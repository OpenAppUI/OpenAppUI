//! [`HitTestPaneWidget`] — most-recent pointer-event Widget pane.
//!
//! # Render shape — most-recent dispatch
//!
//! The pane shows the most-recent dispatch rather than a live pointer-path
//! overlay. A live overlay would require streaming
//! the inspected-window's pointer position into the DevTools window
//! every frame — a cross-window data path the
//! no-feedback-loop rule forbids (the DevTools pane MUST
//! read ONLY from the [`crate::DevToolsSubscriber`] ring buffer, not
//! from inspected-widget arena state). The most-recent-dispatch shape
//! consumes the [`crate::panes::HitTestPane`] query object
//! cleanly: one history slot, render the last `PointerDispatch`'s
//! propagation path as a Column of rows.
//!
//! # Composition
//!
//! Leaf widget that custom-paints a header + a column of rows. The
//! header shows the dispatch kind + wall-time. Each row in the body
//! shows one span id from `PointerDispatch::propagation_path` with a
//! "handled=true/false" annotation derived from
//! `PointerDispatch::handled_by`. Unlike [`crate::panes_widget::event_log`], which hosts
//! a virtualized list, this pane paints its rows itself.
//!
//! # Span-name resolution — render `SpanId` u64
//!
//! The query object exposes `propagation_path: Vec<SpanId>` —
//! the spans' ids only, not their names (the
//! `PointerDispatch` struct has no
//! `name` field). Rather than join back through the ring (which would
//! complicate the paint path), each row renders the canonical
//! `SpanId::as_u64()` value. This matches the existing
//! [`crate::panes_widget::signal_backtrace::SignalBacktracePane`]
//! pattern (it also renders `parent.as_u64()` as the span identifier).
//!
//! # Theme witness
//!
//! Per-row text color reads `ctx.theme.color` per paint. The pane
//! background reads `ctx.theme.background`. PNG goldens pin both
//! light/dark variants per pseudo-state.
//!
//! # No-feedback-loop rule
//!
//! Reads ONLY [`crate::with_current_subscriber`] — no subscription to
//! inspected-widget arena state. The most-recent-dispatch shape is the
//! canonical no-feedback-loop-compliant render shape.

use std::rc::Rc;

use openapp_geo::space::{Point, Rect};
use openapp_geo::Size;
use openapp_platform::UiEvent;
use openapp_text::LaidOutParagraph;
use openapp_widget::{AccessibilityNode, EventCtx, EventResult, PaintCtx, Renderable, Widget};

use crate::inner::event_log_view::{event_log_setting, EventLogSetting};
use crate::inner::panes::{HitTestPane as HitTestQuery, PointerDispatch};
use crate::inner::subscriber::{RingDerived, RingEpochGate};

/// Header strip height (room for "HitTest — kind=PointerDown @<wall>ns").
const HEADER_HEIGHT: f32 = 22.0;

/// Inset of the `pane_kit::header` band from `bounds` (pane margin 4 +
/// rounded-corner clearance 4) so the square band sits cleanly inside the pane.
const HEADER_BAND_INSET: f32 = 8.0;

/// Per-row height in logical pixels.
const ROW_HEIGHT: f32 = 18.0;

/// Row text font size.
const FONT_SIZE: f32 = 12.0;

/// Header text font size.
const HEADER_FONT_SIZE: f32 = 13.0;

/// Inner padding.
const PADDING: f32 = 8.0;

/// **Per-pane vertical-scroll prerequisite** — upper bound on the number
/// of propagation-path rows the pane's size door folds into the content
/// height, so the reported height can never grow unbounded. Matches the
/// `depth_to_dispatch` hop ceiling (256) in
/// [`crate::inner::panes::HitTestPane::dispatches`], which is the largest
/// `propagation_path` a single dispatch can ever yield — so this cap is
/// never reached in practice and `layout()` reports the FULL painted row
/// count for every real dispatch (paint-neutral). `paint()` itself has no
/// count cap (it clips against the pane rect), so layout under no realistic
/// input under-reports what paint draws.
const MAX_PATH_ROWS: usize = 256;

/// HitTest-overlay toggle chip width, in logical pixels.
const HIT_TEST_TOGGLE_CHIP_WIDTH: f32 = 150.0;

