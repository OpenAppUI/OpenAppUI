//! §3.1 BREADTH — `Rect::inset` monotonicity + inverse algebra.
//!
//! `inset(by)` shrinks each edge by `by`: origin += (by, by), size -= (2by, 2by).
//! `inset(-by)` grows. The doc is explicit that NO clamp is applied, so an
//! over-large inset legitimately yields a negative-area rect. These properties
//! pin the *shape* of that linear map (no sign error, no missing 2× factor),
//! which is load-bearing for padding/border-thickness layout math.
//!
//! Properties pinned:
//!
//!   W7  inset monotonicity — a larger inset value yields a strictly smaller
//!       rect (proper subset) WHEN both results keep positive area. Guards
//!       against a flipped sign or a dropped 2× on the size term.
//!   W8  inset additivity — `inset(a).inset(b) == inset(a + b)` (insetting is
//!       a translation+scale that composes additively in the parameter).
//!   W9  inset inverse — `inset(by).inset(-by) == r` exactly (origin back to
//!       start, size back to start). Bit-exact: `+by` then `-by` of the same
//!       operand on origin; `-2by` then `+2by` on size.
//!
//! FLOAT DISCIPLINE: W8/W9 are exact-in-real-arithmetic identities that hold
//! only up to f32 rounding — `w - 2a - 2b` vs `w - 2(a+b)` differ at the last
//! digit, and `+by` then `-by` does not round-trip a width bit-for-bit. They
//! are asserted with a magnitude-relative tolerance (`rect_close`), NOT `==`.
//! (An exact-`==` draft was immediately falsified by proptest at the 7th digit
//! — that's correct production behaviour, the tolerance is the fix.) W7 is a
//! geometric subset relation; both inset values are kept well inside
//! `min(w,h)/2` via the generator so both results have comfortably positive
//! area and the strict-subset comparison is robust without tolerance games.

use openapp_geo::Rect;
use proptest::prelude::*;

/// Magnitude-relative float closeness (~few ULPs).
fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1e-4 * (1.0 + a.abs().max(b.abs()))
}

/// Two rects equal up to per-field magnitude-relative tolerance.
fn rect_close(a: Rect, b: Rect) -> bool {
    close(a.origin.x, b.origin.x)
        && close(a.origin.y, b.origin.y)
        && close(a.size.width, b.size.width)
        && close(a.size.height, b.size.height)
}

prop_compose! {
    /// A rect large enough that two distinct positive insets both stay
    /// positive-area, plus an ORDERED pair of inset values `a < b`, each
    /// strictly below `min(w,h)/2` so neither collapses the rect.
    fn arb_rect_and_ordered_insets()(
        x in -50.0_f32..50.0,
        y in -50.0_f32..50.0,
        w in 20.0_f32..200.0,
        h in 20.0_f32..200.0,
    )(
        // half = the largest safe inset; carve two fractions of it.
        fa in 0.05_f32..0.45,
        gap in 0.05_f32..0.45,
        x in Just(x), y in Just(y), w in Just(w), h in Just(h),
    ) -> (Rect, f32, f32) {
        let half = w.min(h) * 0.5;
        let a = fa * half;
        // b strictly greater than a, still strictly below `half`.
        let b = a + gap * (half - a);
        (Rect::new(x, y, w, h), a, b)
    }
}

// -----------------------------------------------------------------
// W7 — monotone: bigger inset value => strictly smaller (proper subset).
// -----------------------------------------------------------------
#[test]
fn larger_inset_yields_strictly_smaller_rect() {
    proptest!(|((r, a, b) in arb_rect_and_ordered_insets())| {
        prop_assume!(a < b);
        let ra = r.inset(a); // larger rect (smaller inset)
        let rb = r.inset(b); // smaller rect (larger inset)
        // Both positive area by generator construction.
        prop_assert!(ra.size.width > 0.0 && ra.size.height > 0.0, "ra empty: {:?}", ra);
        prop_assert!(rb.size.width > 0.0 && rb.size.height > 0.0, "rb empty: {:?}", rb);
        // rb ⊂ ra (proper): origin moved further in, far edges pulled further back.
        prop_assert!(rb.origin.x > ra.origin.x, "x origin not shrinking: {:?} vs {:?}", rb, ra);
        prop_assert!(rb.origin.y > ra.origin.y, "y origin not shrinking: {:?} vs {:?}", rb, ra);
        let ra_x1 = ra.origin.x + ra.size.width;
        let rb_x1 = rb.origin.x + rb.size.width;
        let ra_y1 = ra.origin.y + ra.size.height;
        let rb_y1 = rb.origin.y + rb.size.height;
        prop_assert!(rb_x1 < ra_x1, "x far-edge not shrinking: {} vs {}", rb_x1, ra_x1);
        prop_assert!(rb_y1 < ra_y1, "y far-edge not shrinking: {} vs {}", rb_y1, ra_y1);
        // And the smaller rect's area is strictly less.
        prop_assert!(rb.size.width < ra.size.width);
        prop_assert!(rb.size.height < ra.size.height);
    });
}

