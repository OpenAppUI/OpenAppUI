//! SPEC — `Rect::contains` half-open boundary `[x, x+w) × [y, y+h)`.
//!
//! Area: Rect — exhaustive. Pins min-edge-inclusive / max-edge-exclusive
//! containment precisely at every corner and edge midpoint, plus the
//! empty-rect-contains-nothing contract. (`src/rect.rs:52-82`, ARCHITECTURE
//! §3.1; staff-adjudicated Q1 APPROVED.)
//!
//! Band-aid-immune: a flipped `<`/`<=` or `>`/`>=` on any of the four
//! comparisons in `contains` regresses at least one assertion here.
//!
//! Classification: GREEN_COVERAGE. All comparisons are exact `bool` — no float
//! tolerance is meaningful for a boolean predicate.

use openapp_geo::{Point, Rect};

fn p(x: f32, y: f32) -> Point {
    Point::new(x, y)
}

#[test]
fn corners_origin_rect() {
    let r = Rect::new(0.0, 0.0, 10.0, 10.0);
    // Top-left (min, min): INCLUSIVE.
    assert!(r.contains(p(0.0, 0.0)), "TL corner must be included");
    // Top-right (max x, min y): EXCLUSIVE on x.
    assert!(!r.contains(p(10.0, 0.0)), "TR corner excluded (max x)");
    // Bottom-left (min x, max y): EXCLUSIVE on y.
    assert!(!r.contains(p(0.0, 10.0)), "BL corner excluded (max y)");
    // Bottom-right (max, max): EXCLUSIVE.
    assert!(!r.contains(p(10.0, 10.0)), "BR corner excluded");
}

#[test]
fn corners_nonzero_origin_rect() {
    // Non-zero origin shifts the half-open window without changing semantics.
    let r = Rect::new(10.0, 20.0, 5.0, 7.0); // covers [10,15) × [20,27)
    assert!(r.contains(p(10.0, 20.0)), "TL inclusive");
    assert!(!r.contains(p(15.0, 20.0)), "TR excluded (x == x+w)");
    assert!(!r.contains(p(10.0, 27.0)), "BL excluded (y == y+h)");
    assert!(!r.contains(p(15.0, 27.0)), "BR excluded");
    assert!(r.contains(p(12.0, 23.0)), "interior included");
}

#[test]
fn edge_midpoints_min_inclusive_max_exclusive() {
    let r = Rect::new(0.0, 0.0, 10.0, 10.0);
    // Left edge (x == min): inclusive.
    assert!(r.contains(p(0.0, 5.0)), "left edge inclusive");
    // Top edge (y == min): inclusive.
    assert!(r.contains(p(5.0, 0.0)), "top edge inclusive");
    // Right edge (x == max): exclusive.
    assert!(!r.contains(p(10.0, 5.0)), "right edge exclusive");
    // Bottom edge (y == max): exclusive.
    assert!(!r.contains(p(5.0, 10.0)), "bottom edge exclusive");
}

#[test]
fn just_inside_max_edge_is_included() {
    // A point one ULP-ish step inside the max edge is still contained — pins
    // that the exclusivity is *only* exactly at the boundary.
    let r = Rect::new(0.0, 0.0, 10.0, 10.0);
    assert!(r.contains(p(9.999, 9.999)));
}

#[test]
fn empty_rects_contain_nothing() {
    // Zero-width, zero-height, and negative-area rects all contain no point —
    // including their own origin and any interior/corner sample.
    let zero_w = Rect::new(0.0, 0.0, 0.0, 10.0);
    let zero_h = Rect::new(0.0, 0.0, 10.0, 0.0);
    let neg = Rect::new(0.0, 0.0, -10.0, -10.0);
    for sample in [p(0.0, 0.0), p(5.0, 5.0), p(-5.0, -5.0), p(-1.0, -1.0)] {
        assert!(!zero_w.contains(sample), "zero-width contains nothing");
        assert!(!zero_h.contains(sample), "zero-height contains nothing");
        assert!(!neg.contains(sample), "negative-area contains nothing");
    }
}
