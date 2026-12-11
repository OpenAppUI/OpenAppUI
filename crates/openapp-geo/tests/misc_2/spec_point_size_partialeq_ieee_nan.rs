//! W2 — derived `PartialEq` is IEEE-754: NaN breaks reflexivity.
//!
//! This is the HIGHEST-VALUE witness for this area. It locks in that geo's
//! f32-discipline keeps Point/Size on *derived* (field-wise, IEEE-754)
//! equality and did NOT silently route them through `lib.rs::approx_eq`
//! (the Affine-only epsilon helper). If a future refactor replaces the
//! derived `PartialEq` with an epsilon impl, NaN would start comparing equal
//! to itself (or any epsilon impl would have to special-case NaN), and these
//! `assert_ne!`s go RED — exactly the regression guard the exhaustive bar
//! wants.
//!
//! Contract is EXACT and must NOT pass through any epsilon. NaN != NaN is an
//! IEEE-754 invariant; a value with any NaN component is != itself.

use openapp_geo::{Point, Size};

const NAN: f32 = f32::NAN;

#[test]
fn raw_f32_nan_is_not_reflexive() {
    // Sanity anchor: the language-level fact this witness depends on.
    // `black_box` keeps the operands runtime values so the assertion is a
    // genuine runtime check (and not folded to `assert!(true)` by clippy).
    let nan = std::hint::black_box(NAN);
    assert!(nan != nan);
    assert!(!(nan == nan));
}

#[test]
fn point_with_nan_x_is_not_equal_to_itself() {
    let p = Point::new(NAN, 0.0);
    assert_ne!(p, p);
    assert!(!(p == p));
}

#[test]
fn point_with_nan_y_is_not_equal_to_itself() {
    let p = Point::new(0.0, NAN);
    assert_ne!(p, p);
}

#[test]
fn point_with_both_nan_is_not_equal_to_itself() {
    let p = Point::new(NAN, NAN);
    assert_ne!(p, p);
}

#[test]
fn point_with_nan_is_not_equal_to_other_nan_point() {
    let a = Point::new(NAN, 1.0);
    let b = Point::new(NAN, 1.0);
    assert_ne!(a, b);
}

#[test]
fn size_with_nan_width_is_not_equal_to_itself() {
    let s = Size {
        width: NAN,
        height: 0.0,
    };
    assert_ne!(s, s);
    assert!(!(s == s));
}

#[test]
fn size_with_nan_height_is_not_equal_to_itself() {
    let s = Size {
        width: 0.0,
        height: NAN,
    };
    assert_ne!(s, s);
}

#[test]
fn size_with_both_nan_is_not_equal_to_itself() {
    let s = Size {
        width: NAN,
        height: NAN,
    };
    assert_ne!(s, s);
}

#[test]
fn non_nan_point_remains_reflexive() {
    // Counter-anchor: equality is still reflexive when no field is NaN, so
    // the NaN behavior above is genuinely IEEE-754 and not a broken impl.
    let p = Point::new(3.0, -7.5);
    assert_eq!(p, p);
}

#[test]
fn non_nan_size_remains_reflexive() {
    let s = Size {
        width: 12.0,
        height: 0.25,
    };
    assert_eq!(s, s);
}
