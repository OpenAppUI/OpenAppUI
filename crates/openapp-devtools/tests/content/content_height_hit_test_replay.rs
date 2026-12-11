//! **Phase 4.7c — `HitTestReplayPaneWidget::layout()` reports its TRUE
//! CONTENT HEIGHT** (prerequisite for per-pane vertical scroll).
//!
//! # What this witness pins
//!
//! Before this change every DevTools pane's `layout()` returned
//! `Size { width: max.width, height: max.height }` — fill-the-viewport. A
//! future `scroll_area` wrapping the pane would therefore see content
//! height == viewport height and never scroll. This witness pins the
//! corrected contract: `layout()` returns the pane's NATURAL content
//! height, mirroring exactly how `paint()` stacks rows, so the content can
//! OVERFLOW a small viewport (→ scrollable).
//!
//! The content-height formula (mirrors `hit_test_replay.rs::paint`):
//!
//! ```text
//!   content_height = PADDING            (top padding before the header)
//!                  + HEADER_HEIGHT      (the header strip)
//!                  + rows * ROW_HEIGHT  (one row per dispatch the query returns)
//!                  + PADDING            (bottom padding, symmetric)
//! ```
//!
//! where `rows = dispatch_count.min(history_len).max(1)` — the SAME
//! `HitTestReplay::dispatches` query the pane's `paint()` reads, bounded by
//! the `history_len` cap (= `REPLAY_WINDOW` = 50) so the height can never
//! grow unbounded, and floored at one row so an EMPTY pane returns a
//! sensible minimum (header + the one "(no dispatches …)" hint line) rather
//! than 0 / NaN.
//!
//! # Why this is a faithful AP#15 RED witness
//!
//! Every assertion uses only PRE-EXISTING public APIs
//! (`HitTestReplayPaneWidget`, `Renderable::layout`, `LayoutCtx::new`,
//! `openapp_devtools::panes::HitTestReplay`, `with_current_subscriber`,
//! `openapp_trace::__dispatch`). The file COMPILES today. The overflow arm
//! FAILS today — today's `layout()` returns `max.height` (40), NOT the
//! content height (which is `> 40` once dispatches are seeded). It turns
//! GREEN when `layout()` reports the natural content height. The empty-pane
//! arm pins the floor (56.0 = header + one row + padding), which today's
//! fill-the-viewport `layout()` also violates (it returns 40, not 56).
//!
//! Seeding drives the production trace path
//! (`openapp_trace::__dispatch(Trace::Event { name: "event::dispatch", .. })`)
//! into the SAME process-global ring the pane reads via
//! `with_current_subscriber`. `dispatch` asserts the main thread, so the
//! whole body runs through `common::on_main` (which also serializes the
//! signals runtime that `LayoutCtx` / pane construction may touch).

// Gated on `widget-body` as well as `devtools`: this witness names
// `HitTestReplayPaneWidget` + `openapp_widget::{LayoutCtx, Renderable}`, and the
// pane-Widget surface only exists under `widget-body`. Its five sibling
// `content_height_*` witnesses already carry the `all(..)` gate; this one did
// not, so `cargo check -p openapp-devtools --all-targets --features devtools`
// (without `widget-body`) failed to compile the whole crate's test set.
#![forbid(unsafe_code)]

use openapp_devtools::panes::HitTestReplay;
use openapp_devtools::{
    install_devtools_with, with_current_subscriber, DevToolsConfig, HitTestReplayPaneWidget,
};
use openapp_geo::{BoxConstraints, Size};
use openapp_trace::{Field, FieldValue, Trace};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// Layout constants — MUST stay lock-step with `hit_test_replay.rs`.
const ROW_HEIGHT: f32 = 18.0;
const HEADER_HEIGHT: f32 = 22.0;
const PADDING: f32 = 8.0;
/// Canonical replay window (= `REPLAY_WINDOW` in the pane). Rows are capped
/// at this count by the `HitTestReplay::dispatches` query.
const REPLAY_WINDOW: usize = 50;

/// The natural content height for `rows` rendered rows — mirrors
/// `hit_test_replay.rs::paint`'s row stack exactly.
fn content_height_for(rows: usize) -> f32 {
    PADDING + HEADER_HEIGHT + (rows as f32) * ROW_HEIGHT + PADDING
}

