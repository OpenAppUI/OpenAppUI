//! SPEC — `Rect::contains` under DEGENERATE / EXTREME float inputs.
//!
//! Area: Rect — exhaustive. Load-bearing degenerate pins (HARD RULE 5): NaN,
//! ±infinity, and `f32::MAX` coordinates / extents must produce a *defined*
//! boolean with NO panic. The spec is silent on these; this file pins the
//! ACTUAL IEEE-comparison behavior so any future change is visible.
//!
//! Pinned actuals (flagged in the consolidated report):
//!   * NaN anywhere ⇒ `contains` is `false` (every NaN comparison is false).
//!   * +inf extent ⇒ rect contains finite points (inf upper bound).
//!   * f32::MAX origin + extent ⇒ no overflow panic; contains is well-defined.
//!
//! Classification: GREEN_COVERAGE. Exact `bool`; the load-bearing assertion is
//! also "did not panic" (reaching the assert at all proves no panic).

use openapp_geo::{Point, Rect};

const NAN: f32 = f32::NAN;
const INF: f32 = f32::INFINITY;
const MAX: f32 = f32::MAX;

fn p(x: f32, y: f32) -> Point {
    Point::new(x, y)
}

#[test]
fn nan_point_coord_is_not_contained() {
    let r = Rect::new(0.0, 0.0, 10.0, 10.0);
    // NaN in either coordinate ⇒ false, no panic.
    assert!(!r.contains(p(NAN, 5.0)));
    assert!(!r.contains(p(5.0, NAN)));
    assert!(!r.contains(p(NAN, NAN)));
}

#[test]
fn nan_in_rect_fields_contains_nothing() {
    // NaN in origin or size ⇒ the half-open comparison is always false.
    let nan_origin = Rect::new(NAN, NAN, 10.0, 10.0);
    let nan_size = Rect::new(0.0, 0.0, NAN, NAN);
    assert!(!nan_origin.contains(p(0.0, 0.0)));
    assert!(!nan_size.contains(p(5.0, 5.0)));
}

#[test]
fn positive_infinite_extent_contains_finite_points() {
    // +inf width/height ⇒ upper bound is inf, so any finite point >= origin is
    // inside. No panic.
    let r = Rect::new(0.0, 0.0, INF, INF);
    assert!(r.contains(p(0.0, 0.0)), "origin included");
    assert!(r.contains(p(1e30, 1e30)), "huge finite point included");
    // Below the (finite) origin is still excluded.
    assert!(!r.contains(p(-1.0, 0.0)));
}

#[test]
fn negative_infinite_extent_contains_nothing() {
    // -inf width ⇒ x < origin.x + (-inf) == x < -inf is always false.
    let r = Rect::new(0.0, 0.0, -INF, 10.0);
    assert!(!r.contains(p(0.0, 5.0)));
    assert!(!r.contains(p(-1e30, 5.0)));
}

#[test]
fn f32_max_origin_and_extent_no_overflow_panic() {
    // origin.x + size.width == MAX + MAX saturates to +inf (no panic), so any
    // point >= MAX is contained on the x axis. Pins the saturating-to-inf
    // upper-bound behavior.
    let r = Rect::new(MAX, 0.0, MAX, 10.0);
    assert!(r.contains(p(MAX, 5.0)), "MAX < MAX+MAX (==inf) ⇒ contained");
    // A point below the MAX origin is excluded.
    assert!(!r.contains(p(0.0, 5.0)));
}
