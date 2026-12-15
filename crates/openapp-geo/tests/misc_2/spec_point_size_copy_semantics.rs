//! W5 — Point/Size are `Copy` (use-after-copy), `Clone` reproduces, and
//! mutating a copy does not affect the original.
//!
//! The use-after-move bindings below COMPILE only because the types are
//! `Copy` (not move-only) — that is the band-aid-immune observable: if a
//! refactor dropped `#[derive(Copy)]`, this file would fail to compile.
//! Contract is EXACT.

use openapp_geo::{Point, Size};

#[test]
fn point_is_copy_original_usable_after_bind() {
    let a = Point::new(1.0, 2.0);
    let b = a; // copy, not move
    let _still_a = a; // would NOT compile if `a` had moved
    assert_eq!(a, b);
}

#[test]
fn point_mutating_copy_does_not_affect_original() {
    let a = Point::new(1.0, 2.0);
    let mut c = a;
    c.x += 1.0;
    assert_ne!(a, c);
    assert_eq!(a, a); // original unchanged + still reflexive (no NaN)
    assert_eq!(a, Point::new(1.0, 2.0));
    assert_eq!(c, Point::new(2.0, 2.0));
}

#[test]
#[allow(clippy::clone_on_copy)] // exercising `Clone` is exactly what's pinned
fn point_clone_reproduces_value() {
    let a = Point::new(-3.5, 9.0);
    let cloned = a.clone();
    assert_eq!(a, cloned);
}

#[test]
fn point_copy_through_by_value_function() {
    fn consume(p: Point) -> f32 {
        p.x + p.y
    }
    let a = Point::new(4.0, 6.0);
    let sum = consume(a);
    // `a` still usable after the by-value call ⇒ Copy.
    assert_eq!(sum, 10.0_f32);
    assert_eq!(a, Point::new(4.0, 6.0));
}

#[test]
fn size_is_copy_original_usable_after_bind() {
    let a = Size {
        width: 10.0,
        height: 20.0,
    };
    let b = a;
    let _still_a = a;
    assert_eq!(a, b);
}

#[test]
fn size_mutating_copy_does_not_affect_original() {
    let a = Size {
        width: 10.0,
        height: 20.0,
    };
    let mut c = a;
    c.width += 5.0;
    assert_ne!(a, c);
    assert_eq!(
        a,
        Size {
            width: 10.0,
            height: 20.0
        }
    );
    assert_eq!(
        c,
        Size {
            width: 15.0,
            height: 20.0
        }
    );
}

#[test]
#[allow(clippy::clone_on_copy)] // exercising `Clone` is exactly what's pinned
fn size_clone_reproduces_value() {
    let a = Size {
        width: 100.0,
        height: 0.0,
    };
    let cloned = a.clone();
    assert_eq!(a, cloned);
}
