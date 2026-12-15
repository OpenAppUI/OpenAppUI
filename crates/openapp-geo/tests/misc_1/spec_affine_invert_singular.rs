//! W6 — `invert` returns `None` for singular matrices (finite det within
//! `EPSILON = 1e-6` of zero).
//!
//! Pins the singular gate across several routes to det≈0: zero scale factors
//! (`scale(0,1)`, `scale(1,0)`, `scale(0,0)`), a hand-built RANK-1 matrix
//! whose determinant is exactly zero (`[2,4,1,2,...]`: `2*2 - 4*1 == 0`), and
//! the EPSILON boundary itself (`5e-7` below the gate -> None; `1e-3` above ->
//! Some). No tolerance needed — the observable is the `Some`/`None` partition.
//! Band-aid-immune: a det check that used `< 0` (only) or forgot `abs()`, or
//! a gate set at the wrong magnitude, would misclassify one of these.

use openapp_geo::Affine;

/// Zero scale factors are singular.
#[test]
fn zero_scale_is_singular() {
    assert!(Affine::scale(0.0, 1.0).invert().is_none());
    assert!(Affine::scale(1.0, 0.0).invert().is_none());
    assert!(Affine::scale(0.0, 0.0).invert().is_none());
}

/// A hand-built rank-1 matrix (det exactly 0) has no inverse.
#[test]
fn rank_one_matrix_is_singular() {
    // det = a*d - b*c = 2*2 - 4*1 = 0
    let rank1 = Affine::from_array([2.0, 4.0, 1.0, 2.0, 0.0, 0.0]);
    assert!(rank1.invert().is_none());
}

/// The EPSILON gate: det just below `1e-6` is treated as singular (None);
/// det comfortably above is invertible (Some).
#[test]
fn epsilon_band_boundary() {
    // det = 1 * 5e-7 = 5e-7 <= EPSILON (1e-6) -> singular.
    assert!(Affine::from_array([1.0, 0.0, 0.0, 5e-7, 0.0, 0.0])
        .invert()
        .is_none());
    // det = 1 * 1e-3 = 1e-3 > EPSILON -> invertible.
    assert!(Affine::from_array([1.0, 0.0, 0.0, 1e-3, 0.0, 0.0])
        .invert()
        .is_some());
}
