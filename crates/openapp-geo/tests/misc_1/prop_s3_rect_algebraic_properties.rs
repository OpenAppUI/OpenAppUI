//! §3.1 BREADTH — algebraic properties of `Rect` not pinned elsewhere.
//!
//! This file is a *robustness/breadth* expansion (all GREEN), distinct from the
//! RED gap-pins in PR #14 (`arch_s3_*`) and from the existing intersection-
//! subset witnesses in `spec_property_rect_intersection_subset.rs` (which pin
//! W4 subset / W5 midpoint / W6 some⇔true — NOT re-asserted here).
//!
//! Properties pinned here (load-bearing for the layout + hit-test pipeline):
//!
//!   W1  contains-convexity — the midpoint of two contained interior points is
//!       itself contained. A rect is a convex region; if `contains` ever flips
//!       an inequality the convex hull breaks and adjacent hit-tests glitch.
//!   W2  intersection idempotence — `r.intersection(r) == Some(r)` (a non-empty
//!       rect overlaps itself exactly). Catches a min↔max swap in the overlap
//!       math that a one-operand test cannot see.
//!   W3  intersection monotonicity — `r1 ⊆ r2 ⟹ (r1∩r3) ⊆ (r2∩r3)`. Clipping
//!       a smaller region against the same clip never yields a *larger* result.
//!   W4  offset additivity — `r.offset(a,b).offset(c,d) == r.offset(a+c,b+d)`.
//!       Translation composes; a sign flip or accumulation bug breaks it.
//!   W5  offset containment preservation — translating a rect and a contained
//!       point by the same vector preserves membership (membership is
//!       translation-invariant).
//!   W6  inset/offset interaction — inset commutes with translation:
//!       `r.offset(dx,dy).inset(by) == r.inset(by).offset(dx,dy)`.
//!
//! FLOAT DISCIPLINE: offset additivity (W4), inset/offset commute (W6), and
//! self-intersection (W2) are mathematically exact identities but in f32 they
//! hold only up to rounding — f32 `+` is NOT associative, and `intersection`
//! reconstructs `width = (origin+width).min(...) - origin`, which need not
//! round-trip the original `width` bit-for-bit. They are therefore asserted
//! with a magnitude-relative tolerance (`rect_close`), NOT `==`. Convexity /
//! monotonicity (W1/W3) are geometric subset relations checked with the same
//! ABS_TOL slack to absorb min/max ULP drift.
//!
//! (An earlier draft of this file asserted W2/W4/W6 with `==` and proptest
//! immediately surfaced f32 non-associativity — e.g. `(y+380.99783)+122.26253`
//! ≠ `y+503.26035` at the 6th digit. That is correct production behaviour, not
//! a bug; the tolerance is the fix.)
//!
//! GENERATOR DISCIPLINE: rects drawn from a bounded finite band with strictly
//! positive extents; degenerate/extreme rects are pinned in
//! `spec_property_no_panic_extreme_floats.rs` + `fuzz_s3_rect_boundary.rs`.

use openapp_geo::{Point, Rect, Size};
use proptest::prelude::*;

/// Absolute slack for geometric edge comparisons (f32 min/max ULP drift).
const ABS_TOL: f32 = 1e-3;

/// Min/max edges of a rect as `(x0, y0, x1, y1)`.
fn edges(r: Rect) -> (f32, f32, f32, f32) {
    (
        r.origin.x,
        r.origin.y,
        r.origin.x + r.size.width,
        r.origin.y + r.size.height,
    )
}

/// Magnitude-relative float closeness (mirrors the crate's private `approx_eq`
/// shape; `approx_eq` itself is `pub(crate)` so not reachable from an
/// integration test, hence this local copy). ~few ULPs of relative slack.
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

/// `inner` ⊆ `outer` up to ABS_TOL on every edge.
fn subset_within_tol(inner: Rect, outer: Rect) -> bool {
    let (ix0, iy0, ix1, iy1) = edges(inner);
    let (ox0, oy0, ox1, oy1) = edges(outer);
    ix0 >= ox0 - ABS_TOL && iy0 >= oy0 - ABS_TOL && ix1 <= ox1 + ABS_TOL && iy1 <= oy1 + ABS_TOL
}

prop_compose! {
    /// A rect with bounded origin and strictly-positive bounded extent.
    fn arb_rect()(
        x in -100.0_f32..100.0,
        y in -100.0_f32..100.0,
        w in 1.0_f32..200.0,
        h in 1.0_f32..200.0,
    ) -> Rect {
        Rect::new(x, y, w, h)
    }
}

