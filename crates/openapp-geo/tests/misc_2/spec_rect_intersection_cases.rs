//! SPEC — `Rect::intersection` hand-computed geometry.
//!
//! Area: Rect — exhaustive. Pins exact intersection rects for the canonical
//! cases: disjoint → None, edge/corner touch → None, full containment → inner,
//! partial overlap → hand-computed rect, self-intersection idempotent.
//! (`src/rect.rs:142-158`.)
//!
//! Float discipline: all inputs are integer-valued, and the intersection
//! arithmetic is min/max + a single subtraction over integer-valued f32, which
//! is exact. These therefore assert with exact `==` (HARD RULE 4 carve-out:
//! integer-valued results are exact).
//!
//! Classification: GREEN_COVERAGE.

use openapp_geo::Rect;

#[test]
fn disjoint_horizontal_and_vertical_are_none() {
    let a = Rect::new(0.0, 0.0, 10.0, 10.0);
    assert_eq!(
        a.intersection(Rect::new(20.0, 0.0, 5.0, 5.0)),
        None,
        "H-disjoint"
    );
    assert_eq!(
        a.intersection(Rect::new(0.0, 20.0, 5.0, 5.0)),
        None,
        "V-disjoint"
    );
    assert_eq!(
        a.intersection(Rect::new(20.0, 20.0, 5.0, 5.0)),
        None,
        "diag-disjoint"
    );
}

#[test]
fn edge_touch_is_none() {
    let a = Rect::new(0.0, 0.0, 10.0, 10.0);
    // Shares the line x == 10 — zero-area overlap ⇒ None.
    assert_eq!(a.intersection(Rect::new(10.0, 0.0, 10.0, 10.0)), None);
    // Shares the line y == 10.
    assert_eq!(a.intersection(Rect::new(0.0, 10.0, 10.0, 10.0)), None);
}

#[test]
fn corner_touch_is_none() {
    let a = Rect::new(0.0, 0.0, 10.0, 10.0);
    // Shares the single point (10, 10).
    assert_eq!(a.intersection(Rect::new(10.0, 10.0, 10.0, 10.0)), None);
}

#[test]
fn full_containment_returns_inner_rect() {
    let outer = Rect::new(0.0, 0.0, 100.0, 100.0);
    let inner = Rect::new(10.0, 10.0, 5.0, 5.0);
    // The intersection of an outer with a fully-contained inner is the inner.
    assert_eq!(outer.intersection(inner), Some(inner));
    // And commutatively.
    assert_eq!(inner.intersection(outer), Some(inner));
}

#[test]
fn partial_overlap_hand_computed() {
    let a = Rect::new(0.0, 0.0, 10.0, 10.0);

    // a ∩ (-3, 4, 8, 20): x ∈ [max(0,-3), min(10,5)) = [0,5); y ∈ [4, 10).
    // ⇒ origin (0,4), size (5,6). Exact.
    assert_eq!(
        a.intersection(Rect::new(-3.0, 4.0, 8.0, 20.0)),
        Some(Rect::new(0.0, 4.0, 5.0, 6.0))
    );

    // a ∩ (5,5,10,10) ⇒ (5,5,5,5). Exact.
    assert_eq!(
        a.intersection(Rect::new(5.0, 5.0, 10.0, 10.0)),
        Some(Rect::new(5.0, 5.0, 5.0, 5.0))
    );
}

#[test]
fn self_intersection_is_idempotent_for_positive_area() {
    let r = Rect::new(3.0, 7.0, 12.0, 9.0);
    assert_eq!(r.intersection(r), Some(r));
}
