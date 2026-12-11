//! # Round-to-pixel SNAP primitive — exhaustive UNIT witnesses (RED, compile-gated)
//!
//! Pins the `openapp_paint::snap` helper contract that crisp-thin-line
//! snapping is built on. These are PURE-FUNCTION tests over the planned
//! signatures (FINAL PLAN §1) — no harness, no rasterizer, no signals.
//!
//! ## Status: RED via COMPILE-GAP (the house `⊘` pattern)
//!
//! The `openapp_paint::snap` module does NOT exist yet — it lands with
//! card **C1** (the snap primitive). Until C1 lands this file does not
//! COMPILE, which is the intended RED for a compile-gated witness: the
//! contract is authored against the planned API and the suite is RED
//! (build failure for THIS test binary) until the production module
//! exists. Once C1 lands the assertions below become the GREEN gate on
//! the primitive's parity/rounding correctness.
//!
//! It is therefore NOT `#[ignore]`d — per the truth-bomb convention a
//! compile-gated witness ships visibly RED (it fails to build) and is
//! greened only by the real production module.
//!
//! ## The model (FINAL PLAN §1, verified against ARCH §7.2)
//!
//! Scale is applied ONCE at the canvas (`canvas.scale(sf, sf)`); widgets
//! paint in LOGICAL coords. A widget at logical `L` renders at physical
//! `L*sf`. To be CRISP a thin primitive's PHYSICAL position must align to
//! the physical pixel grid. The helpers below transform a LOGICAL
//! coordinate so that, after the canvas multiply, the primitive lands on
//! whole device pixels.
//!
//! Two parity regimes (T1):
//!
//!   * **FILLED thin rect (Rule A).** Snap the NEAR edge to a device
//!     integer; quantize the device WIDTH with a SINGLE rounding (never
//!     two independent edge rounds — that double-rounds and yields a
//!     position-DEPENDENT thickness, MF-1). Result: a filled band whose
//!     device endpoints are integers and whose device width is constant
//!     for a given scale, regardless of input position.
//!
//!   * **CENTERED stroke (Rule B).** A stroke rasterizes centered on its
//!     edge. For ODD device stroke width the CENTER must sit at a
//!     half-pixel (`floor(c_dev)+0.5`) so the odd width covers whole
//!     pixels; for EVEN device width the center sits on an INTEGER. Get
//!     this parity wrong and snapping makes the line BLURRIER (T1).
//!
//! Rounding mode is PINNED to `f32::round()` = round-half-away-from-zero
//! (`16.5.round()==17`, `2.5.round()==3`); the SAME mode at every call
//! site is what makes thickness consistent (FINAL PLAN §1).
//!
//! ## Coverage matrix
//!
//! scales {1.0, 1.5, 2.0, 3.0} × logical inputs {integer, half,
//! arbitrary-fractional 33.33} × stroke parity {odd w_dev, even w_dev}.
//! Plus the defensive band (scale ≤ 0, non-finite input → passthrough)
//! and the width floor (never collapse to 0/negative device px).

#![forbid(unsafe_code)]

use openapp_geo::{Point, Rect, Size};
use openapp_paint::snap::{
    snap_edge, snap_fill_extent, snap_fill_rect, snap_stroke_center, snap_stroke_rect,
};

/// Absolute tolerance for f32 device-grid comparisons. Snapped values are
/// `round(L*sf)/sf` etc.; the round() output is exact-integer in device
/// space, the /sf reintroduces float error. 1e-4 is far tighter than any
/// observable pixel difference yet absorbs the division round-trip.
const EPS: f32 = 1e-4;

/// Assert `a` and `b` are within [`EPS`].
#[track_caller]
fn near(a: f32, b: f32, what: &str) {
    assert!(
        (a - b).abs() <= EPS,
        "[snap unit] {what}: {a} not within {EPS} of {b} (Δ={})",
        (a - b).abs()
    );
}

/// Round-trip a LOGICAL value to DEVICE space (the value the rasterizer
/// actually sees after `canvas.scale(sf,sf)`).
fn to_dev(logical: f32, sf: f32) -> f32 {
    logical * sf
}

// ───────────────────────────────────────────────────────────────────────
// snap_edge — a single edge → nearest DEVICE integer (logical-space result)
// ───────────────────────────────────────────────────────────────────────

