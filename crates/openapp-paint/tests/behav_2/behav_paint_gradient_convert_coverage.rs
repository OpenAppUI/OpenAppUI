//! **openapp-paint airtight — Wave 3 COVERAGE: gradient-convert.**
//!
//! Closes the hunt's gradient coverage gaps across two modules:
//!   - `crates/openapp-paint/src/skia/paint_convert.rs` (the NON-cached
//!     `apply_paint_source` gradient arms, lines 95-148), and
//!   - `crates/openapp-paint/src/gradient_cache.rs` (`GradientKey::from_radial`
//!     epsilon quantization + the `(pos*1000.0)` stop bucket + the live
//!     hit/miss counter through `build_fill_paint_with_cache`).
//!
//! # Why a SEPARATE file (no duplication)
//!
//! The card-A degenerate witnesses (`behav_paint_gradient_degenerate_no_panic`,
//! `prop_paint_gradient_totality`) already drive the CACHED fill path
//! (`fill_rect`/`fill_circle` → `build_fill_paint_with_cache` →
//! `apply_paint_source_with_cache`). They never exercise the NON-cached
//! `apply_paint_source` gradient arms, which live behind the public
//! `stroke_*` entry points (`stroke_rect`/`stroke_rrect`/`stroke_path` →
//! `build_stroke_paint` → `apply_paint_source`). The two paths are
//! INTENTIONALLY divergent for empty stops (both fall back to the base
//! color, but through different code), and that divergence must be
//! witnessed so it is not later mistaken for a bug.
//!
//! `gradient_cache_epsilon_match` pins only the LINEAR `from_linear` key.
//! `gradient_cache_behavioral_hit_miss` drives `get_or_build` with a
//! hand-rolled shader, never through the real `build_fill_paint_with_cache`
//! painter entry. This file adds: the RADIAL key epsilon (the `from_radial`
//! analog), the `quantize_pos`/`(pos*1000.0)` bucket boundaries asserted via
//! observable key equality, and the painter-level hit/miss counter that
//! proves the production `fill_*` arm actually populates + re-hits the cache.
//!
//! # Doctrine — band-aid-immune BEHAVIORAL assertions
//!
//! Pixel readback (`read_pixels`, `Unpremul`) for the render arms; observable
//! `GradientKey` equality/inequality for the quantization arms; live
//! `painter.gradient_cache().{hit,miss}_count()` for the cache-counter arm.
//! No source-string greps anywhere.
//!
//! Run (single named target only):
//! ```text
//! cargo test -p openapp-paint --features __test-support \
//!     --test behav_paint_gradient_convert_coverage
//! ```

#![forbid(unsafe_code)]

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{
    Color, GradientCache, GradientKey, Image, ImagePaint, LinearGradient, Paint, Painter,
    RadialGradient,
};
use skia_safe::{surfaces, ImageInfo};

const W: i32 = 64;
const H: i32 = 64;

/// Allocate a fresh raster surface pre-cleared to FULLY TRANSPARENT so the
/// only non-transparent pixels are the ones the `Painter` call paints.
fn transparent_surface() -> skia_safe::Surface {
    let info = ImageInfo::new_n32_premul((W, H), None);
    let mut surface = surfaces::raster(&info, None, None).expect("alloc raster surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(0x00, 0x00, 0x00, 0x00));
    surface
}

/// Read a surface back as canonical RGBA8 (`[R, G, B, A]` per pixel,
/// `W * 4`-byte rows), `Unpremul` so the alpha byte is literal coverage.
fn read_rgba(surface: &mut skia_safe::Surface) -> Vec<u8> {
    let row_bytes = (W as usize) * 4;
    let mut rgba = vec![0u8; (H as usize) * row_bytes];
    let info = skia_safe::ImageInfo::new(
        (W, H),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    let ok = surface.read_pixels(&info, &mut rgba, row_bytes, (0, 0));
    assert!(ok, "read_pixels failed for {W}x{H}");
    rgba
}

/// RGB at surface pixel `(x, y)`.
fn rgb_at(rgba: &[u8], x: i32, y: i32) -> [u8; 3] {
    let idx = ((y * W + x) as usize) * 4;
    [rgba[idx], rgba[idx + 1], rgba[idx + 2]]
}

/// RGBA at surface pixel `(x, y)`.
fn rgba_at(rgba: &[u8], x: i32, y: i32) -> [u8; 4] {
    let idx = ((y * W + x) as usize) * 4;
    [rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3]]
}

// =====================================================================
// PART 1 — the NON-cached `apply_paint_source` gradient arms.
//
// `stroke_rect`/`stroke_path` → `build_stroke_paint` → `apply_paint_source`
// (paint_convert.rs:95-148). Distinct production code from the cached
// `apply_paint_source_with_cache` the card-A witnesses cover.
// =====================================================================

/// A horizontal band stroke whose TOP edge runs along y=`y_line` from
/// x=4..60. The default stroke is 1px butt-miter (`build_stroke_paint`
/// passes `None`), so the gradient renders on the 1px-thick rect outline.
const STROKE_RECT: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(4.0, 8.0),
    size: Size {
        width: 56.0,
        height: 48.0,
    },
};

