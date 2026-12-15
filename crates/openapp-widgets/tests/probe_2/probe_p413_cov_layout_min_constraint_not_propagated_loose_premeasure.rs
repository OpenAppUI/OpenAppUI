//! **P4.13 coverage probe — min-constraint propagation in the flex
//! loose pre-measure (layout/measure dimension; POSITIVE-PATH /
//! pins the loose-min behavior).**
//!
//! # Seam
//!
//! `crates/openapp-widgets/src/flex_helper.rs`:
//!   - `compute_child_layouts` (~:97-115): EVERY child is pre-measured
//!     with `let child_c = BoxConstraints::loose(parent_c.max);` (~:110).
//!     `BoxConstraints::loose` (see `openapp-geo/src/constraints.rs`
//!     ~:102) constructs `min: Size::default()` (zero) regardless of the
//!     parent's INCOMING `c.min`. So the parent's incoming cross-axis min
//!     is NEVER threaded into the child's pre-measure constraints.
//!   - `constrain_child_for_flex` (~:395): for ANY non-`Stretch` align
//!     mode the child's flex leaf is pinned `min == max == intrinsic`
//!     (~:444-449), where `intrinsic` is exactly the size the child
//!     returned from `child.layout(child_c)` under the loose (min=0)
//!     constraints above.
//!
//! Net: drive a `Column` whose OWN incoming `BoxConstraints` carry a
//! non-zero cross-axis `min` (here `min.width = MIN_W`) and give it a
//! single child whose intrinsic width (`SMALL_W`) is far BELOW `MIN_W`,
//! under `AlignItems::Start` (NOT `Stretch`). A min-PROPAGATING layout
//! would floor the child's cross-axis size up to `parent.min` (≈ MIN_W).
//! The current loose pre-measure floors the child's min to ZERO, so the
//! child keeps its small intrinsic width (≈ SMALL_W) — the parent's
//! cross-axis min does NOT reach the child.
//!
//! # Assertion (meaningful / band-aid-immune)
//!
//! Resolved child rect width ≈ `SMALL_W` (intrinsic) AND strictly
//! `< MIN_W` (NOT floored to the parent's incoming cross-axis min). The
//! gap between `SMALL_W` and `MIN_W` is large (40 vs 300) so neither
//! Taffy whole-pixel rounding nor any plausible epsilon can blur the two
//! outcomes. If a future correct min-propagating layout flooret the
//! child up to `MIN_W`, the `< MIN_W` assertion FLIPS RED — surfacing the
//! behavior change. Today it is GREEN and pins min-not-propagated.
//!
//! This is the POSITIVE direction of the "loose pre-measure" contract:
//! it documents the actual observable (the small child is NOT inflated
//! to the parent min on the cross axis) rather than merely asserting an
//! internal constraint field.
//!
//! # Existing coverage this does NOT duplicate (DEDUP)
//!
//! `crates/openapp-widgets/tests/misc_20/column_row_layout.rs`:
//!   - `column_lays_out_children_with_gap_and_alignment_start`,
//!     `row_align_items_center_centers_short_children`,
//!     `column_align_items_stretch_fills_cross_axis` — ALL pass an
//!     incoming `min: Size::default()` (zero). NONE supply a NON-ZERO
//!     incoming cross-axis min on the flex parent, and NONE assert
//!     whether that min reaches the child. The Stretch test asserts the
//!     OPPOSITE-mode cross-axis FILL (width == container_w); this probe
//!     asserts NON-Stretch cross-axis NON-inflation under a non-zero
//!     parent min.
//! No `probe_p413_*` file (T1..T8, L1..L6, the cov_layout_* set) drives
//! a flex parent under a non-zero incoming min — this is a true gap.

#![forbid(unsafe_code)]

use openapp_geo::{BoxConstraints, Size};
use openapp_layout::AlignItems;
use openapp_widgets::column;

#[allow(unused_imports)]
use crate::common;

use common::{lay_out_column, on_main, test_box};

/// Child intrinsic cross-axis (width) — deliberately tiny.
const SMALL_W: f32 = 40.0;
/// Parent incoming cross-axis (width) MIN — far above `SMALL_W`.
const MIN_W: f32 = 300.0;
/// Parent incoming cross-axis (width) MAX — above the parent min.
const MAX_W: f32 = 600.0;
/// Child intrinsic main-axis (height).
const CHILD_H: f32 = 30.0;
/// Generous main-axis ceiling so the child's height is never clamped.
const MAX_H: f32 = 5000.0;

/// Tolerance for Taffy whole-pixel rounding on the resolved child rect.
/// `SMALL_W` (40) and `MIN_W` (300) are 260 px apart, so this epsilon
/// cannot blur the two outcomes.
const EPS: f32 = 2.0;

#[test]
fn column_child_cross_axis_min_not_propagated_from_parent() {
    let rects = on_main(|| {
        // `AlignItems::Start` (NOT Stretch): under any non-Stretch align
        // the child's flex leaf is pinned to its INTRINSIC cross-axis
        // size (`constrain_child_for_flex` ~:444). The only way the child
        // could inflate to `MIN_W` is if the parent's incoming cross-axis
        // min were threaded through the loose pre-measure — which it is
        // not.
        let col = || {
            column()
                .align(AlignItems::Start)
                .child(test_box(SMALL_W, CHILD_H))
        };

        // Incoming constraints carry a NON-ZERO cross-axis (width) min.
        // This is the load-bearing difference from every existing
        // column_row_layout test (all of which pass min == zero).
        let layout = lay_out_column(
            col,
            BoxConstraints {
                min: Size {
                    width: MIN_W,
                    height: 0.0,
                },
                max: Size {
                    width: MAX_W,
                    height: MAX_H,
                },
            },
        );
        layout.child_rects().to_vec()
    });

    assert_eq!(rects.len(), 1, "expected exactly one child rect");
    let child_w = rects[0].size.width;

    // (1) The child keeps its small INTRINSIC width — the parent's
    //     incoming cross-axis min did NOT inflate it.
    assert!(
        (child_w - SMALL_W).abs() < EPS,
        "child cross-axis (width) should equal its intrinsic {SMALL_W} \
         (loose pre-measure floors min to ZERO, not the parent min), \
         got {child_w}"
    );

    // (2) Strictly BELOW the parent's incoming cross-axis min. This is
    //     the band-aid-immune half: a min-PROPAGATING layout would floor
    //     the child up to >= MIN_W and flip this RED.
    assert!(
        child_w < MIN_W - EPS,
        "child width {child_w} should be strictly below the parent's \
         incoming cross-axis min {MIN_W} — the loose pre-measure does NOT \
         propagate parent min to the child (flex_helper.rs:110). A \
         min-propagating layout would floor it to >= {MIN_W}."
    );
}
