//! §3.1 CONFORMANCE — global invariants of the geometric-primitive surface.
//!
//! Pins the closing prose of `docs/ARCHITECTURE.md` §3.1 line 126:
//!
//! > `f32` throughout. No `f64` anywhere. Pixel positions are logical
//! > (pre-scale-factor); the runtime applies `scale_factor` at paint time.
//!
//! Plus the crate-level discipline restated in §3.1's framing and
//! `crates/openapp-geo/src/lib.rs:30-37`: every public type is `Copy`, lives on
//! the stack, and the crate forbids `unsafe`.
//!
//! Status: CONFORMANT. These GREEN tests assert the consequences that hold iff
//! the invariant holds.

use openapp_geo::{BoxConstraints, Insets, Point, Rect, Size};

/// §3.1: `f32` throughout — every public field of every §3.1 type binds to an
/// `f32` slot. If any field were `f64`, the binding `let _: f32 = field;`
/// would be a type-mismatch compile error in THIS test, and the assertions on
/// the round-tripped values would not hold.
#[test]
fn conf_all_fields_are_f32() {
    let p = Point::new(1.5, 2.5);
    let _px: f32 = p.x;
    let _py: f32 = p.y;

    let s = Size {
        width: 3.5,
        height: 4.5,
    };
    let _sw: f32 = s.width;
    let _sh: f32 = s.height;

    let r = Rect { origin: p, size: s };
    let _rox: f32 = r.origin.x;
    let _rsh: f32 = r.size.height;

    let i = Insets {
        top: 1.0,
        right: 2.0,
        bottom: 3.0,
        left: 4.0,
    };
    let _it: f32 = i.top;
    let _il: f32 = i.left;

    let c = BoxConstraints { min: s, max: s };
    let _cmw: f32 = c.min.width;
    let _cmh: f32 = c.max.height;

    // Round-trip an f32-precision value that f64 would carry more exactly:
    // 0.1_f32 != 0.1_f64 as f32 only because of rounding; we assert the field
    // holds the f32 bit-pattern, confirming the storage type.
    let probe = Point::new(0.1, 0.0);
    assert_eq!(
        probe.x.to_bits(),
        0.1_f32.to_bits(),
        "x stores an f32, not a widened f64"
    );
    assert_eq!(_px, 1.5_f32);
    assert_eq!(_sh, 4.5_f32);
}

/// §3.1: `f32` is 32 bits wide — a `mem::size_of` witness that the field type
/// is the 4-byte float, not the 8-byte `f64`. A `Point` of two `f32` is 8
/// bytes total; if either field were `f64` it would be 16 (or 12+pad).
#[test]
fn conf_no_f64_via_layout_size() {
    use core::mem::size_of;
    assert_eq!(size_of::<Point>(), 2 * size_of::<f32>(), "Point = two f32");
    assert_eq!(size_of::<Size>(), 2 * size_of::<f32>(), "Size = two f32");
    assert_eq!(size_of::<Rect>(), 4 * size_of::<f32>(), "Rect = four f32");
    assert_eq!(
        size_of::<Insets>(),
        4 * size_of::<f32>(),
        "Insets = four f32"
    );
    assert_eq!(
        size_of::<BoxConstraints>(),
        4 * size_of::<f32>(),
        "BoxConstraints = four f32"
    );
    // And f32 itself is the 4-byte float (sanity anchor for the above).
    assert_eq!(size_of::<f32>(), 4);
}

/// §3.1: every public type is `Copy`. A generic helper bounded on `Copy` is
/// instantiated for each §3.1 type; it only type-checks if the bound holds.
#[test]
fn conf_all_types_are_copy() {
    fn assert_copy<T: Copy>(v: T) -> (T, T) {
        (v, v) // uses `v` twice by value => requires Copy
    }
    let _ = assert_copy(Point::new(0.0, 0.0));
    let _ = assert_copy(Size {
        width: 0.0,
        height: 0.0,
    });
    let _ = assert_copy(Rect::new(0.0, 0.0, 1.0, 1.0));
    let _ = assert_copy(Insets::default());
    let _ = assert_copy(BoxConstraints {
        min: Size::default(),
        max: Size::default(),
    });
}

/// §3.1: pixel positions are LOGICAL (pre-scale-factor). The crate stores raw
/// logical values and performs NO scale-factor multiplication itself — the
/// runtime applies `scale_factor` at paint time. Witness: a constructed Rect
/// reports back exactly the logical numbers it was given, with no device-pixel
/// scaling baked in.
#[test]
fn conf_coordinates_are_logical_unscaled() {
    // If the crate applied any (e.g. 2x retina) scale at construction, these
    // would not round-trip 1:1.
    let logical = Rect::new(100.0, 200.0, 300.0, 400.0);
    assert_eq!(logical.origin.x, 100.0);
    assert_eq!(logical.origin.y, 200.0);
    assert_eq!(logical.size.width, 300.0);
    assert_eq!(logical.size.height, 400.0);
    // contains() also works in logical space, no scale applied.
    assert!(logical.contains(Point::new(100.0, 200.0)));
    assert!(!logical.contains(Point::new(400.0, 600.0)));
}