// ── P1: NON-cached LINEAR empty-stops falls back to the base color ─────
//
// Drives `apply_paint_source`'s LinearGradient arm (the `positions_slice`
// `None` branch + `set_shader(None)` fallback) — NOT the cached sibling.
// Post-fix: no panic; a `None` shader leaves the SkPaint base color
// (opaque black), so the stroke outline reads opaque black.
#[test]
fn noncached_empty_stops_linear_stroke_falls_back_to_base_color() {
    let paint = Paint::LinearGradient(
        // degenerate: empty stops → Skia None.
        LinearGradient::new(
            openapp_geo::space::Point::new(4.0, 8.0),
            openapp_geo::space::Point::new(60.0, 8.0),
            vec![],
        ),
    );
    let surface = transparent_surface();
    let mut painter = build_test_painter(surface);
    painter.stroke_rect(STROKE_RECT, &paint, &openapp_paint::Stroke::default());
    let mut surface = drain_test_painter(painter).expect("test-mode painter must yield surface");
    let rgba = read_rgba(&mut surface);

    // Sample a pixel ON the top stroke line (y≈8, x=32). The 1px stroke
    // straddles the integer edge; AA may soften it, so we look for an
    // opaque-ish black pixel along the top edge band (y in 7..=9).
    let mut found_opaque_black = false;
    for y in 7..=9 {
        for x in 10..=50 {
            let [r, g, b, a] = rgba_at(&rgba, x, y);
            if a > 0x40 {
                // Painted coverage here must be the BLACK base color (a None
                // shader leaves the constructor color), NOT a gradient sweep.
                assert!(
                    r == 0 && g == 0 && b == 0,
                    "non-cached empty-stops linear must fall back to the BLACK \
                     base color on covered pixels; got rgba=\
                     [{r:#04x},{g:#04x},{b:#04x},{a:#04x}] at ({x},{y})"
                );
                found_opaque_black = true;
            }
        }
    }
    assert!(
        found_opaque_black,
        "non-cached empty-stops linear stroke must actually DRAW the opaque \
         base-color fallback (some covered pixel along the top edge)"
    );
}

// ── P1: NON-cached RADIAL empty-stops falls back to the base color ─────
#[test]
fn noncached_empty_stops_radial_stroke_falls_back_to_base_color() {
    let paint = Paint::RadialGradient(
        // degenerate: empty stops → Skia None.
        RadialGradient::new(openapp_geo::space::Point::new(32.0, 32.0), 24.0, vec![]),
    );
    let surface = transparent_surface();
    let mut painter = build_test_painter(surface);
    painter.stroke_rect(STROKE_RECT, &paint, &openapp_paint::Stroke::default());
    let mut surface = drain_test_painter(painter).expect("test-mode painter must yield surface");
    let rgba = read_rgba(&mut surface);

    let mut found_opaque_black = false;
    for y in 7..=9 {
        for x in 10..=50 {
            let [r, g, b, a] = rgba_at(&rgba, x, y);
            if a > 0x40 {
                assert!(
                    r == 0 && g == 0 && b == 0,
                    "non-cached empty-stops radial must fall back to the BLACK \
                     base color; got rgba=[{r:#04x},{g:#04x},{b:#04x},{a:#04x}] \
                     at ({x},{y})"
                );
                found_opaque_black = true;
            }
        }
    }
    assert!(
        found_opaque_black,
        "non-cached empty-stops radial stroke must DRAW the opaque base-color \
         fallback"
    );
}

