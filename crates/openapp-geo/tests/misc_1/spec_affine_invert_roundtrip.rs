//! W5 — `invert` is a two-sided inverse for non-singular transforms.
//!
//! For each non-singular matrix in the table — including ones carrying a
//! translation, which exercise the `-(L⁻¹·t)` translation-inverse terms —
//! both `A ∘ A⁻¹` and `A⁻¹ ∘ A` must report as identity, and applying the
//! inverse must undo `transform_point` on probe points. The compose checks
//! use `is_identity()` (its own crate epsilon, the documented round-trip
//! tolerance); the point checks use an explicit ABS tolerance. A bounded
//! proptest generalises the round-trip over a non-singular domain.
//! Band-aid-immune: an inverse that dropped the translation-inverse terms
//! would pass for pure scales but fail the translation-carrying cases.

use openapp_geo::{Affine, Point};
use proptest::prelude::*;

/// Absolute tolerance for inverse-round-trip point comparisons.
const ABS_TOL: f32 = 1e-4;

fn point_close(a: Point, b: Point) -> bool {
    (a.x - b.x).abs() <= ABS_TOL && (a.y - b.y).abs() <= ABS_TOL
}

/// Two-sided inverse over a table including a translation-carrying and a
/// sheared matrix.
#[test]
fn invert_is_two_sided_inverse() {
    let cases = [
        Affine::scale(2.0, 4.0),
        Affine::rotate(0.7),
        Affine::translate(7.0, -3.0).compose(Affine::scale(2.0, 4.0)),
        Affine::from_array([2.0, 0.0, 1.0, 3.0, 5.0, -2.0]), // sheared + translated
    ];
    for a in cases {
        let inv = a.invert().expect("matrix is non-singular");
        assert!(
            a.compose(inv).is_identity(),
            "A ∘ A⁻¹ not identity for {a:?}"
        );
        assert!(
            inv.compose(a).is_identity(),
            "A⁻¹ ∘ A not identity for {a:?}"
        );
        // The inverse undoes transform_point on several probe points.
        for p in [
            Point::new(5.0, 9.0),
            Point::new(-3.0, 2.0),
            Point::new(0.0, 0.0),
        ] {
            let round = inv.transform_point(a.transform_point(p));
            assert!(
                point_close(round, p),
                "round-trip {p:?} -> {round:?} for {a:?}"
            );
        }
    }
}

proptest! {
    /// Over a bounded non-singular domain (scale away from zero, any rotation,
    /// bounded translation) the inverse round-trips a probe point back to
    /// itself within ABS_TOL.
    #[test]
    fn invert_roundtrips_over_bounded_domain(
        sx in 0.1_f32..5.0,
        sy in 0.1_f32..5.0,
        r in -std::f32::consts::PI..std::f32::consts::PI,
        tx in -20.0_f32..20.0,
        ty in -20.0_f32..20.0,
        px in -10.0_f32..10.0,
        py in -10.0_f32..10.0,
    ) {
        let a = Affine::translate(tx, ty)
            .compose(Affine::rotate(r))
            .compose(Affine::scale(sx, sy));
        let inv = a.invert().expect("bounded scale/rotate/translate is non-singular");
        let p = Point::new (  px,  py );
        let round = inv.transform_point(a.transform_point(p));
        prop_assert!(point_close(round, p), "round-trip {:?} -> {:?}", p, round);
    }
}
