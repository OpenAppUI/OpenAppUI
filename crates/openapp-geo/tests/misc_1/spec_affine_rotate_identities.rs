//! W3 — rotation angle identities.
//!
//! `rotate(0)` and `rotate(2π)` are (approximately) the identity, while
//! `rotate(π)` is a 180° flip that is NOT the identity. The `is_identity()`
//! check carries its own crate `EPSILON` tolerance, so it is the right tool
//! for the 0 / 2π cases (where `sin_cos(2π)` leaves a ~1e-7 residue). Where
//! we compare transformed points directly we use an explicit ABS tolerance.
//! Band-aid-immune: pins that a half-turn is distinguishable from identity
//! (a naive `approx_eq` over-widened to swallow `-1 ≈ 1` would fail).

use openapp_geo::{Affine, Point};

/// Absolute tolerance for transformed-point comparisons (a half-turn leaves
/// a ~9e-8 residue on the would-be-zero component).
const ABS_TOL: f32 = 1e-5;

fn close(a: f32, b: f32) {
    assert!(
        (a - b).abs() <= ABS_TOL,
        "expected {b}, got {a} (tol {ABS_TOL})"
    );
}

/// `rotate(0)` reports as identity.
#[test]
fn rotate_zero_is_identity() {
    assert!(Affine::rotate(0.0).is_identity());
}

/// `rotate(2π)` reports as identity (the residual from `sin_cos` stays inside
/// the crate epsilon).
#[test]
fn rotate_two_pi_is_identity() {
    let r = Affine::rotate(2.0 * std::f32::consts::PI);
    assert!(r.is_identity());
    // And it maps (1,0) back to ~(1,0).
    let p = r.transform_point(Point::new(1.0, 0.0));
    close(p.x, 1.0);
    close(p.y, 0.0);
}

/// `rotate(π)` is a half-turn: it maps (1,0) to ~(-1,0) and is NOT identity.
#[test]
fn rotate_pi_is_half_turn_not_identity() {
    let r = Affine::rotate(std::f32::consts::PI);
    assert!(
        !r.is_identity(),
        "a 180-degree rotation must not report as identity"
    );
    let p = r.transform_point(Point::new(1.0, 0.0));
    close(p.x, -1.0);
    close(p.y, 0.0);
    // (0,1) maps to ~(0,-1).
    let q = r.transform_point(Point::new(0.0, 1.0));
    close(q.x, 0.0);
    close(q.y, -1.0);
}
