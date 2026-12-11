//! Spec-surface conformance: `Affine` constructors / point transform under
//! NaN / infinity, plus exact `as_array`/`from_array` round-trip.
//!
//! The crate spec is SILENT on non-finite construction inputs. These
//! witnesses PIN the empirically-observed actual behavior (no panic; NaN
//! propagates) so any future change is caught. `as_array`/`from_array` is a
//! pure data round-trip and is asserted EXACTLY (contract is bit-faithful
//! storage, no float math).

use openapp_geo::{Affine, Point};

// ---- rotate(NaN/inf): linear part becomes all-NaN, no panic. ---------------

/// `rotate(NaN)` -> `sin_cos(NaN)` = (NaN, NaN) -> linear part `[NaN; 4]`,
/// translation untouched `[0, 0]`. No panic. Pinned actual.
#[test]
fn rotate_nan_all_nan_linear_no_panic() {
    let out = std::panic::catch_unwind(|| Affine::rotate(f32::NAN).as_array());
    let a = out.expect("rotate(NaN) must not panic");
    assert!(a[0].is_nan() && a[1].is_nan() && a[2].is_nan() && a[3].is_nan());
    // Translation column is constructed from literals, stays exact zero.
    assert_eq!(a[4], 0.0);
    assert_eq!(a[5], 0.0);
}

/// `rotate(+inf)` and `rotate(-inf)` -> `sin_cos(inf)` = (NaN, NaN). Same
/// shape as NaN. No panic. Pinned actual.
#[test]
fn rotate_infinity_all_nan_linear_no_panic() {
    for r in [f32::INFINITY, f32::NEG_INFINITY] {
        let out = std::panic::catch_unwind(|| Affine::rotate(r).as_array());
        let a = out.unwrap_or_else(|_| panic!("rotate({r}) must not panic"));
        assert!(a[0].is_nan() && a[1].is_nan() && a[2].is_nan() && a[3].is_nan());
        assert_eq!(a[4], 0.0);
        assert_eq!(a[5], 0.0);
    }
}

// ---- transform_point NaN propagation, no panic. ----------------------------

/// A NaN point coordinate propagates to NaN output; finite axes still compute.
/// No panic. Pinned actual.
#[test]
fn transform_point_nan_propagates_no_panic() {
    let t = Affine::translate(1.0, 2.0);
    let out = std::panic::catch_unwind(|| t.transform_point(Point::new(f32::NAN, 5.0)));
    let p = out.expect("transform_point must not panic on NaN coord");
    // x depends on the NaN coordinate -> NaN.
    assert!(p.x.is_nan(), "NaN x coordinate should propagate");
    // y = 0*NaN + 1*5 + 2 ... but translate has b=0, so y = 0*NaN + 1*5 + 2.
    // 0*NaN = NaN, so y is actually NaN too for a translate (b row uses x).
    // Pin the actual: for translate [1,0,0,1,e,f], y = 0*x + 1*py + f.
    // 0*NaN = NaN -> y is NaN. Pin that.
    assert!(
        p.y.is_nan(),
        "PINNED ACTUAL: 0*NaN term makes y NaN for translate too"
    );
}

/// `transform_point` with an infinite coordinate: pin actual (no panic).
#[test]
fn transform_point_inf_no_panic() {
    let s = Affine::scale(2.0, 3.0);
    let out = std::panic::catch_unwind(|| s.transform_point(Point::new(f32::INFINITY, 1.0)));
    let p = out.expect("transform_point must not panic on inf coord");
    // scale = [2,0,0,3,0,0]: x = a*px + c*py + e = 2*inf + 0*1 + 0 = inf.
    assert!(p.x.is_infinite(), "2 * inf = inf");
    // y = b*px + d*py + f = 0*inf + 3*1 + 0. 0*inf = NaN, so y is NaN.
    assert!(p.y.is_nan(), "PINNED ACTUAL: 0*inf cross term makes y NaN");
}

// ---- compose with inf*0 term -> NaN, no panic. -----------------------------

/// Composing a matrix carrying `inf` against one carrying `0` produces a
/// `inf*0 = NaN` cross term. No panic. Pinned actual.
#[test]
fn compose_inf_times_zero_nan_no_panic() {
    let a = Affine::from_array([f32::INFINITY, 0.0, 0.0, 1.0, 0.0, 0.0]);
    let b = Affine::from_array([0.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    let out = std::panic::catch_unwind(|| a.compose(b).as_array());
    let r = out.expect("compose must not panic on inf*0");
    // a*a2 + c*b2 = inf*0 + 0*0 = NaN.
    assert!(r[0].is_nan(), "PINNED ACTUAL: inf*0 cross term -> NaN");
}

// ---- as_array / from_array exact round-trip (no float math). ---------------

/// `from_array(as_array(m)) == m` exactly, including NaN-bit and inf entries
/// (asserted via array equality where NaN != NaN, so compare bit patterns).
#[test]
fn as_from_array_round_trip_exact() {
    let arr = [1.5, -2.25, 3.0, -4.0, 5.5, -6.5];
    let m = Affine::from_array(arr);
    assert_eq!(
        m.as_array(),
        arr,
        "round-trip must be exact (bit-faithful storage)"
    );
    // And constructing from a known array equals a known constructor.
    assert_eq!(
        Affine::from_array([1.0, 0.0, 0.0, 1.0, 5.0, 7.0]),
        Affine::translate(5.0, 7.0)
    );
}

/// Round-trip preserves non-finite entries by bit pattern (NaN payload + inf).
#[test]
fn as_from_array_round_trip_preserves_non_finite_bits() {
    let arr = [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::MAX,
        f32::MIN,
        0.0,
    ];
    let got = Affine::from_array(arr).as_array();
    for (i, (g, a)) in got.iter().zip(arr.iter()).enumerate() {
        assert_eq!(
            g.to_bits(),
            a.to_bits(),
            "entry {i} bit pattern must survive round-trip"
        );
    }
}
