// QUARANTINED pending the framework `SplitView` widget (Phase 4.7 card
// P4.7.9a-0, the §26 widget build that lands BEFORE the five-pane mount):
// this file references `openapp_widgets::SplitView` and its __test-support
// layout seam `SplitView::compute_with_child_rects_for_test(&mut ctx, c)`,
// NEITHER of which exists at HEAD (`grep -rn SplitView crates/openapp-widgets/`
// → zero hits; `openapp-widgets/src/sidebar.rs` defines only `Sidebar`).
// Because the type is absent the test binary CANNOT COMPILE against the
// current crate, so `#![cfg(any())]` compiles it out until P4.7.9a-0 lands
// the §26 `SplitView` + its `compute_with_child_rects_for_test` seam. The
// maker UN-GATES this file (delete the `#![cfg(any())]` line) when the type
// lands; its RED then becomes the layout-correctness assertion failing
// against the freshly-authored geometry during TDD, NOT a missing-type build
// error (AP#15 "must compile, RED is a runtime failure").
//
// Missing symbols (owned by P4.7.9a-0):
//   - `openapp_widgets::SplitView` (the §26 widget type)
//   - `SplitView::new(leading, trailing)` / `.orientation(..)` / `.split(..)`
//     / `.min_leading(..)` / `.min_trailing(..)` builders
//   - `SplitView::compute_with_child_rects_for_test(&mut ctx, c) -> (Size, Vec<Rect>)`
//     (the Q18 __test-support layout seam, mirroring `Column`/`Row`)
//! INTENTIONAL RED — Phase 4.7 P4.7.9a-0 (framework `SplitView` to spec).
//!
//! EXPECTED TO FAIL until Phase 4.7 P4.7.9a-0 lands the §26 framework
//! `SplitView` widget in `crates/openapp-widgets/src/sidebar.rs` (per
//! `docs/WIDGETS.md` §26 + `docs/CRATES.md` L1755 "`Sidebar, SplitView`" /
//! L259 "built using framework widgets (`SplitView`, …)").
//!
//! # The gap this witness drives
//!
//! gap: `crates/openapp-widgets/src/sidebar.rs` (and the whole crate) — the
//!   `SplitView` type and its two-region layout body DO NOT EXIST. `grep -rn
//!   SplitView crates/openapp-widgets/` returns ZERO production hits at HEAD;
//!   `openapp-widgets/src/lib.rs` exports only `Sidebar` from the `sidebar`
//!   module (no `SplitView` symbol), and `sidebar.rs` defines only the
//!   `Sidebar` widget. `docs/WIDGETS.md` §15 lists `SplitView` among the 12
//!   containers and `docs/WIDGETS.md` §26 freezes its public API
//!   (`new(leading, trailing)`, `orientation(Orientation)`,
//!   `split(Signal<f32>)`, `min_leading(f32)`, `min_trailing(f32)`), but no
//!   widget realizes it — so there is NO two-region layout to assert on.
//!
//! # Why RED (band-aid-immune, real observable — NOT a proxy)
//!
//! The observable is the **REAL resolved layout rectangles** the `SplitView`
//! produces for its two child regions — the per-region `Rect`s read from the
//! connected per-window `WidgetBounds` after `Runtime::layout` (P4.15.14-b
//! production-path re-anchor; the regions are placed by the SplitView's
//! `structural_placement` hook), mirroring the canonical
//! rect-distinctness/non-overlap witness `tests/column_row_layout.rs` and its
//! `tests/common/mod.rs::lay_out_column` production driver. It is NOT a return-value
//! flag, NOT a "the builder ran" trace, NOT a NextWake proxy: the assertions
//! pin (A) exactly TWO child rects, (B) the two rects are DISTINCT origins +
//! NON-OVERLAPPING, (C) the `split(Signal<f32>)` fraction is honored (leading
//! extent ≈ parent_extent * fraction), and (D) the min_leading/min_trailing
//! clamps are respected at extreme fractions. A `SplitView` whose layout body
//! returned overlapping rects, ignored the split fraction, or skipped the
//! clamps would FAIL these even though the type compiled — exactly the
//! green-but-broken gap the AP#15 doctrine guards against.
//!
//! This is a UNIT/WIDGET-level layout witness, deliberately SEPARATE from and
//! complementary to the DevTools five-pane MOUNT witnesses
//! (`crates/openapp-devtools/tests/p4_7/p4_7_9a_split_view_five_regions_pixel_witness.rs`,
//! owned by P4.7.9a-1, the SIMULTANEOUS five-pane mount observable). No
//! collision: this one pins the framework widget's two-region geometry in
//! isolation; that one pins the DevTools shell mounting five panes through it.
//!
//! # AP#18 revert-replay note
//!
//! If a maker reverts the `SplitView` layout body to a no-op / single-region
//! stub (e.g. returns one rect spanning the whole parent, or two identical
//! overlapping rects, or ignores the `split` fraction), this witness goes RED
//! again at the genuine downstream assertion (region count / non-overlap /
//! fraction / clamp), not at a return-value flag — the revert is replayed
//! against the real resolved geometry.
//!
//! # DO NOT delete or `#[ignore]` this witness.
//! Un-gate it (remove the `#![cfg(any())]` quarantine) when P4.7.9a-0 lands
//! the `SplitView` type; do not weaken the assertions.
//!
//! # Registry
//! docs/build/phase4.7/INDEX.md (card P4.7.9a-0 — framework `SplitView`).

