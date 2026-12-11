//! Spec-surface conformance: `Affine::compose` algebraic laws.
//!
//! Contract (src/affine.rs:21-26, 110-125): `compose` is matrix
//! multiplication with the post-multiply ("A after B") convention:
//! `A.compose(B).transform_point(p) == A.transform_point(B.transform_point(p))`.
//! IDENTITY is the two-sided neutral element; composition is associative.
//!
//! INTEGER-EXACT APPROACH (no tolerance). Matrix multiplication is associative
//! as a THEOREM: for real-valued matrices `(A·B)·C == A·(B·C)` regardless of
//! convention, so over arbitrary f32 the ONLY reason `left != right` is IEEE-754
//! rounding — a tolerance-budget associativity test characterizes the float unit
//! rather than `compose`. We sidestep that entirely by drawing exactly-
//! representable INTEGER inputs: small integer-valued f32 entries (in `-8..=8`)
//! and integer points. Every product and sum in a triple affine composition of
//! such integers stays far below `2^24`, so it is exactly representable in f32
//! and a CORRECT associative compose yields BIT-FOR-BIT identical matrices in
//! either evaluation order. We therefore assert EXACT equality (`assert_eq!` /
//! `prop_assert_eq!`) with NO tolerance: this pins the genuine algebraic
//! property — a structurally non-bilinear compose fails deterministically —
//! while remaining robust at any `PROPTEST_CASES` count, since a bit-exact
//! equality can never flake on rounding. IDENTITY neutrality and the "A after B"
//! order are likewise pinned exactly. The post-multiply convention is checked
//! over integer matrices/points where a flipped convention yields a different
//! (exactly different) point.

use openapp_geo::{Affine, Point};
use proptest::prelude::*;

// ---- IDENTITY is the EXACT two-sided neutral. ------------------------------

/// `m.compose(IDENTITY) == m` exactly: composing against identity reproduces
/// every entry bit-for-bit (multiplications are by 0.0 / 1.0, adds of 0.0).
#[test]
fn identity_right_neutral_exact() {
    let m = Affine::from_array([2.0, 3.0, -1.0, 0.5, 10.0, -20.0]);
    assert_eq!(m.compose(Affine::IDENTITY), m);
}

/// `IDENTITY.compose(m) == m` exactly.
#[test]
fn identity_left_neutral_exact() {
    let m = Affine::from_array([2.0, 3.0, -1.0, 0.5, 10.0, -20.0]);
    assert_eq!(Affine::IDENTITY.compose(m), m);
}

// ---- "A after B" order is pinned via transform_point. ----------------------

/// `a.compose(b).transform_point(p) == a.transform_point(b.transform_point(p))`
/// — pinned with a concrete translate-after-scale where the two orders give
/// visibly different results, so a flipped convention cannot pass.
#[test]
fn compose_is_a_after_b_exact() {
    let a = Affine::translate(0.0, 10.0);
    let b = Affine::scale(2.0, 2.0);
    let p = Point::new(1.0, 1.0);
    // "translate after scale": scale first -> (2,2), then translate +10y -> (2,12).
    let via_compose = a.compose(b).transform_point(p);
    let via_nested = a.transform_point(b.transform_point(p));
    assert_eq!(via_compose, via_nested);
    assert_eq!(via_compose, Point::new(2.0, 12.0));
}

proptest! {
    /// W7a: associativity (a.b).c == a.(b.c), asserted EXACTLY.
    /// Entries are small integer-valued f32 (-8..=8). Every product and sum
    /// in a triple affine composition of such integers is exactly
    /// representable in f32 (all intermediate + final entries stay far below
    /// 2^24), so a correct associative compose yields BIT-FOR-BIT identical
    /// matrices regardless of evaluation order. We assert exact equality with
    /// NO float tolerance: this pins the genuine algebraic property (a
    /// structurally non-bilinear compose fails deterministically) without
    /// characterizing f32 rounding. Robust at any PROPTEST_CASES by construction.
    #[test]
    fn compose_associative(
        a in prop::array::uniform6(-8i8..=8),
        b in prop::array::uniform6(-8i8..=8),
        c in prop::array::uniform6(-8i8..=8),
    ) {
        let to_affine = |arr: [i8; 6]| Affine::from_array(arr.map(|x| x as f32));
        let (ma, mb, mc) = (to_affine(a), to_affine(b), to_affine(c));
        prop_assert_eq!(ma.compose(mb).compose(mc), ma.compose(mb.compose(mc)));
    }

    /// W7b: post-multiply convention (a.b)(p) == a(b(p)), asserted EXACTLY
    /// over integer-valued matrices and points (all exactly representable; no
    /// tolerance). A flipped convention yields a different point and fails.
    #[test]
    fn compose_matches_nested_transform(
        a in prop::array::uniform6(-8i8..=8),
        b in prop::array::uniform6(-8i8..=8),
        px in -64i16..=64,
        py in -64i16..=64,
    ) {
        let to_affine = |arr: [i8; 6]| Affine::from_array(arr.map(|x| x as f32));
        let (ma, mb) = (to_affine(a), to_affine(b));
        let p = Point::new (  px as f32,  py as f32 );
        prop_assert_eq!(
            ma.compose(mb).transform_point(p),
            ma.transform_point(mb.transform_point(p))
        );
    }
}
