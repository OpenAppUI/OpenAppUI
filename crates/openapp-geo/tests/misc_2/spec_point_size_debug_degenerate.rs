//! W6 — derived `Debug` renders degenerate floats verbatim.
//!
//! Pins that `{:?}` of a Point/Size surfaces NaN / +inf / -inf / -0.0 in the
//! standard library spelling (`NaN`, `inf`, `-inf`, `-0.0`). A future custom
//! `Debug` impl that hides or normalises these (e.g. printing `0.0` for a
//! `-0.0`, or rounding away an infinity) would break these substring checks.
//!
//! Tolerance: exact substring match. The exact full-string layout of derived
//! Debug is intentionally NOT asserted (it would be brittle across rustc
//! versions); only the degenerate-float spellings are pinned.

use openapp_geo::{Point, Size};

#[test]
fn raw_f32_debug_spellings_anchor() {
    // Sanity anchors for std's f32 Debug spellings.
    assert_eq!(format!("{:?}", f32::NAN), "NaN");
    assert_eq!(format!("{:?}", f32::INFINITY), "inf");
    assert_eq!(format!("{:?}", f32::NEG_INFINITY), "-inf");
    assert_eq!(format!("{:?}", -0.0_f32), "-0.0");
}

#[test]
fn point_debug_contains_nan() {
    let s = format!("{:?}", Point::new(f32::NAN, 0.0));
    assert!(s.contains("NaN"), "got: {s}");
}

#[test]
fn point_debug_contains_positive_infinity() {
    let s = format!("{:?}", Point::new(f32::INFINITY, 0.0));
    assert!(s.contains("inf"), "got: {s}");
}

#[test]
fn point_debug_contains_negative_infinity() {
    let s = format!("{:?}", Point::new(f32::NEG_INFINITY, 0.0));
    assert!(s.contains("-inf"), "got: {s}");
}

#[test]
fn point_debug_contains_negative_zero() {
    let s = format!("{:?}", Point::new(-0.0, -0.0));
    assert!(s.contains("-0.0"), "got: {s}");
}

#[test]
fn point_debug_with_nan_and_infinity_shows_both() {
    let s = format!("{:?}", Point::new(f32::NAN, f32::INFINITY));
    assert!(s.contains("NaN"), "got: {s}");
    assert!(s.contains("inf"), "got: {s}");
}

#[test]
fn size_debug_contains_nan() {
    let s = format!(
        "{:?}",
        Size {
            width: f32::NAN,
            height: 0.0
        }
    );
    assert!(s.contains("NaN"), "got: {s}");
}

#[test]
fn size_debug_contains_positive_infinity() {
    let s = format!(
        "{:?}",
        Size {
            width: f32::INFINITY,
            height: 0.0
        }
    );
    assert!(s.contains("inf"), "got: {s}");
}

#[test]
fn size_debug_contains_negative_infinity() {
    let s = format!(
        "{:?}",
        Size {
            width: f32::NEG_INFINITY,
            height: 0.0
        }
    );
    assert!(s.contains("-inf"), "got: {s}");
}

#[test]
fn size_debug_contains_negative_zero() {
    let s = format!(
        "{:?}",
        Size {
            width: -0.0,
            height: -0.0
        }
    );
    assert!(s.contains("-0.0"), "got: {s}");
}
