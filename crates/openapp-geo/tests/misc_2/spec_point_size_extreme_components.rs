//! W7 — extreme finite components store exactly & self-equal; negative/zero
//! Size constructs without panic and is `!= default()`.
//!
//! Pins:
//! - `f32::MAX`, `f32::MIN`, `f32::MIN_POSITIVE`, and large negatives are
//!   stored verbatim (no silent clamping/saturation) and compare equal to
//!   themselves under derived eq.
//! - A negative Size (`{-5.0, -5.0}`) constructs without panic (no
//!   construction-time validation — documented as "syntactically allowed"),
//!   round-trips its fields exactly, and is `!= Size::default()`.
//! - A zero-but-not-default-by-construction comparison: a Size with one zero
//!   field is still distinct from a fully-negative one.
//!
//! All comparisons are EXACT: these are exact-magnitude / sentinel values,
//! not arithmetic results that could drift, so no epsilon is appropriate.

use openapp_geo::{Point, Size};

#[test]
fn point_f32_max_stores_exactly_and_self_equal() {
    let p = Point::new(f32::MAX, f32::MIN);
    assert_eq!(p.x, f32::MAX);
    assert_eq!(p.y, f32::MIN);
    assert_eq!(p, Point::new(f32::MAX, f32::MIN));
}

#[test]
fn point_min_positive_stores_exactly() {
    let p = Point::new(f32::MIN_POSITIVE, f32::MIN_POSITIVE);
    assert_eq!(p.x, f32::MIN_POSITIVE);
    assert_eq!(p, Point::new(f32::MIN_POSITIVE, f32::MIN_POSITIVE));
}

#[test]
fn point_large_negative_stores_exactly() {
    let p = Point::new(-1.0e30, -1.0e30);
    assert_eq!(p.x, -1.0e30_f32);
    assert_eq!(p, Point::new(-1.0e30, -1.0e30));
}

#[test]
fn point_max_and_min_are_distinct() {
    assert_ne!(Point::new(f32::MAX, 0.0), Point::new(f32::MIN, 0.0),);
}

#[test]
fn size_f32_max_stores_exactly_and_self_equal() {
    let s = Size {
        width: f32::MAX,
        height: f32::MAX,
    };
    assert_eq!(s.width, f32::MAX);
    assert_eq!(s.height, f32::MAX);
    assert_eq!(
        s,
        Size {
            width: f32::MAX,
            height: f32::MAX
        }
    );
}

#[test]
fn size_min_positive_stores_exactly() {
    let s = Size {
        width: f32::MIN_POSITIVE,
        height: f32::MIN_POSITIVE,
    };
    assert_eq!(s.width, f32::MIN_POSITIVE);
    assert_eq!(
        s,
        Size {
            width: f32::MIN_POSITIVE,
            height: f32::MIN_POSITIVE
        }
    );
}

#[test]
fn negative_size_constructs_without_panic_and_round_trips() {
    // Documented: negative values are syntactically allowed (no panic).
    let s = Size {
        width: -5.0,
        height: -5.0,
    };
    assert_eq!(s.width, -5.0_f32);
    assert_eq!(s.height, -5.0_f32);
    assert_eq!(
        s,
        Size {
            width: -5.0,
            height: -5.0
        }
    );
}

#[test]
fn negative_size_is_not_equal_to_default() {
    assert_ne!(
        Size {
            width: -5.0,
            height: -5.0
        },
        Size::default()
    );
}

#[test]
fn negative_size_distinct_from_partially_zero_size() {
    assert_ne!(
        Size {
            width: -5.0,
            height: -5.0
        },
        Size {
            width: 0.0,
            height: -5.0
        },
    );
}

#[test]
fn size_min_value_stores_exactly() {
    // f32::MIN is the most-negative finite value (= -f32::MAX), distinct
    // from negative infinity.
    let s = Size {
        width: f32::MIN,
        height: f32::MIN,
    };
    assert_eq!(s.width, f32::MIN);
    assert_ne!(
        s,
        Size {
            width: f32::NEG_INFINITY,
            height: f32::NEG_INFINITY
        }
    );
}