#[test]
fn snap_edge_lands_on_device_integers_across_scales() {
    // For every (scale, input) the DEVICE-space image of the snapped edge
    // must be an exact integer — that is the whole point of snap_edge.
    let cases: &[(f32, &[f32])] = &[
        (1.0, &[0.0, 10.0, 10.3, 33.33, 33.5]),
        (1.5, &[10.0, 10.3, 33.33]),
        (2.0, &[10.0, 10.3, 33.33, 33.25]),
        (3.0, &[10.0, 10.3, 21.4, 33.33]),
    ];
    for (sf, inputs) in cases {
        for &v in *inputs {
            let snapped = snap_edge(v, *sf);
            let dev = to_dev(snapped, *sf);
            near(
                dev,
                dev.round(),
                &format!("snap_edge({v}, {sf}) device image must be integer (got dev={dev})"),
            );
        }
    }
}

#[test]
fn snap_edge_is_nearest_not_floor() {
    // 10.3 @ sf=1.0 → device 10.3 → nearest int 10. 10.7 → 11.
    near(snap_edge(10.3, 1.0), 10.0, "snap_edge round-down");
    near(snap_edge(10.7, 1.0), 11.0, "snap_edge round-up");
    // half-away-from-zero pin: 10.5 → 11.
    near(snap_edge(10.5, 1.0), 11.0, "snap_edge half-away-from-zero");
}

// ───────────────────────────────────────────────────────────────────────
// snap_fill_extent — Rule A: near edge → int, width single-rounded
// ───────────────────────────────────────────────────────────────────────

#[test]
fn fill_extent_near_edge_is_device_integer() {
    let cases: &[(f32, f32, f32)] = &[
        // (near_logical, thickness_logical, scale)
        (33.33, 1.0, 1.0),
        (10.30, 1.0, 1.0),
        (33.33, 1.0, 1.5),
        (10.00, 1.0, 1.5),
        (33.33, 1.0, 2.0),
        (10.30, 1.0, 2.0),
        (10.30, 1.0, 3.0),
        (21.40, 1.0, 3.0),
    ];
    for &(near_l, th, sf) in cases {
        let (near2, _w2) = snap_fill_extent(near_l, th, sf);
        let near_dev = to_dev(near2, sf);
        near(
            near_dev,
            near_dev.round(),
            &format!("fill_extent near edge device-integer for near={near_l} sf={sf}"),
        );
    }
}

#[test]
fn fill_extent_device_width_is_position_independent() {
    // MF-1 core invariant: at a given scale, a 1px-logical filled line's
    // DEVICE width is the SAME regardless of where it sits. (The
    // investigation's "snap each edge independently" rule VIOLATES this:
    // a y=33.33 line went thinner while x=10.0 went fatter at sf=1.5.)
    for sf in [1.0_f32, 1.5, 2.0, 3.0] {
        let positions = [0.0_f32, 10.0, 10.3, 33.33, 33.25, 21.4, 7.77];
        let widths: Vec<f32> = positions
            .iter()
            .map(|&p| {
                let (_n, w) = snap_fill_extent(p, 1.0, sf);
                to_dev(w, sf)
            })
            .collect();
        let first = widths[0];
        for (i, &w) in widths.iter().enumerate() {
            near(
                w,
                first,
                &format!(
                    "fill_extent device width must be position-independent at sf={sf}: \
                     position[{i}]={} gave width {w}, expected {first}. widths={widths:?}",
                    positions[i]
                ),
            );
        }
        // And it must be the single-rounded device width of 1.0 logical px.
        let expected_w_dev = (1.0_f32 * sf).round().max(1.0);
        near(
            first,
            expected_w_dev,
            &format!("fill_extent 1px-logical → device width round(1*{sf})=.{expected_w_dev}"),
        );
    }
}

#[test]
fn fill_extent_device_width_never_collapses_to_zero() {
    // A sub-device-pixel thickness (e.g. 0.4 logical @ sf=1.0 → 0.4 dev)
    // must floor to 1 device px, not vanish.
    for sf in [1.0_f32, 1.5, 2.0] {
        let (_n, w) = snap_fill_extent(20.0, 0.1, sf);
        let w_dev = to_dev(w, sf);
        assert!(
            w_dev >= 1.0 - EPS,
            "[snap unit] fill_extent must floor device width at 1.0 (sf={sf}, got {w_dev})"
        );
    }
}

