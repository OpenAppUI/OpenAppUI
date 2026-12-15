//! Spec-surface conformance: `Rect::intersects` / `intersection` on the
//! disjoint / edge-touch / corner-touch / nested cases.
//!
//! Contract (src/rect.rs:84-158): `intersects` is interior-strict — two rects
//! that meet only on an edge or a single corner (zero-area overlap) return
//! `false`, and `intersection` returns `None`. A nested rect intersects to the
//! inner rect. All assertions EXACT (bool / `Rect` equality on integer coords).

use openapp_geo::Rect;

// ---- disjoint -> false / None. ---------------------------------------------

#[test]
fn fully_disjoint_no_overlap() {
    let a = Rect::new(0.0, 0.0, 10.0, 10.0);
    let b = Rect::new(20.0, 20.0, 10.0, 10.0);
    assert!(!a.intersects(b));
    assert_eq!(a.intersection(b), None);
}

// ---- edge touch -> false / None (interior-strict). -------------------------

/// Right edge of `a` touches left edge of `b` at x = 10. Zero-area overlap.
#[test]
fn vertical_edge_touch_is_not_intersection() {
    let a = Rect::new(0.0, 0.0, 10.0, 10.0);
    let b = Rect::new(10.0, 0.0, 10.0, 10.0);
    assert!(!a.intersects(b), "edge-sharing rects must not intersect");
    assert_eq!(a.intersection(b), None);
}

/// Bottom edge of `a` touches top edge of `b` at y = 10.
#[test]
fn horizontal_edge_touch_is_not_intersection() {
    let a = Rect::new(0.0, 0.0, 10.0, 10.0);
    let b = Rect::new(0.0, 10.0, 10.0, 10.0);
    assert!(!a.intersects(b));
    assert_eq!(a.intersection(b), None);
}

// ---- corner touch -> false / None. -----------------------------------------

/// `a`'s bottom-right corner (10,10) coincides with `b`'s top-left corner.
#[test]
fn corner_touch_is_not_intersection() {
    let a = Rect::new(0.0, 0.0, 10.0, 10.0);
    let b = Rect::new(10.0, 10.0, 10.0, 10.0);
    assert!(!a.intersects(b), "corner-touching rects must not intersect");
    assert_eq!(a.intersection(b), None);
}

// ---- genuine overlap -> Some(overlap). -------------------------------------

#[test]
fn partial_overlap_intersection_is_overlap_region() {
    let a = Rect::new(0.0, 0.0, 10.0, 10.0);
    let b = Rect::new(5.0, 5.0, 10.0, 10.0);
    assert!(a.intersects(b));
    assert_eq!(a.intersection(b), Some(Rect::new(5.0, 5.0, 5.0, 5.0)));
    // Symmetric.
    assert_eq!(b.intersection(a), Some(Rect::new(5.0, 5.0, 5.0, 5.0)));
}

/// A nested (fully-contained) rect intersects to itself.
#[test]
fn nested_rect_intersection_is_inner() {
    let outer = Rect::new(0.0, 0.0, 100.0, 100.0);
    let inner = Rect::new(10.0, 10.0, 20.0, 20.0);
    assert!(outer.intersects(inner));
    assert_eq!(outer.intersection(inner), Some(inner));
    assert_eq!(inner.intersection(outer), Some(inner));
}

/// Self-intersection of a non-empty rect is the rect itself.
#[test]
fn self_intersection_is_self() {
    let a = Rect::new(3.0, 4.0, 30.0, 40.0);
    assert!(a.intersects(a));
    assert_eq!(a.intersection(a), Some(a));
}

/// `intersects` is symmetric on a genuinely-overlapping pair.
#[test]
fn intersects_is_symmetric() {
    let a = Rect::new(0.0, 0.0, 10.0, 10.0);
    let b = Rect::new(5.0, 5.0, 10.0, 10.0);
    assert_eq!(a.intersects(b), b.intersects(a));
}
