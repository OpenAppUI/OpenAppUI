//! Spec-surface conformance: `Rect` half-open `contains` boundary +
//! `inset`/`offset` algebra, exhaustive over all four edges.
//!
//! Contract (src/rect.rs:52-82, 160-208, Q1 APPROVED): `contains` covers
//! `[x, x+w) x [y, y+h)` — INCLUSIVE on the min (origin) edges, EXCLUSIVE on
//! the max edges. `offset` preserves size exactly; `inset(by)` moves origin by
//! `(by, by)` and shrinks size by `2*by` (negative `by` grows). All boundary
//! points here are integer-valued, so assertions are EXACT.

use openapp_geo::{Point, Rect, Size};

/// A non-origin rect so the boundary test is not accidentally satisfied by
/// zeros: origin (10, 20), size 30 x 40 -> covers [10,40) x [20,60).
fn r() -> Rect {
    Rect::new(10.0, 20.0, 30.0, 40.0)
}

// ---- min edges INCLUSIVE. --------------------------------------------------

#[test]
fn left_edge_inclusive() {
    assert!(r().contains(Point::new(10.0, 30.0)));
}

#[test]
fn top_edge_inclusive() {
    assert!(r().contains(Point::new(20.0, 20.0)));
}

#[test]
fn top_left_corner_inclusive() {
    assert!(r().contains(Point::new(10.0, 20.0)));
}

// ---- max edges EXCLUSIVE. --------------------------------------------------

#[test]
fn right_edge_exclusive() {
    // x = 10 + 30 = 40 is the exclusive max edge.
    assert!(!r().contains(Point::new(40.0, 30.0)));
    // Just inside is contained.
    assert!(r().contains(Point::new(39.0, 30.0)));
}

#[test]
fn bottom_edge_exclusive() {
    // y = 20 + 40 = 60 is the exclusive max edge.
    assert!(!r().contains(Point::new(20.0, 60.0)));
    assert!(r().contains(Point::new(20.0, 59.0)));
}

#[test]
fn bottom_right_corner_exclusive() {
    assert!(!r().contains(Point::new(40.0, 60.0)));
}

#[test]
fn just_below_min_excluded() {
    // Just left of / above the inclusive min edges -> excluded.
    assert!(!r().contains(Point::new(9.0, 30.0)));
    assert!(!r().contains(Point::new(20.0, 19.0)));
}

// ---- inset / offset algebra (exact). ---------------------------------------

#[test]
fn offset_preserves_size_exactly() {
    let moved = r().offset(3.5, -4.0);
    assert_eq!(moved.size, r().size, "offset must not touch size");
    assert_eq!(moved.origin, Point::new(13.5, 16.0));
}

#[test]
fn inset_positive_shrinks_by_two_per_axis() {
    let r0 = Rect::new(10.0, 10.0, 100.0, 80.0);
    let r1 = r0.inset(5.0);
    assert_eq!(r1, Rect::new(15.0, 15.0, 90.0, 70.0));
}

#[test]
fn inset_negative_grows() {
    let r0 = Rect::new(10.0, 10.0, 100.0, 80.0);
    let r1 = r0.inset(-5.0);
    assert_eq!(r1, Rect::new(5.0, 5.0, 110.0, 90.0));
}

/// Over-inset (more than half the smaller dimension) yields a negative-area
/// rect, which the API treats as empty.
#[test]
fn over_inset_produces_empty_rect() {
    let r0 = Rect::new(0.0, 0.0, 10.0, 10.0);
    let r1 = r0.inset(20.0); // origin (20,20), size (10 - 40) = -30.
    assert_eq!(
        r1.size,
        Size {
            width: -30.0,
            height: -30.0
        }
    );
    // Empty: contains nothing, intersects nothing.
    assert!(!r1.contains(Point::new(20.0, 20.0)));
    assert!(!r1.intersects(Rect::new(0.0, 0.0, 100.0, 100.0)));
}

/// `offset` then inverse-`offset` is the exact identity (integer translation).
#[test]
fn offset_round_trip_exact() {
    let r0 = r();
    assert_eq!(r0.offset(7.0, -9.0).offset(-7.0, 9.0), r0);
}
