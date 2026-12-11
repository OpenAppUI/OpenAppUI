//! Phase 4.13 invariant **L-INV4 — relayout_determinism**.
//!
//! AP#15-style executable witness. Over RANDOM, non-trivial mixed-leaf
//! trees (nested Column / leaf-Row containers with fixed `TestBox` boxes
//! AND real wrapping / multi-line `Text` leaves) laid out through the
//! production `Runtime::layout`, laying out the SAME tree TWICE (no signal
//! writes between the two passes) must yield BIT-IDENTICAL bounds for every
//! children-walked id.
//!
//! # The property (band-aid-immune, NON-VACUOUS)
//!
//! For every id reached by the recursive `Widget::children` arena walk from
//! `Runtime::root()`, the rect read after pass 1 and after pass 2 must be
//! equal under `f32::to_bits` on ALL FOUR fields:
//!
//! ```text
//!   r1.x.to_bits() == r2.x.to_bits()  &&  r1.y.to_bits() == r2.y.to_bits()
//!   r1.w.to_bits() == r2.w.to_bits()  &&  r1.h.to_bits() == r2.h.to_bits()
//! ```
//!
//! Bit-equality (not approximate `==`) is the load-bearing strength here:
//! it catches sub-ULP non-determinism — e.g. a `HashMap`-iteration order
//! leaking into the Taffy compute path, which would perturb a multi-child
//! subtree's rects by a few ULP on the second pass. An approximate compare
//! would mask exactly the regression this invariant exists to pin.
//!
//! ## Why non-vacuous (rejects degenerate / toy trees)
//!
//! Per run the test asserts:
//!   - both passes enumerated the SAME id set (same length, same ids in
//!     sorted order) — a shrinking/growing id set across re-layout is
//!     itself a determinism bug, and would otherwise let the bit-compare
//!     pass vacuously over an empty zip;
//!   - `>= 2` ids were compared (a single-rect tree is near-vacuous);
//!   - at least one Text leaf demonstrably WRAPPED to multiple lines, so
//!     the determinism law is exercised against the variable-height
//!     text-reflow path (the `measure_text` callback), not only the
//!     fixed-box flex path. A text-shaping cache or font-metric source that
//!     was non-deterministic across passes would surface here.
//!
//! # Seam (canonical, Defect-E-immune)
//!
//! Both passes read rects via `Runtime::bounds_for_test_support().get(id)`
//! (NEVER `bounds_snapshot_for_test`, Defect E); ids come from the
//! recursive `Widget::children` walk from `Runtime::root()`.
//!
//! # Expected
//!
//! GREEN (pins HashMap-iteration sub-pixel reordering — the same property
//! the prior `taffy_node_relayout_determinism_proptest` pins, generalized
//! to mixed Col/Row nesting WITH real wrapping Text). A bit-divergence is
//! an HONEST WITNESS of layout non-determinism — land un-`#[ignore]`'d; do
//! NOT weaken to an approximate compare, do NOT edit production to chase it.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::inv_p413_common;
use inv_p413_common::{
    lay_out_one_text, lay_out_twice, on_main, spec_strategy, FONT_SIZE_MAX, VIEW_H, VIEW_W,
};

use openapp_geo::Size;
use proptest::prelude::*;