#![forbid(unsafe_code)]

use openapp_widget::Widget;
use std::num::NonZeroU64;

use openapp_geo::{BoxConstraints, Size};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_signals::Signal;
use openapp_widgets::{Orientation, Splitter};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box};

/// Layout-rect tolerance. Taffy rounds to whole pixels by default
/// (`use_rounding` = true); a single split boundary can drift up to ~1.0 px,
/// and the fraction → extent product compounds at most one rounded boundary,
/// so a 2.0 px window covers the split-position assertions while staying
/// tight enough to catch a genuinely-wrong (e.g. 50/50 default) split.
const EPS: f32 = 2.0;

/// Resolve the SplitView's two child region rects through the CONNECTED
/// PRODUCTION solve.
///
/// **P4.15.14-b re-anchor: production-path harness.** Drives
/// `Runtime::layout` (the connected per-window tree, which places the
/// SplitView's two regions through its `structural_placement` hook) and
/// reads the resolved region rects from the `WidgetBounds` sidecar —
/// instead of the retired bridge's test-only
/// `compute_with_child_rects_for_test` (which survives `-a` only as the
/// ephemeral `compute_flex_inner` solve, NOT the persistent path). The
/// `(Size, Vec<Rect>)` return shape is preserved so the region-geometry
/// assertions read the GENUINE production split bounds with no edit.
///
/// Constructed INSIDE the supplied closure's `on_main` scope because
/// `split(Signal::new(frac))` allocates a scope-local `Signal`, which the
/// signals runtime requires to run on the worker thread (the `on_main`
/// single-thread-affinity contract — see `tests/common/mod.rs`).
fn lay_out_split(split: impl FnOnce() -> Splitter, c: BoxConstraints) -> (Size, Vec<Rect>) {
    use openapp_platform::WindowId;
    let mut runtime = openapp_widget::Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
    let split = runtime.scope_run(split);
    let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(split));
    runtime.set_root(root_id);
    runtime.layout(c.max);

    let bounds = runtime.bounds_for_test_support();
    let size = bounds.get(root_id).map(|r| r.size).unwrap_or_default();
    let mut child_ids: Vec<openapp_geo::WidgetId> = Vec::new();
    runtime
        .arena()
        .get(root_id)
        .expect("SplitView root present")
        .children(&mut child_ids);
    let rects = child_ids
        .iter()
        .map(|id| bounds.get(*id).unwrap_or_default())
        .collect();
    (size, rects)
}

