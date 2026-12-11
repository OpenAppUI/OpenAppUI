//! §3.1 CONFORMANCE — `Rect::new(x, y, w, h)`.
//!
//! Pins the doc contract from `docs/ARCHITECTURE.md` §3.1 line 107:
//!
//! ```text
//! pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self;
//! ```
//!
//! Status: CONFORMANT (`crates/openapp-geo/src/rect.rs:42`). GREEN test
//! asserting the documented (x, y, w, h) -> Rect mapping.

use openapp_geo::{Point, Rect, Size};

/// §3.1: `Rect::new(x, y, w, h)` maps the four scalars into
/// `origin = (x, y)`, `size = (w, h)`.
#[test]
fn conf_rect_new_maps_xywh_to_origin_size() {
    let r = Rect::new(10.0, 20.0, 30.0, 40.0);
    assert_eq!(r.origin, Point::new(10.0, 20.0));
    assert_eq!(
        r.size,
        Size {
            width: 30.0,
            height: 40.0
        }
    );
}

/// §3.1: argument ORDER is (x, y, w, h) — a separate witness against an
/// accidental x/y or w/h transposition.
#[test]
fn conf_rect_new_argument_order() {
    let r = Rect::new(1.0, 2.0, 3.0, 4.0);
    assert_eq!(r.origin.x, 1.0, "1st arg is origin.x");
    assert_eq!(r.origin.y, 2.0, "2nd arg is origin.y");
    assert_eq!(r.size.width, 3.0, "3rd arg is size.width");
    assert_eq!(r.size.height, 4.0, "4th arg is size.height");
}

/// §3.1: the `f32` arguments pass through unmodified, including negatives
/// (negative size is "syntactically representable" per the type doc).
#[test]
fn conf_rect_new_passes_through_negatives() {
    let r = Rect::new(-5.0, -6.0, -7.0, -8.0);
    assert_eq!(r.origin, Point::new(-5.0, -6.0));
    assert_eq!(
        r.size,
        Size {
            width: -7.0,
            height: -8.0
        }
    );
}
