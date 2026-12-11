//! Phase 4.13 invariant **L-INV3 — bounds_finite_and_present**.
//!
//! AP#15-style executable witness + the META-invariant that LICENSES the
//! rest of the cluster. Over the SAME random, non-trivial mixed-leaf trees
//! (nested Column / leaf-Row containers with fixed boxes AND real wrapping
//! Text) laid out through `Runtime::layout`, EVERY id reached by the
//! recursive `Widget::children` arena walk from `Runtime::root()` must have
//! a PRESENT bounds entry, and all four rect fields must be FINITE (no
//! NaN / Inf).
//!
//! # Why this is load-bearing (not a tautology)
//!
//! A MISSING child rect would let L-INV1 (no-overlap) and L-INV2
//! (containment) pass VACUOUSLY — you cannot overlap or escape a box that
//! was never recorded. L-INV3 closes that hole: it asserts the bounds
//! sidecar actually recorded a finite rect for every arena-reachable
//! widget (the exact Defect-E failure mode where `widget_to_node.keys()`
//! enumeration DROPS real flex children). Read via the canonical
//! `bounds_for_test_support().get(id)` (NEVER `bounds_snapshot_for_test`).
//!
//! # Non-vacuity
//!
//! The generator guarantees `>= 2` walked ids and at least one multi-line
//! Text leaf per run, so the universal "every id is present + finite" is
//! checked against a real, populated tree — not an empty walk.
//!
//! # Expected
//!
//! GREEN. A missing or non-finite rect is an HONEST WITNESS of a real
//! enumeration / placement gap (land un-`#[ignore]`'d; do NOT weaken).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::inv_p413_common;
use inv_p413_common::{lay_out_and_snapshot, on_main, spec_strategy, Snapshot, VIEW_H, VIEW_W};

use openapp_geo::Size;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 32,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// L-INV3: every children-walked id has a present rect with all 4
    /// fields finite.
    #[test]
    fn l_inv3_bounds_finite_and_present(spec in spec_strategy()) {
        let viewport = Size { width: VIEW_W, height: VIEW_H };
        let Snapshot {
            rects,
            sibling_groups,
            wrapped_text_leaves,
            missing_ids,
            nonfinite_ids,
            all_present_and_finite,
            ..
        } = on_main(move || lay_out_and_snapshot(spec, viewport));

        // ── NON-VACUITY: a real, populated tree (>= 2 walked rects, and at
        //    least one sibling group + one multi-line Text leaf).
        prop_assert!(
            rects.len() >= 2,
            "L-INV3 non-vacuity: the walk reached < 2 ids — the present/finite law \
             would be near-vacuous. rects = {:?}",
            rects
        );
        prop_assert!(
            sibling_groups.iter().any(|g| g.len() >= 2),
            "L-INV3 non-vacuity: no multi-child sibling group — tree is degenerate."
        );
        prop_assert!(
            wrapped_text_leaves >= 1,
            "L-INV3 non-vacuity: no multi-line Text leaf was laid out — the tree did \
             not exercise variable-height wrapped text."
        );

        // ── LOAD-BEARING (presence): every walked id recorded a rect.
        prop_assert!(
            missing_ids.is_empty(),
            "L-INV3 VIOLATION (honest witness): {} arena-reachable id(s) had NO entry \
             in bounds_for_test_support() after Runtime::layout — {:?}. The bounds \
             sidecar under-enumerated real flex children (Defect-E failure mode). A \
             missing rect makes no-overlap / containment pass vacuously. Do NOT weaken.",
            missing_ids.len(), missing_ids
        );

        // ── LOAD-BEARING (finiteness): every recorded rect is all-finite.
        prop_assert!(
            nonfinite_ids.is_empty(),
            "L-INV3 VIOLATION (honest witness): {} id(s) had a NON-FINITE rect field \
             (NaN / Inf) — {:?}. A non-finite rect corrupts every downstream geometric \
             law. Do NOT weaken.",
            nonfinite_ids.len(), nonfinite_ids
        );

        // Centrally-computed mirror of the two checks above.
        prop_assert!(
            all_present_and_finite,
            "L-INV3: all_present_and_finite was false despite empty missing/nonfinite \
             id lists — internal snapshot inconsistency."
        );
    }
}
