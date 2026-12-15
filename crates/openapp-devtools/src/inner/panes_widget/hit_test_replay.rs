//! [`HitTestReplayPaneWidget`] — 50-dispatch replay Widget pane.
//!
//! # Render shape — single-line row per dispatch
//!
//! Each row is a single-line summary: `@<wall>ns kind=<kind> @(<x>,<y>) hops=<N>
//! handled_by=<sid|none>` — the `@(<x>,<y>)` click coordinate
//! is the "where was the click", rendered from
//! [`crate::panes::PointerDispatch::click_point`]; non-pointer (or
//! legacy) dispatches with no position render `@(—)`. The
//! expandable-row interaction would
//! require `Widget::handle` PointerDown routing + per-row state
//! storage (a `Cell<Option<usize>>` tracking the expanded row id) —
//! which the read-only tabular shape does not have.
//!
//! # Composition
//!
//! Leaf widget that custom-paints a header + a column of rows. Same
//! pattern as [`crate::panes_widget::event_log::EventLogPane`] but
//! reads from [`crate::panes::HitTestReplay::dispatches`] instead of
//! the chronological event ring. Newest-first within the dispatch
//! window — most recent dispatch renders first.
//!
//! # Theme witness
//!
//! Per-row text color reads `ctx.theme.color` per paint. Pane
//! background reads `ctx.theme.background`. PNG goldens pin
//! light/dark variants per pseudo-state.
//!
//! # No-feedback-loop rule
//!
//! Reads ONLY [`crate::with_current_subscriber`]; no inspected-widget
//! arena subscription.

use std::rc::Rc;

use openapp_geo::space::{Point, Rect};
use openapp_geo::Size;
use openapp_text::LaidOutParagraph;
use openapp_widget::{AccessibilityNode, PaintCtx, Renderable, Widget};

use crate::inner::event_log_view::{event_log_setting, EventLogSetting};
use crate::inner::panes::{HitTestReplay, PointerDispatch};
use crate::inner::subscriber::{RingDerived, RingEpochGate};

/// Default replay-window size in dispatches. Matches the
/// [`HitTestReplay::default()`] (50).
const REPLAY_WINDOW: usize = 50;

/// Per-row line height in logical pixels.
const ROW_HEIGHT: f32 = 18.0;

/// Row text font size.
const FONT_SIZE: f32 = 12.0;

/// Header strip height.
const HEADER_HEIGHT: f32 = 22.0;

/// Inset of the `pane_kit::header` band from `bounds` (pane margin 4 +
/// rounded-corner clearance 4) so the square band sits cleanly inside the pane.
const HEADER_BAND_INSET: f32 = 8.0;

/// Inner padding.
const PADDING: f32 = 8.0;

/// HitTestReplay Widget pane — renders the trailing 50 pointer
/// dispatches as a vertical scrolling list of one-line summary rows.
///
/// # Construction
///
/// Instantiate with [`Self::new`] (canonical 50-dispatch window) or
/// [`Self::with_history_len`], and insert into the Tabs shell.
pub struct HitTestReplayPaneWidget {
    /// Number of trailing dispatches to render. Default
    /// [`REPLAY_WINDOW`] = 50.
    history_len: usize,
    /// phase4.7c PART 1 — single-sourced ring-epoch repaint gate (repaint only
    /// when the ring grew; idle ⇒ idle-skip). See [`RingEpochGate`].
    epoch_gate: RingEpochGate,
    /// The trailing dispatches, derived once per ring revision and
    /// shared by the size door and paint (a resize re-measures without
    /// re-querying the ring).
    dispatches: RingDerived<(bool, Rc<Vec<PointerDispatch>>)>,
    /// The Event Log's pointer-motion choice, shared: motion
    /// is left out of the replay unless the log shows it.
    log_setting: Rc<EventLogSetting>,
}

impl HitTestReplayPaneWidget {
    /// Construct a new HitTestReplayPaneWidget with the canonical 50-
    /// dispatch window.
    #[must_use]
    pub fn new() -> Self {
        Self::with_history_len(REPLAY_WINDOW)
    }

    /// A pane rendering the trailing `history_len` dispatches.
    #[must_use]
    pub fn with_history_len(history_len: usize) -> Self {
        Self {
            history_len,
            epoch_gate: RingEpochGate::new(),
            dispatches: RingDerived::new(),
            log_setting: event_log_setting(),
        }
    }

    /// The number of trailing dispatches this pane renders.
    #[must_use]
    pub fn history_len(&self) -> usize {
        self.history_len
    }
}

impl Default for HitTestReplayPaneWidget {
    fn default() -> Self {
        Self::new()
    }
}

impl Renderable for HitTestReplayPaneWidget {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // phase4.7c PART 1 — record the ring epoch we render at (epoch-gate).
        self.epoch_gate.mark_painted();
        // D9 BINDING — theme-driven background + text colors. AP#15
        // Part B: coherent fallback — transparent `root_default` bg pairs
        // the dark-grey fallback with LIGHT text (not the pre-fix BLACK
        // `ctx.theme.color`) so the degraded path clears WCAG AA. See
        // `crate::inner::chrome_fallback::resolve_chrome_paint`.
        let (bg, text_color) = crate::inner::chrome_fallback::resolve_chrome_paint(&ctx.theme);
        let _ = &bg;
        crate::inner::chrome_fallback::paint_pane_surface(ctx, bounds);

        // Header strip — pane label + window size.
        let header_text = format!(
            "HitTest Replay — last {} pointer dispatches (newest first)",
            self.history_len
        );
        // du-02 — draw the header through the shared `pane_kit::header` band.
        // Behaviour-preserving: the band occupies the reserved header strip
        // (bottom rule at `PADDING + HEADER_HEIGHT`, the rows-region top), so
        // the rows region is UNCHANGED.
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
        crate::inner::pane_kit::header(ctx, header_rect, &header_text, None);

