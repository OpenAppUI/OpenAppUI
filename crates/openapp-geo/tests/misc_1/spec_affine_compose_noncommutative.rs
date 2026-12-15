//! W4 — `compose` is NON-commutative in general, and associativity holds
//! structurally on a triple distinct from the one in `properties.rs`.
//!
//! Non-commutativity is the load-bearing correctness property of an affine
//! algebra: `translate ∘ scale != scale ∘ translate`. We witness it with
//! integer-valued probe points so the expected outputs are EXACT, and we
//! also assert the two composed matrices are NOT `PartialEq`-equal.
//! Associativity is re-pinned here on a fresh triple with an explicit ABS
//! tolerance (float reassociation drift). Band-aid-immune: an implementation
//! that silently symmetrised compose (e.g. averaged the two orderings) would
//! fail the inequality.

use openapp_geo::{Affine, Point};

/// Absolute tolerance for associativity point comparisons.
const ABS_TOL: f32 = 1e-5;

/// `translate(10,0) ∘ scale(2,2)` differs from `scale(2,2) ∘ translate(10,0)`
/// both as matrices and on a probe point. Expected outputs are integer-valued
/// hence checked EXACTLY.
#[test]
fn translate_scale_does_not_commute() {
    let t = Affine::translate(10.0, 0.0);
    let s = Affine::scale(2.0, 2.0);

    let ts = t.compose(s); // "translate after scale": scale first, then translate.
    let st = s.compose(t); // "scale after translate": translate first, then scale.

    // The two composed transforms are distinct matrices.
    assert_ne!(ts, st, "translate∘scale must not equal scale∘translate");

    let p = Point::new(1.0, 1.0);
    // scale (1,1)->(2,2) then +10 in x  => (12, 2)
    assert_eq!(ts.transform_point(p), Point::new(12.0, 2.0));
    // translate (1,1)->(11,1) then *2   => (22, 2)
    assert_eq!(st.transform_point(p), Point::new(22.0, 2.0));
}

/// Associativity `(a∘b)∘c == a∘(b∘c)` on a triple distinct from the one in
/// `properties.rs` (here: scale, rotate, translate), pinned via transformed
/// points within an explicit ABS tolerance.
#[test]
fn compose_is_associative_on_distinct_triple() {
    let a = Affine::scale(1.5, 2.5);
    let b = Affine::rotate(0.9);
    let c = Affine::translate(-4.0, 6.0);

    let left = a.compose(b).compose(c);
    let right = a.compose(b.compose(c));

    for p in [
        Point::new(0.0, 0.0),
        Point::new(1.0, 0.0),
        Point::new(0.0, 1.0),
        Point::new(3.0, -2.0),
    ] {
        let lp = left.transform_point(p);
        let rp = right.transform_point(p);
        assert!(
            (lp.x - rp.x).abs() <= ABS_TOL && (lp.y - rp.y).abs() <= ABS_TOL,
            "associativity drift at {p:?}: {lp:?} vs {rp:?}"
        );
    }
}
