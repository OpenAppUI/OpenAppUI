//! Property witness — `Affine::compose` associativity over ARBITRARY matrices.
//!
//! `properties.rs::affine_compose_is_associative` only generates matrices
//! built from the `translate`/`scale`/`rotate` *constructors*, which can
//! never produce a general shear (independent off-diagonal `b`/`c`). This
//! witness builds affines via `from_array` from a bounded band of all six
//! entries, exercising the shear / mixed-matrix paths through `compose`.
//!
//! Property (W3):  (A∘B)∘C ≈ A∘(B∘C)
//!
//! FLOAT DISCIPLINE: compared via the images of a fixed basis under a
//! magnitude-relative tolerance — NOT exact float eq — because re-associating
//! three f32 matrix products differs in the last bits. The band is bounded so
//! a *correct* implementation stays inside tolerance; drift past it is a real
//! associativity defect.

use openapp_geo::{Affine, Point};
use proptest::prelude::*;

/// Magnitude-relative tolerance on the basis-image coordinates. Looser than
/// the crate EPSILON to absorb FMA re-ordering across the two groupings on
/// M-series hardware.
const TOL: f32 = 1e-3;

/// Two affines are equal iff they map the basis {(0,0),(1,0),(0,1)} to equal
/// points. Compare those images with a magnitude-relative tolerance.
fn compose_images_close(x: Affine, y: Affine, tol: f32) -> bool {
    let basis = [
        Point::new(0.0, 0.0),
        Point::new(1.0, 0.0),
        Point::new(0.0, 1.0),
    ];
    basis.iter().all(|&p| {
        let px = x.transform_point(p);
        let py = y.transform_point(p);
        let rel = |a: f32, b: f32| (a - b).abs() <= tol * (1.0 + a.abs().max(b.abs()));
        rel(px.x, py.x) && rel(px.y, py.y)
    })
}

// -----------------------------------------------------------------
// W3 — (A∘B)∘C ≈ A∘(B∘C) over arbitrary from_array affines.
// -----------------------------------------------------------------
#[test]
fn compose_is_associative_over_arbitrary_affines() {
    // Bounded band: linear entries in ±10 (shear included), translation in
    // ±100. Wide enough to cover shear/mixed matrices the constructor
    // generator cannot build, tight enough that f32 drift stays < TOL.
    let entry = -10.0_f32..10.0;
    let trans = -100.0_f32..100.0;
    proptest!(|(
        a0 in entry.clone(), b0 in entry.clone(), c0 in entry.clone(), d0 in entry.clone(),
        e0 in trans.clone(), f0 in trans.clone(),
        a1 in entry.clone(), b1 in entry.clone(), c1 in entry.clone(), d1 in entry.clone(),
        e1 in trans.clone(), f1 in trans.clone(),
        a2 in entry.clone(), b2 in entry.clone(), c2 in entry.clone(), d2 in entry.clone(),
        e2 in trans.clone(), f2 in trans.clone(),
    )| {
        let a = Affine::from_array([a0, b0, c0, d0, e0, f0]);
        let b = Affine::from_array([a1, b1, c1, d1, e1, f1]);
        let c = Affine::from_array([a2, b2, c2, d2, e2, f2]);

        let left  = a.compose(b).compose(c);
        let right = a.compose(b.compose(c));
        prop_assert!(
            compose_images_close(left, right, TOL),
            "associativity drift: (a∘b)∘c={:?} a∘(b∘c)={:?}",
            left.as_array(), right.as_array()
        );
    });
}
