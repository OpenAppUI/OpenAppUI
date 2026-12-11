//! §3.1 CONFORMANCE — `Rect::intersects(other)`.
//!
//! Pins the doc contract from `docs/ARCHITECTURE.md` §3.1 line 113
//! (`pub fn intersects(&self, other: Rect) -> bool;`) together with the
//! rect-type doc (`crates/openapp-geo/src/rect.rs:84-89`):
//!
//! > Returns `true` when the rectangles overlap on a region of strictly
//! > positive area. Two rectangles that meet only on an edge or a corner
//! > (zero-area touch) return `false`. Empty rectangles never intersect
//! > anything.
//!
//! Status: CONFORMANT (`crates/openapp-geo/src/rect.rs:103-120`). GREEN tests.

use openapp_geo::Rect;

/// §3.1: overlapping rects (positive shared area) intersect.
#[test]
fn conf_intersects_overlap_true() {
    let a = Rect::new(0.0, 0.0, 10.0, 10.0);
    let b = Rect::new(5.0, 5.0, 10.0, 10.0);
    assert!(a.intersects(b));
    assert!(b.intersects(a), "symmetric");
}

/// §3.1: fully disjoint rects do not intersect.
#[test]
fn conf_intersects_disjoint_false() {
    let a = Rect::new(0.0, 0.0, 10.0, 10.0);
    let c = Rect::new(20.0, 20.0, 10.0, 10.0);
    assert!(!a.intersects(c));
}

/// §3.1: rects meeting only on a shared EDGE (zero-area touch) return false.
#[test]
fn conf_intersects_edge_touch_false() {
    let a = Rect::new(0.0, 0.0, 10.0, 10.0);
    // shares the x == 10.0 vertical edge, no positive-area overlap
    let right = Rect::new(10.0, 0.0, 10.0, 10.0);
    assert!(!a.intersects(right), "edge-only touch must be false");
}

/// §3.1: rects meeting only at a CORNER (zero-area touch) return false.
#[test]
fn conf_intersects_corner_touch_false() {
    let a = Rect::new(0.0, 0.0, 10.0, 10.0);
    let diag = Rect::new(10.0, 10.0, 10.0, 10.0); // shares only the (10,10) corner
    assert!(!a.intersects(diag), "corner-only touch must be false");
}

/// §3.1 / rect-type doc: an empty (zero-area) rect never intersects, even when
/// geometrically enclosed by a real rect.
#[test]
fn conf_intersects_empty_never_intersects() {
    let big = Rect::new(0.0, 0.0, 100.0, 100.0);
    let zero_w = Rect::new(50.0, 50.0, 0.0, 10.0);
    let zero_h = Rect::new(50.0, 50.0, 10.0, 0.0);
    let neg = Rect::new(50.0, 50.0, -10.0, -10.0);
    assert!(!big.intersects(zero_w), "zero-width is empty");
    assert!(!big.intersects(zero_h), "zero-height is empty");
    assert!(!big.intersects(neg), "negative-area is empty");
    assert!(
        !zero_w.intersects(big),
        "symmetric: empty self never intersects"
    );
}

/// §3.1: a rect fully containing another (proper overlap) intersects.
#[test]
fn conf_intersects_nested_true() {
    let outer = Rect::new(0.0, 0.0, 100.0, 100.0);
    let inner = Rect::new(10.0, 10.0, 10.0, 10.0);
    assert!(outer.intersects(inner));
    assert!(inner.intersects(outer));
}
