//! Spec-surface conformance: `Affine::invert` singularity gate + degenerate
//! determinant inputs.
//!
//! Contract (src/affine.rs:140-170): a matrix is "singular" — `invert`
//! returns `None` — when `|det| <= EPSILON` where `EPSILON = 1e-6` and
//! `det = a*d - b*c`. The doc pins the EPSILON-band boundary with two
//! examples: `det = 5e-7` -> `None`, `det = 1e-3` -> `Some`.
//!
//! W3 pins the singular / EPSILON-band behavior (GREEN-coverage, exact on the
//! `Option` discriminant). W4 pins the ACTUAL behavior on NON-FINITE inputs
//! (NaN entry, inf entry, det overflow to inf) — the spec is SILENT here, so
//! the witness pins the empirically-observed result and FLAGS the absence of a
//! finite-det guard for human review (deferred-flag, not auto-fixed).

use openapp_geo::Affine;

// ---- W3: singular + EPSILON-band gate (exact Option discriminant). ---------

/// det exactly 0 (a zero matrix linear part) -> None.
#[test]
fn invert_zero_det_is_none() {
    // det = 0*0 - 0*0 = 0.
    let m = Affine::from_array([0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    assert_eq!(m.invert(), None);
}

/// A `scale(0, 1)` is singular (det = 0) -> None.
#[test]
fn invert_scale_by_zero_is_none() {
    assert!(Affine::scale(0.0, 1.0).invert().is_none());
    assert!(Affine::scale(1.0, 0.0).invert().is_none());
    assert!(Affine::scale(0.0, 0.0).invert().is_none());
}

/// EPSILON-band boundary: det = 5e-7 is below the 1e-6 gate -> None.
#[test]
fn invert_det_below_epsilon_is_none() {
    // det = 1*5e-7 - 0*0 = 5e-7  (<= 1e-6).
    let m = Affine::from_array([1.0, 0.0, 0.0, 5e-7, 0.0, 0.0]);
    assert_eq!(m.invert(), None);
}

/// EPSILON-band boundary: det = 1e-3 is above the 1e-6 gate -> Some.
#[test]
fn invert_det_above_epsilon_is_some() {
    let m = Affine::from_array([1.0, 0.0, 0.0, 1e-3, 0.0, 0.0]);
    assert!(m.invert().is_some());
}

/// Negative det of large magnitude is still invertible.
#[test]
fn invert_negative_det_is_some() {
    // det = a*d - b*c = 1*(-2) - 0*0 = -2.
    let m = Affine::from_array([1.0, 0.0, 0.0, -2.0, 0.0, 0.0]);
    assert!(m.invert().is_some());
}

// ---- W4: NON-FINITE inputs — pin ACTUAL behavior, FLAG for human. ----------

/// W4a: a NaN matrix entry. `det.abs() <= EPSILON` is FALSE for a NaN det
/// (all NaN comparisons are false), so `invert` PROCEEDS and returns
/// `Some([NaN; 6])`. No panic.
///
/// SPEC SILENCE / DEFERRED-FLAG: `invert` does NOT guard against a non-finite
/// determinant. A NaN-laced matrix yields a NaN inverse rather than `None`.
/// This witness PINS the actual behavior; whether `invert` should reject
/// non-finite dets (return `None`) is flagged for human adjudication.
#[test]
fn invert_nan_entry_returns_some_no_panic_pinned_actual() {
    let m = Affine::from_array([f32::NAN, 0.0, 0.0, 1.0, 0.0, 0.0]);
    let out = std::panic::catch_unwind(|| m.invert());
    let inv = out.expect("invert must not panic on a NaN entry");
    // ACTUAL: returns Some (no finite-det guard).
    assert!(
        inv.is_some(),
        "PINNED ACTUAL: NaN-entry invert returns Some, not None"
    );
    // And the inverse carries NaN through.
    assert!(inv.unwrap().as_array().iter().any(|v| v.is_nan()));
}

/// W4b: an infinite matrix entry. det = inf, `inf.abs() <= EPSILON` is false,
/// so `invert` proceeds; `inv_det = 1/inf = 0`, producing an all-zero linear
/// part. No panic. Pinned actual.
#[test]
fn invert_inf_entry_returns_some_no_panic_pinned_actual() {
    let m = Affine::from_array([f32::INFINITY, 0.0, 0.0, 1.0, 0.0, 0.0]);
    let out = std::panic::catch_unwind(|| m.invert());
    let inv = out.expect("invert must not panic on an inf entry");
    assert!(
        inv.is_some(),
        "PINNED ACTUAL: inf-entry invert returns Some"
    );
}

/// W4c: determinant overflow. `a = d = f32::MAX` gives det = MAX*MAX which
/// overflows to +inf; `inv_det = 1/inf = 0` -> Some with an all-zero (signed)
/// linear part. No panic. Pinned actual.
#[test]
fn invert_det_overflow_returns_some_all_zero_linear_pinned_actual() {
    let m = Affine::from_array([f32::MAX, 0.0, 0.0, f32::MAX, 0.0, 0.0]);
    let out = std::panic::catch_unwind(|| m.invert());
    let inv = out.expect("invert must not panic on det overflow");
    let arr = inv
        .expect("PINNED ACTUAL: det-overflow invert returns Some")
        .as_array();
    // inv_det -> 0, so linear part collapses to (signed) zero.
    assert_eq!(arr[0], 0.0);
    assert_eq!(arr[1], 0.0);
    assert_eq!(arr[2], 0.0);
    assert_eq!(arr[3], 0.0);
}