// ── Happy-path floor: NON-cached 2-stop LINEAR renders a real sweep ────
//
// Guards `apply_paint_source`'s LinearGradient arm against regressing a
// valid gradient into a flat fallback. The top stroke edge runs red→blue
// left→right; the left band must be red-dominant, the right blue-dominant.
#[test]
fn noncached_two_stop_linear_stroke_renders_color_sweep() {
    let paint = Paint::LinearGradient(LinearGradient::new(
        openapp_geo::space::Point::new(4.0, 8.0),
        openapp_geo::space::Point::new(60.0, 8.0),
        vec![
            (0.0, Color::rgba(255, 0, 0, 255)),
            (1.0, Color::rgba(0, 0, 255, 255)),
        ],
    ));
    let surface = transparent_surface();
    let mut painter = build_test_painter(surface);
    painter.stroke_rect(STROKE_RECT, &paint, &openapp_paint::Stroke::default());
    let mut surface = drain_test_painter(painter).expect("test-mode painter must yield surface");
    let rgba = read_rgba(&mut surface);

    // Pick the most-opaque pixel in a small column window near the left
    // and the right of the top stroke edge (robust to 1px AA jitter).
    let left = dominant_edge_rgb(&rgba, 8, 14);
    let right = dominant_edge_rgb(&rgba, 50, 56);
    assert!(
        left[0] > left[2],
        "non-cached 2-stop linear sweep: left edge must be red-dominant (R>B); \
         got rgb=[{:#04x},{:#04x},{:#04x}] — a flat fallback would NOT vary by x",
        left[0],
        left[1],
        left[2]
    );
    assert!(
        right[2] > right[0],
        "non-cached 2-stop linear sweep: right edge must be blue-dominant (B>R); \
         got rgb=[{:#04x},{:#04x},{:#04x}]",
        right[0],
        right[1],
        right[2]
    );
    assert!(
        left != right,
        "non-cached 2-stop linear must render a SWEEP (distinct L vs R), not a \
         flat fallback. left={left:?} right={right:?}"
    );
}

/// Return the RGB of the most-opaque pixel found in the top-edge band
/// (y in 7..=9) across x in `x0..=x1`. The 1px AA stroke may land on
/// any of those rows; the most-opaque sample is the truest gradient color.
fn dominant_edge_rgb(rgba: &[u8], x0: i32, x1: i32) -> [u8; 3] {
    let mut best = [0u8; 3];
    let mut best_a = 0u8;
    for y in 7..=9 {
        for x in x0..=x1 {
            let [r, g, b, a] = rgba_at(rgba, x, y);
            if a > best_a {
                best_a = a;
                best = [r, g, b];
            }
        }
    }
    assert!(
        best_a > 0x20,
        "expected a covered (opaque-ish) stroke pixel in x={x0}..={x1}; \
         the stroke must have drawn there"
    );
    best
}

// =====================================================================
// PART 2 — `GradientKey::from_radial` epsilon / quantization.
//
// The radial analog of the existing linear `from_linear` epsilon test.
// `from_radial` quantizes (center.x, center.y, radius) to 0.5px buckets
// via `quantize_pos` = `(p * 2.0).round() as i32`.
// =====================================================================

fn radial(cx: f32, cy: f32, radius: f32) -> RadialGradient {
    RadialGradient::new(
        openapp_geo::space::Point::new(cx, cy),
        radius,
        vec![
            (0.0, Color::rgba(255, 0, 0, 255)),
            (1.0, Color::rgba(0, 0, 255, 255)),
        ],
    )
}

// SEAM-TEST-TAXONOMY: cell=D6×L4; kind=ship-gate; mechanism=gradient-key-radial-epsilon
#[test]
fn radial_sub_half_pixel_center_drift_hits_same_key() {
    // center.x 50.0 → bucket 100; 50.2 → bucket 100 (within 0.5px).
    let a = radial(50.0, 50.0, 24.0);
    let b = radial(50.2, 50.0, 24.0);
    assert_eq!(
        GradientKey::from_radial(&a),
        GradientKey::from_radial(&b),
        "radial center sub-0.5px drift must hit the SAME key (0.5px epsilon)"
    );
}

// SEAM-TEST-TAXONOMY: cell=D6×L4; kind=ship-gate; mechanism=gradient-key-radial-epsilon
#[test]
fn radial_supra_half_pixel_center_drift_misses() {
    // center.x 50.0 → bucket 100; 50.6 → bucket 101 (outside 0.5px).
    let a = radial(50.0, 50.0, 24.0);
    let c = radial(50.6, 50.0, 24.0);
    assert_ne!(
        GradientKey::from_radial(&a),
        GradientKey::from_radial(&c),
        "radial center 0.6px drift must hit a DIFFERENT key"
    );
}

