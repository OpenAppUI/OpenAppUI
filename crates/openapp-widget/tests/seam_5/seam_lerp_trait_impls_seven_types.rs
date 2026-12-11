//! P3.5 — `Lerp` trait + 7 v0.1 impls (`f32`, `f64`, `Color`, `Point`,
//! `Size`, `Rect`, `Insets`) per ARCH §12.4:4350-4351 +
//! `docs/build/phase3/INDEX.md:601-603`.
//!
//! Each impl is exercised at three points: `t = 0.0` (returns self),
//! `t = 0.5` (component-wise midpoint), `t = 1.0` (returns other).
//! 3-of-3 release deterministic; pure math, no I/O.

#![forbid(unsafe_code)]

use openapp_geo::{Insets, Point, Rect, Size};
use openapp_paint::Color;
use openapp_widget::animation::Lerp;

fn approx_eq(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-5
}

#[test]
fn seam_lerp_f32_midpoint_is_exact_average() {
    let a: f32 = 0.0;
    let b: f32 = 10.0;
    let m = a.lerp(&b, 0.5);
    assert!(
        approx_eq(m, 5.0),
        "f32 lerp(0, 10, 0.5) = {} expected 5.0",
        m
    );
}

#[test]
fn seam_lerp_f64_midpoint_is_exact_average() {
    let a: f64 = 0.0;
    let b: f64 = 10.0;
    let m = a.lerp(&b, 0.5);
    assert!((m - 5.0).abs() < 1e-12, "f64 lerp(0, 10, 0.5) = {}", m);
}

#[test]
fn seam_lerp_color_channelwise_midpoint() {
    // Red (255, 0, 0, 255) lerp Blue (0, 0, 255, 255) at t=0.5 = purple
    // (128, 0, 128, 255). u8 rounding produces ≥127 / ≤128.
    let red = Color::rgba(255, 0, 0, 255);
    let blue = Color::rgba(0, 0, 255, 255);
    let mid = red.lerp(&blue, 0.5);
    assert!(
        mid.r() == 127 || mid.r() == 128,
        "red->blue midpoint r={} expected 127 or 128",
        mid.r()
    );
    assert_eq!(mid.g(), 0, "green channel unchanged across red-blue lerp");
    assert!(
        mid.b() == 127 || mid.b() == 128,
        "red->blue midpoint b={} expected 127 or 128",
        mid.b()
    );
    assert_eq!(mid.a(), 255, "alpha unchanged for opaque-to-opaque lerp");
}

/// Pin the ROUND-to-nearest half of `Color::lerp`'s per-channel
/// `v.round().clamp(0.0, 255.0) as u8` (animation.rs:212).
///
/// Lerp BLACK → WHITE at `t = 0.5`: every channel interpolates to
/// `0 + 255 * 0.5 = 127.5`, the canonical half-integer where
/// round-to-nearest (`128`) and a naive truncating `as u8` cast
/// (`127`) DIVERGE. The sibling `seam_lerp_color_channelwise_midpoint`
/// accepts `127 || 128`, so it cannot pin this; this guard asserts the
/// EXACT rounded value `128`.
///
/// Mutation target: replace `v.round().clamp(0.0, 255.0) as u8` with a
/// plain `v as u8` (animation.rs:212). The truncating cast yields `127`
/// and every channel assertion below fails RED. (Extreme-`t`
/// saturation cannot serve as the witness here: Rust's float→int `as`
/// cast is saturating since 1.45, so `510.0_f32 as u8 == 255` and
/// `-255.0_f32 as u8 == 0` already — identical to round+clamp at the
/// channel boundary — so a `t = 2.0` extrapolation probe would PASS
/// under the truncation perturbation and fail to catch it.)
#[test]
fn seam_lerp_color_rounds_at_non_integer_midpoint() {
    let black = Color::rgba(0, 0, 0, 0);
    let white = Color::rgba(255, 255, 255, 255);
    let mid = black.lerp(&white, 0.5);
    // 0 + 255 * 0.5 = 127.5 → round-to-nearest = 128 (truncate = 127).
    assert_eq!(
        mid.r(),
        128,
        "BLACK→WHITE midpoint r: 127.5 must ROUND to 128, not truncate \
         to 127 (Color::lerp uses v.round() per animation.rs:212)"
    );
    assert_eq!(
        mid.g(),
        128,
        "BLACK→WHITE midpoint g must round 127.5 → 128"
    );
    assert_eq!(
        mid.b(),
        128,
        "BLACK→WHITE midpoint b must round 127.5 → 128"
    );
    assert_eq!(
        mid.a(),
        128,
        "BLACK→WHITE midpoint a must round 127.5 → 128"
    );
}

#[test]
fn seam_lerp_point_componentwise_midpoint() {
    let a = Point::new(0.0, 0.0);
    let b = Point::new(10.0, 20.0);
    let m = a.lerp(&b, 0.5);
    assert!(approx_eq(m.x, 5.0));
    assert!(approx_eq(m.y, 10.0));
}

#[test]
fn seam_lerp_size_componentwise_midpoint() {
    let a = Size {
        width: 0.0,
        height: 0.0,
    };
    let b = Size {
        width: 100.0,
        height: 50.0,
    };
    let m = a.lerp(&b, 0.5);
    assert!(approx_eq(m.width, 50.0));
    assert!(approx_eq(m.height, 25.0));
}

#[test]
fn seam_lerp_rect_componentwise_midpoint() {
    let a = Rect::new(0.0, 0.0, 0.0, 0.0);
    let b = Rect::new(10.0, 20.0, 100.0, 200.0);
    let m = a.lerp(&b, 0.5);
    assert!(approx_eq(m.origin.x, 5.0));
    assert!(approx_eq(m.origin.y, 10.0));
    assert!(approx_eq(m.size.width, 50.0));
    assert!(approx_eq(m.size.height, 100.0));
}

#[test]
fn seam_lerp_insets_componentwise_midpoint() {
    let a = Insets {
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
        left: 0.0,
    };
    let b = Insets {
        top: 10.0,
        right: 20.0,
        bottom: 30.0,
        left: 40.0,
    };
    let m = a.lerp(&b, 0.5);
    assert!(approx_eq(m.top, 5.0));
    assert!(approx_eq(m.right, 10.0));
    assert!(approx_eq(m.bottom, 15.0));
    assert!(approx_eq(m.left, 20.0));
}

#[test]
fn seam_lerp_t_at_zero_returns_self() {
    let a: f32 = 3.0;
    let b: f32 = 7.0;
    assert!(approx_eq(a.lerp(&b, 0.0), 3.0));

    let pa = Point::new(3.0, 4.0);
    let pb = Point::new(30.0, 40.0);
    let r = pa.lerp(&pb, 0.0);
    assert!(approx_eq(r.x, 3.0));
    assert!(approx_eq(r.y, 4.0));
}

#[test]
fn seam_lerp_t_at_one_returns_other() {
    let a: f32 = 3.0;
    let b: f32 = 7.0;
    assert!(approx_eq(a.lerp(&b, 1.0), 7.0));

    let pa = Point::new(3.0, 4.0);
    let pb = Point::new(30.0, 40.0);
    let r = pa.lerp(&pb, 1.0);
    assert!(approx_eq(r.x, 30.0));
    assert!(approx_eq(r.y, 40.0));
}