prop_compose! {
    /// An outer rect plus an inner rect strictly inside it (so `inner ⊆ outer`
    /// holds as a *construction* invariant, not an assumption we filter on).
    fn arb_nested()(
        ox in -100.0_f32..100.0,
        oy in -100.0_f32..100.0,
        ow in 4.0_f32..200.0,
        oh in 4.0_f32..200.0,
    )(
        // Fractions in (0, 1) carve a sub-rect that stays inside [ox..ox+ow].
        fx in 0.0_f32..0.5,
        fw in 0.1_f32..0.5,
        fy in 0.0_f32..0.5,
        fh in 0.1_f32..0.5,
        ox in Just(ox), oy in Just(oy), ow in Just(ow), oh in Just(oh),
    ) -> (Rect, Rect) {
        let outer = Rect::new(ox, oy, ow, oh);
        let inner = Rect::new(
            ox + fx * ow,
            oy + fy * oh,
            fw * ow,
            fh * oh,
        );
        (inner, outer)
    }
}

// -----------------------------------------------------------------
// W1 — contains-convexity: midpoint of two contained interior points
//      is itself contained. We sample two STRICT-interior points by
//      construction so the half-open exclusion on the max edge cannot
//      vacuously fail the property.
// -----------------------------------------------------------------
#[test]
fn contains_is_convex_on_interior_midpoints() {
    proptest!(|(r in arb_rect(),
                fa in 0.05_f32..0.95, ga in 0.05_f32..0.95,
                fb in 0.05_f32..0.95, gb in 0.05_f32..0.95)| {
        let p = Point::new (  r.origin.x + fa * r.size.width,   r.origin.y + ga * r.size.height );
        let q = Point::new (  r.origin.x + fb * r.size.width,   r.origin.y + gb * r.size.height );
        // Both endpoints are interior by construction.
        prop_assert!(r.contains(p), "endpoint p {:?} not in {:?}", p, r);
        prop_assert!(r.contains(q), "endpoint q {:?} not in {:?}", q, r);
        let mid = Point::new (  (p.x + q.x) * 0.5,  (p.y + q.y) * 0.5 );
        prop_assert!(r.contains(mid), "midpoint {:?} of {:?},{:?} not in {:?}", mid, p, q, r);
    });
}

// -----------------------------------------------------------------
// W2 — intersection idempotence: a non-empty rect overlaps itself.
//      Tolerance, not `==`: intersection reconstructs width as
//      (origin+width).min(origin+width) - origin, which need not round-trip
//      the original width bit-for-bit in f32.
// -----------------------------------------------------------------
#[test]
fn intersection_with_self_is_self() {
    proptest!(|(r in arb_rect())| {
        let i = r.intersection(r);
        prop_assert!(i.is_some(), "rect does not intersect itself: {:?}", r);
        prop_assert!(rect_close(i.unwrap(), r),
            "self-intersection {:?} != {:?}", i.unwrap(), r);
        // And it must report an overlap with itself.
        prop_assert!(r.intersects(r));
    });
}

// -----------------------------------------------------------------
// W3 — intersection monotonicity: r1 ⊆ r2 ⟹ (r1∩r3) ⊆ (r2∩r3).
//      Clipping a smaller region against the same clip never grows.
// -----------------------------------------------------------------
#[test]
fn intersection_is_monotone_in_first_operand() {
    proptest!(|((inner, outer) in arb_nested(), clip in arb_rect())| {
        // Precondition sanity: the generator guarantees inner ⊆ outer.
        prop_assert!(subset_within_tol(inner, outer),
            "generator broke nesting: {:?} not in {:?}", inner, outer);
        if let Some(i_inner) = inner.intersection(clip) {
            // If the smaller rect overlaps the clip, the larger one MUST too.
            let i_outer = outer.intersection(clip);
            prop_assert!(i_outer.is_some(),
                "inner∩clip={:?} but outer∩clip=None", i_inner);
            prop_assert!(subset_within_tol(i_inner, i_outer.unwrap()),
                "(inner∩clip)={:?} ⊄ (outer∩clip)={:?}", i_inner, i_outer.unwrap());
        }
    });
}

// -----------------------------------------------------------------
// W4 — offset additivity: composing two translations equals one summed
//      translation, up to f32 rounding (addition is not associative:
//      (y+b)+d need not equal y+(b+d) bit-for-bit).
// -----------------------------------------------------------------
#[test]
fn offset_composition_is_additive() {
    proptest!(|(r in arb_rect(),
                a in -500.0_f32..500.0, b in -500.0_f32..500.0,
                c in -500.0_f32..500.0, d in -500.0_f32..500.0)| {
        let twice = r.offset(a, b).offset(c, d);
        let once = r.offset(a + c, b + d);
        prop_assert!(rect_close(twice, once), "{:?} != {:?}", twice, once);
    });
}

