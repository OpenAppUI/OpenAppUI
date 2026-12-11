//! W4 — infinities under derived equality: `inf == inf`, `inf != -inf`,
//! `inf != MAX`.
//!
//! Pins that infinite components compare by IEEE-754 identity (derived eq),
//! and that +inf is distinct from both -inf and the largest finite f32.
//! Contract is EXACT.

use openapp_geo::{Point, Size};

const INF: f32 = f32::INFINITY;
const NEG_INF: f32 = f32::NEG_INFINITY;

#[test]
fn raw_f32_infinity_anchors() {
    // Sanity anchors for the facts this witness leans on. `black_box` keeps
    // these as runtime comparisons (clippy folds all-const compares away).
    let inf = std::hint::black_box(INF);
    let neg_inf = std::hint::black_box(NEG_INF);
    let max = std::hint::black_box(f32::MAX);
    let min = std::hint::black_box(f32::MIN);
    assert_eq!(inf, inf);
    assert!(inf != neg_inf);
    assert!(inf != max);
    assert!(neg_inf != min);
}

#[test]
fn point_positive_infinity_equals_itself() {
    assert_eq!(Point::new(INF, INF), Point::new(INF, INF),);
}

#[test]
fn point_positive_infinity_ne_negative_infinity() {
    assert_ne!(Point::new(INF, 0.0), Point::new(NEG_INF, 0.0),);
}

#[test]
fn point_infinity_ne_max_finite() {
    assert_ne!(Point::new(INF, 0.0), Point::new(f32::MAX, 0.0),);
}

#[test]
fn point_negative_infinity_equals_itself() {
    assert_eq!(Point::new(NEG_INF, NEG_INF), Point::new(NEG_INF, NEG_INF),);
}

#[test]
fn size_positive_infinity_equals_itself() {
    assert_eq!(
        Size {
            width: INF,
            height: INF
        },
        Size {
            width: INF,
            height: INF
        },
    );
}

#[test]
fn size_positive_infinity_ne_negative_infinity() {
    assert_ne!(
        Size {
            width: INF,
            height: 0.0
        },
        Size {
            width: NEG_INF,
            height: 0.0
        },
    );
}

#[test]
fn size_infinity_ne_max_finite() {
    assert_ne!(
        Size {
            width: INF,
            height: 0.0
        },
        Size {
            width: f32::MAX,
            height: 0.0
        },
    );
}

#[test]
fn size_negative_infinity_equals_itself() {
    assert_eq!(
        Size {
            width: NEG_INF,
            height: NEG_INF
        },
        Size {
            width: NEG_INF,
            height: NEG_INF
        },
    );
}