/// (A) + (B) + (C) — a Horizontal SplitView at fraction 0.30 lays out exactly
/// TWO child regions that are distinct + non-overlapping along x, and the
/// leading region's width honors the split fraction.
#[test]
fn horizontal_split_two_distinct_non_overlapping_regions_honor_fraction() {
    let parent_w = 800.0_f32;
    let parent_h = 400.0_f32;
    let fraction = 0.30_f32;

    let (_size, rects) = on_main(move || {
        let split = move || {
            Splitter::new_boxed(vec![
                (test_box(50.0, 50.0)).into_boxed_widget(),
                (test_box(50.0, 50.0)).into_boxed_widget(),
            ])
            .orientation(Orientation::Horizontal)
            .sizes(Signal::new(vec![fraction, 1.0 - (fraction)]))
        };
        lay_out_split(
            split,
            BoxConstraints {
                min: Size::default(),
                max: Size {
                    width: parent_w,
                    height: parent_h,
                },
            },
        )
    });

    // (A) exactly TWO child rects (the two split regions).
    assert_eq!(
        rects.len(),
        2,
        "a SplitView lays out exactly TWO regions (leading, trailing); got {}",
        rects.len()
    );
    let leading = rects[0];
    let trailing = rects[1];

    // (B) DISTINCT origins (the two regions are not the same rect).
    assert!(
        (leading.origin.x - trailing.origin.x).abs() > EPS
            || (leading.origin.y - trailing.origin.y).abs() > EPS,
        "the two split regions must have DISTINCT origins, but both are at \
         ({}, {}) / ({}, {})",
        leading.origin.x,
        leading.origin.y,
        trailing.origin.x,
        trailing.origin.y
    );

    // (B) NON-OVERLAPPING along the split axis (Horizontal → x):
    // leading.right <= trailing.left within EPS.
    let leading_right = leading.origin.x + leading.size.width;
    assert!(
        leading_right <= trailing.origin.x + EPS,
        "Horizontal split regions must NOT overlap on x: leading.right = {} \
         must be <= trailing.left = {} (EPS {EPS})",
        leading_right,
        trailing.origin.x
    );

    // (C) the split fraction is honored: leading width ≈ parent_w * fraction.
    let expected_leading_w = parent_w * fraction;
    assert!(
        (leading.size.width - expected_leading_w).abs() <= EPS,
        "split({fraction}) must size the leading region to ≈ parent_w * \
         fraction = {expected_leading_w}, but leading.size.width = {} \
         (a 50/50 or full-width default fails here)",
        leading.size.width
    );
}

/// (A) + (B) + (C) — the Vertical orientation is the y-axis symmetric: two
/// distinct, non-overlapping regions stacked top/bottom, leading height
/// honoring the fraction.
#[test]
fn vertical_split_two_distinct_non_overlapping_regions_honor_fraction() {
    let parent_w = 400.0_f32;
    let parent_h = 600.0_f32;
    let fraction = 0.40_f32;

    let (_size, rects) = on_main(move || {
        let split = move || {
            Splitter::new_boxed(vec![
                (test_box(50.0, 50.0)).into_boxed_widget(),
                (test_box(50.0, 50.0)).into_boxed_widget(),
            ])
            .orientation(Orientation::Vertical)
            .sizes(Signal::new(vec![fraction, 1.0 - (fraction)]))
        };
        lay_out_split(
            split,
            BoxConstraints {
                min: Size::default(),
                max: Size {
                    width: parent_w,
                    height: parent_h,
                },
            },
        )
    });

    assert_eq!(rects.len(), 2, "Vertical SplitView lays out TWO regions");
    let leading = rects[0];
    let trailing = rects[1];

    // DISTINCT origins.
    assert!(
        (leading.origin.x - trailing.origin.x).abs() > EPS
            || (leading.origin.y - trailing.origin.y).abs() > EPS,
        "the two vertical split regions must have DISTINCT origins"
    );

    // NON-OVERLAPPING along the split axis (Vertical → y):
    // leading.bottom <= trailing.top within EPS.
    let leading_bottom = leading.origin.y + leading.size.height;
    assert!(
        leading_bottom <= trailing.origin.y + EPS,
        "Vertical split regions must NOT overlap on y: leading.bottom = {} \
         must be <= trailing.top = {} (EPS {EPS})",
        leading_bottom,
        trailing.origin.y
    );

    // Fraction honored on the y-axis: leading height ≈ parent_h * fraction.
    let expected_leading_h = parent_h * fraction;
    assert!(
        (leading.size.height - expected_leading_h).abs() <= EPS,
        "split({fraction}) must size the leading region to ≈ parent_h * \
         fraction = {expected_leading_h}, but leading.size.height = {}",
        leading.size.height
    );
}