/// Compute the "Show HitTest overlay" toggle chip's
/// `Rect` for a given pane `bounds`. Promoted from inline math inside
/// `paint()` so [`Widget::handle`] uses the EXACT same geometry
/// the paint pass draws.
#[inline]
fn compute_hit_test_toggle_chip_rect<S>(
    bounds: openapp_geo::space::Rect<S>,
) -> openapp_geo::space::Rect<S> {
    openapp_geo::space::Rect::<S> {
        origin: openapp_geo::space::Point::<S>::new(
            bounds.origin.x + bounds.size.width - HIT_TEST_TOGGLE_CHIP_WIDTH - PADDING,
            bounds.origin.y + PADDING,
        ),
        size: Size {
            width: HIT_TEST_TOGGLE_CHIP_WIDTH,
            height: HEADER_HEIGHT - 4.0,
        },
    }
}

/// HitTest Widget pane — renders the most-recent pointer dispatch's
/// propagation path as a vertical list of "span N — handled=true/false"
/// rows.
///
/// # HitTest-overlay toggle
///
/// The header chip paints and inverts the same shared flag used by the status
/// bar, shortcuts and inspected runtime. The setter invalidates the epoch and
/// wakes paint; this pane has no local mirror.
pub struct HitTestPaneWidget {
    /// Last-painted bounds in window-local logical pixels.
    ///
    /// Recorded by [`Renderable::paint`] each frame; consumed by
    /// [`Widget::handle`] so the HitTest-toggle chip click
    /// hit-test operates on the EXACT same `Rect` the visible chip
    /// was painted at, like
    /// `DevToolsRoot::last_painted_bounds`.
    geometry_bounds: openapp_widget::GeometryBounds,
    /// phase4.7c PART 1 — single-sourced ring-epoch repaint gate (repaint only
    /// when the ring grew; idle ⇒ idle-skip). See [`RingEpochGate`].
    epoch_gate: RingEpochGate,
    /// The latest dispatch, derived once per ring revision (and the
    /// motion choice) and shared by the size door and paint (a resize
    /// re-measures without re-querying).
    latest: RingDerived<(bool, Option<Rc<DispatchSnapshot>>)>,
    /// The Event Log's pointer-motion choice, shared: motion
    /// is left out of the pane unless the log shows it.
    log_setting: Rc<EventLogSetting>,
}

impl HitTestPaneWidget {
    /// Project a committed paint observation through this mounted owner's frame.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn native_committed_point_for_test(
        &self,
        frame: &openapp_widget::Frame<'_>,
        point: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) -> Option<openapp_geo::space::Point<openapp_geo::space::Window>> {
        self.geometry_bounds.get()?;
        self.geometry_bounds
            .to_window(frame, self.geometry_bounds.to_local(point))
    }

    /// Construct a new HitTestPaneWidget with the HitTest-overlay
    /// toggle disabled (BC #4 default).
    #[must_use]
    pub fn new() -> Self {
        Self {
            geometry_bounds: Default::default(),
            epoch_gate: RingEpochGate::new(),
            latest: RingDerived::new(),
            log_setting: event_log_setting(),
        }
    }
}

impl Default for HitTestPaneWidget {
    fn default() -> Self {
        Self::new()
    }
}

/// Owned snapshot of one [`crate::panes::PointerDispatch`]. Lives
/// outside the closure so the paint loop owns the data with no
/// subscriber-mutex held.
struct DispatchSnapshot {
    wall_time_ns: u64,
    kind: Option<String>,
    propagation_path: Vec<u64>,
    handled_by: Option<u64>,
}

impl Renderable for HitTestPaneWidget {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // phase4.7c PART 1 — record the ring epoch we render at (epoch-gate).
        self.epoch_gate.mark_painted();
        // P4.31 — record the last-painted bounds so
        // `Widget::handle` can resolve a chip click against the
        // EXACT same `Rect` the visible chip was painted at.

        // D9 BINDING — theme-driven background + text colors. AP#15
        // Part B: coherent fallback — when the theme background is
        // transparent (`root_default`) the dark-grey sentinel keeps the
        // pane bounds visible AND is paired with LIGHT text (not the
        // pre-fix BLACK `ctx.theme.color`) so the degraded path clears
        // WCAG AA. See
        // `crate::inner::chrome_fallback::resolve_chrome_paint`.
        let (bg, text_color) = crate::inner::chrome_fallback::resolve_chrome_paint(&ctx.theme);
        let _ = &bg;
        crate::inner::chrome_fallback::paint_pane_surface(ctx, bounds);

        // D-02 — the latest dispatch for this ring revision (shared with the
        // size door).
        let motion = self.log_setting.shown().motion;
        let snapshot = self
            .latest
            .get_keyed(motion, |&motion| latest_dispatch(motion));