/// Bit-pattern equality on all four rect fields via `f32::to_bits`.
fn rect_bits_equal(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0].to_bits() == b[0].to_bits()
        && a[1].to_bits() == b[1].to_bits()
        && a[2].to_bits() == b[2].to_bits()
        && a[3].to_bits() == b[3].to_bits()
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 32,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// L-INV4: re-laying out the SAME tree twice ⇒ bit-identical rects for
    /// every children-walked id.
    #[test]
    fn l_inv4_relayout_determinism(spec in spec_strategy()) {
        let viewport = Size { width: VIEW_W, height: VIEW_H };
        let (pass1, pass2) = on_main(move || lay_out_twice(spec, viewport));

        // ── NON-VACUITY 1: same id SET across the two passes (same length,
        //    same sorted ids). A re-layout that adds/drops ids is itself a
        //    determinism defect and must not let the bit-compare zip pass
        //    vacuously.
        prop_assert_eq!(
            pass1.len(), pass2.len(),
            "L-INV4 VIOLATION (honest witness): re-layout changed the id COUNT \
             ({} → {}). The same tree must enumerate the same widgets on every \
             pass.",
            pass1.len(), pass2.len()
        );
        let ids1: Vec<u64> = pass1.iter().map(|(id, _)| *id).collect();
        let ids2: Vec<u64> = pass2.iter().map(|(id, _)| *id).collect();
        prop_assert_eq!(
            &ids1, &ids2,
            "L-INV4 VIOLATION (honest witness): re-layout changed the id SET / order.\n\
             pass1 = {:?}\n  pass2 = {:?}",
            ids1, ids2
        );

        // ── NON-VACUITY 2: a real, populated tree (>= 2 rects compared).
        prop_assert!(
            pass1.len() >= 2,
            "L-INV4 non-vacuity: < 2 rects compared — determinism law near-vacuous. \
             ids = {:?}",
            ids1
        );

        // ── LOAD-BEARING: every id's rect is bit-identical across passes.
        let mut compared = 0usize;
        for ((id1, r1), (id2, r2)) in pass1.iter().zip(pass2.iter()) {
            prop_assert_eq!(
                id1, id2,
                "L-INV4: zip id mismatch ({} vs {}) despite equal sorted id sets — \
                 internal inconsistency.",
                id1, id2
            );
            compared += 1;
            prop_assert!(
                rect_bits_equal(*r1, *r2),
                "L-INV4 VIOLATION (honest witness): widget {} bounds differ \
                 BIT-PATTERN across re-layout.\n  pass1 = {:?}\n  pass2 = {:?}\n\
                 Layout must be a pure function of (tree, viewport). A bit-divergence \
                 means a non-deterministic input leaked into the compute path \
                 (e.g. HashMap iteration order, an unstable text-shaping cache). \
                 Do NOT weaken to an approximate compare.",
                id1, r1, r2
            );
        }
        prop_assert!(
            compared >= 2,
            "L-INV4 non-vacuity: fewer than 2 rects were actually compared."
        );
    }
}

/// Determinism witness specifically for the width-WRAPPED text-reflow path.
/// A long multi-word sentence laid out in a NARROW box soft-wraps to several
/// lines (variable height driven by the `measure_text` shaping callback);
/// re-laying out the same Text twice must reproduce the EXACT wrapped height
/// bit-for-bit. This pins that the text-shaping / measure path feeding
/// layout is itself deterministic (no per-pass font-metric or cache drift).
#[test]
fn l_inv4_wrapped_text_height_deterministic_witness() {
    const LONG: &str = "the quick brown fox jumps over the lazy sleeping dog again and again today";
    let font_size = FONT_SIZE_MAX;
    // Narrow viewport → the long sentence soft-wraps to multiple lines.
    let viewport = Size {
        width: 200.0,
        height: 900.0,
    };

    let content = LONG.to_string();
    let snap1 = on_main({
        let c = content.clone();
        move || lay_out_one_text(c, font_size, viewport)
    });
    let snap2 = on_main(move || lay_out_one_text(content, font_size, viewport));

    // The Text must have genuinely wrapped (multi-line) so we are pinning
    // the variable-height reflow path, not a single-line constant.
    assert!(
        snap1.engine_line_count >= 2,
        "determinism witness: expected the long sentence to wrap to >= 2 lines at \
         a 200px viewport; got {} line(s). The witness would be testing single-line \
         text only.",
        snap1.engine_line_count
    );

    // Same id-count, same line-count, and BIT-IDENTICAL stored height/width
    // across two independent layouts of the same Text.
    assert_eq!(
        snap1.text_leaf_count, 1,
        "determinism witness: expected exactly one Text leaf; got {}.",
        snap1.text_leaf_count
    );
    assert_eq!(
        snap1.engine_line_count, snap2.engine_line_count,
        "determinism witness: wrapped line_count differed across passes ({} vs {}).",
        snap1.engine_line_count, snap2.engine_line_count
    );
    assert!(
        rect_bits_equal(snap1.text_rect, snap2.text_rect),
        "determinism witness: the wrapped Text leaf's stored bounds differed \
         BIT-PATTERN across two layouts.\n  pass1 = {:?}\n  pass2 = {:?}\n\
         The width-aware text-reflow measure path must be deterministic.",
        snap1.text_rect,
        snap2.text_rect
    );
}
