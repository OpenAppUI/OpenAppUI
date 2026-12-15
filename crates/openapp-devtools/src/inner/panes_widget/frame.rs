//! [`FramePane`], the per-frame report table with an expandable
//! detail band (Graphite Rail + Inspector).
//!
//! # What it answers
//!
//! "What did the last frame do?" — the question the harness answers in tests
//! via `HeadlessHarness::last_frame`, surfaced LIVE. One row per
//! [`openapp_widget::devtools_bridge::FrameRecord`] the bridge ring holds
//! (newest first), columns `# · ms · evt · wri · eff · lay · dmg · paint · ax
//! · wake`. The `ms` cell paints [`dp::DANGER`] over the 16.6 ms budget and
//! [`dp::WARN`] over 12 ms (state is never colour-only — the number itself is
//! the datum). Selecting/expanding a row opens a [`dp::SURFACE_SUNKEN`] detail
//! band of [`pane_kit::kv_row`]s: the dispatched events (kind → claiming widget
//! id → result), signal writes, effects, layout nodes re-solved, damage rects,
//! paint ops, AX builds, and the wake decision.
//!
//! # Data source (no new read seam)
//!
//! Reads [`openapp_widget::devtools_bridge::frame_records`] per paint — a value
//! copy of the published ring, never a reference into the inspected arena and
//! never a subscription to an inspected-window signal. The demand that fills
//! the ring (`FrameReports`) is turned on/off by the pane's owner
//! ([`super::super::window_widget`]'s Performance left slot) so the ring stays
//! empty — and the idle cost stays nil — while the pane is hidden.
//!
//! # Custom paint
//!
//! Like [`super::flame_graph::FrameFlameGraphPane`] and
//! [`super::dirty_diff::DirtyDiffPaneWidget`], this pane is a single custom-paint
//! leaf (the 10-column table + detail band are painted directly through
//! `pane_kit` helpers) rather than a composed `virtual_list` of child widgets:
//! the per-cell colour + the in-place detail band do not map onto a row
//! template, and a leaf keeps the swap in the Performance slot a plain
//! structural child. The visible-window is the rows that fit; the ring is
//! capped at 120 frames.

use std::cell::Cell;

use openapp_geo::space::{Committed, Point, Rect};
use openapp_geo::Size;
use openapp_paint::{Color, Paint};
use openapp_platform::{Key, MouseButton, NextWake, UiEvent};
use openapp_signals::Signal;
use openapp_widget::devtools_bridge::{self, FrameRecord};
use openapp_widget::{AccessibilityNode, EventCtx, EventResult, PaintCtx, Renderable, Widget};

use crate::inner::devtools_palette as dp;
use crate::inner::pane_kit;

/// The 16.6 ms per-frame budget (60 fps). `ms` over this paints [`dp::DANGER`].
const BUDGET_MS: f32 = 16.6;
/// The "near budget" threshold (ms over this but under [`BUDGET_MS`] paints
/// [`dp::WARN`]).
const WARN_MS: f32 = 12.0;

/// `Flame` view index of the Performance left slot's `[Flame | Frames]` switch.
pub(crate) const VIEW_FLAME: usize = 0;
/// `Frames` view index of the Performance left slot's `[Flame | Frames]` switch.
pub(crate) const VIEW_FRAMES: usize = 1;

/// The ten report columns, in paint order: (label, cell width in logical px).
/// The header row + every data row lay their cells out at the same running-sum
/// x, so the columns line up.
const COLS: [(&str, f32); 10] = [
    ("#", 40.0),
    ("ms", 42.0),
    ("evt", 30.0),
    ("wri", 32.0),
    ("eff", 30.0),
    ("lay", 32.0),
    ("dmg", 36.0),
    ("paint", 44.0),
    ("ax", 28.0),
    ("wake", 40.0),
];

/// Header band + column-header row + data-row pitch (logical px).
const HEADER_H: f32 = pane_kit::HEADER_HEIGHT;
const COLHEAD_H: f32 = pane_kit::ROW_HEIGHT;
const ROW_H: f32 = pane_kit::ROW_HEIGHT;

