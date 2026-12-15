//! W1 — `Affine::IDENTITY` is the exact, two-sided neutral element of
//! `compose`, and the identity-producing constructors emit the exact
//! identity array.
//!
//! Contract is EXACT here (`assert_eq!`, not an epsilon): `IDENTITY` is a
//! `const` literal `[1,0,0,1,0,0]`, and matrix multiplication by it is a
//! pure data passthrough with no float drift (the off-diagonal products are
//! `x*0` and `x*1`, both exact in IEEE-754). Band-aid-immune: an
//! implementation that quietly perturbed IDENTITY or rounded in compose
//! would fail the exact equality.

use openapp_geo::Affine;

/// `IDENTITY` is exactly the canonical row-major array.
#[test]
fn identity_array_is_exact() {
    assert_eq!(Affine::IDENTITY.as_array(), [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
}

/// `IDENTITY` is the two-sided neutral element of `compose`, exactly, over a
/// table spanning every constructor and a composed matrix.
#[test]
fn identity_is_two_sided_neutral_exact() {
    let cases = [
        Affine::IDENTITY,
        Affine::translate(3.5, -7.25),
        Affine::scale(2.0, 0.5),
        Affine::rotate(0.7),
        Affine::translate(1.0, 2.0).compose(Affine::scale(2.0, 3.0)),
    ];
    for a in cases {
        // Right neutral: a * I == a, exactly.
        assert_eq!(a.compose(Affine::IDENTITY), a);
        // Left neutral: I * a == a, exactly.
        assert_eq!(Affine::IDENTITY.compose(a), a);
    }
}

/// The identity-producing constructor arguments emit the exact identity
/// array — `translate(0,0)` and `scale(1,1)` are byte-for-byte IDENTITY.
#[test]
fn identity_producing_constructors_are_exact() {
    assert_eq!(
        Affine::translate(0.0, 0.0).as_array(),
        [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]
    );
    assert_eq!(
        Affine::scale(1.0, 1.0).as_array(),
        [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]
    );
    // And they are PartialEq-equal to the constant.
    assert_eq!(Affine::translate(0.0, 0.0), Affine::IDENTITY);
    assert_eq!(Affine::scale(1.0, 1.0), Affine::IDENTITY);
}