// SEAM-TEST-TAXONOMY: cell=D6×L4; kind=ship-gate; mechanism=gradient-key-radial-epsilon
#[test]
fn radial_sub_half_pixel_radius_drift_hits_same_key() {
    // radius 24.0 → bucket 48; 24.2 → bucket 48 (within 0.5px).
    let a = radial(50.0, 50.0, 24.0);
    let b = radial(50.0, 50.0, 24.2);
    assert_eq!(
        GradientKey::from_radial(&a),
        GradientKey::from_radial(&b),
        "radial RADIUS sub-0.5px drift must hit the SAME key — the radius is a \
         positional parameter quantized identically to the center coords"
    );
}

// SEAM-TEST-TAXONOMY: cell=D6×L4; kind=ship-gate; mechanism=gradient-key-radial-epsilon
#[test]
fn radial_supra_half_pixel_radius_drift_misses() {
    // radius 24.0 → bucket 48; 24.6 → bucket 49 (outside 0.5px).
    let a = radial(50.0, 50.0, 24.0);
    let c = radial(50.0, 50.0, 24.6);
    assert_ne!(
        GradientKey::from_radial(&a),
        GradientKey::from_radial(&c),
        "radial RADIUS 0.6px drift must hit a DIFFERENT key"
    );
}

// SEAM-TEST-TAXONOMY: cell=D6×L4; kind=ship-gate; mechanism=gradient-key-radial-y-epsilon
#[test]
fn radial_center_y_participates_in_quantization() {
    // Each of the three positional inputs (cx, cy, radius) must independently
    // discriminate. cy is the one the cx/radius tests above hold fixed; pin it.
    let base = radial(50.0, 50.0, 24.0);
    let cy_drift_sub = radial(50.0, 50.2, 24.0); // within 0.5px → same
    let cy_drift_supra = radial(50.0, 50.6, 24.0); // outside 0.5px → different
    assert_eq!(
        GradientKey::from_radial(&base),
        GradientKey::from_radial(&cy_drift_sub),
        "radial center.y sub-0.5px drift must hit the same key"
    );
    assert_ne!(
        GradientKey::from_radial(&base),
        GradientKey::from_radial(&cy_drift_supra),
        "radial center.y 0.6px drift must hit a different key — cy must \
         participate in the quantized key"
    );
}

// =====================================================================
// PART 3 — `quantize_pos` 0.5px bucket boundary + the `(pos*1000.0)`
// stop bucket, asserted through observable `GradientKey` equality.
//
// `quantize_pos(p) = (p * 2.0).round() as i32`. The bucket boundary sits
// at half-integers of `p` (every 0.5px). We pin the rounding behavior at
// the *.25 and *.75 boundaries (round-half-to-even is irrelevant here —
// 0.5 ± ε resolves cleanly) on FINITE inputs.
// =====================================================================

fn lin_x(end_x: f32) -> LinearGradient {
    LinearGradient::new(
        openapp_geo::space::Point::new(0.0, 0.0),
        openapp_geo::space::Point::new(end_x, 0.0),
        vec![
            (0.0, Color::rgba(255, 0, 0, 255)),
            (1.0, Color::rgba(0, 0, 255, 255)),
        ],
    )
}

// SEAM-TEST-TAXONOMY: cell=D6×L4; kind=ship-gate; mechanism=quantize-pos-bucket-boundary
#[test]
fn quantize_pos_buckets_within_half_pixel_window_collapse() {
    // The bucket for p=100.0 is round(200.0)=200. Every p in
    // (99.75, 100.25) rounds to the same 200 bucket → same key.
    let center = GradientKey::from_linear(&lin_x(100.0));
    for &p in &[99.76_f32, 99.9, 100.0, 100.1, 100.24] {
        assert_eq!(
            center,
            GradientKey::from_linear(&lin_x(p)),
            "p={p} is inside the 0.5px window around 100.0 → must collapse to \
             the SAME quantized bucket (round(p*2)=200)"
        );
    }
}

// SEAM-TEST-TAXONOMY: cell=D6×L4; kind=ship-gate; mechanism=quantize-pos-bucket-boundary
#[test]
fn quantize_pos_crossing_a_half_pixel_boundary_changes_the_bucket() {
    // 100.24 → round(200.48)=200; 100.26 → round(200.52)=201. Crossing the
    // 100.25 half-window edge flips the bucket → different key.
    let inside = GradientKey::from_linear(&lin_x(100.24));
    let outside = GradientKey::from_linear(&lin_x(100.26));
    assert_ne!(
        inside, outside,
        "crossing the 0.5px bucket boundary (100.24 vs 100.26 → buckets 200 vs \
         201) must produce DISTINCT keys"
    );
}

