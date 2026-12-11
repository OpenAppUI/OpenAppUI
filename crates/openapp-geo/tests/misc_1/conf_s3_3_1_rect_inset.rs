//! §3.1 CONFORMANCE — `Rect::inset(by) -> Rect`.
//!
//! Pins the doc contract from `docs/ARCHITECTURE.md` §3.1 line 115
//! (`pub fn inset(&self, by: f32) -> Rect;`) together with the rect-type doc
//! (`crates/openapp-geo/src/rect.rs:160-165`):
//!
//! > Shrink the rectangle uniformly by `by` logical pixels on each edge. Use a
//! > negative value to grow. The result's origin moves by `(by, by)` and its
//! > size shrinks by `2 * by` in each axis. No clamp is applied, so an
//! > over-large inset can produce a negative-area rectangle (which the rest of
//! > the API treats as empty).
//!
//! Status: CONFORMANT (`crates/openapp-geo/src/rect.rs:176-187`). GREEN tests.

use openapp_geo::Rect;

/// §3.1: a positive inset shrinks uniformly — origin += (by, by), size -= 2*by.
#[test]
fn conf_inset_positive_shrinks_uniformly() {
    let r = Rect::new(10.0, 10.0, 100.0, 80.0).inset(5.0);
    assert_eq!(r, Rect::new(15.0, 15.0, 90.0, 70.0));
}

/// §3.1: a negative inset GROWS the rectangle (origin moves out, size grows).
#[test]
fn conf_inset_negative_grows() {
    let r = Rect::new(10.0, 10.0, 100.0, 80.0).inset(-5.0);
    assert_eq!(r, Rect::new(5.0, 5.0, 110.0, 90.0));
}

/// §3.1: origin moves by exactly `(by, by)`; the shrink is `2*by` per axis
/// (i.e. `by` off each of the two opposing edges).
#[test]
fn conf_inset_origin_and_size_deltas() {
    let r = Rect::new(0.0, 0.0, 20.0, 20.0).inset(3.0);
    assert_eq!(r.origin.x, 3.0, "origin.x += by");
    assert_eq!(r.origin.y, 3.0, "origin.y += by");
    assert_eq!(r.size.width, 20.0 - 6.0, "width -= 2*by");
    assert_eq!(r.size.height, 20.0 - 6.0, "height -= 2*by");
}

/// §3.1: NO clamp — an over-large inset produces a negative-area rect rather
/// than being clamped to zero.
#[test]
fn conf_inset_no_clamp_allows_negative_area() {
    // by=10 shrinks a 10-wide rect by 20 in each axis => -10 dimension.
    let r = Rect::new(0.0, 0.0, 10.0, 10.0).inset(10.0);
    assert_eq!(r.origin.x, 10.0);
    assert_eq!(r.origin.y, 10.0);
    assert_eq!(
        r.size.width, -10.0,
        "width is allowed to go negative (no clamp)"
    );
    assert_eq!(
        r.size.height, -10.0,
        "height is allowed to go negative (no clamp)"
    );
}

/// §3.1: inset by zero is identity.
#[test]
fn conf_inset_zero_is_identity() {
    let r = Rect::new(1.0, 2.0, 3.0, 4.0);
    assert_eq!(r.inset(0.0), r);
}
