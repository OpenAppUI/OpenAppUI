//! Phase 4.13 invariant **L-INV8 — intrinsic_leaf_not_crushed**.
//!
//! AP#15-style executable witness. Over RANDOM, non-trivial mixed-leaf
//! trees (nested Column / leaf-Row containers carrying fixed-size `TestBox`
//! intrinsic leaves alongside real wrapping / multi-line `Text` leaves) laid
//! out through the production `Runtime::layout`, an INTRINSIC-sized leaf is
//! NEVER crushed below its intrinsic extent — and, when there is space, is
//! laid out at EXACTLY its intrinsic (no spurious grow / shrink).
//!
//! Each `TestBox` declares a fixed `(w, h)`; its `Renderable::layout`
//! constrains to exactly that, so `(w, h)` IS its intrinsic size on both
//! axes. The leaf is tagged during the children-walk by DOWNCAST (not
//! positional correlation), so the comparison is robust.
//!
//! # The two sub-properties (one file)
//!
//! **(a) Cross-viewport NOT-crushed monotonicity.** Lay the SAME tree out at
//! a viewport `V1`, then at `V2 = V1 + non-negative deltas` (only grows). For
//! every fixed leaf, its stored extent at `V2`:
//!   - is `>= intrinsic - EPS` on BOTH axes (never crushed below intrinsic),
//!     AND
//!   - is `>= its extent at V1 - EPS` on BOTH axes (growing the viewport
//!     never SHRINKS an intrinsic leaf).
//! This directly encodes Defect A (intrinsic-leaf `flex_shrink = 0`): a
//! `flex_shrink > 0` default would let a leaf be crushed when its container
//! ran short, RED-ing the `>= intrinsic` clause.
//!
//! **(b) Identity in a fits-container.** In a FIT-SIZED tree (laid out at the
//! root's intrinsic footprint + margin, `JustifyContent::Start` /
//! `AlignItems::Start`, NO Spacer), every fixed leaf's stored extent EQUALS
//! its intrinsic on BOTH axes within `EPS`. This guards BOTH directions:
//! a non-zero `flex_grow` default would OVER-expand a leaf (extent >
//! intrinsic), and a `flex_shrink` regression would crush it (extent <
//! intrinsic). Equality pins the leaf to its declared size exactly.
//!
//! # Non-vacuity
//!
//! Each run asserts `>= 1` fixed `TestBox` leaf was actually checked (a tree
//! with only Text leaves would make the law vacuous) AND — for the
//! cross-viewport arm — that the generator placed at least one multi-line
//! Text leaf, so the not-crushed law coexists with real variable-height
//! wrapped text in the SAME container (Text reflow must not perturb the
//! fixed leaves' not-crushed guarantee). A degenerate tree fails these
//! guards and the run errors loudly.
//!
//! # Seam
//!
//! Extents via `bounds_for_test_support().get(id)`; leaves tagged by the
//! `Widget::children` walk + a `TestBox` downcast (Defect-E-immune).
//!
//! # Expected
//!
//! GREEN on `phase4.13` (Defect A fixed: intrinsic-leaf `flex_shrink = 0`,
//! 30199e4e). A crushed or over-grown intrinsic leaf is an HONEST WITNESS of
//! a real flex-sizing gap — land un-`#[ignore]`'d; do NOT weaken, do NOT
//! edit production to chase it.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::inv_p413_common;
use inv_p413_common::{
    lay_out_and_snapshot, lay_out_and_snapshot_fit, on_main, spec_strategy, LeafSpec, Snapshot,
    Spec, VIEW_H, VIEW_W,
};
// `spec_strategy` is consumed inside `spec_with_fixed_leaf` below.

use openapp_geo::Size;
use proptest::prelude::*;

/// Extent tolerance (logical px). Skia's per-line integer rounding leaves a
/// Text leaf's height up to ~1px off, and the Taffy float chain can leave a
/// fixed leaf a sub-pixel from its declared extent; 1.0px covers that while
/// keeping any multi-pixel crush / over-grow a hard failure. A real Defect-A
/// crush collapses a leaf by tens-to-hundreds of px, far above this.
const EPS: f32 = 1.0;

