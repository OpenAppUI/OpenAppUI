//! Phase 4.13 invariant **L-INV1 — no_overlap_siblings (KEYSTONE)**.
//!
//! AP#15-style executable witness. Over RANDOM, NON-TRIVIAL widget trees
//! (nested Column containers + leaf-level Row containers whose children are
//! a MIX of fixed-size `TestBox` leaves AND real `Text` leaves with VARIED
//! content — short single-word AND long multi-word strings that WRAP to
//! multiple lines at the child's assigned width) laid out through the
//! production `Runtime::layout`, NO two SIBLING rects may overlap by
//! positive area.
//!
//! # The property (band-aid-immune, NON-VACUOUS)
//!
//! For every internal node, its `Widget::children(out)` ordered list is one
//! SIBLING GROUP. For every unordered pair `(a, b)` in a group, the
//! half-open intersection AREA must be `<= EPS_AREA`:
//!
//! ```text
//!   a.intersection(b).map(|r| r.area()).unwrap_or(0.0) <= EPS_AREA
//! ```
//!
//! `Rect::intersection` is half-open (rect.rs:103/143) — abutting siblings
//! that share an edge produce a zero-area (or `None`) intersection and are
//! NOT an overlap, which is correct flex packing. The property therefore
//! REJECTS only genuine positive-area overlap.
//!
//! ## Why this is non-vacuous (rejects degenerate / toy trees)
//!
//! Per run the test asserts:
//!   - at least one sibling GROUP with `>= 2` members exists (else
//!     "no overlap" is trivially true);
//!   - every checked pair has TWO positive-area rects (a zero-area rect
//!     overlaps nothing — would be vacuous);
//!   - at least one generated `Text` leaf actually WRAPPED to `>= 2` lines
//!     (its stored bounds height exceeds a single-line oracle by `>= 1.5x`),
//!     so the no-overlap law is genuinely exercised against variable-height
//!     wrapped text — not only fixed boxes / single-line text.
//! A degenerate/empty tree fails these guards and the run errors loudly.
//!
//! # Seam (canonical, Defect-E-immune)
//!
//! Per-widget final rects are read via
//! `Runtime::bounds_for_test_support().get(id)` (the one canonical
//! current-frame accessor — NEVER `bounds_snapshot_for_test`, Defect E).
//! The id set + sibling grouping come from the recursive `Widget::children`
//! arena walk from `Runtime::root()` — the enumeration that reaches the real
//! flex children that `widget_to_node.keys()` drops.
//!
//! # Fits-sizing (keeps the law honest)
//!
//! The root viewport is GENEROUS relative to the bounded content (depth
//! <= 3, fan-out <= 4, small leaves, no Spacer) so no genuine overflow is
//! FORCED — an over-stuffed container legitimately overflows post-Defect-A
//! (no crush), which is not an overlap bug. Forcing fit keeps a positive-
//! area sibling intersection a true violation.
//!
//! # Expected
//!
//! GREEN on `phase4.13` (Defect A fixed: intrinsic-leaf `flex_shrink=0`,
//! 30199e4e). If a positive-area sibling overlap surfaces, that RED is an
//! HONEST WITNESS of a real placement gap — land it un-`#[ignore]`'d; do NOT
//! weaken the assertion, do NOT edit production to chase it.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::inv_p413_common;
use inv_p413_common::{
    lay_out_and_snapshot, on_main, spec_strategy, LeafSpec, Snapshot, Spec, VIEW_H, VIEW_W,
};

use openapp_geo::{Rect, Size};
use proptest::prelude::*;

/// Half-open positive-area overlap between two `[x, y, w, h]` rects.
fn overlap_area(a: [f32; 4], b: [f32; 4]) -> f32 {
    let ar = Rect::new(a[0], a[1], a[2], a[3]);
    let br = Rect::new(b[0], b[1], b[2], b[3]);
    ar.intersection(br)
        .map(|r| r.size.width.max(0.0) * r.size.height.max(0.0))
        .unwrap_or(0.0)
}

