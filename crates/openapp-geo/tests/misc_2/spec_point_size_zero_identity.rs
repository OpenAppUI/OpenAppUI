//! W1 — `Point::ZERO` triple-identity + Size's zero is `default()`.
//!
//! Pins (contract is EXACT, not epsilon):
//! - `Point::ZERO == Point::default() == Point { x: 0.0, y: 0.0 }`.
//! - `Point::ZERO` is a genuine `const` (usable to initialise other `const`s).
//! - Size has NO `Size::ZERO`; its zero value is `Size::default()`
//!   (`{ 0.0, 0.0 }`). This witness deliberately does NOT reference a
//!   `Size::ZERO` — doing so would be a compile error, and the brief's
//!   "Size (+ZERO)" framing is drift (flagged in the report).
//!
//! Band-aid-immune: a refactor that turns `ZERO` into a non-const, or that
//! makes `ZERO != default()`, or that adds a divergent `Size::ZERO`, breaks
//! these.

use openapp_geo::{Point, Size};

#[test]
fn point_zero_equals_default() {
    assert_eq!(Point::ZERO, Point::default());
}

#[test]
fn point_zero_equals_struct_literal() {
    assert_eq!(Point::ZERO, Point::new(0.0, 0.0));
}

#[test]
fn point_default_equals_struct_literal() {
    assert_eq!(Point::default(), Point::new(0.0, 0.0));
}

#[test]
fn point_zero_fields_are_exactly_zero() {
    // Exact equality: the contract is integer-valued (0.0), not approximate.
    assert_eq!(Point::ZERO.x, 0.0_f32);
    assert_eq!(Point::ZERO.y, 0.0_f32);
}

#[test]
fn point_zero_is_usable_in_const_context() {
    // If `ZERO` ever loses `const`-ness this fails to COMPILE, which is the
    // strongest possible band-aid-immune guard for the const contract.
    const C: Point = Point::ZERO;
    assert_eq!(C, Point::default());
}

#[test]
fn point_zero_initialises_other_consts() {
    // Mirrors the documented use case: ZERO initialising another const item.
    const ORIGIN_X: f32 = Point::ZERO.x;
    const ORIGIN_Y: f32 = Point::ZERO.y;
    assert_eq!(ORIGIN_X, 0.0_f32);
    assert_eq!(ORIGIN_Y, 0.0_f32);
}

#[test]
fn size_zero_value_is_default_not_a_named_const() {
    // Size has no `ZERO` const; the zero value is `default()`.
    assert_eq!(
        Size::default(),
        Size {
            width: 0.0,
            height: 0.0
        }
    );
    assert_eq!(Size::default().width, 0.0_f32);
    assert_eq!(Size::default().height, 0.0_f32);
}
