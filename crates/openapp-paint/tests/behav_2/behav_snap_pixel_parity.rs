//! **Pixel-snap PARITY witnesses** for `openapp_paint::snap` (v0.1 polish,
//! ARCH §7.2 step 4).
//!
//! These are deterministic UNIT witnesses that pin the exact round-to-pixel
//! parity contract documented in `crates/openapp-paint/src/snap.rs` with
//! worked numbers — not source greps. Each helper is PURE `f32` / `Rect`
//! math (no skia), so this target runs under DEFAULT features:
//!
//! ```text
//! cargo test -p openapp-paint --test behav_snap_pixel_parity
//! ```
//!
//! Contract recap (see the module docs):
//!   * `snap_edge`        — `round(logical * scale) / scale` (round-half-away).
//!   * `snap_fill_extent` — Rule A: near edge to a device integer, device
//!     WIDTH a SINGLE rounding floored at one device px (position-INDEPENDENT
//!     thickness, the MF-1 invariant).
//!   * `snap_fill_rect`   — both axes via `snap_fill_extent`.
//!   * `snap_stroke_center` — Rule B: ODD device width → `floor(c_dev)+0.5`,
//!     EVEN → `round(c_dev)` (the `+0.5` parity rule).
//!   * `snap_stroke_rect` — four edges as parity centers, rebuilt.
//!
//! Every helper PASSES THROUGH its input unchanged when `scale` is
//! non-finite or `<= 0.0`, or when a coordinate input is non-finite.

#![forbid(unsafe_code)]

use openapp_geo::Rect;
use openapp_paint::{
    snap_edge, snap_fill_extent, snap_fill_rect, snap_stroke_center, snap_stroke_rect,
};

/// Absolute float tolerance for device-space equality assertions. The math
/// is exact at integer scales; this band only absorbs the `/ scale`
/// reciprocal at non-integer scales (e.g. `33.333332` vs `33.333` at 1.5).
const EPS: f32 = 1e-4;

/// `x * scale` rounds to (within `EPS` of) a whole device pixel.
fn lands_on_device_grid(logical: f32, scale: f32) -> bool {
    let dev = logical * scale;
    (dev - dev.round()).abs() <= EPS
}

// ───────────────────────── snap_edge ─────────────────────────

#[test]
fn snap_edge_quantizes_to_nearest_device_pixel_at_sf1() {
    // Round-to-NEAREST (NOT floor): below-.5 rounds down, above-.5 up.
    assert_eq!(
        snap_edge(10.3, 1.0),
        10.0,
        "10.3 @ sf=1.0 must round DOWN to 10.0"
    );
    assert_eq!(
        snap_edge(10.7, 1.0),
        11.0,
        "10.7 @ sf=1.0 must round UP to 11.0"
    );
    // Already-integer logical edges are fixed points.
    assert_eq!(snap_edge(10.0, 1.0), 10.0);
    assert_eq!(snap_edge(0.0, 1.0), 0.0);
}

#[test]
fn snap_edge_half_rounds_away_from_zero() {
    // The PINNED mode is round-half-AWAY-from-zero: 10.5 -> 11, 2.5 -> 3.
    assert_eq!(
        snap_edge(10.5, 1.0),
        11.0,
        "10.5 must round half-AWAY to 11.0"
    );
    assert_eq!(snap_edge(2.5, 1.0), 3.0, "2.5 must round half-AWAY to 3.0");
    // Negative side: -2.5 -> -3 (still away from zero).
    assert_eq!(
        snap_edge(-2.5, 1.0),
        -3.0,
        "-2.5 must round half-AWAY to -3.0"
    );
}

#[test]
fn snap_edge_snaps_in_device_space_not_logical_space() {
    // At sf=1.5 a logical 33.33 maps to device 49.995 -> rounds to 50 ->
    // logical 50/1.5 = 33.333…; the OUTPUT lands on the device grid even
    // though it is NOT an integer logical coordinate.
    let out = snap_edge(33.33, 1.5);
    assert!(
        lands_on_device_grid(out, 1.5),
        "snap_edge output {out} must land on the device grid at sf=1.5 (dev={})",
        out * 1.5
    );
    assert!(
        (out * 1.5 - 50.0).abs() <= EPS,
        "33.33 @ sf=1.5 -> device 50"
    );
}