/// `spec_strategy()` (the shared generator) guarantees a multi-line Text
/// leaf but NOT a fixed `TestBox` leaf — a run can randomly draw an
/// all-Text tree, against which the intrinsic-leaf law is vacuous. This
/// wrapper INJECTS a generated fixed leaf as a direct child of the root
/// Column so EVERY tree has `>= 1` intrinsic leaf to check, while keeping
/// the random shape (and the shared generator's guaranteed wrapping Text).
fn spec_with_fixed_leaf() -> impl Strategy<Value = Spec> {
    (spec_strategy(), 12.0f32..70.0, 12.0f32..70.0).prop_map(|(spec, fw, fh)| {
        let fixed = Spec::Leaf(LeafSpec::Fixed { w: fw, h: fh });
        match spec {
            Spec::Col {
                gap,
                padding,
                mut children,
            } => {
                // Insert the fixed leaf as a sibling of the root's children
                // (after the guaranteed-multiline first child) so the tree
                // keeps both a wrapping Text leaf AND a fixed intrinsic leaf.
                let pos = children.len().min(1);
                children.insert(pos, fixed);
                Spec::Col {
                    gap,
                    padding,
                    children,
                }
            }
            // `spec_strategy` always returns a Col, but stay total: wrap any
            // other shape in a Col carrying it plus the fixed leaf.
            other => Spec::Col {
                gap: 0.0,
                padding: 0.0,
                children: vec![other, fixed],
            },
        }
    })
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 32,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// L-INV8 (a): growing the viewport never crushes an intrinsic leaf
    /// below its intrinsic, and never SHRINKS its extent vs the smaller
    /// viewport.
    #[test]
    fn l_inv8a_intrinsic_leaf_not_crushed_across_viewport_growth(
        spec in spec_with_fixed_leaf(),
        dw in 0.0f32..400.0,
        dh in 0.0f32..400.0,
    ) {
        // Two viewports: V1, then V2 = V1 + non-negative deltas (grows only).
        let v1 = Size { width: VIEW_W * 0.6, height: VIEW_H * 0.6 };
        let v2 = Size { width: v1.width + dw, height: v1.height + dh };

        let spec1 = spec.clone();
        let snap1: Snapshot = on_main(move || lay_out_and_snapshot(spec1, v1));
        let snap2: Snapshot = on_main(move || lay_out_and_snapshot(spec, v2));

        // ── NON-VACUITY: real wrapped Text coexists with the fixed leaves.
        prop_assert!(
            snap2.wrapped_text_leaves >= 1,
            "L-INV8a non-vacuity: no multi-line Text leaf laid out — the not-crushed \
             law was not exercised alongside variable-height wrapped text."
        );

        // id -> extent at V1 for the cross-viewport SHRINK check.
        let mut v1_extent: std::collections::HashMap<u64, (f32, f32)> =
            std::collections::HashMap::new();
        for (id, _w, _h, r) in &snap1.fixed_leaves {
            v1_extent.insert(*id, (r[2], r[3]));
        }

        let mut checked = 0usize;
        for (id, iw, ih, r2) in &snap2.fixed_leaves {
            let (ew2, eh2) = (r2[2], r2[3]);
            checked += 1;

            // (i) never crushed below intrinsic on BOTH axes at V2.
            prop_assert!(
                ew2 >= *iw - EPS && eh2 >= *ih - EPS,
                "L-INV8a VIOLATION (honest witness): intrinsic leaf {} CRUSHED below \
                 its intrinsic at V2={:?}.\n  intrinsic = ({:.3}, {:.3})\n  extent    = \
                 ({:.3}, {:.3})\n A fixed leaf must keep `flex_shrink = 0` (Defect A). \
                 Do NOT weaken (eps={}).",
                id, v2, iw, ih, ew2, eh2, EPS
            );

            // (ii) growing the viewport never SHRINKS the leaf vs V1.
            if let Some((ew1, eh1)) = v1_extent.get(id) {
                prop_assert!(
                    ew2 >= *ew1 - EPS && eh2 >= *eh1 - EPS,
                    "L-INV8a VIOLATION (honest witness): intrinsic leaf {} SHRANK when \
                     the viewport GREW ({:?} → {:?}).\n  extent@V1 = ({:.3}, {:.3})\n  \
                     extent@V2 = ({:.3}, {:.3})\n A larger viewport must never crush an \
                     intrinsic leaf. Do NOT weaken (eps={}).",
                    id, v1, v2, ew1, eh1, ew2, eh2, EPS
                );
            }
        }

        prop_assert!(
            checked >= 1,
            "L-INV8a non-vacuity: no fixed `TestBox` intrinsic leaf was checked — the \
             not-crushed law never ran against a real intrinsic leaf. (The generated \
             tree had only Text leaves.)"
        );
    }

    /// L-INV8 (b): in a fits-container with no Spacer, every intrinsic leaf
    /// is laid out at EXACTLY its intrinsic on both axes (no spurious
    /// grow / shrink).
    #[test]
    fn l_inv8b_intrinsic_leaf_identity_in_fits_container(spec in spec_with_fixed_leaf()) {
        // FIT-SIZED: laid out at the root's intrinsic footprint + margin, so
        // no container is space-clamped. With Start/Start packing and no
        // Spacer, every leaf should land at exactly its intrinsic.
        let snap: Snapshot = on_main(move || lay_out_and_snapshot_fit(spec, None));

        prop_assert!(
            snap.wrapped_text_leaves >= 1,
            "L-INV8b non-vacuity: no multi-line Text leaf laid out — identity law not \
             exercised alongside variable-height wrapped text."
        );

        let mut checked = 0usize;
        for (id, iw, ih, r) in &snap.fixed_leaves {
            let (ew, eh) = (r[2], r[3]);
            checked += 1;
            prop_assert!(
                (ew - *iw).abs() <= EPS && (eh - *ih).abs() <= EPS,
                "L-INV8b VIOLATION (honest witness): intrinsic leaf {} does NOT equal \
                 its intrinsic in a fits-container.\n  intrinsic = ({:.3}, {:.3})\n  \
                 extent    = ({:.3}, {:.3})\n In a fits-sized Start/Start container with \
                 no Spacer a fixed leaf must keep `flex_grow = 0` AND `flex_shrink = 0` \
                 (extent == intrinsic). A larger extent ⇒ spurious grow; a smaller ⇒ \
                 crush. Do NOT weaken (eps={}).",
                id, iw, ih, ew, eh, EPS
            );
        }

        prop_assert!(
            checked >= 1,
            "L-INV8b non-vacuity: no fixed `TestBox` intrinsic leaf was checked — the \
             identity law never ran against a real intrinsic leaf."
        );
    }
}