        // Header line — pane label.
        let header_text = match &snapshot {
            Some(s) => {
                let kind_str = s.kind.as_deref().unwrap_or("<unknown>");
                format!(
                    "HitTest — kind={kind_str} @{}ns ({} hop{})",
                    s.wall_time_ns,
                    s.propagation_path.len(),
                    if s.propagation_path.len() == 1 {
                        ""
                    } else {
                        "s"
                    }
                )
            }
            None => "HitTest — (no pointer events captured yet)".to_string(),
        };
        // du-02 — draw the pane label through the shared `pane_kit::header`
        // band. Behaviour-preserving: the band occupies the reserved header
        // strip (bottom rule at `PADDING + HEADER_HEIGHT`, the rows-region
        // top), so the rows region is UNCHANGED; the overlay-toggle chip below
        // still paints ON TOP of the band.
        let header_rect = Rect {
            origin: Point::new(
                bounds.origin.x + HEADER_BAND_INSET,
                bounds.origin.y + HEADER_BAND_INSET,
            ),
            size: Size {
                width: (bounds.size.width - 2.0 * HEADER_BAND_INSET).max(0.0),
                height: HEADER_HEIGHT,
            },
        };
        // P4.31 — the overlay-toggle chip geometry is computed FIRST (a pure
        // fn of `bounds`) so the header collision rule can reserve it.
        let toggle_chip_rect = compute_hit_test_toggle_chip_rect(bounds);
        // dr-00 (V1) — draw the title through the kit's action slot (mirroring
        // the flame graph's FPS chip): reserve the chip's width on the header
        // band's right so the title ELIDES clear of it, instead of running
        // under the chip (the golden showed the chip sitting across the title).
        let band_right = header_rect.origin.x + header_rect.size.width;
        let actions_width = (band_right - toggle_chip_rect.origin.x).max(0.0) + 4.0;
        crate::inner::pane_kit::header_with_actions(
            ctx,
            header_rect,
            &header_text,
            None,
            actions_width,
        );

        // ─── P4.27d Sub-D — "Show HitTest overlay" toggle chip ────────
        //
        // Same shape as the FrameFlameGraphPane FPS-toggle chip
        // (`panes_widget/flame_graph.rs` § "P4.27d Sub-D"). Click-to-
        // toggle is a Phase 5 follow-on; programmatic toggling via
        // `set_hit_test_overlay_enabled` is the v0.1 shape.
        // P4.31 — geometry computed via
        // `compute_hit_test_toggle_chip_rect` so the paint pass +
        // click hit-test (`Widget::handle`) share a single
        // source of truth.
        let toggle_active = crate::overlays::hit_test_overlay_enabled();
        let toggle_label = "Show HitTest overlay";
        crate::inner::chrome_fallback::paint_chip(ctx, toggle_chip_rect, toggle_active);
        let toggle_para = LaidOutParagraph::from_simple_string(
            toggle_label,
            HEADER_FONT_SIZE,
            text_color,
            crate::inner::DEVTOOLS_TEXT_DIRECTION,
        );
        ctx.painter.draw_paragraph(
            &toggle_para,
            Point::new(
                toggle_chip_rect.origin.x + 8.0,
                toggle_chip_rect.origin.y + 3.0,
            ),
        );

        let Some(snapshot) = snapshot else {
            return;
        };

        // Render rows below the header.
        let rows_origin_y = bounds.origin.y + PADDING + HEADER_HEIGHT;
        let row_max_y = bounds.origin.y + bounds.size.height - ROW_HEIGHT;
        let mut y = rows_origin_y;
        if snapshot.propagation_path.is_empty() {
            // The dispatch exists but had no resolvable propagation path
            // (no `widget::handle` ancestors). Render a hint so the user
            // sees that an event arrived but its path was empty.
            let hint = LaidOutParagraph::from_simple_string(
                "(propagation path empty — no widget::handle ancestors)",
                FONT_SIZE,
                text_color,
                crate::inner::DEVTOOLS_TEXT_DIRECTION,
            );
            ctx.painter
                .draw_paragraph(&hint, Point::new(bounds.origin.x + PADDING, y));
            return;
        }
        for span_id in &snapshot.propagation_path {
            if y > row_max_y {
                break;
            }
            let handled = snapshot.handled_by == Some(*span_id);
            let row_text = format!("span #{span_id} — handled={handled}");
            let p = LaidOutParagraph::from_simple_string(
                &row_text,
                FONT_SIZE,
                text_color,
                crate::inner::DEVTOOLS_TEXT_DIRECTION,
            );
            ctx.painter
                .draw_paragraph(&p, Point::new(bounds.origin.x + PADDING, y));
            y += ROW_HEIGHT;
        }
    }
}