#[test]
fn fill_extent_band_endpoints_are_both_integers_in_device_space() {
    // Worked example from the FINAL PLAN §1 table — every snapped filled
    // band has INTEGER device endpoints (no AA fringe row).
    // (near_logical, scale, expected_dev_near, expected_dev_far)
    let cases: &[(f32, f32, f32, f32)] = &[
        (33.33, 1.0, 33.0, 34.0),
        (10.30, 1.0, 10.0, 11.0),
        (33.33, 1.5, 50.0, 52.0),
        (10.00, 1.5, 15.0, 17.0),
        (33.33, 2.0, 67.0, 69.0),
        (10.30, 2.0, 21.0, 23.0),
        (10.30, 3.0, 31.0, 34.0),
        (21.40, 3.0, 64.0, 67.0),
    ];
    for &(near_l, sf, exp_near, exp_far) in cases {
        let (n2, w2) = snap_fill_extent(near_l, 1.0, sf);
        let dev_near = to_dev(n2, sf);
        let dev_far = to_dev(n2 + w2, sf);
        near(
            dev_near,
            exp_near,
            &format!("fill band near edge for near={near_l} sf={sf}"),
        );
        near(
            dev_far,
            exp_far,
            &format!("fill band far edge for near={near_l} sf={sf}"),
        );
        // Both endpoints integer (redundant with the table but pins the
        // general invariant for any future row).
        near(dev_near, dev_near.round(), "fill band near integer");
        near(dev_far, dev_far.round(), "fill band far integer");
    }
}

#[test]
fn fill_rect_snaps_both_axes_to_device_integers() {
    let r = Rect {
        origin: Point::new(10.30, 33.33),
        size: Size {
            width: 100.0,
            height: 1.0,
        },
    };
    for sf in [1.0_f32, 1.5, 2.0, 3.0] {
        let s = snap_fill_rect(r, sf);
        for (coord, what) in [
            (s.origin.x, "x near"),
            (s.origin.y, "y near"),
            (s.origin.x + s.size.width, "x far"),
            (s.origin.y + s.size.height, "y far"),
        ] {
            let dev = to_dev(coord, sf);
            near(
                dev,
                dev.round(),
                &format!("snap_fill_rect {what} device-integer at sf={sf} (dev={dev})"),
            );
        }
    }
}

// ───────────────────────────────────────────────────────────────────────
// snap_stroke_center — Rule B: parity-correct centered stroke (T1)
// ───────────────────────────────────────────────────────────────────────

#[test]
fn stroke_center_odd_width_lands_on_half_device_pixel() {
    // For ODD device stroke width the center must be at *.5 in device
    // space so the odd-width stroke covers whole pixels symmetrically.
    // 1px-logical stroke: w_dev = round(1*sf).
    // sf=1.0 → w_dev=1 (odd) → center at k+0.5.
    // sf=3.0 → w_dev=3 (odd) → center at k+0.5.
    let odd_cases: &[(f32, f32)] = &[
        (33.33, 1.0),
        (10.00, 1.0),
        (33.5, 1.0),
        (10.00, 3.0),
        (33.33, 3.0),
    ];
    for &(c, sf) in odd_cases {
        let w_dev = (1.0_f32 * sf).round();
        assert!(
            (w_dev as i64) % 2 == 1,
            "[snap unit] precondition: sf={sf} must give ODD device width (got {w_dev})"
        );
        let snapped = snap_stroke_center(c, sf, 1.0);
        let c_dev = to_dev(snapped, sf);
        let frac = c_dev - c_dev.floor();
        near(
            frac,
            0.5,
            &format!("odd stroke center must be at *.5 device px (c={c} sf={sf} c_dev={c_dev})"),
        );
    }
}

#[test]
fn stroke_center_even_width_lands_on_integer_device_pixel() {
    // For EVEN device stroke width the center sits on an INTEGER device px
    // (the stroke edges then fall on integers). 1px-logical @ sf=1.5 →
    // w_dev=round(1.5)=2 (even); @ sf=2.0 → w_dev=2 (even).
    let even_cases: &[(f32, f32)] = &[(33.33, 1.5), (33.33, 2.0), (10.30, 2.0), (10.0, 2.0)];
    for &(c, sf) in even_cases {
        let w_dev = (1.0_f32 * sf).round();
        assert!(
            (w_dev as i64) % 2 == 0,
            "[snap unit] precondition: sf={sf} must give EVEN device width (got {w_dev})"
        );
        let snapped = snap_stroke_center(c, sf, 1.0);
        let c_dev = to_dev(snapped, sf);
        near(
            c_dev,
            c_dev.round(),
            &format!("even stroke center must be integer device px (c={c} sf={sf} c_dev={c_dev})"),
        );
    }
}

