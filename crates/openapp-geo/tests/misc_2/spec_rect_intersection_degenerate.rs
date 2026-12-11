//! SPEC — `Rect::intersection` / `intersects` under DEGENERATE / EXTREME input.
//!
//! Area: Rect — exhaustive. Load-bearing degenerate pins (HARD RULE 5) for the
//! overlap math: NaN, ±infinity, and `f32::MAX` extents must NOT panic
//! (no overflow, no debug-assert), and the documented `None`-on-disjoint /
//! consistency contracts must hold. The spec is silent on these; this file
//! pins the ACTUAL behavior (flagged in the consolidated report).
//!
//! Pinned actuals:
//!   * NaN coords/extents ⇒ `intersects` false, `intersection` None.
//!   * +inf extents ⇒ `Some` with an inf-valued field (NOT None). FLAGGED.
//!   * f32::MAX extents ⇒ `Some` with FINITE, non-NaN fields, no overflow
//!     panic (the +MAX term saturates, `.min()` discards it). FLAGGED.
//!
//! Classification: GREEN_COVERAGE. Reaching each assert proves "no panic".

use openapp_geo::Rect;

const NAN: f32 = f32::NAN;
const INF: f32 = f32::INFINITY;
const MAX: f32 = f32::MAX;

#[test]
fn nan_extents_never_intersect_and_intersection_is_none() {
    let a = Rect::new(0.0, 0.0, 10.0, 10.0);
    let nan_size = Rect::new(0.0, 0.0, NAN, NAN);
    let nan_origin = Rect::new(NAN, NAN, 10.0, 10.0);

    assert!(
        !a.intersects(nan_size),
        "NaN size ⇒ no intersection (size <= 0 path / NaN cmp false)"
    );
    assert!(!a.intersects(nan_origin));
    assert_eq!(a.intersection(nan_size), None);
    assert_eq!(a.intersection(nan_origin), None);
    // Symmetric.
    assert!(!nan_origin.intersects(a));
    assert_eq!(nan_origin.intersection(a), None);
}

#[test]
fn infinite_extent_intersection_is_some_with_infinite_field() {
    // FLAGGED actual: two +inf-extent rects DO intersect, and the resulting
    // width/height is infinite (not None, not clamped). Pins that the math
    // does not panic and surfaces the inf rather than sanitizing it.
    let a = Rect::new(0.0, 0.0, INF, INF);
    let b = Rect::new(5.0, 5.0, INF, INF);
    assert!(a.intersects(b));
    let i = a.intersection(b).expect("inf-extent rects intersect");
    assert!(i.size.width.is_infinite(), "width is inf (actual, flagged)");
    assert!(
        i.size.height.is_infinite(),
        "height is inf (actual, flagged)"
    );
    // Origin is the finite max of the two origins.
    assert_eq!(i.origin.x, 5.0);
    assert_eq!(i.origin.y, 5.0);
}

#[test]
fn f32_max_extent_intersection_is_finite_no_overflow_panic() {
    // FLAGGED actual: with both rects at f32::MAX extent the +MAX upper-bound
    // terms saturate (one to MAX, one to +inf), and `.min()` keeps the FINITE
    // one — so the resulting width/height is finite and non-NaN. No panic.
    let a = Rect::new(0.0, 0.0, MAX, MAX);
    let b = Rect::new(MAX * 0.5, MAX * 0.5, MAX, MAX);
    assert!(a.intersects(b));
    let i = a.intersection(b).expect("MAX-extent rects intersect");
    assert!(i.size.width.is_finite(), "width finite (actual, flagged)");
    assert!(!i.size.width.is_nan());
    assert!(i.size.height.is_finite(), "height finite (actual, flagged)");
    assert!(!i.size.height.is_nan());
    // origin is the finite max of the two origins (== b's origin here).
    assert!(i.origin.x.is_finite());
    assert!(i.origin.y.is_finite());
}

#[test]
fn mixed_finite_and_nan_intersection_is_none() {
    // One sane rect, one with a single NaN field ⇒ None, no panic.
    let a = Rect::new(0.0, 0.0, 10.0, 10.0);
    let b = Rect::new(5.0, NAN, 10.0, 10.0);
    assert!(!a.intersects(b));
    assert_eq!(a.intersection(b), None);
}