/// `[Flame|Frames]` switch chip geometry (right-aligned in the header band).
const SWITCH_CHIP_W: f32 = 56.0;
const SWITCH_CHIP_H: f32 = 20.0;
const SWITCH_GAP: f32 = 4.0;
const SWITCH_INSET: f32 = 8.0;

/// One frame's row, projected from a [`FrameRecord`] into display cells (the
/// pane's "row model"). Newest-first order matches the pane's paint order.
#[derive(Clone, Debug)]
pub struct FrameRowData {
    /// The record's `frame_index` (the `#` cell).
    pub frame_index: u64,
    /// Wall-clock frame duration in milliseconds (the `ms` cell value).
    pub ms: f32,
    /// Dispatched-event count (the `evt` cell).
    pub events: usize,
    /// Signal writes drained (`wri`).
    pub signal_writes: usize,
    /// Subscriber notifications run (`eff`).
    pub effects_run: usize,
    /// Layout subtrees re-solved (`lay`).
    pub layout_solved: usize,
    /// Damage rects (`dmg`).
    pub damage: usize,
    /// Paint ops (`paint`).
    pub paint_ops: usize,
    /// AX tree builds (`ax`).
    pub ax_builds: usize,
    /// Wake decision (`wake`), formatted.
    pub wake: String,
    /// The detail-band key/value pairs for this row (events / writes / … ).
    pub detail: Vec<(String, String)>,
}

impl FrameRowData {
    /// The token the `ms` cell paints in — [`dp::DANGER`] over the 16.6 ms
    /// budget, [`dp::WARN`] over 12 ms, else [`dp::TEXT_PRIMARY`]. The INVARIANT
    /// the witness pins (which token at which threshold), single-sourced with
    /// [`FramePane::paint`].
    #[must_use]
    pub fn ms_color(&self) -> Color {
        if self.ms > BUDGET_MS {
            dp::DANGER
        } else if self.ms > WARN_MS {
            dp::WARN
        } else {
            dp::TEXT_PRIMARY
        }
    }
}

/// Format a [`NextWake`] for the `wake` cell.
fn fmt_wake(wake: NextWake) -> String {
    wake.name().to_string()
}

