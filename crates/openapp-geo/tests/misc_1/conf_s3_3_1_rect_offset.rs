//! §3.1 CONFORMANCE — `Rect::offset(dx, dy) -> Rect`.
//!
//! Pins the doc contract from `docs/ARCHITECTURE.md` §3.1 line 116
//! (`pub fn offset(&self, dx: f32, dy: f32) -> Rect;`) together with the
//! rect-type doc (`crates/openapp-geo/src/rect.rs:189`):
//!
//! > Translate the rectangle by `(dx, dy)`. The size is unchanged.
//!
//! Status: CONFORMANT (`crates/openapp-geo/src/rect.rs:200-208`). GREEN tests.

use openapp_geo::{Point, Rect};

/// §3.1: offset translates the origin by `(dx, dy)`.
#[test]
fn conf_offset_translates_origin() {
    let r = Rect::new(0.0, 0.0, 10.0, 10.0).offset(3.0, 4.0);
    assert_eq!(r, Rect::new(3.0, 4.0, 10.0, 10.0));
}

/// §3.1: the SIZE is unchanged by an offset.
#[test]
fn conf_offset_size_unchanged() {
    let base = Rect::new(5.0, 6.0, 70.0, 80.0);
    let moved = base.offset(100.0, -200.0);
    assert_eq!(moved.size, base.size, "size must be preserved");
    assert_eq!(moved.origin, Point::new(105.0, -194.0));
}

/// §3.1: offsets compose additively (dx, dy applied to origin coordinates).
#[test]
fn conf_offset_negative_and_axis_independent() {
    let r = Rect::new(10.0, 10.0, 4.0, 4.0).offset(-3.0, 7.0);
    assert_eq!(r.origin.x, 7.0, "dx applies to x only");
    assert_eq!(r.origin.y, 17.0, "dy applies to y only");
    assert_eq!(r.size.width, 4.0);
    assert_eq!(r.size.height, 4.0);
}

/// §3.1: offset by `(0, 0)` is identity.
#[test]
fn conf_offset_zero_is_identity() {
    let r = Rect::new(1.0, 2.0, 3.0, 4.0);
    assert_eq!(r.offset(0.0, 0.0), r);
}
