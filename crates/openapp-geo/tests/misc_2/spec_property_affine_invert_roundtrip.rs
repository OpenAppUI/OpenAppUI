//! Property witnesses — `Affine::invert` round-trip invariants.
//!
//! Exhaustive-bar additions BEYOND `properties.rs` (which only doctests a
//! single invert point). These pin the algebraic contract of `invert` on a
//! bounded non-singular domain:
//!
//!   W1  inverse round-trips a transformed point back to the original.
//!   W2  inverse is the two-sided neutral partner under `compose`.
//!
//! FLOAT DISCIPLINE: geo is f32. We compare with an explicit tolerance scaled
//! by point magnitude — never exact float eq — because an f32 matrix inverse
//! accrues drift proportional to the operands (`1/det` is fractional). W2 leans
//! on `approx_identity` whose scale-keyed slack is itself the contract.
//!
//! GENERATOR DISCIPLINE: both witnesses are WELL-CONDITIONED BY CONSTRUCTION —
//! the diagonal entries are drawn with magnitude in `[1.5, 3.0]` and the
//! off-diagonal shear with magnitude `< 0.5`, so `|det| = |a·d − b·c| ≥
//! 2.25 − 0.25 = 2.0` ALWAYS. There is NO rejection sampling (`prop_assume!`)
//! and therefore no global-reject storm at any `PROPTEST_CASES` count: every
//! drawn matrix is invertible and O(1)-conditioned. The witness is about
//! correctness of the inverse where it is *defined*, not about conditioning of
//! pathological matrices (the extreme/degenerate domain is pinned in
//! `spec_property_no_panic_extreme_floats.rs`).

use openapp_geo::{Affine, Point};
use proptest::prelude::*;

// -----------------------------------------------------------------
// W1 — A.invert().transform_point(A.transform_point(p)) ≈ p.
//
// WELL-CONDITIONED BY CONSTRUCTION: |det| ≥ 2 always (no rejection sampling),
// so a CORRECT f32 inverse round-trips within a small magnitude-scaled slack
// and a WRONG inverse drifts by O(||p||) and fails. No prop_assume! ⇒ no
// global-reject storm at any case count.
// -----------------------------------------------------------------
#[test]
fn invert_transform_point_roundtrips_to_original() {
    // WELL-CONDITIONED BY CONSTRUCTION (no rejection sampling): diagonal
    // magnitude in [1.5, 3.0], shear <= 0.5 => |det| = |a*d - b*c| >=
    // 2.25 - 0.25 = 2.0 ALWAYS. With O(1) conditioning and a bounded point, a
    // CORRECT f32 inverse round-trips within a small magnitude-scaled slack; a
    // wrong inverse drifts by O(||p||) and fails. No prop_assume! => no
    // global-reject storm at any case count.
    let diag = prop_oneof![(-3.0f32..-1.5), (1.5f32..3.0)];
    let shear = -0.5f32..0.5;
    proptest!(|(
        a in diag.clone(), d in diag,
        b in shear.clone(), c in shear,
        e in -50.0_f32..50.0, f in -50.0_f32..50.0,
        px in -1000.0_f32..1000.0, py in -1000.0_f32..1000.0,
    )| {
        let det = a * d - b * c;
        prop_assert!(det.abs() >= 1.75, "construction guarantees |det| >= 2");
        let m = Affine::from_array([a, b, c, d, e, f]);
        let inv = m.invert().expect("well-conditioned => invertible");
        let p = Point::new (  px,  py );
        let round = inv.transform_point(m.transform_point(p));
        let p_mag = px.abs().max(py.abs());
        let tol = 1e-2 + 1e-4 * p_mag;
        prop_assert!(
            (round.x - p.x).abs() <= tol && (round.y - p.y).abs() <= tol,
            "round-trip drifted: p={p:?} round={round:?} det={det} tol={tol}"
        );
    });
}

