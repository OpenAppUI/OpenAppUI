//! Spec-surface conformance: `Rect` under degenerate / extreme geometry.
//!
//! Contract (src/rect.rs:52-158): empty rects (`width <= 0` or `height <= 0`)
//! contain no points and never intersect; `intersection` is `None` on
//! disjoint / touching. The doc is SILENT on NaN dimensions and on
//! overflow-to-infinity coordinates — these witnesses PIN the actual behavior
//! and FLAG the gap that the empty-guard `width <= 0.0` does NOT explicitly
//! catch NaN (NaN <= 0 is false), so emptiness for a NaN-dim rect relies on
//! downstream `<` comparisons all returning false.
//!
//! All assertions here are EXACT (bool / `Option` discriminant).

use openapp_geo::{Point, Rect};

// ---- zero / negative area rects are empty. ---------------------------------

/// Zero-width rect contains nothing (half-open: `x < x + 0` is false).
#[test]
fn zero_width_rect_contains_nothing() {
    let r = Rect::new(0.0, 0.0, 0.0, 10.0);
    assert!(!r.contains(Point::new(0.0, 5.0)));
    assert!(!r.contains(Point::new(-1.0, 5.0)));
}

/// Zero-height rect contains nothing.
#[test]
fn zero_height_rect_contains_nothing() {
    let r = Rect::new(0.0, 0.0, 10.0, 0.0);
    assert!(!r.contains(Point::new(5.0, 0.0)));
}

/// Negative-area rect (from over-inset) is empty and never intersects.
#[test]
fn negative_area_rect_is_empty() {
    let r = Rect::new(10.0, 10.0, -5.0, -5.0);
    assert!(!r.contains(Point::new(8.0, 8.0)));
    let other = Rect::new(0.0, 0.0, 100.0, 100.0);
    assert!(!r.intersects(other));
    assert_eq!(r.intersection(other), None);
}

/// An empty rect never intersects even a rect that geometrically overlaps its
/// origin region.
#[test]
fn empty_rect_never_intersects() {
    let empty = Rect::new(5.0, 5.0, 0.0, 0.0);
    let big = Rect::new(0.0, 0.0, 100.0, 100.0);
    assert!(!empty.intersects(big));
    assert!(!big.intersects(empty));
    assert_eq!(empty.intersection(big), None);
    assert_eq!(big.intersection(empty), None);
}

// ---- NaN-dimension rects — pin actual, FLAG missing explicit guard. --------

/// W8a: a NaN-width rect. `contains` is false (all comparisons against NaN are
/// false). No panic. Pinned actual.
#[test]
fn nan_width_rect_contains_false_no_panic() {
    let r = Rect::new(0.0, 0.0, f32::NAN, 10.0);
    let out = std::panic::catch_unwind(|| r.contains(Point::new(5.0, 5.0)));
    assert!(!out.expect("contains must not panic on NaN width"));
}

/// W8b: NaN-width rect against a finite rect: `intersects` false,
/// `intersection` None. No panic.
///
/// SPEC-SILENCE / DEFERRED-FLAG: the empty-guard `self.size.width <= 0.0` does
/// NOT catch a NaN width (`NaN <= 0.0` is false), so the rect is NOT short-
/// circuited as empty — `intersects` returns false only because the
/// downstream `ax0 < bx1 && bx0 < ax1 && ...` chain contains a NaN comparison
/// that evaluates false. The OUTCOME is correct; the FLAG is that emptiness is
/// not made explicit for NaN. Pinned for human review.
#[test]
fn nan_width_rect_intersects_false_intersection_none_pinned_actual() {
    let r = Rect::new(0.0, 0.0, f32::NAN, 10.0);
    let finite = Rect::new(0.0, 0.0, 10.0, 10.0);
    let ix = std::panic::catch_unwind(|| r.intersects(finite));
    assert!(!ix.expect("intersects must not panic"));
    let inter = std::panic::catch_unwind(|| r.intersection(finite));
    assert_eq!(inter.expect("intersection must not panic"), None);
}

/// W8c: NaN on the height axis is the symmetric case — pin it too.
#[test]
fn nan_height_rect_intersects_false_pinned_actual() {
    let r = Rect::new(0.0, 0.0, 10.0, f32::NAN);
    let finite = Rect::new(0.0, 0.0, 10.0, 10.0);
    assert!(!r.intersects(finite));
    assert_eq!(r.intersection(finite), None);
}

// ---- extreme finite coordinates — overflow to infinity. --------------------

/// W8d: a rect at `f32::MAX` origin with `f32::MAX` size. The far edge
/// `x1 = MAX + MAX` overflows to `+inf`. `intersects(self)` is TRUE because
/// the `<` comparisons involve `+inf`. No panic. Pinned actual.
#[test]
fn max_coord_rect_intersects_self_pinned_actual() {
    let r = Rect::new(f32::MAX, f32::MAX, f32::MAX, f32::MAX);
    // Sanity: the far edge overflows.
    assert!((f32::MAX + f32::MAX).is_infinite());
    let out = std::panic::catch_unwind(|| r.intersects(r));
    assert!(out.expect("intersects must not panic on overflow"));
}

/// W8e: an `f32::MAX`-dimension rect still reports a width-positive guard pass
/// (`MAX > 0`), confirming the overflow path is reached rather than the
/// empty short-circuit.
#[test]
fn max_dim_rect_is_not_short_circuited_empty() {
    let r = Rect::new(0.0, 0.0, f32::MAX, f32::MAX);
    // MAX > 0 so the empty guard does not fire; a contained interior point.
    assert!(r.contains(Point::new(1.0, 1.0)));
}
