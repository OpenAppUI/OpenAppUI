//! W2 — the `translate`, `scale`, and `rotate` constructors emit the exact
//! documented row-major arrays, including for NEGATIVE and ZERO arguments.
//!
//! Contract is EXACT (integer-valued literals): these constructors are pure
//! placements of their arguments into `[a,b,c,d,e,f]` with no arithmetic, so
//! exact equality is the right bar. The rotate case uses `sin_cos`, so the
//! `rotate(0)` row is pinned exactly (`sin 0 == 0`, `cos 0 == 1` are exact in
//! IEEE-754) while a general angle is checked structurally elsewhere (W3).
//! Band-aid-immune: a transposed or sign-flipped layout would fail.

use openapp_geo::Affine;

/// `translate` places `(dx, dy)` into the translation column exactly, for
/// positive, negative, and zero arguments.
#[test]
fn translate_array_is_exact() {
    assert_eq!(
        Affine::translate(5.0, 7.0).as_array(),
        [1.0, 0.0, 0.0, 1.0, 5.0, 7.0]
    );
    assert_eq!(
        Affine::translate(-5.0, -2.0).as_array(),
        [1.0, 0.0, 0.0, 1.0, -5.0, -2.0]
    );
    assert_eq!(
        Affine::translate(0.0, 0.0).as_array(),
        [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]
    );
}

/// `scale` places `(sx, sy)` on the diagonal exactly, including negative
/// (reflection) and zero (degenerate / singular) factors.
#[test]
fn scale_array_is_exact() {
    assert_eq!(
        Affine::scale(2.0, 3.0).as_array(),
        [2.0, 0.0, 0.0, 3.0, 0.0, 0.0]
    );
    assert_eq!(
        Affine::scale(-2.0, 3.0).as_array(),
        [-2.0, 0.0, 0.0, 3.0, 0.0, 0.0]
    );
    assert_eq!(
        Affine::scale(0.0, 0.0).as_array(),
        [0.0, 0.0, 0.0, 0.0, 0.0, 0.0]
    );
    assert_eq!(
        Affine::scale(1.0, 0.0).as_array(),
        [1.0, 0.0, 0.0, 0.0, 0.0, 0.0]
    );
}

/// `rotate(0)` is the exact identity rotation: `[1,0,0,1,0,0]`.
#[test]
fn rotate_zero_array_is_exact() {
    assert_eq!(
        Affine::rotate(0.0).as_array(),
        [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]
    );
}
