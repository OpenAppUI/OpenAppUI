//! P3.8 boundary test — re-layout with same inputs produces byte-
//! identical output.
//!
//! **Producer:** [`openapp_widget::Runtime::layout`] driven twice
//! over the same widget tree, with EVERY committed id force-marked
//! layout-dirty between the calls (P4.15.14-b non-vacuity, ruling #4):
//! the connected tree's P4.15.15 nothing-dirty skip gate would otherwise
//! make the second pass re-publish the prior bounds verbatim (vacuous);
//! the forced dirty bits make the second pass a GENUINE re-solve.
//!
//! **Consumer:** the post-layout [`openapp_widget::WidgetBounds`]
//! map (snapshotted via [`Runtime::bounds_snapshot_for_test`]).
//!
//! **Test surface:** for each proptest-generated widget tree
//! (variable child count, gap, padding), assert the bounds map
//! re-solved by Frame 2 equals the bounds map produced by Frame 1
//! BYTE-IDENTICALLY (every `f32` field's bit pattern equal via
//! `f32::to_bits`).
//!
//! The canonical home for the force-dirty determinism contract is
//! `inv_p415_layout_relayout_determinism_force_dirty.rs` (the P4.15.15
//! GREEN seam, which marks every reachable id dirty + asserts bit-equal
//! across the forced re-solve); this file pins the same property on the
//! Column/Row flex shape.
//!
//! # Mutation-resistance pin
//!
//! Introduce a non-deterministic ordering into the connected solve's
//! child-node walk — e.g., iterate child nodes via a `HashMap` instead
//! of a `Vec` (HashMap iteration order is randomized by default in
//! Rust). On a tree with >1 child, the forced re-solve's bounds would
//! differ from frame 1's by sub-pixel reordering artifacts. The
//! bit-identical comparison catches this.
//!
//! Per P3.8 spec Sub-deliverable S8 (PLAN §8.4 test #16).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::Column;
use proptest::prelude::*;

use openapp_widgets_testkit::on_main;

struct DetermLeaf {
    w: f32,
    h: f32,
}

impl Renderable for DetermLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for DetermLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: self.w,
            height: self.h,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

/// Bit-pattern comparison of two `Rect`s using `f32::to_bits` for
/// each scalar field — catches sub-ULP non-determinism that
/// approximate float equality would mask.
fn rect_bits_equal(a: Rect, b: Rect) -> bool {
    a.origin.x.to_bits() == b.origin.x.to_bits()
        && a.origin.y.to_bits() == b.origin.y.to_bits()
        && a.size.width.to_bits() == b.size.width.to_bits()
        && a.size.height.to_bits() == b.size.height.to_bits()
}

/// Snapshot of post-layout `WidgetBounds` keyed by `WidgetId`.
type BoundsSnapshot = Vec<(openapp_geo::WidgetId, Rect)>;

/// Returns a `(frame1, frame2)` pair. Caller compares pair-by-pair.
fn run_one_case(
    child_count: usize,
    child_w: f32,
    child_h: f32,
    viewport_w: f32,
    viewport_h: f32,
) -> (BoundsSnapshot, BoundsSnapshot) {
    let scope = SignalScope::new();
    scope.run(|| {
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
        let mut column = Column::new();
        for _ in 0..child_count {
            column = runtime.scope_run(|| {
                column.child(DetermLeaf {
                    w: child_w,
                    h: child_h,
                })
            });
        }
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(column));
        runtime.set_root(root_id);
        let viewport = Size {
            width: viewport_w,
            height: viewport_h,
        };

        runtime.layout(viewport);
        let bounds_1 = runtime.bounds_snapshot_for_test();

        // **P4.15.14-b non-vacuity (ruling #4).** Under the P4.15.15
        // nothing-dirty skip gate, a second `layout(viewport)` with no
        // dirty widgets would SKIP the solve and re-publish `prev_bounds`
        // VERBATIM — making the bit-identical comparison below trivially
        // true (same bytes, not a re-computation). To assert genuine
        // determinism we force a REAL re-solve: mark every committed id
        // layout-dirty (the production `DirtyBits.mark_layout` path) so
        // `n_dirty_subtrees > 0` defeats the skip gate and the second pass
        // re-runs the connected solve from scratch. The canonical home for
        // this force-dirty determinism contract is
        // `inv_p415_layout_relayout_determinism_force_dirty.rs` (the
        // P4.15.15 GREEN seam); this file's smoke pins the same property on
        // the Column/Row flex shape.
        for (wid, _) in runtime.bounds_snapshot_for_test() {
            runtime.arena().mark_layout_dirty_for_test(wid);
        }
        runtime.layout(viewport);
        let bounds_2 = runtime.bounds_snapshot_for_test();
        (bounds_1, bounds_2)
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn taffy_relayout_with_identical_inputs_produces_byte_identical_bounds(
        child_count in 1_usize..=6_usize,
        child_w in 5.0_f32..=80.0_f32,
        child_h in 5.0_f32..=80.0_f32,
        viewport_w in 100.0_f32..=600.0_f32,
        viewport_h in 100.0_f32..=600.0_f32,
    ) {
        let (mut bounds_1, mut bounds_2) = on_main(move || {
            run_one_case(child_count, child_w, child_h, viewport_w, viewport_h)
        });
        prop_assert_eq!(
            bounds_1.len(),
            bounds_2.len(),
            "P3.8 BT-5: bounds map size mismatch across re-layout"
        );
        // Sort both by WidgetId so HashMap iteration order doesn't
        // pollute the pairwise comparison.
        bounds_1.sort_by_key(|(wid, _)| wid.raw().get());
        bounds_2.sort_by_key(|(wid, _)| wid.raw().get());
        for ((wid_1, rect_1), (wid_2, rect_2)) in
            bounds_1.iter().zip(bounds_2.iter())
        {
            prop_assert_eq!(
                wid_1.raw().get(),
                wid_2.raw().get(),
                "P3.8 BT-5: WidgetId ordering mismatch across re-layout"
            );
            prop_assert!(
                rect_bits_equal(*rect_1, *rect_2),
                "P3.8 BT-5: widget {} bounds differ bit-pattern across \
                 the forced re-solve (frame_1=({},{},{},{}) \
                 frame_2=({},{},{},{})). Mutation: introduce HashMap \
                 iteration over child nodes in the connected solve's \
                 child walk → trees with >1 child trip this assertion.",
                wid_1.raw().get(),
                rect_1.origin.x,
                rect_1.origin.y,
                rect_1.size.width,
                rect_1.size.height,
                rect_2.origin.x,
                rect_2.origin.y,
                rect_2.size.width,
                rect_2.size.height
            );
        }
    }
}
