//! SPEC — the `intersects(o) ⟺ intersection(o).is_some()` invariant.
//!
//! Area: Rect — exhaustive. This is the load-bearing consistency property
//! between the two overlap predicates. `intersection` is implemented as
//! `if !self.intersects(other) { None } else { Some(..) }` (`src/rect.rs:144`),
//! so the equivalence is guaranteed *by construction* — this file pins it so a
//! refactor that splits the two code paths cannot silently diverge.
//!
//! Also pins commutativity of `intersects`.
//!
//! Classification: GREEN_COVERAGE. Exact `bool` — no float tolerance. The
//! proptest extends `properties.rs` (which omits negative extents) by sampling
//! w,h in -10..100, i.e. degenerate / negative-area rects included.

use openapp_geo::Rect;
use proptest::prelude::*;

/// (name, a, b, expected_intersects)
fn cases() -> Vec<(&'static str, Rect, Rect, bool)> {
    vec![
        (
            "real overlap",
            Rect::new(0.0, 0.0, 10.0, 10.0),
            Rect::new(5.0, 5.0, 10.0, 10.0),
            true,
        ),
        (
            "edge touch (shared vertical edge, zero-area)",
            Rect::new(0.0, 0.0, 10.0, 10.0),
            Rect::new(10.0, 0.0, 10.0, 10.0),
            false,
        ),
        (
            "corner touch (single shared point)",
            Rect::new(0.0, 0.0, 10.0, 10.0),
            Rect::new(10.0, 10.0, 10.0, 10.0),
            false,
        ),
        (
            "fully disjoint",
            Rect::new(0.0, 0.0, 10.0, 10.0),
            Rect::new(20.0, 20.0, 10.0, 10.0),
            false,
        ),
        (
            "one empty (zero width)",
            Rect::new(0.0, 0.0, 0.0, 10.0),
            Rect::new(0.0, 0.0, 10.0, 10.0),
            false,
        ),
        (
            "one empty (negative area) overlapping region",
            Rect::new(0.0, 0.0, -10.0, -10.0),
            Rect::new(0.0, 0.0, 10.0, 10.0),
            false,
        ),
        (
            "full containment",
            Rect::new(0.0, 0.0, 100.0, 100.0),
            Rect::new(10.0, 10.0, 5.0, 5.0),
            true,
        ),
    ]
}

#[test]
fn deterministic_table_intersects_iff_intersection_some() {
    for (name, a, b, expected) in cases() {
        assert_eq!(a.intersects(b), expected, "intersects mismatch: {name}");
        assert_eq!(
            a.intersection(b).is_some(),
            expected,
            "intersection.is_some() mismatch: {name}"
        );
        // The invariant itself, both directions.
        assert_eq!(
            a.intersects(b),
            a.intersection(b).is_some(),
            "consistency invariant broken: {name}"
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2048))]

    /// Over an adversarial domain that INCLUDES zero and negative extents.
    #[test]
    fn intersects_iff_intersection_some(
        ax in -50.0f32..50.0, ay in -50.0f32..50.0,
        aw in -10.0f32..100.0, ah in -10.0f32..100.0,
        bx in -50.0f32..50.0, by in -50.0f32..50.0,
        bw in -10.0f32..100.0, bh in -10.0f32..100.0,
    ) {
        let a = Rect::new(ax, ay, aw, ah);
        let b = Rect::new(bx, by, bw, bh);
        prop_assert_eq!(a.intersects(b), a.intersection(b).is_some());
        // Commutativity of the predicate.
        prop_assert_eq!(a.intersects(b), b.intersects(a));
        // Commutativity carries to existence of an intersection.
        prop_assert_eq!(a.intersection(b).is_some(), b.intersection(a).is_some());
    }
}
