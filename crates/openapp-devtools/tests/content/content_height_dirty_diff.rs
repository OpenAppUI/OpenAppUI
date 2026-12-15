//! **DirtyDiff pane content-height layout (AP#15 RED witness).**
//!
//! Vertical-scroll prerequisite: [`DirtyDiffPaneWidget`]'s `Renderable::layout`
//! must report the pane's TRUE NATURAL CONTENT HEIGHT — not
//! `constraints.max.height` (the legacy fill-the-viewport return). Today every
//! DevTools pane returns `Size { width: max.width, height: max.height }`, so a
//! future `scroll_area` wrapping the pane sees `content == viewport` and can
//! never scroll. After the fix `layout()` returns the content's natural height
//! so an enclosing `scroll_area` can scroll the overflowing attribution rows.
//!
//! # The exact content-height formula (mirrors `paint_dirty_diff`)
//!
//! `dirty_diff_layout::paint_dirty_diff` stacks the pane vertically from
//! `bounds.origin.y` down:
//!
//! ```text
//!   PADDING (8)          top inset
//! + HEADER_HEIGHT (22)   pane-label header
//! + TOGGLE_HEIGHT (24)   pivot chip strip
//!                        (rows begin at PADDING + HEADER_HEIGHT + TOGGLE_HEIGHT)
//! + row_count * ROW_HEIGHT (18)  one row per (paint/layout span, signal) pair
//! + PADDING (8)          bottom inset
//! ```
//!
//! The row COUNT is read the SAME way `paint()` reads it — the live trace ring
//! via `with_current_subscriber` → `DirtyDiff::attributions` — and is clamped
//! to `[1, MAX_ROWS=200]` (an EMPTY pane reports a sensible header-plus-one-row
//! minimum, never 0/NaN; a flooded ring can never grow the height unbounded).
//!
//! # Why it is RED at HEAD
//!
//! At HEAD `DirtyDiffPaneWidget::layout` returns `constraints.max.height`. Driven
//! with a SMALL viewport (`max.height = 40`) over a ring seeded with 5
//! attribution rows, HEAD returns `40` — but the natural content height is
//! `8 + 22 + 24 + 5*18 + 8 = 152`. The witness asserts the returned height
//! EQUALS the content-height formula AND is strictly GREATER than the 40px
//! viewport (proving overflow → scrollable). FALSE at HEAD (returns 40), GREEN
//! after `layout()` reports the natural content height.
//!
//! SEAM-TEST-TAXONOMY: cell=D8 × L5; kind=ship-gate;
//! mechanism=DirtyDiffPaneWidget_layout_reports_natural_content_height_header_plus_toggle_plus_capped_rows_times_ROW_HEIGHT_plus_padding_NOT_constraints_max_height_so_an_enclosing_scroll_area_can_scroll_the_overflowing_attribution_rows

// Gated on `widget-body` as well as `devtools`: this witness names
// `DirtyDiffPaneWidget` + `openapp_widget::{LayoutCtx, Renderable}`, and the
// pane-Widget surface only exists under `widget-body`. Same omission (and same
// fix) as its `content_height_*` siblings.
#![forbid(unsafe_code)]

use openapp_devtools::panes::DirtyDiff;
use openapp_devtools::{
    install_devtools_with, with_current_subscriber, DevToolsConfig, DirtyDiffPaneWidget,
};
use openapp_geo::{BoxConstraints, Size};
use openapp_trace::{Field, FieldValue, Trace};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ── The paint-pass constants the content-height formula is built from
//    (`dirty_diff_layout.rs`). Duplicated here as the INDEPENDENT oracle so the
//    witness pins the production formula by VALUE, not by importing the private
//    helper (the helper is `pub(super)` — not reachable from an integration
//    test; an integration test is an external crate). If the pane's paint
//    geometry ever changes, BOTH this oracle and `content_height` must move in
//    lockstep, which is the point.
const PADDING: f32 = 8.0;
const HEADER_HEIGHT: f32 = 22.0;
const TOGGLE_HEIGHT: f32 = 24.0;
const ROW_HEIGHT: f32 = 18.0;
const MAX_ROWS: usize = 200;