/// Positive-area overlap tolerance (px^2). Sub-pixel rounding from the
/// Taffy chain can leave a hairline overlap with area far below this; a
/// real stacking / misplacement bug overlaps by hundreds-to-thousands px^2.
const EPS_AREA: f32 = 1.0;

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 32,
        // Integration-test crate has no lib.rs/main.rs anchor for the
        // regression-file persistence; disable it (avoids the noisy
        // "failed to find lib.rs" notice + a stray .proptest-regressions).
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// L-INV1 (KEYSTONE): no two SIBLING rects overlap by positive area.
    #[test]
    fn l_inv1_no_overlap_siblings(spec in spec_strategy()) {
        let viewport = Size { width: VIEW_W, height: VIEW_H };
        let Snapshot { rects, sibling_groups, wrapped_text_leaves, .. } =
            on_main(move || lay_out_and_snapshot(spec, viewport));

        // id -> rect for O(1) lookup.
        let mut by_id: std::collections::HashMap<u64, [f32; 4]> =
            std::collections::HashMap::with_capacity(rects.len());
        for (id, r) in &rects {
            by_id.insert(*id, *r);
        }

        // ── NON-VACUITY GUARD 1: a sibling group with >= 2 members.
        let multi_sibling_groups: usize =
            sibling_groups.iter().filter(|g| g.len() >= 2).count();
        prop_assert!(
            multi_sibling_groups >= 1,
            "L-INV1 non-vacuity: the generated tree produced NO sibling group with \
             >= 2 members — the no-overlap law would be vacuous. groups = {:?}",
            sibling_groups
        );

        // ── NON-VACUITY GUARD 2: at least one Text leaf actually WRAPPED
        //    (its stored height exceeds a single-line oracle by >= 1.5x),
        //    so the law is exercised against variable-height wrapped text.
        prop_assert!(
            wrapped_text_leaves >= 1,
            "L-INV1 non-vacuity: NO generated Text leaf wrapped to >= 2 lines — the \
             no-overlap law was only exercised against fixed/single-line boxes. \
             wrapped_text_leaves = {wrapped_text_leaves}. (The generator MUST place \
             long multi-word Text in containers narrow enough to wrap.)"
        );

        // ── LOAD-BEARING: every sibling pair must not overlap by area.
        let mut checked_pairs = 0usize;
        for group in &sibling_groups {
            for i in 0..group.len() {
                for j in (i + 1)..group.len() {
                    let (Some(&a), Some(&b)) =
                        (by_id.get(&group[i]), by_id.get(&group[j]))
                    else {
                        prop_assert!(
                            false,
                            "L-INV1 setup: sibling id {} or {} has no rect entry — \
                             cannot evaluate overlap (would be vacuous). See L-INV3.",
                            group[i], group[j]
                        );
                        unreachable!()
                    };
                    let area_a = a[2].max(0.0) * a[3].max(0.0);
                    let area_b = b[2].max(0.0) * b[3].max(0.0);
                    if area_a > 0.5 && area_b > 0.5 {
                        checked_pairs += 1;
                    }
                    let ov = overlap_area(a, b);
                    prop_assert!(
                        ov <= EPS_AREA,
                        "L-INV1 VIOLATION (honest witness): siblings {} and {} overlap \
                         by {:.3} px^2 (> {} eps).\n  a = {:?}\n  b = {:?}\n\
                         Half-open packing must never let two siblings share positive \
                         area. This is a real placement gap — do NOT weaken the \
                         assertion.",
                        group[i], group[j], ov, EPS_AREA, a, b
                    );
                }
            }
        }

        // ── NON-VACUITY GUARD 3: positive-area sibling pairs were checked.
        prop_assert!(
            checked_pairs >= 1,
            "L-INV1 non-vacuity: no sibling pair had two positive-area rects — the \
             overlap check never ran against real boxes. rects = {:?}",
            rects
        );
    }
}

/// Deterministic SOFT-WRAP coverage witness (width-driven). A long
/// multi-word single-paragraph (NO hard breaks) Text laid out NEXT to a
/// fixed box in a NARROW Column soft-wraps to multiple lines purely
/// because of the width the flex pass assigns it (confirmed: a 537px-wide
/// max-content sentence reflows to ~48px / 3 lines at a 200px viewport).
/// Pins that the no-overlap law also holds when a sibling is a
/// genuinely width-wrapped (not hard-break) Text leaf.
#[test]
fn l_inv1_softwrap_sibling_no_overlap_witness() {
    const LONG: &str = "the quick brown fox jumps over the lazy sleeping dog again and again today";
    let spec = Spec::Col {
        gap: 6.0,
        padding: 4.0,
        children: vec![
            Spec::Leaf(LeafSpec::Text {
                content: LONG.to_string(),
                font_size: 16.0,
            }),
            Spec::Leaf(LeafSpec::Fixed { w: 40.0, h: 30.0 }),
            Spec::Leaf(LeafSpec::Text {
                content: LONG.to_string(),
                font_size: 16.0,
            }),
        ],
    };
    // NARROW viewport forces the long sentences to soft-wrap.
    let viewport = Size {
        width: 200.0,
        height: 900.0,
    };
    let snap = on_main(move || lay_out_and_snapshot(spec, viewport));

    // (a) a Text leaf must have soft-wrapped to multiple lines.
    assert!(
        snap.wrapped_text_leaves >= 1,
        "soft-wrap witness: expected >= 1 width-wrapped Text leaf at a 200px \
         viewport; got {}. (If 0, the flex pass did not assign the Text a narrow \
         width — the witness would be testing single-line text only.)",
        snap.wrapped_text_leaves
    );

    // (b) no sibling overlap among the three Column children.
    let mut by_id: std::collections::HashMap<u64, [f32; 4]> = std::collections::HashMap::new();
    for (id, r) in &snap.rects {
        by_id.insert(*id, *r);
    }
    for group in &snap.sibling_groups {
        for i in 0..group.len() {
            for j in (i + 1)..group.len() {
                let a = by_id[&group[i]];
                let b = by_id[&group[j]];
                let ov = overlap_area(a, b);
                assert!(
                    ov <= EPS_AREA,
                    "soft-wrap witness: siblings {} and {} overlap by {:.3} px^2.\n\
                     a = {:?}\n  b = {:?}",
                    group[i],
                    group[j],
                    ov,
                    a,
                    b
                );
            }
        }
    }
}