/// Summarise a record's dispatched events for the detail band's first row:
/// `kind → #id (result)` joined by ` · ` (all events, so the witness can find
/// the claiming widget by identity). `#id` is the claiming widget's raw id, or
/// `—` when nothing claimed the event.
fn fmt_events(record: &FrameRecord) -> String {
    if record.report.events.is_empty() {
        return "none".to_string();
    }
    record
        .report
        .events
        .iter()
        .map(|e| {
            let claimed = match e.claimed_by {
                Some(id) => format!("#{}", id.raw().get()),
                None => "—".to_string(),
            };
            format!("{} → {} ({:?})", e.kind, claimed, e.result)
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Project the bridge ring into newest-first display rows.
fn project_rows() -> Vec<FrameRowData> {
    devtools_bridge::frame_records()
        .into_iter()
        .rev()
        .map(|record| {
            let r = &record.report;
            let ms = record.duration.as_secs_f64() as f32 * 1000.0;
            let detail = vec![
                ("events".to_string(), fmt_events(&record)),
                ("writes".to_string(), r.signal_writes.to_string()),
                ("effects".to_string(), r.effects_run.to_string()),
                ("layout".to_string(), r.layout_solved.to_string()),
                ("damage".to_string(), format!("{} rect(s)", r.damage.len())),
                ("paint".to_string(), r.paint_ops.to_string()),
                ("ax".to_string(), r.ax_builds.to_string()),
                ("wake".to_string(), fmt_wake(r.wake)),
            ];
            FrameRowData {
                frame_index: r.frame_index,
                ms,
                events: r.events.len(),
                signal_writes: r.signal_writes,
                effects_run: r.effects_run,
                layout_solved: r.layout_solved,
                damage: r.damage.len(),
                paint_ops: r.paint_ops,
                ax_builds: r.ax_builds,
                wake: fmt_wake(r.wake),
                detail,
            }
        })
        .collect()
}

/// DevTools Frame pane — the per-frame report table.
///
/// Lives in the Performance workspace's left slot under the `[Flame | Frames]`
/// switch; [`FramePane::new`] shares the switch [`Signal`] with the slot so a
/// header-chip click (or Cmd+9) swaps it out for the flame graph.
pub struct FramePane {
    /// The `[Flame | Frames]` view selector, shared with the Performance left
    /// slot (`0` = Flame, `1` = Frames). A click on the header `Flame` chip
    /// writes `VIEW_FLAME` here, which the slot observes to swap this pane out.
    flame_or_frames: Signal<usize>,
    /// The selected row index (into the newest-first projection), or `None`.
    selected: Signal<Option<usize>>,
    /// Whether the selected row's detail band is expanded.
    expanded: Signal<bool>,
    /// Last-painted bounds (window-local logical px), for the row / switch
    /// hit-test in `handle`. Mirrors the shipped pane idiom.
    geometry_bounds: openapp_widget::GeometryBounds,
    /// The ring length observed at the last paint — the repaint gate:
    /// the pane requests a continuous repaint only while the ring is growing.
    last_ring_len: Cell<usize>,
}

impl FramePane {
    /// Construct a Frame pane sharing the `flame_or_frames` view selector with
    /// its Performance-slot owner.
    #[must_use]
    pub fn new(flame_or_frames: Signal<usize>) -> Self {
        Self {
            flame_or_frames,
            selected: Signal::new(None),
            expanded: Signal::new(false),
            geometry_bounds: Default::default(),
            last_ring_len: Cell::new(0),
        }
    }

    /// The pane's row model (newest-first) — the seam a test reads instead of
    /// pixel-scraping the table.
    #[must_use]
    pub fn rows(&self) -> Vec<FrameRowData> {
        project_rows()
    }

    /// The selected row index, or `None`.
    #[must_use]
    pub fn selected(&self) -> Option<usize> {
        self.selected.get()
    }

    /// Whether the selected row's detail band is expanded.
    #[must_use]
    pub fn is_expanded(&self) -> bool {
        self.expanded.get()
    }

    /// Right-to-left `[Flame|Frames]` switch chip rects in the header band:
    /// returns `(flame_rect, frames_rect)`.
    fn switch_rects<S>(
        &self,
        bounds: openapp_geo::space::Rect<S>,
    ) -> (openapp_geo::space::Rect<S>, openapp_geo::space::Rect<S>) {
        let y = bounds.origin.y + (HEADER_H - SWITCH_CHIP_H) * 0.5;
        let frames_x = bounds.origin.x + bounds.size.width - SWITCH_INSET - SWITCH_CHIP_W;
        let flame_x = frames_x - SWITCH_GAP - SWITCH_CHIP_W;
        (
            openapp_geo::space::Rect::<S> {
                origin: openapp_geo::space::Point::<S>::new(flame_x, y),
                size: Size {
                    width: SWITCH_CHIP_W,
                    height: SWITCH_CHIP_H,
                },
            },
            openapp_geo::space::Rect::<S> {
                origin: openapp_geo::space::Point::<S>::new(frames_x, y),
                size: Size {
                    width: SWITCH_CHIP_W,
                    height: SWITCH_CHIP_H,
                },
            },
        )
    }

    /// The detail band height for the currently-selected row (0 when nothing is
    /// selected / expanded).
    fn detail_band_height(&self) -> f32 {
        match self.selected.get() {
            Some(sel) => {
                let rows = project_rows();
                rows.get(sel)
                    .map(|r| r.detail.len() as f32 * pane_kit::KV_ROW_HEIGHT)
                    .unwrap_or(0.0)
            }
            None => 0.0,
        }
    }

    /// Resolve a click at window-local `pos` to the data-row index under it (if
    /// any), honouring the inserted detail band.
    fn row_at<S>(
        &self,
        bounds: openapp_geo::space::Rect<S>,
        pos: openapp_geo::space::Point<S>,
    ) -> Option<usize> {
        let rows = project_rows();
        let expanded = self.expanded.get();
        let sel = self.selected.get();
        let mut y = bounds.origin.y + HEADER_H + COLHEAD_H;
        for i in 0..rows.len() {
            let top = y;
            let bot = top + ROW_H;
            if pos.y >= top && pos.y < bot {
                return Some(i);
            }
            y = bot;
            if expanded && sel == Some(i) {
                y += self.detail_band_height();
            }
            if y > bounds.origin.y + bounds.size.height {
                break;
            }
        }
        None
    }

    /// Select `i` (clamped) and expand its detail band. Re-selecting the
    /// expanded row collapses it.
    fn toggle_row(&self, i: usize) {
        let rows_len = project_rows().len();
        if i >= rows_len {
            return;
        }
        if self.selected.peek() == Some(i) && self.expanded.peek() {
            self.expanded.set(false);
        } else {
            self.selected.set(Some(i));
            self.expanded.set(true);
        }
    }

    /// Move the selection by `delta` (keyboard Up/Down), clamped to the row
    /// range; seeds selection at the top row when nothing is selected.
    fn move_selection(&self, delta: i32) {
        let rows_len = project_rows().len();
        if rows_len == 0 {
            return;
        }
        // With nothing selected, the first Up/Down lands on the TOP row (index
        // 0), not on 0±delta — the selection seeds AT the top, then moves.
        let next = match self.selected.peek() {
            Some(s) => (s as i32 + delta).clamp(0, rows_len as i32 - 1) as usize,
            None => 0,
        };
        self.selected.set(Some(next));
    }
}

impl Renderable for FramePane {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let rows = project_rows();
        self.last_ring_len.set(rows.len());

        // Card surface (floats on BG like every pane).
        pane_kit::paint_pane_surface(ctx, bounds);

        // Header band + title + [Flame|Frames] switch.
        let header = Rect {
            origin: bounds.origin,
            size: Size {
                width: bounds.size.width,
                height: HEADER_H,
            },
        };
        let subtitle = format!("{} frames", rows.len());
        pane_kit::header(ctx, header, "Frame Timeline", Some(&subtitle));
        let (flame_chip, frames_chip) = self.switch_rects(bounds);
        pane_kit::paint_chip(ctx, flame_chip, false);
        crate::inner::pane_kit::chip_label(ctx, flame_chip, "Flame", dp::TEXT_PRIMARY);
        pane_kit::paint_chip(ctx, frames_chip, true);
        crate::inner::pane_kit::chip_label(ctx, frames_chip, "Frames", dp::TEXT_PRIMARY);

        if rows.is_empty() {
            let body = Rect {
                origin: Point::new(bounds.origin.x, bounds.origin.y + HEADER_H),
                size: Size {
                    width: bounds.size.width,
                    height: (bounds.size.height - HEADER_H).max(0.0),
                },
            };
            pane_kit::empty_state(
                ctx,
                body,
                "No frames captured yet",
                "The Frames view records each inspected frame while it is open",
            );
            return;
        }

        // Column-header row.
        let colhead = Rect {
            origin: Point::new(bounds.origin.x, bounds.origin.y + HEADER_H),
            size: Size {
                width: bounds.size.width,
                height: COLHEAD_H,
            },
        };
        paint_cells(
            ctx,
            colhead,
            &COLS
                .iter()
                .map(|(l, _)| (*l).to_string())
                .collect::<Vec<_>>(),
            dp::TEXT_SECONDARY,
            None,
        );

        // Data rows (newest first), inserting the detail band after the
        // expanded selected row.
        let sel = self.selected.get();
        let expanded = self.expanded.get();
        let mut y = bounds.origin.y + HEADER_H + COLHEAD_H;
        let bottom = bounds.origin.y + bounds.size.height;
        for (i, row) in rows.iter().enumerate() {
            if y >= bottom {
                break;
            }
            let rect = Rect {
                origin: Point::new(bounds.origin.x, y),
                size: Size {
                    width: bounds.size.width,
                    height: ROW_H,
                },
            };
            let is_sel = sel == Some(i);
            pane_kit::row(
                ctx,
                rect,
                "",
                pane_kit::RowState {
                    selected: is_sel,
                    zebra_odd: i % 2 == 1,
                    ..pane_kit::RowState::default()
                },
            );
            let cells = vec![
                row.frame_index.to_string(),
                format!("{:.1}", row.ms),
                row.events.to_string(),
                row.signal_writes.to_string(),
                row.effects_run.to_string(),
                row.layout_solved.to_string(),
                row.damage.to_string(),
                row.paint_ops.to_string(),
                row.ax_builds.to_string(),
                row.wake.clone(),
            ];
            // The `ms` cell (index 1) is the only per-value colour cell.
            paint_cells(
                ctx,
                rect,
                &cells,
                dp::TEXT_PRIMARY,
                Some((1, row.ms_color())),
            );
            y += ROW_H;

            if expanded && is_sel {
                let band_h = row.detail.len() as f32 * pane_kit::KV_ROW_HEIGHT;
                let band = Rect {
                    origin: Point::new(bounds.origin.x, y),
                    size: Size {
                        width: bounds.size.width,
                        height: band_h,
                    },
                };
                ctx.painter
                    .fill_rect(band, &Paint::Solid(dp::SURFACE_SUNKEN));
                let mut ky = y;
                for (k, v) in &row.detail {
                    let kv = Rect {
                        origin: Point::new(bounds.origin.x, ky),
                        size: Size {
                            width: bounds.size.width,
                            height: pane_kit::KV_ROW_HEIGHT,
                        },
                    };
                    pane_kit::kv_row(ctx, kv, k, v);
                    ky += pane_kit::KV_ROW_HEIGHT;
                }
                y += band_h;
            }
        }
    }
}

impl Widget for FramePane {
    // U5-1 a3 — fills both axes, declared.
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        super::size_door::fill()
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        super::size_door::fill_both()
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.geometry_bounds))
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        match event {
            UiEvent::MouseDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                let local_pos = self.geometry_bounds.to_local(*pos);
                let pos = &local_pos;
                let bounds = self
                    .geometry_bounds
                    .local()
                    .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
                if bounds.size.width <= 0.0 || bounds.size.height <= 0.0 {
                    return EventResult::Ignored;
                }
                // The header `[Flame|Frames]` switch — a click on `Flame` swaps
                // this pane out (the slot observes `flame_or_frames`).
                let (flame_chip, _frames_chip) = self.switch_rects(bounds);
                if (flame_chip).contains(*pos) {
                    self.flame_or_frames.set(VIEW_FLAME);
                    return EventResult::Handled;
                }
                if let Some(i) = self.row_at(bounds, *pos) {
                    self.toggle_row(i);
                    return EventResult::Handled;
                }
                EventResult::Ignored
            }
            UiEvent::KeyDown { key, .. } => match key {
                Key::ArrowDown => {
                    self.move_selection(1);
                    EventResult::Handled
                }
                Key::ArrowUp => {
                    self.move_selection(-1);
                    EventResult::Handled
                }
                Key::ArrowRight | Key::Space => {
                    if let Some(sel) = self.selected.peek() {
                        self.selected.set(Some(sel));
                        self.expanded.set(true);
                        return EventResult::Handled;
                    }
                    EventResult::Ignored
                }
                Key::ArrowLeft => {
                    self.expanded.set(false);
                    EventResult::Handled
                }
                _ => EventResult::Ignored,
            },
            _ => EventResult::Ignored,
        }
    }

    fn is_focusable(&self) -> bool {
        true
    }

    fn wants_continuous_repaint(&self) -> bool {
        project_rows().len() != self.last_ring_len.get()
    }

    fn type_name(&self) -> &'static str {
        "FramePane"
    }

    fn accessibility(&self) -> Option<AccessibilityNode> {
        None
    }
}

/// Paint the ten column cells into `rect` at the running-sum column x. `base`
/// is the default cell colour; `override_cell` optionally recolours one cell
/// (the `ms` value).
fn paint_cells(
    ctx: &mut PaintCtx<'_>,
    rect: Rect<Committed>,
    cells: &[String],
    base: Color,
    override_cell: Option<(usize, Color)>,
) {
    let mut x = rect.origin.x + pane_kit::INSET;
    for (i, (_, width)) in COLS.iter().enumerate() {
        let Some(text) = cells.get(i) else { break };
        let color = match override_cell {
            Some((idx, c)) if idx == i => c,
            _ => base,
        };
        let para = openapp_text::LaidOutParagraph::from_simple_string(
            text,
            12.0,
            color,
            crate::inner::DEVTOOLS_TEXT_DIRECTION,
        );
        let y = rect.origin.y + (rect.size.height - para.height()).max(0.0) * 0.5;
        ctx.painter.draw_paragraph(&para, Point::new(x, y));
        x += width;
    }
}