/// The expected natural content height for `row_count` attribution rows —
/// the witness oracle, mirroring `dirty_diff_layout::content_height`. Clamps to
/// `[1, MAX_ROWS]` exactly as the production helper does.
fn expected_content_height(row_count: usize) -> f32 {
    let rows = row_count.clamp(1, MAX_ROWS);
    PADDING + HEADER_HEIGHT + TOGGLE_HEIGHT + (rows as f32) * ROW_HEIGHT + PADDING
}

/// A constraints value with a SMALL viewport height — the scroll-prerequisite
/// scenario. `max.height = 40` is deliberately far below any real content
/// height (the empty-pane minimum alone is 80px), so a `layout()` that returns
/// `constraints.max.height` is trivially distinguishable from one that reports
/// the natural content height.
fn small_viewport_constraints() -> BoxConstraints {
    BoxConstraints::loose(Size {
        width: 600.0,
        height: 40.0,
    })
}

/// Seed `n` distinct attribution rows into the live shared DevTools ring — the
/// SAME ring `layout()`/`paint()` read via `with_current_subscriber`.
///
/// Shape (mirrors `p4_16_dirty_diff_attribution.rs`): one `event::handler` span
/// emits a `signal::set` Event, then `n` distinct `widget::paint` spans each
/// parented to that handler. `DirtyDiff::attributions` attributes each paint
/// span to the handler's signal (literal-ancestry, hop 1) → exactly `n`
/// `DirtyAttribution` entries (one (paint span, signal) pair per paint span).
///
/// Records are pushed through `openapp_trace::__dispatch`, which the
/// `install_devtools_with` forwarding shim relays into the shared ring — so the
/// pane's `with_current_subscriber` read sees them.
fn seed_attribution_rows(n: usize) {
    let handler = openapp_trace::__alloc_span_id();
    openapp_trace::__dispatch(Trace::SpanEnter {
        id: handler,
        parent: None,
        name: "event::handler",
        fields: &[],
        wall_time_ns: 100,
    });
    let sf: [Field<'_>; 1] = [("signal", FieldValue::U64(7))];
    openapp_trace::__dispatch(Trace::Event {
        name: "signal::set",
        parent: Some(handler),
        fields: &sf,
        wall_time_ns: 110,
    });
    openapp_trace::__dispatch(Trace::SpanExit {
        id: handler,
        duration_ns: 100,
    });
    for i in 0..n {
        let paint = openapp_trace::__alloc_span_id();
        openapp_trace::__dispatch(Trace::SpanEnter {
            id: paint,
            parent: Some(handler),
            name: "widget::paint",
            fields: &[],
            wall_time_ns: 200 + i as u64,
        });
        openapp_trace::__dispatch(Trace::SpanExit {
            id: paint,
            duration_ns: 1_000,
        });
    }
}

/// **RED at HEAD.** A DirtyDiff pane whose ring holds MORE attribution rows than
/// fit a small (40px) viewport reports the natural content height (which exceeds
/// the viewport → scrollable), NOT `constraints.max.height`.
// SEAM-WITNESS-REVERT-ENV: (mutation arm — revert `layout()`'s height to
// `constraints.max.height` to fire this RED)
#[test]
fn dirty_diff_layout_reports_content_height_over_a_small_viewport() {
    on_main(|| {
        // Install the shared subscriber via the production path (sets the trace
        // slot + SHARED_SUBSCRIBER) so the seeded records reach the SAME ring
        // the pane's `with_current_subscriber` read consults.
        let _ = install_devtools_with(DevToolsConfig::default());

        // ── ARM 1 — EMPTY pane returns the sensible minimum (header + one row),
        //    never 0/NaN. Asserted FIRST, before any seeding, so the ring is
        //    guaranteed empty (a fresh install's ring holds no `widget::paint`
        //    spans → `attributions()` is empty).
        let empty_count =
            with_current_subscriber(|sub| DirtyDiff.attributions(sub).len()).unwrap_or(0);
        assert_eq!(
            empty_count, 0,
            "precondition: the freshly-installed ring must hold no attributions \
             (got {empty_count}); the empty-pane minimum arm assumes a pristine ring."
        );
        let empty_size = openapp_widgets_testkit::Solve::new(small_viewport_constraints())
            .in_column()
            .size(DirtyDiffPaneWidget::new);
        // Empty min = PADDING + HEADER + TOGGLE + 1*ROW + PADDING = 80.
        let expected_empty = expected_content_height(0);
        assert!(
            (expected_empty - 80.0).abs() < 1e-3,
            "oracle sanity: empty-pane minimum should be 80px, got {expected_empty}"
        );
        assert!(
            (empty_size.height - expected_empty).abs() < 1e-3,
            "EMPTY DirtyDiff pane must report the header-plus-one-row minimum \
             ({expected_empty}px), never 0/NaN and never the {}px viewport; got \
             height={}. (RED at HEAD: layout() returns constraints.max.height = {}.)",
            small_viewport_constraints().max.height,
            empty_size.height,
            small_viewport_constraints().max.height,
        );
        assert!(
            empty_size.height > 0.0 && empty_size.height.is_finite(),
            "EMPTY pane height must be a sensible positive finite minimum, got {}",
            empty_size.height
        );
        // Width stays the viewport width (vertical-only scroll).
        assert!(
            (empty_size.width - small_viewport_constraints().max.width).abs() < 1e-3,
            "width must stay constraints.max.width ({}), got {}",
            small_viewport_constraints().max.width,
            empty_size.width
        );

        // ── ARM 2 — a populated ring overflows the small viewport.
        const SEEDED_ROWS: usize = 5;
        seed_attribution_rows(SEEDED_ROWS);

        // Producer precondition (NOT the acceptance assertion): the seed landed
        // exactly SEEDED_ROWS attributions in the live ring, so the height
        // assertion below is meaningful (not vacuous).
        let row_count =
            with_current_subscriber(|sub| DirtyDiff.attributions(sub).len()).unwrap_or(0);
        assert_eq!(
            row_count, SEEDED_ROWS,
            "the seed must land exactly {SEEDED_ROWS} DirtyDiff attributions in the live \
             ring (one (widget::paint span, signal) pair per seeded paint span); got \
             {row_count}."
        );

        let size = openapp_widgets_testkit::Solve::new(small_viewport_constraints())
            .in_column()
            .size(DirtyDiffPaneWidget::new);

        let expected = expected_content_height(row_count);
        // expected = 8 + 22 + 24 + 5*18 + 8 = 152.
        assert!(
            (expected - 152.0).abs() < 1e-3,
            "oracle sanity: 5 rows should be 152px, got {expected}"
        );

        // THE ACCEPTANCE PROOF: the returned height EQUALS the content-height
        // formula AND is strictly GREATER than the 40px viewport (overflow →
        // scrollable). RED at HEAD: layout() returns constraints.max.height = 40
        // (== the viewport, NOT the content), so BOTH assertions fail.
        assert!(
            (size.height - expected).abs() < 1e-3,
            "DirtyDiff pane layout() must report the NATURAL content height \
             (PADDING + HEADER_HEIGHT + TOGGLE_HEIGHT + {row_count}*ROW_HEIGHT + PADDING = \
             {expected}px), NOT constraints.max.height ({}px). Got height={}. RED at HEAD: \
             layout() returns the {}px viewport, so a future scroll_area sees \
             content == viewport and never scrolls.",
            small_viewport_constraints().max.height,
            size.height,
            small_viewport_constraints().max.height,
        );
        assert!(
            size.height > small_viewport_constraints().max.height,
            "the content height ({}) must STRICTLY EXCEED the {}px viewport so the \
             overflowing attribution rows are scrollable (content > viewport). At HEAD \
             layout() returns the viewport height itself → content == viewport → not \
             scrollable → RED.",
            size.height,
            small_viewport_constraints().max.height,
        );
        // Width unchanged (vertical-only).
        assert!(
            (size.width - small_viewport_constraints().max.width).abs() < 1e-3,
            "width must stay constraints.max.width ({}), got {}",
            small_viewport_constraints().max.width,
            size.width
        );
    });
}