// -----------------------------------------------------------------
// W5 — offset preserves containment: shifting a rect and a contained
//      point by the same vector keeps the point inside.
// -----------------------------------------------------------------
#[test]
fn offset_preserves_membership() {
    proptest!(|(r in arb_rect(),
                fx in 0.05_f32..0.95, fy in 0.05_f32..0.95,
                dx in -500.0_f32..500.0, dy in -500.0_f32..500.0)| {
        let p = Point::new (  r.origin.x + fx * r.size.width,  r.origin.y + fy * r.size.height );
        prop_assert!(r.contains(p));
        let r2 = r.offset(dx, dy);
        let p2 = Point::new (  p.x + dx,  p.y + dy );
        prop_assert!(r2.contains(p2),
            "translated point {:?} not in translated rect {:?}", p2, r2);
        // Inverse direction: a point NOT in r, shifted into r's translate, is in.
        // (membership is a pure translate-invariant, both directions.)
        let outside = Point::new (  r.origin.x - 1.0,  r.origin.y - 1.0 );
        prop_assert_eq!(r.contains(outside),
            r2.contains(Point::new (  outside.x + dx,  outside.y + dy )));
    });
}

// -----------------------------------------------------------------
// W6 — inset commutes with offset: translate-then-shrink == shrink-then-
//      translate, up to f32 rounding (origin gets (x+dx)+by vs (x+by)+dx).
// -----------------------------------------------------------------
#[test]
fn inset_commutes_with_offset() {
    proptest!(|(r in arb_rect(),
                dx in -500.0_f32..500.0, dy in -500.0_f32..500.0,
                by in -50.0_f32..50.0)| {
        let a = r.offset(dx, dy).inset(by);
        let b = r.inset(by).offset(dx, dy);
        prop_assert!(rect_close(a, b), "{:?} != {:?}", a, b);
    });
}

// -----------------------------------------------------------------
// Spot fixtures — exact hand-computed anchors guarding the above.
// -----------------------------------------------------------------

#[test]
fn fixture_intersection_self_exact() {
    let r = Rect::new(3.0, 7.0, 11.0, 13.0);
    assert_eq!(r.intersection(r), Some(r));
}

#[test]
fn fixture_offset_additive_exact() {
    let r = Rect::new(0.0, 0.0, 10.0, 10.0);
    assert_eq!(r.offset(2.0, 3.0).offset(4.0, 5.0), r.offset(6.0, 8.0));
    assert_eq!(r.offset(6.0, 8.0), Rect::new(6.0, 8.0, 10.0, 10.0));
}

#[test]
fn fixture_inset_offset_commute_exact() {
    let r = Rect::new(10.0, 20.0, 100.0, 80.0);
    let want = Rect::new(
        10.0 + 3.0 + 5.0,
        20.0 + 4.0 + 5.0,
        100.0 - 10.0,
        80.0 - 10.0,
    );
    assert_eq!(r.offset(3.0, 4.0).inset(5.0), want);
    assert_eq!(r.inset(5.0).offset(3.0, 4.0), want);
}

#[test]
fn fixture_convex_midpoint_exact() {
    let r = Rect::new(0.0, 0.0, 10.0, 10.0);
    let p = Point::new(1.0, 1.0);
    let q = Point::new(9.0, 9.0);
    assert!(r.contains(p) && r.contains(q));
    assert!(r.contains(Point::new(5.0, 5.0))); // midpoint
}

#[test]
fn fixture_monotone_intersection_exact() {
    let outer = Rect::new(0.0, 0.0, 100.0, 100.0);
    let inner = Rect::new(10.0, 10.0, 20.0, 20.0);
    let clip = Rect::new(15.0, 15.0, 50.0, 50.0);
    let i_inner = inner.intersection(clip).unwrap();
    let i_outer = outer.intersection(clip).unwrap();
    // inner∩clip = [15,30)×[15,30) ; outer∩clip = [15,65)×[15,65)
    assert_eq!(i_inner, Rect::new(15.0, 15.0, 15.0, 15.0));
    assert_eq!(i_outer, Rect::new(15.0, 15.0, 50.0, 50.0));
    assert!(subset_within_tol(i_inner, i_outer));
}

#[test]
fn fixture_offset_membership_roundtrip() {
    let r = Rect::new(5.0, 5.0, 10.0, 10.0);
    let p = Point::new(6.0, 6.0);
    assert!(r.contains(p));
    let r2 = r.offset(-100.0, 50.0);
    assert!(r2.contains(Point::new(p.x - 100.0, p.y + 50.0)));
}

#[test]
fn fixture_grow_via_negative_inset_then_shrink_roundtrip() {
    // inset(-by) grows by `by` on each edge; inset(by) undoes it (bit-exact
    // because origin and size each see +by then -by of the SAME operand).
    let r = Rect::new(10.0, 10.0, 40.0, 40.0);
    let by = 7.0;
    let round = r.inset(-by).inset(by);
    assert_eq!(round.origin, r.origin);
    // size: -2*(-by) then -2*by  ==>  +2by -2by == 0 net, but it's two distinct
    // operations; check via exact reconstruction.
    let grown = Rect::new(10.0 - by, 10.0 - by, 40.0 + 2.0 * by, 40.0 + 2.0 * by);
    assert_eq!(r.inset(-by), grown);
    assert_eq!(grown.inset(by), Rect::new(10.0, 10.0, 40.0, 40.0));
    // Size round-trips to the original.
    assert_eq!(
        round.size,
        Size {
            width: 40.0,
            height: 40.0
        }
    );
}
