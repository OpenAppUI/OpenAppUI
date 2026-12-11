//! W10 — DEGENERATE / EXTREME inputs: PINS the ACTUAL behavior and FLAGS the
//! contract gap. (The load-bearing "exhaustive" bar for a geometry crate.)
//!
//! These are the inputs the spec is SILENT about. The witness pins what the
//! real crate does today so it cannot silently change, and the investigation
//! flags the doc/contract gap separately (see the consolidated WIRING-NEEDS
//! list — this is a DEFERRED-FLAG, not a wire-now). All assertions are
//! structural (`is_nan()` / `is_infinite()` / `is_some()` / `is_none()`) —
//! never a float `==` on a NaN. The universal contract pinned across every
//! case: NO PANIC (geo is `#![forbid(unsafe_code)]`, pure math, no UB).
//!
//! THE FLAGGED GAP: `invert`'s doc promises `None` "if the matrix is
//! singular … determinant within EPSILON of zero". But the gate is
//! `det.abs() <= EPSILON`, and every comparison against a NaN det is false,
//! while an overflowed (±inf) det yields `inv_det == 0` and a silently-wrong
//! "inverse". So a NaN matrix and a det-overflowing matrix both return
//! `Some(garbage)` rather than `None`. Empirically verified against the real
//! crate; pinned below.

use openapp_geo::{Affine, Point};

/// A matrix containing NaN is NOT caught by the singular gate: `invert`
/// returns `Some` whose entries are all NaN (FLAGGED gap — doc implies None).
#[test]
fn nan_matrix_invert_returns_some_all_nan() {
    let m = Affine::from_array([f32::NAN, 0.0, 0.0, 1.0, 0.0, 0.0]);
    let inv = m.invert();
    assert!(
        inv.is_some(),
        "NaN det is not <= EPSILON, so the gate is bypassed"
    );
    let arr = inv.unwrap().as_array();
    assert!(
        arr.iter().all(|v| v.is_nan()),
        "all entries propagate NaN: {arr:?}"
    );
}

/// `scale(inf, 1).invert()` returns `Some` with NaN entries (det = inf ->
/// inv_det = 0 -> `0 * inf = NaN`). No None, no panic.
#[test]
fn scale_inf_invert_returns_some_with_nan() {
    let inv = Affine::scale(f32::INFINITY, 1.0).invert();
    assert!(inv.is_some());
    let arr = inv.unwrap().as_array();
    // At least one entry is NaN (the inf-derived terms).
    assert!(
        arr.iter().any(|v| v.is_nan()),
        "expected NaN propagation: {arr:?}"
    );
}

/// `scale(MAX, MAX).invert()` overflows the determinant to +inf, giving
/// `inv_det == 0` and an all-zero linear part — a silently-WRONG "inverse"
/// returned as `Some` rather than `None`. PINNED so it cannot drift unnoticed.
#[test]
fn scale_max_invert_returns_some_with_zero_linear_part() {
    let inv = Affine::scale(f32::MAX, f32::MAX).invert();
    assert!(
        inv.is_some(),
        "det overflows to +inf, not within EPSILON, so gate is bypassed"
    );
    let arr = inv.unwrap().as_array();
    // Linear part collapses to zero (1/inf == 0); no NaN here.
    assert_eq!(arr[0], 0.0);
    assert_eq!(arr[3], 0.0);
    assert!(
        arr.iter().all(|v| !v.is_nan()),
        "MAX scale path is all-finite-zero: {arr:?}"
    );
}

/// `rotate(NaN)` produces a NaN linear part with a clean zero translation —
/// `sin_cos(NaN)` is NaN. No panic.
#[test]
fn rotate_nan_propagates_into_linear_part() {
    let arr = Affine::rotate(f32::NAN).as_array();
    assert!(arr[0].is_nan() && arr[1].is_nan() && arr[2].is_nan() && arr[3].is_nan());
    // Translation column stays exactly zero.
    assert_eq!(arr[4], 0.0);
    assert_eq!(arr[5], 0.0);
}

/// `transform_point` propagates inf/NaN from either the matrix or the point;
/// no panic.
#[test]
fn transform_point_propagates_nonfinite() {
    // Infinite scale -> infinite coordinates.
    let sp = Affine::scale(f32::INFINITY, f32::INFINITY).transform_point(Point::new(1.0, 1.0));
    assert!(sp.x.is_infinite() && sp.y.is_infinite());

    // A non-finite point through IDENTITY: the `0 * inf` cross terms make
    // both outputs NaN (verified against the real crate).
    let np = Affine::IDENTITY.transform_point(Point::new(f32::NAN, f32::INFINITY));
    assert!(np.x.is_nan(), "x = 1*NaN + 0*inf + 0 -> NaN");
    assert!(np.y.is_nan(), "y = 0*NaN + 1*inf + 0 -> NaN (0*NaN term)");
}
