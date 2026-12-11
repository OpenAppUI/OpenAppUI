//! §3.1 CONFORMANCE — `Point` struct surface.
//!
//! Pins the doc contract for `Point` from `docs/ARCHITECTURE.md` §3.1
//! (lines 97-98):
//!
//! ```text
//! #[derive(Clone, Copy, Debug, Default, PartialEq)]
//! pub struct Point { pub x: f32, pub y: f32 }
//! ```
//!
//! Status: CONFORMANT (`crates/openapp-geo/src/point.rs:21-27`). These are
//! GREEN tests asserting the documented contract directly — each derive and
//! field is exercised by its observable behavior, not merely "compiles".

use openapp_geo::Point;

/// §3.1: `Point` has public `x: f32` and `y: f32` fields, constructible by the
/// documented struct literal `Point { x, y }`.
#[test]
fn conf_point_public_f32_fields() {
    // The struct-literal form in the doc only type-checks if both fields are
    // public and of type f32. Bind through f32 locals to nail the type.
    let x: f32 = 12.5;
    let y: f32 = -34.25;
    let p = Point::new(x, y);
    assert_eq!(p.x, 12.5_f32);
    assert_eq!(p.y, -34.25_f32);
}

/// §3.1 derive: `Copy` (so passing by value does not move). After copying `p`
/// into `q`, the original `p` is still usable — only `Copy` permits this.
#[test]
fn conf_point_derives_copy() {
    let p = Point::new(1.0, 2.0);
    let q = p; // copy, not move
    assert_eq!(p, q); // p still readable => Copy
    assert_eq!(p.x, 1.0);
}

/// §3.1 derive: `Clone`. `clone()` yields an equal, independent value.
#[test]
fn conf_point_derives_clone() {
    let p = Point::new(3.0, 4.0);
    // The explicit `.clone()` is the POINT of this test (it witnesses the
    // `Clone` derive); keep it even though `Point` is also `Copy`.
    #[allow(clippy::clone_on_copy)]
    let c = p.clone();
    assert_eq!(p, c);
}

/// §3.1 derive: `Debug`. The formatted representation names the type and both
/// field values.
#[test]
fn conf_point_derives_debug() {
    let s = format!("{:?}", Point::new(7.0, 8.0));
    assert!(s.contains("Point"), "Debug must name the type: {s}");
    assert!(s.contains('7'), "Debug must show x: {s}");
    assert!(s.contains('8'), "Debug must show y: {s}");
}

/// §3.1 derive: `Default`. The default `Point` is the origin `(0.0, 0.0)`.
#[test]
fn conf_point_derives_default_is_origin() {
    let d = Point::default();
    assert_eq!(d, Point::new(0.0, 0.0));
    assert_eq!(d.x, 0.0);
    assert_eq!(d.y, 0.0);
}

/// §3.1 derive: `PartialEq`. Two points are equal iff both components are
/// equal; differing in either component compares unequal.
#[test]
fn conf_point_derives_partialeq() {
    assert_eq!(Point::new(1.0, 2.0), Point::new(1.0, 2.0));
    assert_ne!(Point::new(1.0, 2.0), Point::new(1.0, 9.0));
    assert_ne!(Point::new(0.0, 2.0), Point::new(1.0, 2.0));
}
