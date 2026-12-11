//! W3 — `+0.0 == -0.0` under derived equality.
//!
//! IEEE-754 signed zeros compare equal, and derived `PartialEq` inherits
//! this. Pins that geo did not normalise or special-case signed zero.
//! Contract is EXACT.

use openapp_geo::{Point, Size};

#[test]
fn raw_f32_signed_zeros_compare_equal() {
    // Sanity anchor. `black_box` keeps this a runtime compare.
    let pos = std::hint::black_box(0.0_f32);
    let neg = std::hint::black_box(-0.0_f32);
    assert_eq!(pos, neg);
}

#[test]
fn point_positive_and_negative_zero_are_equal() {
    assert_eq!(Point::new(0.0, 0.0), Point::new(-0.0, -0.0),);
}

#[test]
fn point_mixed_signed_zero_components_are_equal() {
    assert_eq!(Point::new(0.0, -0.0), Point::new(-0.0, 0.0),);
}

#[test]
fn point_negative_zero_equals_default() {
    assert_eq!(Point::new(-0.0, -0.0), Point::default());
}

#[test]
fn size_positive_and_negative_zero_are_equal() {
    assert_eq!(
        Size {
            width: 0.0,
            height: 0.0
        },
        Size {
            width: -0.0,
            height: -0.0
        },
    );
}

#[test]
fn size_negative_zero_equals_default() {
    assert_eq!(
        Size {
            width: -0.0,
            height: -0.0
        },
        Size::default()
    );
}
