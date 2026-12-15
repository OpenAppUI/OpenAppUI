//! §3.1 CONFORMANCE — `Rect::intersection(other) -> Option<Rect>`.
//!
//! Pins the doc contract from `docs/ARCHITECTURE.md` §3.1 line 114
//! (`pub fn intersection(&self, other: Rect) -> Option<Rect>;`) together with
//! the rect-type doc (`crates/openapp-geo/src/rect.rs:122-127`):
//!
//! > Returns `Some(Rect)` of the overlap region, or `None` when the
//! > rectangles are disjoint (no shared area). Touching rectangles that share
//! > only an edge return `None` because the overlap region has zero area in at
//! > least one dimension.
//!
//! Status: CONFORMANT (`crates/openapp-geo/src/rect.rs:142-158`). GREEN tests.

use openapp_geo::Rect;

/// §3.1: the overlap region of two intersecting rects is computed as the
/// max-of-origins / min-of-far-corners box.
#[test]
fn conf_intersection_overlap_region() {
    let a = Rect::new(0.0, 0.0, 10.0, 10.0);
    let b = Rect::new(5.0, 5.0, 10.0, 10.0);
    assert_eq!(a.intersection(b), Some(Rect::new(5.0, 5.0, 5.0, 5.0)));
}

/// §3.1: intersection is symmetric — `a ∩ b == b ∩ a`.
#[test]
fn conf_intersection_symmetric() {
    let a = Rect::new(0.0, 0.0, 10.0, 10.0);
    let b = Rect::new(5.0, 5.0, 10.0, 10.0);
    assert_eq!(a.intersection(b), b.intersection(a));
}

/// §3.1: when one rect is nested inside the other, the intersection is the
/// inner rect.
#[test]
fn conf_intersection_nested_yields_inner() {
    let outer = Rect::new(0.0, 0.0, 100.0, 100.0);
    let inner = Rect::new(10.0, 20.0, 5.0, 6.0);
    assert_eq!(outer.intersection(inner), Some(inner));
}

/// §3.1: disjoint rects return `None`.
#[test]
fn conf_intersection_disjoint_none() {
    let a = Rect::new(0.0, 0.0, 10.0, 10.0);
    let disjoint = Rect::new(20.0, 20.0, 5.0, 5.0);
    assert_eq!(a.intersection(disjoint), None);
}

/// §3.1: edge-only touching rects return `None` (zero-area overlap).
#[test]
fn conf_intersection_edge_touch_none() {
    let a = Rect::new(0.0, 0.0, 10.0, 10.0);
    let right = Rect::new(10.0, 0.0, 10.0, 10.0); // shares x == 10.0 edge only
    assert_eq!(a.intersection(right), None);
}

/// §3.1: corner-only touching rects return `None`.
#[test]
fn conf_intersection_corner_touch_none() {
    let a = Rect::new(0.0, 0.0, 10.0, 10.0);
    let diag = Rect::new(10.0, 10.0, 10.0, 10.0); // shares only the (10,10) corner
    assert_eq!(a.intersection(diag), None);
}

/// §3.1: the returned region is consistent with `intersects` — `Some` iff the
/// pair intersects, and the result has positive area.
#[test]
fn conf_intersection_consistent_with_intersects() {
    let a = Rect::new(0.0, 0.0, 10.0, 10.0);
    let b = Rect::new(8.0, 8.0, 10.0, 10.0);
    assert!(a.intersects(b));
    let i = a.intersection(b).expect("intersecting pair yields Some");
    assert!(
        i.size.width > 0.0 && i.size.height > 0.0,
        "overlap has positive area"
    );
    assert_eq!(i, Rect::new(8.0, 8.0, 2.0, 2.0));
}