        // Materialize the snapshot inside the closure; render outside.
        // The query returns oldest-first; reverse for newest-first
        // (matches the EventLog pane's newest-first row ordering).
        // D-02 — the per-revision dispatches the size door also reads.
        let motion = self.log_setting.shown().motion;
        let dispatches = self.dispatches.get_keyed(motion, |&motion| {
            trailing_dispatches(self.history_len, motion)
        });
        let rows: Vec<String> = dispatches
            .iter()
            .rev()
            .map(|d| {
                let kind_str = d.kind.as_deref().unwrap_or("<unknown>");
                let hops = d.propagation_path.len();
                let handled_str: String = d
                    .handled_by
                    .map(|s| format!("span#{}", s.as_u64()))
                    .unwrap_or_else(|| "none".to_string());
                // P4.7.2 — render the §15.5 "where was the click"
                // coordinate from the materialized `click_point`.
                // Pointer dispatches paint `@(x,y)`; non-pointer (or
                // legacy) dispatches with no position paint `@(—)`, so
                // the `Option<Point>::None` branch never paints a bogus
                // `(0,0)`.
                let point_str: String = match d.click_point {
                    Some(p) => format!("@({:.0},{:.0})", p.x, p.y),
                    None => "@(—)".to_string(),
                };
                format!(
                    "@{}ns kind={kind_str} {point_str} hops={hops} handled_by={handled_str}",
                    d.wall_time_ns
                )
            })
            .collect::<Vec<_>>();

        // Render rows below the header.
        let rows_origin_y = bounds.origin.y + PADDING + HEADER_HEIGHT;
        let row_max_y = bounds.origin.y + bounds.size.height - ROW_HEIGHT;
        let mut y = rows_origin_y;
        let mut painted_any = false;
        for row in rows {
            if y > row_max_y {
                // Clip to the pane's visible rect — scrolling lands in
                // Phase 5 follow-on.
                break;
            }
            // dr-00 (V3) — elide the dispatch row to the card so a long summary
            // no longer runs off the window's right edge (the golden showed the
            // rows/hint stopping mid-word). Shared `pane_kit::elide_to_width`.
            let avail = (bounds.size.width - 2.0 * PADDING - 6.0).max(0.0);
            let shown = crate::inner::pane_kit::elide_to_width(&row, FONT_SIZE, avail);
            let p = LaidOutParagraph::from_simple_string(
                &shown,
                FONT_SIZE,
                text_color,
                crate::inner::DEVTOOLS_TEXT_DIRECTION,
            );
            ctx.painter
                .draw_paragraph(&p, Point::new(bounds.origin.x + PADDING, y));
            y += ROW_HEIGHT;
            painted_any = true;
        }

        if !painted_any {
            // dr-00 (V3) — the empty-state hint elides too (it is the widest
            // string this pane paints; the golden showed it running to the
            // window edge, `… — tr`).
            let avail = (bounds.size.width - 2.0 * PADDING - 6.0).max(0.0);
            let hint_shown = crate::inner::pane_kit::elide_to_width(
                "(no pointer dispatches captured yet — try clicking in the inspected window)",
                FONT_SIZE,
                avail,
            );
            let hint = LaidOutParagraph::from_simple_string(
                &hint_shown,
                FONT_SIZE,
                text_color,
                crate::inner::DEVTOOLS_TEXT_DIRECTION,
            );
            ctx.painter
                .draw_paragraph(&hint, Point::new(bounds.origin.x + PADDING, rows_origin_y));
        }
    }
}

/// The trailing `history_len` pointer dispatches (oldest first; pointer
/// motion only when `motion`), empty without a subscriber.
fn trailing_dispatches(history_len: usize, motion: bool) -> Rc<Vec<PointerDispatch>> {
    Rc::new(
        crate::with_current_subscriber(|sub| {
            HitTestReplay { history_len }.dispatches_shown(sub, motion)
        })
        .unwrap_or_default(),
    )
}

/// The pane's one height formula (its true content height), read
/// by the leaf-size door from the same per-revision dispatches paint draws.
fn natural_height(
    history_len: usize,
    dispatches: &RingDerived<(bool, Rc<Vec<PointerDispatch>>)>,
    setting: &EventLogSetting,
) -> f32 {
    let motion = setting.shown_untracked().motion;
    let dispatch_count = dispatches
        .get_keyed(motion, |&motion| trailing_dispatches(history_len, motion))
        .len();
    // Mirror the query's own `history_len` cap, then floor at one row
    // for the empty-pane minimum (header + the one hint line).
    let rows = dispatch_count.min(history_len).max(1);
    PADDING + HEADER_HEIGHT + (rows as f32) * ROW_HEIGHT + PADDING
}

impl Widget for HitTestReplayPaneWidget {
    // U5-1 a3 — fills its width, reports its true content height.
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let h = self.history_len;
        let dispatches = self.dispatches.clone();
        let setting = Rc::clone(&self.log_setting);
        super::size_door::fill_width_measure(move || natural_height(h, &dispatches, &setting))
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        super::size_door::fill_width()
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    /// phase4.7c PART 1 — EPOCH-GATED repaint (retires the `-> true` storm):
    /// repaint only when the trace ring grew since last paint, so an idle
    /// DevTools window idle-skips (ZERO frames). Single-sourced via
    /// `RingEpochGate`.
    fn wants_continuous_repaint(&self) -> bool {
        self.epoch_gate.wants_repaint()
    }

    fn type_name(&self) -> &'static str {
        "HitTestReplayPaneWidget"
    }

    fn accessibility(&self) -> Option<AccessibilityNode> {
        None
    }
}