#[test]
fn snap_edge_passthrough_on_degenerate_scale() {
    // Non-finite scale -> input returned UNCHANGED.
    assert_eq!(snap_edge(10.3, f32::NAN), 10.3, "NaN scale -> passthrough");
    assert_eq!(
        snap_edge(10.3, f32::INFINITY),
        10.3,
        "+Inf scale -> passthrough"
    );
    assert_eq!(
        snap_edge(10.3, f32::NEG_INFINITY),
        10.3,
        "-Inf scale -> passthrough"
    );
    // scale <= 0.0 -> passthrough.
    assert_eq!(snap_edge(10.3, 0.0), 10.3, "scale 0 -> passthrough");
    assert_eq!(snap_edge(10.3, -2.0), 10.3, "negative scale -> passthrough");
}

#[test]
fn snap_edge_passthrough_on_non_finite_logical() {
    // Non-finite logical -> returned unchanged (NaN compares unequal, so
    // assert on is_nan / is_infinite directly).
    assert!(snap_edge(f32::NAN, 2.0).is_nan(), "NaN logical -> NaN out");
    assert_eq!(
        snap_edge(f32::INFINITY, 2.0),
        f32::INFINITY,
        "+Inf logical -> +Inf"
    );
    assert_eq!(
        snap_edge(f32::NEG_INFINITY, 2.0),
        f32::NEG_INFINITY,
        "-Inf logical -> -Inf"
    );
}

// ─────────────────────── snap_fill_extent ───────────────────────

#[test]
fn snap_fill_extent_near_edge_to_device_integer() {
    // near 10.2 @ sf=2.0 -> device 20.4 -> round 20 -> logical 10.0.
    let (near, _) = snap_fill_extent(10.2, 1.0, 2.0);
    assert_eq!(near, 10.0, "near 10.2 @ sf=2.0 snaps to logical 10.0");
    assert!(
        lands_on_device_grid(near, 2.0),
        "snapped near must be a device integer"
    );
}

#[test]
fn snap_fill_extent_mf1_thickness_position_independent() {
    // MF-1: a FIXED logical thickness snaps to the SAME device width
    // regardless of `near`, at a fixed scale. thickness 1.0 @ sf=1.5 ->
    // round(1.5) = 2 device px for EVERY near.
    let scale = 1.5;
    let thickness = 1.0;
    let mut device_widths = Vec::new();
    for &near in &[10.0_f32, 10.2, 33.33, 7.77, -4.4, 0.0, 123.456] {
        let (_, t) = snap_fill_extent(near, thickness, scale);
        device_widths.push((t * scale).round());
    }
    let first = device_widths[0];
    assert_eq!(first, 2.0, "thickness 1.0 @ sf=1.5 -> 2 device px");
    assert!(
        device_widths.iter().all(|&w| (w - first).abs() <= EPS),
        "MF-1 violated: device widths vary with position: {device_widths:?}"
    );
}

#[test]
fn snap_fill_extent_width_floored_at_one_device_pixel() {
    // A sub-device-pixel logical thickness must NOT collapse to 0/negative:
    // thickness 0.0 @ sf=2.0 -> w_dev = round(0).max(1) = 1 -> logical 0.5.
    let (_, t) = snap_fill_extent(5.0, 0.0, 2.0);
    assert_eq!(
        t, 0.5,
        "thickness 0 @ sf=2.0 floors to 1 device px = logical 0.5"
    );
    assert!((t * 2.0).round() >= 1.0, "device width must be >= 1");
    // A tiny positive thickness below half a device pixel also floors to 1.
    let (_, t2) = snap_fill_extent(5.0, 0.1, 1.0);
    assert_eq!(
        t2, 1.0,
        "thickness 0.1 @ sf=1.0 -> round(0.1)=0 -> floored to 1"
    );
}

#[test]
fn snap_fill_extent_passthrough_on_degenerate_inputs() {
    // Degenerate scale -> both components returned unchanged.
    assert_eq!(
        snap_fill_extent(10.3, 2.0, 0.0),
        (10.3, 2.0),
        "scale 0 -> passthrough"
    );
    assert_eq!(
        snap_fill_extent(10.3, 2.0, -1.0),
        (10.3, 2.0),
        "neg scale -> passthrough"
    );
    assert_eq!(
        snap_fill_extent(10.3, 2.0, f32::NAN),
        (10.3, 2.0),
        "NaN scale -> passthrough"
    );
    // Non-finite thickness -> passthrough (near untouched too).
    let (n, t) = snap_fill_extent(10.3, f32::INFINITY, 2.0);
    assert_eq!(n, 10.3, "non-finite thickness -> near passthrough");
    assert_eq!(
        t,
        f32::INFINITY,
        "non-finite thickness -> thickness passthrough"
    );
    // Non-finite near -> passthrough.
    let (n2, t2) = snap_fill_extent(f32::NAN, 1.0, 2.0);
    assert!(n2.is_nan(), "NaN near -> NaN passthrough");
    assert_eq!(t2, 1.0, "NaN near -> thickness passthrough");
}

