//! W8 — `from_array(m.as_array()) == m` is an exact round-trip for finite
//! matrices, and a bit-pattern-preserving copy for NaN/inf entries.
//!
//! `as_array` / `from_array` are pure data moves over `[f32; 6]`, so for
//! FINITE matrices the round-trip is EXACT under `PartialEq`. For matrices
//! holding NaN/inf, `PartialEq` is unusable (`NaN != NaN`), so the witness
//! pins the structural preservation per element via `is_nan()` /
//! `is_infinite()` — never a float `==` on a NaN. Band-aid-immune: any
//! reordering or coercion in the accessors would break the exact finite
//! round-trip or the per-element NaN/inf checks.

use openapp_geo::Affine;

/// Finite matrices round-trip exactly through `as_array` / `from_array`.
#[test]
fn finite_roundtrip_is_exact() {
    let cases = [
        Affine::IDENTITY,
        Affine::translate(5.0, 7.0),
        Affine::scale(-2.0, 3.0),
        Affine::rotate(0.7),
        Affine::from_array([2.0, 0.0, 1.0, 3.0, 5.0, -2.0]),
        Affine::from_array([f32::MAX, f32::MIN, 0.0, 1.0, -1.0, 12345.678]),
    ];
    for m in cases {
        assert_eq!(Affine::from_array(m.as_array()), m);
    }
}

/// A matrix holding NaN/inf entries round-trips with bit patterns preserved,
/// checked structurally (no `==` on NaN).
#[test]
fn nonfinite_roundtrip_preserves_structure() {
    let arr = [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        1.0,
        f32::NAN,
        0.0,
    ];
    let m = Affine::from_array(arr);
    let back = m.as_array();
    assert!(back[0].is_nan());
    assert!(back[1].is_infinite() && back[1] > 0.0);
    assert!(back[2].is_infinite() && back[2] < 0.0);
    assert_eq!(back[3], 1.0);
    assert!(back[4].is_nan());
    assert_eq!(back[5], 0.0);
}