/// (D) — `min_leading` clamps the leading region at an extreme-small
/// fraction: even at fraction 0.0 the leading region must keep AT LEAST
/// `min_leading` logical px (and the two regions stay non-overlapping).
#[test]
fn min_leading_clamp_respected_at_extreme_small_fraction() {
    let parent_w = 800.0_f32;
    let parent_h = 400.0_f32;
    let min_leading = 120.0_f32;

    let (_size, rects) = on_main(move || {
        let split = move || {
            Splitter::new_boxed(vec![
                (test_box(50.0, 50.0)).into_boxed_widget(),
                (test_box(50.0, 50.0)).into_boxed_widget(),
            ])
            .orientation(Orientation::Horizontal)
            .mins(vec![min_leading, 0.0])
            // Drive the fraction to 0.0 — without the clamp the leading region
            // would collapse to ~0 width; the clamp must floor it.
            .sizes(Signal::new(vec![0.0, 1.0 - (0.0)]))
        };
        lay_out_split(
            split,
            BoxConstraints {
                min: Size::default(),
                max: Size {
                    width: parent_w,
                    height: parent_h,
                },
            },
        )
    });

    assert_eq!(rects.len(), 2);
    let leading = rects[0];
    let trailing = rects[1];

    assert!(
        leading.size.width + EPS >= min_leading,
        "min_leading({min_leading}) must floor the leading region width even \
         at fraction 0.0, but leading.size.width = {} (the clamp was ignored \
         and the region collapsed)",
        leading.size.width
    );
    // The clamp must not break non-overlap.
    let leading_right = leading.origin.x + leading.size.width;
    assert!(
        leading_right <= trailing.origin.x + EPS,
        "min_leading clamp must keep the regions non-overlapping: \
         leading.right = {} <= trailing.left = {}",
        leading_right,
        trailing.origin.x
    );
}

/// (D) — `min_trailing` clamps the trailing region at an extreme-large
/// fraction: even at fraction 1.0 the trailing region must keep AT LEAST
/// `min_trailing` logical px (so the leading region cannot eat the whole
/// parent), and the regions stay non-overlapping.
#[test]
fn min_trailing_clamp_respected_at_extreme_large_fraction() {
    let parent_w = 800.0_f32;
    let parent_h = 400.0_f32;
    let min_trailing = 150.0_f32;

    let (_size, rects) = on_main(move || {
        let split = move || {
            Splitter::new_boxed(vec![
                (test_box(50.0, 50.0)).into_boxed_widget(),
                (test_box(50.0, 50.0)).into_boxed_widget(),
            ])
            .orientation(Orientation::Horizontal)
            .mins(vec![0.0, min_trailing])
            // Drive the fraction to 1.0 — without the clamp the trailing region
            // would collapse to ~0 width; the clamp must floor it.
            .sizes(Signal::new(vec![1.0, 1.0 - (1.0)]))
        };
        lay_out_split(
            split,
            BoxConstraints {
                min: Size::default(),
                max: Size {
                    width: parent_w,
                    height: parent_h,
                },
            },
        )
    });

    assert_eq!(rects.len(), 2);
    let leading = rects[0];
    let trailing = rects[1];

    assert!(
        trailing.size.width + EPS >= min_trailing,
        "min_trailing({min_trailing}) must floor the trailing region width \
         even at fraction 1.0, but trailing.size.width = {} (the clamp was \
         ignored and the trailing region collapsed)",
        trailing.size.width
    );
    // Non-overlap must survive the clamp.
    let leading_right = leading.origin.x + leading.size.width;
    assert!(
        leading_right <= trailing.origin.x + EPS,
        "min_trailing clamp must keep the regions non-overlapping: \
         leading.right = {} <= trailing.left = {}",
        leading_right,
        trailing.origin.x
    );
}