// ──────────────────────── snap_fill_rect ────────────────────────

#[test]
fn snap_fill_rect_agrees_with_per_edge_helper_on_both_axes() {
    let r = Rect::new(10.2, 7.77, 1.0, 1.0);
    let scale = 1.5;
    let snapped = snap_fill_rect(r, scale);

    let (ex, ew) = snap_fill_extent(r.origin.x, r.size.width, scale);
    let (ey, eh) = snap_fill_extent(r.origin.y, r.size.height, scale);

    assert_eq!(
        snapped.origin.x, ex,
        "x must match snap_fill_extent on the x axis"
    );
    assert_eq!(
        snapped.size.width, ew,
        "width must match snap_fill_extent on the x axis"
    );
    assert_eq!(
        snapped.origin.y, ey,
        "y must match snap_fill_extent on the y axis"
    );
    assert_eq!(
        snapped.size.height, eh,
        "height must match snap_fill_extent on the y axis"
    );

    // Both origin edges land on the device grid.
    assert!(lands_on_device_grid(snapped.origin.x, scale));
    assert!(lands_on_device_grid(snapped.origin.y, scale));
}

#[test]
fn snap_fill_rect_passthrough_on_degenerate_scale() {
    let r = Rect::new(10.3, 20.7, 1.0, 1.0);
    assert_eq!(snap_fill_rect(r, 0.0), r, "scale 0 -> rect unchanged");
    assert_eq!(
        snap_fill_rect(r, f32::NAN),
        r,
        "NaN scale -> rect unchanged"
    );
}

// ─────────────────────── snap_stroke_center ───────────────────────

#[test]
fn snap_stroke_center_odd_device_width_lands_on_half_pixel() {
    // sf=1.0, stroke_w=1.0 -> w_dev = round(1.0) = 1 (ODD) -> center at
    // floor(c_dev)+0.5. c=10.0 -> 10.5; c=10.7 -> floor(10.7)+0.5 = 10.5.
    let a = snap_stroke_center(10.0, 1.0, 1.0);
    assert_eq!(a, 10.5, "odd-width center 10.0 -> 10.5 (half device pixel)");
    let b = snap_stroke_center(10.7, 1.0, 1.0);
    assert_eq!(b, 10.5, "odd-width center 10.7 -> floor+0.5 = 10.5");
    // The device center sits exactly on a half pixel.
    assert!(
        ((a * 1.0) - 10.5).abs() <= EPS,
        "device center on a half pixel"
    );
}

#[test]
fn snap_stroke_center_odd_device_width_at_sf3() {
    // sf=3.0, stroke_w=1.0 -> w_dev = round(3.0) = 3 (ODD) ->
    // c_dev = 10.0*3 = 30.0 -> floor+0.5 = 30.5 -> logical 30.5/3 = 10.1666…
    let out = snap_stroke_center(10.0, 3.0, 1.0);
    assert!(
        (out * 3.0 - 30.5).abs() <= EPS,
        "odd width @ sf=3 -> device center 30.5"
    );
    assert!((out - (30.5 / 3.0)).abs() <= EPS, "logical center = 30.5/3");
}

#[test]
fn snap_stroke_center_even_device_width_lands_on_integer_pixel() {
    // sf=2.0, stroke_w=1.0 -> w_dev = round(2.0) = 2 (EVEN) -> center at
    // round(c_dev). c=10.3 -> c_dev=20.6 -> round 21 -> logical 10.5.
    let out = snap_stroke_center(10.3, 2.0, 1.0);
    assert_eq!(out, 10.5, "even-width center 10.3 @ sf=2.0 -> 10.5");
    assert!(
        lands_on_device_grid(out, 2.0),
        "even-width center on an INTEGER device pixel"
    );
    // c=10.0 -> device 20 -> stays integer -> logical 10.0.
    assert_eq!(
        snap_stroke_center(10.0, 2.0, 1.0),
        10.0,
        "even-width integer center is a fixed point"
    );
}