/// Deterministic identity witness on a hand-built tree mixing a wrapping
/// Text sibling with two fixed boxes inside a fit-sized Column. Pins, on a
/// known fixture, that the two fixed boxes land at EXACTLY their declared
/// sizes even though a width-wrapped Text shares the container.
#[test]
fn l_inv8_fixed_boxes_keep_intrinsic_beside_wrapping_text_witness() {
    use inv_p413_common::LeafSpec;
    const LONG: &str =
        "alpha bravo charlie delta echo foxtrot golf hotel india juliet kilo lima mike";
    let spec = Spec::Col {
        gap: 4.0,
        padding: 3.0,
        children: vec![
            Spec::Leaf(LeafSpec::Text {
                content: LONG.to_string(),
                font_size: 18.0,
            }),
            Spec::Leaf(LeafSpec::Fixed { w: 37.0, h: 23.0 }),
            Spec::Leaf(LeafSpec::Fixed { w: 64.0, h: 19.0 }),
        ],
    };
    let snap = on_main(move || lay_out_and_snapshot_fit(spec, None));

    // Both fixed leaves must be present and at their exact intrinsic.
    assert!(
        snap.fixed_leaves.len() >= 2,
        "witness: expected >= 2 fixed leaves; got {}.",
        snap.fixed_leaves.len()
    );
    for (id, iw, ih, r) in &snap.fixed_leaves {
        let (ew, eh) = (r[2], r[3]);
        assert!(
            (ew - *iw).abs() <= EPS && (eh - *ih).abs() <= EPS,
            "witness: fixed leaf {} extent ({:.3}, {:.3}) != intrinsic ({:.3}, {:.3}) \
             beside a wrapping Text sibling.",
            id,
            ew,
            eh,
            iw,
            ih
        );
    }
}