// SEAM-TEST-TAXONOMY: cell=D6×L4; kind=ship-gate; mechanism=stop-position-milli-bucket
#[test]
fn stop_position_milli_bucket_collapses_sub_milli_drift() {
    // Stop positions are bucketed as `(pos * 1000.0).round() as i32` in
    // `GradientKey::build`. 0.5000 → bucket 500; 0.50004 → round(500.04)=500
    // (same); 0.5009 → round(500.9)=501 (different). The positional endpoints
    // are held identical so ONLY the stop-position bucket varies.
    let make = |p0: f32| {
        LinearGradient::new(
            openapp_geo::space::Point::new(0.0, 0.0),
            openapp_geo::space::Point::new(100.0, 0.0),
            vec![
                (p0, Color::rgba(255, 0, 0, 255)),
                (1.0, Color::rgba(0, 0, 255, 255)),
            ],
        )
    };
    let base = GradientKey::from_linear(&make(0.5000));
    let same = GradientKey::from_linear(&make(0.50004)); // round(500.04)=500
    let diff = GradientKey::from_linear(&make(0.5009)); // round(500.9)=501
    assert_eq!(
        base, same,
        "stop position drift below the milli-bucket (0.5000 vs 0.50004 → both \
         bucket 500) must collapse to the SAME key"
    );
    assert_ne!(
        base, diff,
        "stop position crossing a milli-bucket (0.5000 → 500 vs 0.5009 → 501) \
         must produce a DIFFERENT key"
    );
}

// =====================================================================
// PART 4 — live hit/miss counter through the production
// `build_fill_paint_with_cache` painter entry, plus a real rendered sweep.
//
// Drives `fill_rect`/`fill_circle` (the production cached arm) on a SINGLE
// painter and reads `painter.gradient_cache().{hit,miss}_count()` between
// draws. This is the painter-level (not hand-rolled-builder) cache proof.
// =====================================================================

#[test]
fn cached_fill_rect_linear_first_miss_then_hit_and_renders_sweep() {
    let paint = Paint::LinearGradient(LinearGradient::new(
        openapp_geo::space::Point::new(8.0, 32.0),
        openapp_geo::space::Point::new(56.0, 32.0),
        vec![
            (0.0, Color::rgba(255, 0, 0, 255)),
            (1.0, Color::rgba(0, 0, 255, 255)),
        ],
    ));
    // A quarter pixel off the grid: an opaque gradient on whole pixels is
    // written directly and never asks the shader cache.
    let fill = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(8.0, 8.25),
        size: Size {
            width: 48.0,
            height: 48.0,
        },
    };
    let surface = transparent_surface();
    let mut painter = build_test_painter(surface);

    // Cold cache.
    assert_eq!(painter.gradient_cache().hit_count(), 0);
    assert_eq!(painter.gradient_cache().miss_count(), 0);

    // First draw — cache MISS (cold), shader built + inserted.
    painter.fill_rect(fill, &paint);
    assert_eq!(
        painter.gradient_cache().miss_count(),
        1,
        "first gradient fill_rect through the production cached arm must record \
         exactly one MISS"
    );
    assert_eq!(
        painter.gradient_cache().hit_count(),
        0,
        "first gradient fill must NOT record a hit"
    );

    // Second draw — SAME paint params → SAME key → cache HIT (shader reused).
    painter.fill_rect(fill, &paint);
    assert_eq!(
        painter.gradient_cache().hit_count(),
        1,
        "a second fill_rect with identical gradient params must record exactly \
         one HIT (the shader is reused, not rebuilt)"
    );
    assert_eq!(
        painter.gradient_cache().miss_count(),
        1,
        "the second (identical) fill must not add a miss"
    );

    // Pixel proof: the gradient actually rendered a red→blue sweep (not a
    // flat fallback), so the cache hit serves a REAL shader.
    let mut surface = drain_test_painter(painter).expect("test-mode painter must yield surface");
    let rgba = read_rgba(&mut surface);
    let left = rgb_at(&rgba, 12, 32);
    let right = rgb_at(&rgba, 52, 32);
    assert!(
        left[0] > left[2],
        "cached linear sweep left must be red-dominant; got {left:?}"
    );
    assert!(
        right[2] > right[0],
        "cached linear sweep right must be blue-dominant; got {right:?}"
    );
    assert_ne!(
        left, right,
        "cached linear must render a SWEEP, not a flat fallback"
    );
}