#[test]
fn snap_stroke_center_width_floored_so_zero_width_is_odd() {
    // stroke_w 0.0 -> w_dev = round(0).max(1) = 1 (ODD) -> half-pixel rule.
    let out = snap_stroke_center(10.3, 1.0, 0.0);
    assert_eq!(
        out, 10.5,
        "stroke_w 0 floors to 1 device px (odd) -> floor(10.3)+0.5 = 10.5"
    );
}

#[test]
fn snap_stroke_center_passthrough_on_degenerate_inputs() {
    assert_eq!(
        snap_stroke_center(10.3, 0.0, 1.0),
        10.3,
        "scale 0 -> passthrough"
    );
    assert_eq!(
        snap_stroke_center(10.3, -1.0, 1.0),
        10.3,
        "neg scale -> passthrough"
    );
    assert_eq!(
        snap_stroke_center(10.3, f32::NAN, 1.0),
        10.3,
        "NaN scale -> passthrough"
    );
    assert!(
        snap_stroke_center(f32::NAN, 2.0, 1.0).is_nan(),
        "NaN center -> NaN out"
    );
    assert_eq!(
        snap_stroke_center(f32::INFINITY, 2.0, 1.0),
        f32::INFINITY,
        "+Inf center -> passthrough"
    );
}

// ──────────────────────── snap_stroke_rect ────────────────────────

#[test]
fn snap_stroke_rect_edges_are_parity_centers_rebuilt() {
    // Each of the four edges is snapped as a parity stroke center, and the
    // rect is rebuilt right-left / bottom-top.
    let r = Rect::new(10.0, 20.0, 30.0, 40.0);
    let scale = 1.0;
    let w = 1.0;
    let snapped = snap_stroke_rect(r, scale, w);

    let left = snap_stroke_center(r.origin.x, scale, w);
    let top = snap_stroke_center(r.origin.y, scale, w);
    let right = snap_stroke_center(r.origin.x + r.size.width, scale, w);
    let bottom = snap_stroke_center(r.origin.y + r.size.height, scale, w);

    assert_eq!(snapped.origin.x, left, "origin.x == snapped left edge");
    assert_eq!(snapped.origin.y, top, "origin.y == snapped top edge");
    assert_eq!(snapped.size.width, right - left, "width == right - left");
    assert_eq!(snapped.size.height, bottom - top, "height == bottom - top");

    // sf=1.0/w=1.0 -> odd, so each edge lands on its half pixel: 10.5/20.5
    // and 40.5/60.5; widths/heights stay 30/40.
    assert_eq!(snapped.origin.x, 10.5);
    assert_eq!(snapped.origin.y, 20.5);
    assert_eq!(
        snapped.size.width, 30.0,
        "equal-parity edges preserve the logical width"
    );
    assert_eq!(
        snapped.size.height, 40.0,
        "equal-parity edges preserve the logical height"
    );
}

#[test]
fn snap_stroke_rect_sub_device_pixel_collapses_to_zero() {
    // Documented collapse case: both x edges fall within the SAME device
    // pixel, so after odd-parity snapping they map to the same half pixel
    // and the width collapses to 0. left x=10.0 -> 10.5; right x=10.4 ->
    // floor(10.4)+0.5 = 10.5.
    let r = Rect::new(10.0, 5.0, 0.4, 0.4);
    let snapped = snap_stroke_rect(r, 1.0, 1.0);
    assert_eq!(
        snapped.size.width, 0.0,
        "sub-device-pixel width collapses to 0"
    );
    assert_eq!(
        snapped.size.height, 0.0,
        "sub-device-pixel height collapses to 0"
    );
    // The collapsed rect still sits on the snapped left/top corner.
    assert_eq!(snapped.origin.x, 10.5);
    assert_eq!(snapped.origin.y, 5.5);
}

#[test]
fn snap_stroke_rect_passthrough_on_degenerate_scale() {
    let r = Rect::new(10.0, 20.0, 30.0, 40.0);
    // Every edge passes through, so the rebuilt rect equals the input.
    assert_eq!(
        snap_stroke_rect(r, 0.0, 1.0),
        r,
        "scale 0 -> rect unchanged"
    );
    assert_eq!(
        snap_stroke_rect(r, f32::NAN, 1.0),
        r,
        "NaN scale -> rect unchanged"
    );
}