/// The most recent pointer dispatch (history_len=1 — the query returns the
/// trailing-1 dispatch; pointer motion only when `motion`),
/// materialized inside the closure so it is rendered with no subscriber lock
/// held. `None` before any dispatch (or without a subscriber).
fn latest_dispatch(motion: bool) -> Option<Rc<DispatchSnapshot>> {
    crate::with_current_subscriber(|sub| {
        let query = HitTestQuery { history_len: 1 };
        query
            .dispatches_shown(sub, motion)
            .into_iter()
            .next_back()
            .map(|d: PointerDispatch| {
                Rc::new(DispatchSnapshot {
                    wall_time_ns: d.wall_time_ns,
                    kind: d.kind,
                    propagation_path: d.propagation_path.iter().map(|s| s.as_u64()).collect(),
                    handled_by: d.handled_by.map(|s| s.as_u64()),
                })
            })
    })
    .flatten()
}

/// The pane's one height formula (its true content height), read
/// by the leaf-size door from the same per-revision dispatch paint draws.
fn natural_height(
    latest: &RingDerived<(bool, Option<Rc<DispatchSnapshot>>)>,
    setting: &EventLogSetting,
) -> f32 {
    let row_count = latest
        .get_keyed(setting.shown_untracked().motion, |&motion| {
            latest_dispatch(motion)
        })
        // paint() draws one row per span, OR a single hint row when the path
        // is empty-but-present; no dispatch captured yet -> header-only.
        .map_or(0, |d| d.propagation_path.len().max(1))
        .min(MAX_PATH_ROWS);

    PADDING + HEADER_HEIGHT + (row_count as f32) * ROW_HEIGHT + PADDING
}

impl Widget for HitTestPaneWidget {
    // U5-1 a3 — fills its width, reports its true content height.
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let latest = self.latest.clone();
        let setting = Rc::clone(&self.log_setting);
        super::size_door::fill_width_measure(move || natural_height(&latest, &setting))
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        super::size_door::fill_width()
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.geometry_bounds))
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    /// "Show HitTest overlay" toggle-chip click handler.
    ///
    /// Mirrors [`crate::FrameFlameGraphPane`]'s FPS-toggle handler.
    /// Routes `MouseDown { Left, pos, .. }`:
    ///
    /// 1. Read the current canonical owner bounds. Zero-rect → ignore.
    /// 2. Click inside `compute_hit_test_toggle_chip_rect` flips
    ///    the HitTest-overlay state (the shared flag via [`crate::overlays::set_hit_test_overlay_enabled`]).
    /// 3. Out-of-chip clicks (the propagation-path body) return
    ///    [`EventResult::Ignored`].
    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::MouseDown {
            pos,
            button: openapp_platform::MouseButton::Left,
            ..
        } = event
        {
            let local_pos = self.geometry_bounds.to_local(*pos);
            let pos = &local_pos;
            let bounds = self
                .geometry_bounds
                .local()
                .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
            if bounds.size.width <= 0.0 || bounds.size.height <= 0.0 {
                return EventResult::Ignored;
            }
            let chip = compute_hit_test_toggle_chip_rect(bounds);
            if pos.x >= chip.origin.x
                && pos.x < chip.origin.x + chip.size.width
                && pos.y >= chip.origin.y
                && pos.y < chip.origin.y + chip.size.height
            {
                let current = crate::overlays::hit_test_overlay_enabled();
                // The shared setter invalidates the epoch and wakes paint.
                crate::overlays::set_hit_test_overlay_enabled(!current);
                return EventResult::Handled;
            }
        }
        EventResult::Ignored
    }

    /// phase4.7c PART 1 — EPOCH-GATED repaint (retires the `-> true` storm):
    /// repaint only when the trace ring grew since last paint, so an idle
    /// DevTools window idle-skips (ZERO frames) while a real inspected change
    /// still refreshes. Single-sourced via `RingEpochGate`; production wake
    /// scheduled by the `set_devtools_ring_wake_callback` bridge.
    fn wants_continuous_repaint(&self) -> bool {
        self.epoch_gate.wants_repaint()
    }

    fn type_name(&self) -> &'static str {
        "HitTestPaneWidget"
    }

    /// Focusable so the shell's Cmd+7 (switch to Input + focus HitTest)
    /// lands keyboard focus here and it survives the tab-ring rebuild.
    fn is_focusable(&self) -> bool {
        true
    }

    fn accessibility(&self) -> Option<AccessibilityNode> {
        // P4.27d migrates the full AccessKit tree.
        None
    }
}