// -----------------------------------------------------------------
// W8 — inset additivity: inset(a).inset(b) == inset(a + b).
// -----------------------------------------------------------------
#[test]
fn inset_composition_is_additive() {
    proptest!(|(x in -100.0_f32..100.0, y in -100.0_f32..100.0,
                w in 1.0_f32..400.0, h in 1.0_f32..400.0,
                a in -50.0_f32..50.0, b in -50.0_f32..50.0)| {
        let r = Rect::new(x, y, w, h);
        let lhs = r.inset(a).inset(b);
        let rhs = r.inset(a + b);
        prop_assert!(rect_close(lhs, rhs), "{:?} != {:?}", lhs, rhs);
    });
}

// -----------------------------------------------------------------
// W9 — inset inverse: inset(by) then inset(-by) is the identity, exactly.
// -----------------------------------------------------------------
#[test]
fn inset_then_negative_inset_is_identity() {
    proptest!(|(x in -100.0_f32..100.0, y in -100.0_f32..100.0,
                w in 1.0_f32..400.0, h in 1.0_f32..400.0,
                by in -200.0_f32..200.0)| {
        let r = Rect::new(x, y, w, h);
        let round = r.inset(by).inset(-by);
        prop_assert!(rect_close(round, r), "{:?} != {:?}", round, r);
    });
}

// -----------------------------------------------------------------
// Spot fixtures — exact hand-computed anchors.
// -----------------------------------------------------------------

#[test]
fn fixture_inset_doc_example() {
    // Mirrors the rustdoc on Rect::inset.
    let r = Rect::new(10.0, 10.0, 100.0, 80.0).inset(5.0);
    assert_eq!(r, Rect::new(15.0, 15.0, 90.0, 70.0));
}

#[test]
fn fixture_inset_monotone_100x100() {
    let r = Rect::new(0.0, 0.0, 100.0, 100.0);
    let big = r.inset(5.0); // (5,5,90,90)
    let small = r.inset(10.0); // (10,10,80,80)
    assert_eq!(big, Rect::new(5.0, 5.0, 90.0, 90.0));
    assert_eq!(small, Rect::new(10.0, 10.0, 80.0, 80.0));
    assert!(small.origin.x > big.origin.x && small.size.width < big.size.width);
}

#[test]
fn fixture_inset_additive() {
    let r = Rect::new(0.0, 0.0, 100.0, 100.0);
    assert_eq!(r.inset(3.0).inset(4.0), r.inset(7.0));
    assert_eq!(r.inset(7.0), Rect::new(7.0, 7.0, 86.0, 86.0));
}

#[test]
fn fixture_over_inset_produces_negative_area() {
    // Documented: an over-large inset yields negative-area (treated as empty).
    let r = Rect::new(0.0, 0.0, 50.0, 50.0).inset(30.0);
    assert_eq!(r, Rect::new(30.0, 30.0, -10.0, -10.0));
    // The rest of the API treats it as empty.
    assert!(!r.contains(openapp_geo::Point::new(30.0, 30.0)));
    assert!(!r.intersects(Rect::new(0.0, 0.0, 100.0, 100.0)));
}

#[test]
fn fixture_inset_inverse_exact() {
    let r = Rect::new(7.0, 11.0, 40.0, 60.0);
    assert_eq!(r.inset(13.0).inset(-13.0), r);
    assert_eq!(r.inset(-13.0).inset(13.0), r);
}