#[test]
fn cached_fill_circle_radial_first_miss_then_hit_and_renders_gradient() {
    let paint = Paint::RadialGradient(RadialGradient::new(
        openapp_geo::space::Point::new(32.0, 32.0),
        24.0,
        vec![
            (0.0, Color::rgba(255, 255, 0, 255)), // yellow core
            (1.0, Color::rgba(0, 64, 255, 255)),  // blue rim
        ],
    ));
    let surface = transparent_surface();
    let mut painter = build_test_painter(surface);

    painter.fill_circle(openapp_geo::space::Point::new(32.0, 32.0), 24.0, &paint);
    assert_eq!(
        painter.gradient_cache().miss_count(),
        1,
        "first radial fill_circle must record one MISS"
    );

    painter.fill_circle(openapp_geo::space::Point::new(32.0, 32.0), 24.0, &paint);
    assert_eq!(
        painter.gradient_cache().hit_count(),
        1,
        "second identical radial fill_circle must record one HIT (same key, \
         shader reused)"
    );
    assert_eq!(painter.gradient_cache().miss_count(), 1);

    let mut surface = drain_test_painter(painter).expect("test-mode painter must yield surface");
    let rgba = read_rgba(&mut surface);
    let center = rgb_at(&rgba, 32, 32);
    let rim = rgb_at(&rgba, 52, 32);
    assert!(
        center[0] > 128 && center[1] > 128,
        "radial center must be near the yellow core (R,G high); got {center:?}"
    );
    assert!(
        rim[2] > center[2],
        "radial rim must be bluer than the center (a real gradient via the \
         cached arm); center_b={} rim_b={}",
        center[2],
        rim[2]
    );
}

// A DIFFERENT-key second draw must MISS, proving the painter feeds a real
// content-derived key into the cache (not a constant). Two gradients that
// differ ONLY in their stop colors must both miss.
#[test]
fn cached_fill_distinct_gradients_both_miss_no_false_hit() {
    let red_blue = Paint::LinearGradient(LinearGradient::new(
        openapp_geo::space::Point::new(8.0, 32.0),
        openapp_geo::space::Point::new(56.0, 32.0),
        vec![
            (0.0, Color::rgba(255, 0, 0, 255)),
            (1.0, Color::rgba(0, 0, 255, 255)),
        ],
    ));
    let green_white = Paint::LinearGradient(LinearGradient::new(
        openapp_geo::space::Point::new(8.0, 32.0),
        openapp_geo::space::Point::new(56.0, 32.0),
        vec![
            (0.0, Color::rgba(0, 255, 0, 255)),
            (1.0, Color::rgba(255, 255, 255, 255)),
        ],
    ));
    // A quarter pixel off the grid: an opaque gradient on whole pixels is
    // written directly and never asks the shader cache.
    let fill = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(8.0, 8.25),
        size: Size {
            width: 48.0,
            height: 48.0,
        },
    };
    let surface = transparent_surface();
    let mut painter = build_test_painter(surface);

    painter.fill_rect(fill, &red_blue);
    painter.fill_rect(fill, &green_white);
    assert_eq!(
        painter.gradient_cache().miss_count(),
        2,
        "two gradients differing in stop colors must produce two DISTINCT keys \
         → two misses (a constant-key bug would make the second a false HIT)"
    );
    assert_eq!(
        painter.gradient_cache().hit_count(),
        0,
        "distinct gradients must never falsely hit the cache"
    );

    let _ = drain_test_painter(painter);
}

// =====================================================================
// PART 5 — the NON-gradient arms of BOTH `apply_paint_source` (non-cached,
// via stroke) and `apply_paint_source_with_cache` (cached, via fill).
//
// These arms (Solid + Image) are the fall-through siblings of the gradient
// arms in the SAME match statements; pinning them proves the gradient fix
// did not perturb the neighbors and closes the per-arm coverage.
// =====================================================================

/// A solid-fill stroke must paint the solid color (NON-cached
/// `apply_paint_source::Solid` arm). Magenta is distinct from every other
/// fixture so a wrong arm is observable.
#[test]
fn noncached_solid_stroke_paints_solid_color() {
    let paint = Paint::Solid(Color::rgba(255, 0, 255, 255));
    let surface = transparent_surface();
    let mut painter = build_test_painter(surface);
    painter.stroke_rect(STROKE_RECT, &paint, &openapp_paint::Stroke::default());
    let mut surface = drain_test_painter(painter).expect("test-mode painter must yield surface");
    let rgba = read_rgba(&mut surface);
    let edge = dominant_edge_rgb(&rgba, 20, 44);
    assert!(
        edge[0] > 128 && edge[2] > 128 && edge[1] < 128,
        "non-cached solid stroke must paint MAGENTA (R,B high, G low); got {edge:?}"
    );
}