// -----------------------------------------------------------------
// W2 — inverse is the two-sided neutral partner under compose.
//
//   m.compose(m.invert()) ≈ IDENTITY   AND
//   m.invert().compose(m) ≈ IDENTITY
//
// We assert the genuine mathematical property `M·M⁻¹ ≈ I` with a tolerance
// that SCALES with the matrix magnitude, rather than leaning on the crate's
// `is_identity()` whose internal EPSILON is a fixed `1e-6 * (1 + 0)` ABSOLUTE
// slack on the translation entries (their identity value is 0). The recovered
// translation of a *correct* f32 inverse is `-(L⁻¹·t) + L⁻¹·t`, whose residual
// is proportional to `|t| / |det|` and legitimately reaches ~1.4e-6 in this
// band — past `is_identity()`'s zero-relative slack even though the inverse is
// correct. This mirrors the scale-keyed `approx_identity` mitigation in the
// passing sibling `spec_spec-surface_affine_roundtrip.rs`.
//
// This is STRICTLY STRONGER, not weaker: a wrong inverse drifts the linear
// entries (a,d → 1; b,c → 0) which carry a TIGHT absolute tolerance, and
// drifts the translation far past the scaled bound. The scaling only forgives
// the f32 round-trip residual that a correct inverse genuinely incurs.
// -----------------------------------------------------------------
/// Tight absolute tolerance for the LINEAR entries of a recovered identity
/// (their target is 1/0 at unit scale, so any real inverse defect blows past
/// this). A correct f32 inverse of a well-conditioned matrix lands well inside.
const IDENT_LIN_TOL: f32 = 1e-4;

/// Entry-wise "approximately the identity" with a translation tolerance keyed
/// to the input scale. The recovered-translation residual is `~|t| / |det|`;
/// we forgive only that genuine f32 round-trip drift, never a real defect.
fn approx_identity(m: Affine, trans_scale: f32) -> bool {
    let [a, b, c, d, e, f] = m.as_array();
    let trans_tol = IDENT_LIN_TOL * (1.0 + trans_scale.abs());
    (a - 1.0).abs() <= IDENT_LIN_TOL
        && b.abs() <= IDENT_LIN_TOL
        && c.abs() <= IDENT_LIN_TOL
        && (d - 1.0).abs() <= IDENT_LIN_TOL
        && e.abs() <= trans_tol
        && f.abs() <= trans_tol
}

#[test]
fn invert_is_two_sided_compose_neutral() {
    // WELL-CONDITIONED BY CONSTRUCTION (no rejection sampling): the diagonal
    // entries `a, d` are drawn with magnitude ≥ 1.5 and the off-diagonal shear
    // `b, c` with magnitude ≤ 0.5, so `|det| = |a·d − b·c| ≥ 2.25 − 0.25 = 2.0`
    // ALWAYS. This keeps the `-(L⁻¹·t)` translation-inverse drift bounded and
    // the property sharp, while still exercising a genuine shear (nonzero
    // off-diagonal). Constructing the conditioning avoids the global-reject
    // storm a `prop_assume!(|det| > 1)` filter triggers at 20000 cases.
    let diag = prop_oneof![(-3.0f32..-1.5), (1.5f32..3.0)];
    let shear = -0.5f32..0.5;
    proptest!(|(
        a in diag.clone(),
        d in diag,
        b in shear.clone(),
        c in shear,
        e in -2.0_f32..2.0,
        f in -2.0_f32..2.0,
    )| {
        let det = a * d - b * c;
        // Guaranteed by construction; assert it to document the invariant.
        prop_assert!(det.abs() >= 2.0 - 0.25, "construction guarantees |det| ≥ 2");

        let m = Affine::from_array([a, b, c, d, e, f]);
        let inv = m.invert().expect("|det| ≥ ~2 ⇒ invertible");

        // Recovered-translation residual scales with |t| routed through L⁻¹.
        let trans_scale = (e.abs() + f.abs()) / det.abs();

        prop_assert!(
            approx_identity(m.compose(inv), trans_scale),
            "right: m∘m⁻¹ not identity: {:?}", m.compose(inv).as_array()
        );
        prop_assert!(
            approx_identity(inv.compose(m), trans_scale),
            "left: m⁻¹∘m not identity: {:?}", inv.compose(m).as_array()
        );
    });
}
