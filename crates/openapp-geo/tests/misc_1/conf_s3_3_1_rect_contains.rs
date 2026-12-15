//! §3.1 CONFORMANCE — `Rect::contains(p)` half-open boundary.
//!
//! Pins the doc contract from `docs/ARCHITECTURE.md` §3.1 lines 108-112:
//!
//! > Half-open boundary: `[origin.x, origin.x + size.width) × [origin.y,
//! > origin.y + size.height)`. Min edges (origin) are inclusive; max edges
//! > (origin + size) are exclusive. Matches CSS layout convention and Skia
//! > clip-rect semantics; ensures adjacent rects do not double-hit.
//!
//! The rect-type doc (`crates/openapp-geo/src/rect.rs:60-61`) additionally
//! asserts: "Empty rectangles (`width <= 0.0` or `height <= 0.0`) contain no
//! points."
//!
//! Status: CONFORMANT (`crates/openapp-geo/src/rect.rs:77-82`). GREEN tests
//! asserting each half-open boundary consequence.

use openapp_geo::{Point, Rect};

/// §3.1: the `origin` (min) corner is INCLUSIVE.
#[test]
fn conf_contains_min_corner_inclusive() {
    let r = Rect::new(0.0, 0.0, 10.0, 10.0);
    assert!(
        r.contains(Point::new(0.0, 0.0)),
        "origin corner must be inside"
    );
}

/// §3.1: the min EDGES are inclusive (left edge x == origin.x; top edge
/// y == origin.y), at non-corner points.
#[test]
fn conf_contains_min_edges_inclusive() {
    let r = Rect::new(0.0, 0.0, 10.0, 10.0);
    assert!(r.contains(Point::new(0.0, 5.0)), "left edge inclusive");
    assert!(r.contains(Point::new(5.0, 0.0)), "top edge inclusive");
}

/// §3.1: the far `origin + size` corner is EXCLUSIVE.
#[test]
fn conf_contains_max_corner_exclusive() {
    let r = Rect::new(0.0, 0.0, 10.0, 10.0);
    assert!(
        !r.contains(Point::new(10.0, 10.0)),
        "far corner must be outside"
    );
}

/// §3.1: the max EDGES are exclusive (right edge x == origin.x + width;
/// bottom edge y == origin.y + height).
#[test]
fn conf_contains_max_edges_exclusive() {
    let r = Rect::new(0.0, 0.0, 10.0, 10.0);
    assert!(!r.contains(Point::new(10.0, 5.0)), "right edge exclusive");
    assert!(!r.contains(Point::new(5.0, 10.0)), "bottom edge exclusive");
}

/// §3.1: an interior point is contained.
#[test]
fn conf_contains_interior() {
    let r = Rect::new(0.0, 0.0, 10.0, 10.0);
    assert!(r.contains(Point::new(5.0, 5.0)));
}

/// §3.1: points just OUTSIDE the min edges (negative-ward) are excluded.
#[test]
fn conf_contains_below_min_excluded() {
    let r = Rect::new(0.0, 0.0, 10.0, 10.0);
    assert!(!r.contains(Point::new(-0.001, 5.0)), "left of min excluded");
    assert!(!r.contains(Point::new(5.0, -0.001)), "above min excluded");
}

/// §3.1 / rect-type-doc: half-open means adjacent rects sharing an edge do
/// NOT double-hit. A point on the shared boundary belongs to exactly one of
/// the two stacked rects (the one whose min edge it lies on).
#[test]
fn conf_contains_adjacent_rects_no_double_hit() {
    let top = Rect::new(0.0, 0.0, 10.0, 10.0);
    let bottom = Rect::new(0.0, 10.0, 10.0, 10.0);
    let on_seam = Point::new(5.0, 10.0);
    let in_top = top.contains(on_seam);
    let in_bottom = bottom.contains(on_seam);
    assert!(
        !in_top,
        "seam belongs to bottom (top's max edge is exclusive)"
    );
    assert!(
        in_bottom,
        "seam belongs to bottom (its min edge is inclusive)"
    );
    assert_ne!(
        in_top, in_bottom,
        "exactly one rect may claim the shared boundary"
    );
}

/// Type-doc invariant referenced by §3.1: a zero-width rect contains NO
/// points — not even its origin (`width <= 0.0` => empty).
#[test]
fn conf_contains_zero_width_is_empty() {
    let r = Rect::new(0.0, 0.0, 0.0, 10.0);
    assert!(
        !r.contains(Point::new(0.0, 5.0)),
        "zero-width rect contains nothing"
    );
    assert!(!r.contains(r.origin));
}

/// Type-doc invariant: a zero-height rect contains NO points.
#[test]
fn conf_contains_zero_height_is_empty() {
    let r = Rect::new(0.0, 0.0, 10.0, 0.0);
    assert!(
        !r.contains(Point::new(5.0, 0.0)),
        "zero-height rect contains nothing"
    );
    assert!(!r.contains(r.origin));
}

/// Type-doc invariant: a negative-size rect contains NO points.
#[test]
fn conf_contains_negative_size_is_empty() {
    let r = Rect::new(0.0, 0.0, -10.0, -10.0);
    assert!(!r.contains(Point::new(0.0, 0.0)));
    assert!(!r.contains(Point::new(-5.0, -5.0)));
}
