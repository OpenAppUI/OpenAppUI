//! W9 — `is_identity` pins the crate's approximate-identity tolerance.
//!
//! `is_identity` deliberately uses the magnitude-relative `EPSILON = 1e-6`
//! comparison so that a transform recovered via `compose(t, t.invert())`
//! still reports as identity after one round of float drift. This witness
//! pins where the boundary sits: a `5e-7` perturbation (on the diagonal OR a
//! near-zero off-diagonal) is still "identity", while a `1e-3` perturbation
//! is not. The epsilon IS the contract here, so there is no separate
//! tolerance. Band-aid-immune: widening the tolerance to swallow `1e-3`, or
//! tightening it to reject `5e-7`, would flip one of these assertions.

use openapp_geo::Affine;

/// Within-epsilon perturbations still report as identity.
#[test]
fn within_epsilon_is_identity() {
    assert!(Affine::IDENTITY.is_identity());
    // Diagonal perturbed by 5e-7 (< EPSILON).
    assert!(Affine::from_array([1.0 + 5e-7, 0.0, 0.0, 1.0, 0.0, 0.0]).is_identity());
    // Near-zero off-diagonal entry.
    assert!(Affine::from_array([1.0, 5e-7, 0.0, 1.0, 0.0, 0.0]).is_identity());
}

/// Beyond-epsilon perturbations are NOT identity.
#[test]
fn beyond_epsilon_is_not_identity() {
    assert!(!Affine::from_array([1.0 + 1e-3, 0.0, 0.0, 1.0, 0.0, 0.0]).is_identity());
    assert!(!Affine::translate(1.0, 0.0).is_identity());
    assert!(!Affine::scale(2.0, 1.0).is_identity());
    // A non-zero off-diagonal (shear) is not identity.
    assert!(!Affine::from_array([1.0, 0.0, 0.5, 1.0, 0.0, 0.0]).is_identity());
}