#[test]
fn stroke_center_band_covers_whole_pixels_no_partial_edges() {
    // The synthesized worked examples (FINAL PLAN §1 Rule B table): after
    // snapping, the stroke's device band [c_dev - w/2, c_dev + w/2] has
    // INTEGER endpoints — i.e. it tiles whole device pixels, no partial
    // edge row. This is the property the behavioral pixel witness checks
    // at the framebuffer; here we check it in closed form.
    // (center_logical, scale, expected_dev_lo, expected_dev_hi)
    let cases: &[(f32, f32, f32, f32)] = &[
        (33.33, 1.0, 33.0, 34.0), // w_dev=1 odd, center 33.5
        (10.00, 1.0, 10.0, 11.0),
        (33.33, 1.5, 49.0, 51.0), // w_dev=2 even, center 50.0
        (33.33, 2.0, 66.0, 68.0), // w_dev=2 even, center 67.0
        (10.00, 3.0, 29.0, 32.0), // w_dev=3 odd, center 30.5
    ];
    for &(c, sf, lo, hi) in cases {
        let w_dev = (1.0_f32 * sf).round().max(1.0);
        let snapped = snap_stroke_center(c, sf, 1.0);
        let c_dev = to_dev(snapped, sf);
        let band_lo = c_dev - w_dev / 2.0;
        let band_hi = c_dev + w_dev / 2.0;
        near(band_lo, lo, &format!("stroke band lo (c={c} sf={sf})"));
        near(band_hi, hi, &format!("stroke band hi (c={c} sf={sf})"));
        near(band_lo, band_lo.round(), "stroke band lo integer");
        near(band_hi, band_hi.round(), "stroke band hi integer");
    }
}

#[test]
fn stroke_rect_snaps_all_four_edges_as_parity_centers() {
    // A square stroke rect: all four edges snap as stroke centers so each
    // edge tiles whole device pixels. At sf=1.0 (odd w_dev=1) every edge
    // center must land at *.5 device px.
    let r = Rect {
        origin: Point::new(10.30, 33.33),
        size: Size {
            width: 80.0,
            height: 40.0,
        },
    };
    let s = snap_stroke_rect(r, 1.0, 1.0);
    for (coord, what) in [
        (s.origin.x, "left"),
        (s.origin.y, "top"),
        (s.origin.x + s.size.width, "right"),
        (s.origin.y + s.size.height, "bottom"),
    ] {
        let dev = to_dev(coord, 1.0);
        let frac = dev - dev.floor();
        near(
            frac,
            0.5,
            &format!("stroke_rect {what} edge center at *.5 device px (dev={dev})"),
        );
    }
}

// ───────────────────────────────────────────────────────────────────────
// Defensive band (FINAL PLAN §1 — all five helpers passthrough on
// degenerate scale / non-finite input; width never negative/zero)
// ───────────────────────────────────────────────────────────────────────

#[test]
fn degenerate_scale_is_passthrough() {
    for bad_sf in [0.0_f32, -1.0, -2.5] {
        near(
            snap_edge(33.33, bad_sf),
            33.33,
            "snap_edge passthrough on bad sf",
        );
        let (n, w) = snap_fill_extent(33.33, 1.0, bad_sf);
        near(n, 33.33, "fill_extent near passthrough on bad sf");
        near(w, 1.0, "fill_extent thickness passthrough on bad sf");
        near(
            snap_stroke_center(33.33, bad_sf, 1.0),
            33.33,
            "stroke_center passthrough on bad sf",
        );
    }
}

#[test]
fn non_finite_input_is_passthrough() {
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        // NaN passthrough: result must be the same NaN-class (compare via
        // is_nan / equality on infinities).
        let e = snap_edge(bad, 2.0);
        assert!(
            (bad.is_nan() && e.is_nan()) || e == bad,
            "[snap unit] snap_edge non-finite passthrough failed for {bad} -> {e}"
        );
        let (n, _w) = snap_fill_extent(bad, 1.0, 2.0);
        assert!(
            (bad.is_nan() && n.is_nan()) || n == bad,
            "[snap unit] fill_extent non-finite near passthrough failed for {bad} -> {n}"
        );
        let c = snap_stroke_center(bad, 2.0, 1.0);
        assert!(
            (bad.is_nan() && c.is_nan()) || c == bad,
            "[snap unit] stroke_center non-finite passthrough failed for {bad} -> {c}"
        );
    }
}