/// A non-cached RADIAL with NON-EMPTY stops drives the
/// `positions_slice = Some(&positions)` branch (paint_convert.rs:125) of
/// `apply_paint_source`'s RadialGradient arm — the branch the empty-stops
/// arm skips. We only assert it draws covered (opaque-ish) pixels: the
/// non-empty-positions path executed without panic and rendered.
#[test]
fn noncached_radial_with_stops_drives_positions_some_branch() {
    let paint = Paint::RadialGradient(RadialGradient::new(
        openapp_geo::space::Point::new(32.0, 8.0),
        30.0,
        vec![
            (0.0, Color::rgba(255, 255, 0, 255)),
            (1.0, Color::rgba(0, 0, 255, 255)),
        ],
    ));
    let surface = transparent_surface();
    let mut painter = build_test_painter(surface);
    painter.stroke_rect(STROKE_RECT, &paint, &openapp_paint::Stroke::default());
    let mut surface = drain_test_painter(painter).expect("test-mode painter must yield surface");
    let rgba = read_rgba(&mut surface);
    let edge = dominant_edge_rgb(&rgba, 8, 56);
    // The center sits at x=32; the sampled top-edge band runs x=8..56, so the
    // dominant covered pixel is well off-center radially → near the BLUE rim
    // stop (0,0,255). The load-bearing assertion: it rendered a real gradient
    // color (blue-dominant), NOT the black base-color fallback (which would be
    // r==g==b==0 from a None shader). That proves the non-empty-stops
    // `Some(&positions)` branch built + bound a real shader.
    assert!(
        edge[2] > 128 && edge[2] > edge[0] && edge[2] > edge[1],
        "non-cached radial with non-empty stops must render a real BLUE-rim \
         gradient color on the off-center edge, not the black base-color \
         fallback; got {edge:?}"
    );
}

/// The NON-cached Image arm (`apply_paint_source::Image`) with a
/// no-backing image (`Image::new_empty()` → `skia == None`) falls back to
/// the documented opaque white (`image_fill_shader` returns `None`, §D4).
/// Strokes carry no fill geometry, so `build_stroke_paint` passes
/// `dest = None` and image strokes never map an image onto the stroke
/// (§D2); combined with the absent backing this yields white edges.
#[test]
fn noncached_image_stroke_no_backing_falls_back_to_white() {
    let paint = Paint::Image(ImagePaint::new(Image::new_empty()));
    let surface = transparent_surface();
    let mut painter = build_test_painter(surface);
    painter.stroke_rect(STROKE_RECT, &paint, &openapp_paint::Stroke::default());
    let mut surface = drain_test_painter(painter).expect("test-mode painter must yield surface");
    let rgba = read_rgba(&mut surface);
    let edge = dominant_edge_rgb(&rgba, 20, 44);
    assert!(
        edge[0] > 200 && edge[1] > 200 && edge[2] > 200,
        "a no-backing (`skia == None`) image stroke must fall back to opaque \
         WHITE (§D4; R,G,B all high); got {edge:?}"
    );
}

/// The CACHED Solid arm (`apply_paint_source_with_cache::Solid`,
/// paint_convert.rs:229-231) renders the solid color AND must NOT touch the
/// gradient cache (a solid paint is not a gradient).
#[test]
fn cached_solid_fill_paints_color_and_does_not_touch_gradient_cache() {
    let paint = Paint::Solid(Color::rgba(0, 200, 0, 255));
    let fill = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(8.0, 8.0),
        size: Size {
            width: 48.0,
            height: 48.0,
        },
    };
    let surface = transparent_surface();
    let mut painter = build_test_painter(surface);
    painter.fill_rect(fill, &paint);
    // A solid fill goes through the cached builder's Solid arm, which sets a
    // color and never consults the gradient cache — both counters stay 0.
    assert_eq!(
        painter.gradient_cache().hit_count(),
        0,
        "a solid fill must not record a gradient-cache hit"
    );
    assert_eq!(
        painter.gradient_cache().miss_count(),
        0,
        "a solid fill must not record a gradient-cache miss"
    );
    let mut surface = drain_test_painter(painter).expect("test-mode painter must yield surface");
    let rgba = read_rgba(&mut surface);
    let [r, g, b, a] = rgba_at(&rgba, 32, 32);
    assert_eq!(a, 0xFF, "solid fill center must be opaque; got a={a:#04x}");
    assert!(
        g > 128 && r < 64 && b < 64,
        "cached solid fill must paint GREEN; got rgba=\
         [{r:#04x},{g:#04x},{b:#04x},{a:#04x}]"
    );
}

