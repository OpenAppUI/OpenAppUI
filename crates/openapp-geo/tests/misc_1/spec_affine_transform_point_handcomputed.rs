//! W7 — `transform_point` matches hand-computed results.
//!
//! Pins the formula `(a*x + c*y + e, b*x + d*y + f)` against by-hand values.
//! The rotation cases use an explicit ABS tolerance (the trig residue on the
//! would-be-zero axis is ~4e-8). The hand-built matrix produces integer-valued
//! outputs and is checked EXACTLY. Band-aid-immune: a transposed read of the
//! `[a,b,c,d,e,f]` layout (e.g. using `b` where `c` belongs) would change the
//! hand-matrix output and fail the exact assertion.
//!
//! NOTE: with the row-major layout `[a,b,c,d,e,f]` and
//! `transform_point(x,y) = (a*x + c*y + e, b*x + d*y + f)`, the matrix
//! `[2,0,3,4,5,6]` maps `(1,1)` to `(2*1 + 3*1 + 5, 0*1 + 4*1 + 6) = (10, 10)`
//! — empirically verified against the real crate.

use openapp_geo::{Affine, Point};

/// Absolute tolerance for the trig-based rotation cases.
const ABS_TOL: f32 = 1e-6;

fn close(a: f32, b: f32) {
    assert!(
        (a - b).abs() <= ABS_TOL,
        "expected {b}, got {a} (tol {ABS_TOL})"
    );
}

/// 90° rotation maps the basis vectors as expected.
#[test]
fn rotate_quarter_turn_maps_basis() {
    let r = Affine::rotate(std::f32::consts::FRAC_PI_2);
    let px = r.transform_point(Point::new(1.0, 0.0));
    close(px.x, 0.0);
    close(px.y, 1.0);
    let py = r.transform_point(Point::new(0.0, 1.0));
    close(py.x, -1.0);
    close(py.y, 0.0);
}

/// A hand-built matrix produces an integer-valued, EXACT result.
#[test]
fn hand_matrix_transform_is_exact() {
    // [a,b,c,d,e,f] = [2,0,3,4,5,6]
    // x' = a*x + c*y + e = 2*1 + 3*1 + 5 = 10
    // y' = b*x + d*y + f = 0*1 + 4*1 + 6 = 10
    let h = Affine::from_array([2.0, 0.0, 3.0, 4.0, 5.0, 6.0]);
    assert_eq!(
        h.transform_point(Point::new(1.0, 1.0)),
        Point::new(10.0, 10.0)
    );
    // A second probe to pin both axes independently.
    // x' = 2*2 + 3*0 + 5 = 9 ; y' = 0*2 + 4*0 + 6 = 6
    assert_eq!(
        h.transform_point(Point::new(2.0, 0.0)),
        Point::new(9.0, 6.0)
    );
}

/// A composed `translate ∘ scale` matches the hand-chained value EXACTLY
/// (integer-valued).
#[test]
fn composed_translate_scale_matches_hand_value() {
    // "translate(1,2) after scale(3,4)": scale (2,5)->(6,20), then +（1,2) => (7,22)
    let m = Affine::translate(1.0, 2.0).compose(Affine::scale(3.0, 4.0));
    assert_eq!(
        m.transform_point(Point::new(2.0, 5.0)),
        Point::new(7.0, 22.0)
    );
}
