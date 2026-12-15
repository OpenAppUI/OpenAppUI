//! SPEC — `Rect::inset` / `Rect::offset` algebra (incl. degenerate floats).
//!
//! Area: Rect — exhaustive. Pins inset shrink/grow/over-inset and offset
//! translation, plus the round-trip identity, plus NaN/inf propagation with no
//! panic. (`src/rect.rs:160-208`.)
//!
//! Float discipline: integer-valued inset/offset over integer-valued rects is
//! exact ⇒ exact `==`. The proptest round-trip uses an explicit ABS tolerance
//! (`offset` adds then subtracts the same float, which can round) — NOT exact
//! eq for arbitrary floats.
//!
//! Classification: GREEN_COVERAGE.

use openapp_geo::{Point, Rect, Size};
use proptest::prelude::*;

/// Relative tolerance for non-integer float round-trips. `offset`/`inset` add
/// then subtract the same float, which rounds; at coordinate magnitudes up to
/// ~1e4 the f32 ULP exceeds any fixed 1e-4 absolute bound, so the round-trip
/// check is magnitude-relative (mirrors the crate's own `approx_eq`).
const REL_TOL: f32 = 1e-4;

/// True when `a` and `b` agree within `REL_TOL` of the largest magnitude the
/// computation passed through. The rounding happens at the INTERMEDIATE
/// (`x + dx`, `w - 2·by`), not at the endpoints: a small `x` moved by a large
/// `dx` and back loses up to half an ULP of `|x| + |dx|`, so `via` names that
/// magnitude.
fn approx_via(a: f32, b: f32, via: f32) -> bool {
    (a - b).abs() <= REL_TOL * (1.0 + a.abs().max(b.abs()).max(via))
}

#[test]
fn positive_inset_shrinks_exactly() {
    // origin += (5,5); size -= (10,10). Exact.
    let r = Rect::new(10.0, 10.0, 100.0, 80.0).inset(5.0);
    assert_eq!(r, Rect::new(15.0, 15.0, 90.0, 70.0));
}

#[test]
fn negative_inset_grows_exactly() {
    // Negative `by` outsets: origin += (-5,-5); size -= (-10,-10) = +10. Exact.
    let r = Rect::new(10.0, 10.0, 100.0, 80.0).inset(-5.0);
    assert_eq!(r, Rect::new(5.0, 5.0, 110.0, 90.0));
}

#[test]
fn over_inset_yields_negative_size_treated_empty() {
    // No clamp: inset(6) on a 10×10 rect ⇒ size (-2,-2). Pinned, and the result
    // contains no point (the rest of the API treats negative-area as empty).
    let r = Rect::new(0.0, 0.0, 10.0, 10.0).inset(6.0);
    assert_eq!(
        r.size,
        Size {
            width: -2.0,
            height: -2.0
        }
    );
    assert_eq!(r.origin, Point::new(6.0, 6.0));
    assert!(
        !r.contains(Point::new(5.0, 5.0)),
        "negative-area contains nothing"
    );
    assert!(!r.contains(Point::new(6.0, 6.0)));
}

#[test]
fn inset_nan_propagates_no_panic() {
    // inset(NaN) ⇒ NaN origin and size; no panic.
    let r = Rect::new(0.0, 0.0, 10.0, 10.0).inset(f32::NAN);
    assert!(r.origin.x.is_nan());
    assert!(r.size.width.is_nan());
    assert!(r.size.height.is_nan());
}

#[test]
fn offset_translates_exactly_including_negative() {
    let base = Rect::new(0.0, 0.0, 10.0, 10.0);
    assert_eq!(base.offset(3.0, 4.0), Rect::new(3.0, 4.0, 10.0, 10.0));
    assert_eq!(base.offset(-3.0, -4.0), Rect::new(-3.0, -4.0, 10.0, 10.0));
    // Size is never touched by offset.
    assert_eq!(base.offset(100.0, -100.0).size, base.size);
}

#[test]
fn offset_nan_inf_propagates_no_panic() {
    // offset(NaN, INF) ⇒ NaN x, inf y; size unchanged; no panic.
    let r = Rect::new(0.0, 0.0, 10.0, 10.0).offset(f32::NAN, f32::INFINITY);
    assert!(r.origin.x.is_nan());
    assert!(r.origin.y.is_infinite() && r.origin.y > 0.0);
    assert_eq!(
        r.size,
        Size {
            width: 10.0,
            height: 10.0
        }
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1024))]

    /// offset(d).offset(-d) round-trips to the original within `approx_via`.
    #[test]
    fn offset_round_trip(
        x in -1e4f32..1e4, y in -1e4f32..1e4,
        w in 0.0f32..1e4, h in 0.0f32..1e4,
        dx in -1e4f32..1e4, dy in -1e4f32..1e4,
    ) {
        let r = Rect::new(x, y, w, h);
        let back = r.offset(dx, dy).offset(-dx, -dy);
        prop_assert!(approx_via(back.origin.x, r.origin.x, x.abs() + dx.abs()));
        prop_assert!(approx_via(back.origin.y, r.origin.y, y.abs() + dy.abs()));
        // Size is bit-for-bit untouched ⇒ exact.
        prop_assert_eq!(back.size, r.size);
    }

    /// inset(by).inset(-by) round-trips the rect within `approx_via`.
    #[test]
    fn inset_round_trip(
        x in -1e4f32..1e4, y in -1e4f32..1e4,
        w in 0.0f32..1e4, h in 0.0f32..1e4,
        by in -1e3f32..1e3,
    ) {
        let r = Rect::new(x, y, w, h);
        let back = r.inset(by).inset(-by);
        prop_assert!(approx_via(back.origin.x, r.origin.x, x.abs() + by.abs()));
        prop_assert!(approx_via(back.origin.y, r.origin.y, y.abs() + by.abs()));
        prop_assert!(approx_via(back.size.width, r.size.width, w.abs() + 2.0 * by.abs()));
        prop_assert!(approx_via(back.size.height, r.size.height, h.abs() + 2.0 * by.abs()));
    }
}
