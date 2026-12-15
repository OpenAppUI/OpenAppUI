//! Property witnesses — `Rect::inset` / `Rect::offset` round-trips.
//!
//! Neither op is property-tested in `properties.rs`. These pin the algebraic
//! inverse laws:
//!
//!   W7a  r.inset(by).inset(-by) ≈ r        (inset by `by`, then grow back).
//!   W7b  r.offset(d,d).offset(-d,-d) ≈ r    (translate out and back).
//!
//! FLOAT DISCIPLINE: explicit ABS_TOL slack — `inset` does `origin + by` and
//! `size - 2*by`, so the round-trip is two f32 add/subtracts per field and
//! recovers the original up to a few ULPs, not bit-exactly. `offset` is a pure
//! translate (size untouched), exact for moderate magnitudes, but we still use
//! the tolerance for safety per the float-discipline rule.
//!
//! `inset` round-trip is only meaningful when the inset does not collapse the
//! rect (the op has no clamp and will produce negative area otherwise), so the
//! generator keeps `2*|by| < min(w,h)` via `prop_assume!`.

use openapp_geo::Rect;
use proptest::prelude::*;

/// Absolute tolerance for recovered edges after two f32 add/subtracts.
const ABS_TOL: f32 = 1e-3;

fn rect_close(a: Rect, b: Rect, tol: f32) -> bool {
    (a.origin.x - b.origin.x).abs() <= tol
        && (a.origin.y - b.origin.y).abs() <= tol
        && (a.size.width - b.size.width).abs() <= tol
        && (a.size.height - b.size.height).abs() <= tol
}

// -----------------------------------------------------------------
// W7a — inset / un-inset round-trip (non-collapsing).
// -----------------------------------------------------------------
#[test]
fn inset_then_uninset_recovers_rect() {
    proptest!(|(
        x in -100.0_f32..100.0,
        y in -100.0_f32..100.0,
        w in 1.0_f32..200.0,
        h in 1.0_f32..200.0,
        by in -50.0_f32..50.0,
    )| {
        let r = Rect::new(x, y, w, h);
        // Only round-trip where the inset does not collapse/invert the rect;
        // `inset` applies no clamp, so an over-large inset legitimately
        // produces negative area and the "recover" notion is undefined.
        prop_assume!(2.0 * by.abs() < w.min(h));

        let round = r.inset(by).inset(-by);
        prop_assert!(
            rect_close(round, r, ABS_TOL),
            "inset round-trip drift: r={:?} round={:?} by={}",
            r, round, by
        );
    });
}

// -----------------------------------------------------------------
// W7b — offset / un-offset round-trip; size invariant under translate.
// -----------------------------------------------------------------
#[test]
fn offset_then_unoffset_recovers_rect() {
    proptest!(|(
        x in -100.0_f32..100.0,
        y in -100.0_f32..100.0,
        w in 0.0_f32..200.0,
        h in 0.0_f32..200.0,
        dx in -500.0_f32..500.0,
        dy in -500.0_f32..500.0,
    )| {
        let r = Rect::new(x, y, w, h);
        let moved = r.offset(dx, dy);
        // Size is unchanged by a pure translate — exact contract.
        prop_assert_eq!(moved.size, r.size);
        let round = moved.offset(-dx, -dy);
        prop_assert!(
            rect_close(round, r, ABS_TOL),
            "offset round-trip drift: r={:?} round={:?} d=({},{})",
            r, round, dx, dy
        );
    });
}