/// Emit one `event::dispatch` Event carrying a pointer `kind` into the
/// installed shared ring (production trace path). The `HitTestReplay`
/// query materializes ONE `PointerDispatch` per such record (synthesized-
/// Event topology — the same shape `p4_16_hit_test_replay_path.rs` drives).
fn seed_pointer_dispatch() {
    let fields: [Field<'_>; 1] = [("kind", FieldValue::Str("mouse_down"))];
    openapp_trace::__dispatch(Trace::Event {
        name: "event::dispatch",
        parent: None,
        fields: &fields,
        wall_time_ns: 0,
    });
}

// SEAM-WITNESS-REVERT-ARM: revert `HitTestReplayPaneWidget::layout` to
// `constraints.constrain(Size { width: max.width, height: max.height })`
// (fill-the-viewport) → the seeded pane reports height == 40 (the viewport),
// NOT the content height → both `== content_height` and `> viewport` arms go
// RED. Reporting the true content height re-GREENs.
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=HitTestReplayPaneWidget::layout reports the TRUE content height (PADDING + HEADER_HEIGHT + rows*ROW_HEIGHT + PADDING, rows capped at REPLAY_WINDOW) so it OVERFLOWS a small viewport → an enclosing scroll_area can scroll it; width stays viewport-width (vertical-only).
#[test]
fn layout_reports_content_height_that_overflows_a_small_viewport() {
    on_main(|| {
        let _ = install_devtools_with(DevToolsConfig::default());

        // Seed MORE rows than fit a 40px viewport: 30 pointer dispatches.
        for _ in 0..30 {
            seed_pointer_dispatch();
        }

        let pane = HitTestReplayPaneWidget::new();

        // The row count the pane's `paint()`/`layout()` will materialize —
        // read through the SAME query path so the expectation is robust to
        // any pre-existing ring records (the count only grows; the formula
        // is derived from it, capped by the query at `history_len`).
        let dispatch_count = with_current_subscriber(|sub| {
            HitTestReplay {
                history_len: pane.history_len(),
            }
            .dispatches(sub)
            .len()
        })
        .expect("shared subscriber installed");
        assert!(
            dispatch_count >= 30,
            "precondition: the 30 seeded pointer dispatches must be queryable \
             (got {dispatch_count}). If <30 the seed did not reach the shared ring."
        );
        let expected_rows = dispatch_count.clamp(1, REPLAY_WINDOW);
        let expected_height = content_height_for(expected_rows);

        // A small viewport — height 40 < the content height of >=30 rows.
        const VIEWPORT_H: f32 = 40.0;
        let viewport = Size {
            width: 600.0,
            height: VIEWPORT_H,
        };
        let constraints = BoxConstraints {
            min: Size::default(),
            max: viewport,
        };

        // Heat 3 / U5-1 b2 — the connected solve's answer.
        let size = openapp_widgets_testkit::Solve::new(constraints)
            .in_column()
            .size(HitTestReplayPaneWidget::new);

        // WIDTH stays the viewport width (vertical-only scroll).
        assert_eq!(
            size.width, viewport.width,
            "layout() must keep width == viewport width (vertical-only scroll); got {}",
            size.width
        );

        // HEIGHT is the TRUE content height …
        assert_eq!(
            size.height, expected_height,
            "layout() must report the TRUE content height \
             (PADDING + HEADER_HEIGHT + {expected_rows} rows * ROW_HEIGHT + PADDING = \
             {expected_height}); got {}. Today's fill-the-viewport layout returns \
             max.height ({VIEWPORT_H}) instead.",
            size.height
        );

        // … and it OVERFLOWS the viewport → an enclosing scroll_area scrolls.
        assert!(
            size.height > VIEWPORT_H,
            "layout() height ({}) must STRICTLY EXCEED the {VIEWPORT_H}px viewport so the \
             content overflows and a scroll_area can scroll it. A fill-the-viewport \
             layout returns exactly {VIEWPORT_H} and never overflows.",
            size.height
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=an EMPTY HitTestReplayPaneWidget (zero queryable dispatches) reports the sensible MINIMUM content height (header + one hint row + padding), never 0 / NaN — the empty-pane floor of the content-height formula.
#[test]
fn empty_pane_reports_sensible_minimum_height() {
    on_main(|| {
        let _ = install_devtools_with(DevToolsConfig::default());

        // A `history_len == 0` pane queries ZERO dispatches regardless of the
        // process-global ring contents (`dispatches` drains all but the last
        // `history_len`), so this arm is deterministically EMPTY without a
        // ring reset (there is no public ring-clear). `paint()` paints the
        // single "(no dispatches …)" hint line, so the floor is ONE row.
        let pane = HitTestReplayPaneWidget::with_history_len(0);

        let queryable = with_current_subscriber(|sub| {
            HitTestReplay {
                history_len: pane.history_len(),
            }
            .dispatches(sub)
            .len()
        })
        .expect("shared subscriber installed");
        assert_eq!(
            queryable, 0,
            "precondition: a history_len==0 pane must query zero dispatches (got {queryable})"
        );

        // The empty-pane minimum: header + ONE row + padding.
        let expected_min = content_height_for(1);
        assert_eq!(
            expected_min, 56.0,
            "sanity: the minimum is PADDING(8) + HEADER_HEIGHT(22) + 1*ROW_HEIGHT(18) + PADDING(8)"
        );

        const VIEWPORT_H: f32 = 40.0;
        let viewport = Size {
            width: 600.0,
            height: VIEWPORT_H,
        };
        let constraints = BoxConstraints {
            min: Size::default(),
            max: viewport,
        };

        let history_len = pane.history_len();
        let size = openapp_widgets_testkit::Solve::new(constraints)
            .in_column()
            .size(move || HitTestReplayPaneWidget::with_history_len(history_len));

        assert_eq!(
            size.width, viewport.width,
            "empty pane: width stays viewport width; got {}",
            size.width
        );
        assert_eq!(
            size.height, expected_min,
            "empty pane must report the one-row minimum ({expected_min}), never 0; got {}. \
             Today's fill-the-viewport layout returns max.height ({VIEWPORT_H}) instead.",
            size.height
        );
        assert!(
            size.height.is_finite() && size.height > 0.0,
            "empty-pane height must be finite and > 0 (never 0 / NaN); got {}",
            size.height
        );
    });
}