/// The CACHED Image arm (`apply_paint_source_with_cache::Image`) with an
/// image that has NO decoded backing (`Image::new_empty()` →
/// `skia == None`) falls back to the documented opaque-white output
/// (paint_convert.rs `image_fill_shader` returns `None`, §D4) through the
/// production `fill_rect` path, and likewise leaves the gradient cache
/// untouched. A DECODED image renders its real pixels instead — pinned by
/// the `image_fill_*` witnesses in `skia/painter.rs`; this arm covers the
/// not-ready fallback the widget layer never lets reach production paint.
#[test]
fn cached_image_fill_no_backing_falls_back_to_white_and_skips_gradient_cache() {
    let paint = Paint::Image(ImagePaint::new(Image::new_empty()));
    let fill = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(8.0, 8.0),
        size: Size {
            width: 48.0,
            height: 48.0,
        },
    };
    let surface = transparent_surface();
    let mut painter = build_test_painter(surface);
    painter.fill_rect(fill, &paint);
    assert_eq!(
        painter.gradient_cache().hit_count() + painter.gradient_cache().miss_count(),
        0,
        "an image fill must not touch the gradient cache"
    );
    let mut surface = drain_test_painter(painter).expect("test-mode painter must yield surface");
    let rgba = read_rgba(&mut surface);
    let [r, g, b, a] = rgba_at(&rgba, 32, 32);
    assert_eq!(
        a, 0xFF,
        "no-backing image fill center must be opaque; got a={a:#04x}"
    );
    assert!(
        r > 200 && g > 200 && b > 200,
        "a no-backing (`skia == None`) image fill must fall back to opaque WHITE \
         (§D4); got rgba=[{r:#04x},{g:#04x},{b:#04x},{a:#04x}]"
    );
}

// =====================================================================
// PART 6 — `Debug for GradientCache` observable shape.
//
// The Debug impl (gradient_cache.rs:259-267) renders the live len /
// capacity / hits / misses. Assert the formatted string reflects the REAL
// counters after a draw — a band-aid Debug that printed constants would
// fail the post-draw field-value checks.
// =====================================================================

#[test]
fn gradient_cache_debug_reflects_live_counters() {
    let mut cache = GradientCache::new(GradientCache::DEFAULT_CAPACITY);
    // Fresh cache: zero everything, the documented capacity.
    let fresh = format!("{cache:?}");
    assert!(
        fresh.contains("GradientCache"),
        "Debug must name the type; got {fresh:?}"
    );
    assert!(
        fresh.contains("capacity: 64"),
        "Debug must surface the real capacity (64); got {fresh:?}"
    );
    assert!(
        fresh.contains("hits: 0") && fresh.contains("misses: 0"),
        "fresh-cache Debug must show zero hits/misses; got {fresh:?}"
    );

    // Drive one miss + one hit through the real builder, then re-check.
    let key = GradientKey::from_linear(&lin_x(100.0));
    let _ = cache.get_or_build_for_test(key.clone(), build_minimal_shader); // miss
    let _ = cache.get_or_build_for_test(key.clone(), build_minimal_shader); // hit
    let after = format!("{cache:?}");
    assert!(
        after.contains("hits: 1") && after.contains("misses: 1"),
        "post-draw Debug must reflect the live counters (1 hit, 1 miss), not \
         constants; got {after:?}"
    );
    assert!(
        after.contains("len: 1"),
        "post-draw Debug must reflect the real entry count (len: 1); got {after:?}"
    );
}

/// A minimal valid two-stop linear `Shader` for the Debug-counter fixture.
/// The cache's behavior — not the shader content — is under test.
fn build_minimal_shader() -> Option<skia_safe::Shader> {
    use skia_safe::{gradient, Color4f, Point as SkPoint, TileMode};
    let colors = [
        Color4f::new(1.0, 0.0, 0.0, 1.0),
        Color4f::new(0.0, 0.0, 1.0, 1.0),
    ];
    let grad_colors = gradient::Colors::new(&colors[..], None, TileMode::Clamp, None);
    let grad = gradient::Gradient::new(grad_colors, gradient::Interpolation::default());
    gradient::shaders::linear_gradient(
        (SkPoint::new(0.0, 0.0), SkPoint::new(100.0, 0.0)),
        &grad,
        None,
    )
}
