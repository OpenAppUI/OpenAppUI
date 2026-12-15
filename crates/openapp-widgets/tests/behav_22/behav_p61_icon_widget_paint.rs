//! BEHAVIORAL witness for phase6.1 p61-12 — the `Icon` DISPLAY WIDGET paint
//! path (card C1b). The band-aid-immune downstream observable for the widget's
//! two §D-C1 contracts, read from REAL painted pixels on a Skia raster surface
//! — NOT a return value, NOT a config getter, NOT source text, NOT a trace
//! proxy:
//!
//! 1. **Draw rect within bounds, at the right scale.** The widget's GENUINE
//!    production `Renderable::paint` (which reads `ctx.scale_factor`, calls the
//!    C1a resource's `rasterized_image(w, h, scale)`, and blits via
//!    `Painter::draw_image`) lays the glyph into a known `bounds` at
//!    `scale_factor = 2.0`. We read the REAL Skia surface back: the
//!    non-transparent painted pixels (the glyph) fall WITHIN the widget's
//!    resolved DEVICE bounds (`bounds × scale`), and the covered linear extent
//!    at `scale = 2.0` is ~2× the extent at `scale = 1.0` — proving the widget
//!    handed the device scale to the resolution-independent resource (a baked
//!    bitmap would carry the SAME extent at both scales).
//!
//! 2. **The widget's ink renders monochrome in the given colour.**
//!    `icon(g).color(RED)` (the `Styled` PROPERTIES axis — card
//!    `lcd-icon-styled` replaced the inherent `.tint(Color)` builder) painted
//!    through the production path produces RED-channel pixels where the SVG
//!    (authored GREEN) had fills — the widget handed its own ink to the
//!    resource's colour ladder; an `Icon::original` resource with no widget
//!    ink preserves the authored green.
//!
//! # Why these are band-aid-immune (REAL pixels, not a proxy)
//!
//! The observable is the actual Skia surface the production `Renderable::paint`
//! drew into, read back pixel-by-pixel via `surface.read_pixels` — the very
//! pixels the runtime would composite. The widget never exposes a "draw rect"
//! or "tint" getter; the assertions read painted output downstream of
//! `Painter::draw_image`. A `paint()` body that ignored `ctx.scale_factor`
//! (e.g. hard-coded `scale = 1.0`) would emit the SAME device extent at both
//! scales → assertion #1's scale-doubling re-REDs. A `paint()` body that did
//! not forward the tint into the resource → the centre pixel stays authored
//! green → assertion #2's red-mask re-REDs.
//!
//! # AP#18 revert-replay (verified by the execution maker)
//!
//! - Replace `ctx.scale_factor` with a literal `1.0` in `Icon::paint` → the
//!   scale-2.0 surface carries the scale-1.0 extent → assertion #1's
//!   `~2× linear extent` re-REDs.
//! - Drop the own-ink rung (`own: self.props.color…` → `own: None`) in
//!   `Icon::paint` (so the widget never hands its ink to the resource) → the
//!   inked centre pixel stays authored → assertion #2's RED-mask re-REDs.
//! - Revert the `src/icon.rs` module / `lib.rs` re-export entirely → the file
//!   does not compile against `openapp_widgets::icon` → both re-RED (and the
//!   source-presence guards re-RED).
//!
//! Run (single named target only — never the whole-crate suite, which carries
//! an intentional RED-spec backlog):
//!
//! ```text
//! export CARGO_TARGET_DIR=$WORKTREE
//! cargo test -p openapp-widgets --test behav_p61_icon_widget_paint
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Icon as IconResource, Paint, Painter};
use openapp_widget::{Renderable, Sizable, Styled, WidgetArena};
use openapp_widgets::{icon, Icon as IconWidget};

/// A single solid-green filled rectangle covering most of a 100×100 viewBox —
/// a known shape with a known authored fill (`#00C800` → green-dominant) so the
/// tint-mask assertion is unambiguous (same fixture as the p61-11 resource
/// behavioral witness, so the widget proof composes with the resource proof).
const GREEN_RECT_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
  <rect x="10" y="10" width="80" height="80" fill="#00C800"/>
</svg>"##;

/// The logical draw box the widget is given.
const GLYPH_W: f32 = 48.0;
const GLYPH_H: f32 = 48.0;
/// The widget's resolved bounds origin (logical points) inside the surface.
const BOUNDS_ORIGIN: openapp_geo::space::Point<openapp_geo::space::Committed> =
    openapp_geo::space::Point::new(16.0, 16.0);

/// Build a fresh green-rect `Icon` RESOURCE (the p61-11 type the widget wraps).
fn green_resource() -> IconResource {
    IconResource::original(GREEN_RECT_SVG).expect("parse green-rect SVG fixture")
}

/// Render `widget` through its REAL production `Renderable::paint` at the given
/// `scale_factor` into a transparent device surface sized to comfortably hold
/// the widget's resolved DEVICE bounds, then return the drained Skia surface.
///
/// The surface is device-sized: the widget paints at `bounds × scale_factor`,
/// so a `scale_factor = 2.0` render of a 48×48-at-(16,16) glyph reaches device
/// coord ~(32 .. 128) — the surface is sized to (200 × scale) to leave margin.
fn render_widget(widget: &IconWidget, scale_factor: f32) -> skia_safe::Surface {
    let logical_extent = 160.0_f32;
    let device_extent = (logical_extent * scale_factor).ceil() as i32;
    let info = skia_safe::ImageInfo::new_n32_premul((device_extent, device_extent), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("test surface");
    // Clear transparent so any non-zero alpha is exactly a pixel the glyph
    // covered — an unambiguous "painted vs not" readback.
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(0, 0, 0, 0));
    // Replicate the PRODUCTION hi-DPI composition: `SkiaPainter::begin_frame`
    // applies `canvas.scale(scale_factor)` once so widget bodies paint in
    // LOGICAL coordinates and the canvas maps them to device pixels
    // (painter.rs:462-467). `for_test` (build_test_painter) keeps the existing
    // canvas matrix, so applying the scale here BEFORE wrapping faithfully
    // reproduces the runtime — the widget's logical `dst` lands at
    // `dst × scale_factor` device pixels, and the resource's device-resolution
    // raster blits 1:1. Without this the scale lever would be invisible.
    if (scale_factor - 1.0).abs() > f32::EPSILON {
        surface.canvas().scale((scale_factor, scale_factor));
    }

    let mut painter = build_test_painter(surface);
    // Touch the painter through its public surface once (mirrors the v22 image
    // ship-gate harness) so the trace counters initialise before the widget
    // paint body runs — a transparent no-op fill at the surface origin.
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 0.0,
                height: 0.0,
            },
        },
        &Paint::Solid(Color::rgba(0, 0, 0, 0)),
    );

    let theme = openapp_style::Theme::light();
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
        &mut painter,
        &theme,
        scale_factor,
        widget_id,
        &arena,
    );

    // The widget's RESOLVED logical bounds (the runtime would hand this from the
    // layout solve; an icon with an explicit `.size` resolves to that box).
    let bounds = openapp_geo::space::Rect {
        origin: BOUNDS_ORIGIN,
        size: Size {
            width: GLYPH_W,
            height: GLYPH_H,
        },
    };
    widget.paint(&mut ctx, bounds);

    drain_test_painter(painter).expect("test-mode painter yields surface")
}

/// Canonical platform-independent RGBA8888/Unpremul ImageInfo for `w × h` — the
/// readback layout the p61-11 resource witness uses (`[R, G, B, A]` per pixel
/// regardless of the surface's native kN32 byte order, which differs by arch).
/// Reading back through this explicit info avoids the BGRA-vs-RGBA ambiguity a
/// native-n32 readback carries (a red-vs-green assertion exposes that ambiguity
/// where a symmetric magenta one would not).
fn canonical_rgba_info(w: i32, h: i32) -> skia_safe::ImageInfo {
    skia_safe::ImageInfo::new(
        (w, h),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    )
}

/// Read a single pixel back as canonical RGBA `(R, G, B, A)`.
fn read_pixel(surface: &mut skia_safe::Surface, x: i32, y: i32) -> (u8, u8, u8, u8) {
    let info = canonical_rgba_info(1, 1);
    let mut buf = [0u8; 4];
    let ok = surface.read_pixels(&info, &mut buf, 4, (x, y));
    assert!(ok, "read_pixels failed at ({x},{y})");
    (buf[0], buf[1], buf[2], buf[3])
}

/// Whole-surface non-transparent bounding box in DEVICE pixels (min_x, min_y,
/// max_x, max_y), or `None` when nothing was painted.
fn covered_bbox(
    surface: &mut skia_safe::Surface,
    device_extent: i32,
) -> Option<(i32, i32, i32, i32)> {
    let w = device_extent;
    let h = device_extent;
    let info = canonical_rgba_info(w, h);
    let row_bytes = (w as usize) * 4;
    let mut buf = vec![0u8; (h as usize) * row_bytes];
    let ok = surface.read_pixels(&info, &mut buf, row_bytes, (0, 0));
    assert!(ok, "whole-surface read_pixels failed");
    let mut min_x = i32::MAX;
    let mut min_y = i32::MAX;
    let mut max_x = -1;
    let mut max_y = -1;
    let mut any = false;
    for y in 0..h {
        for x in 0..w {
            let i = (y as usize) * row_bytes + (x as usize) * 4;
            // n32 premul: alpha is byte 3 regardless of RGB order.
            if buf[i + 3] != 0 {
                any = true;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    any.then_some((min_x, min_y, max_x, max_y))
}

// ── (1) Draw rect within bounds, at the right scale. ────────────────────────

#[test]
fn glyph_paints_within_resolved_device_bounds_and_tracks_scale() {
    let widget1 = icon(green_resource()).width(GLYPH_W).height(GLYPH_H);
    let widget2 = icon(green_resource()).width(GLYPH_W).height(GLYPH_H);

    // --- scale 1.0 ---
    let dev1 = (160.0_f32 * 1.0).ceil() as i32;
    let mut surf1 = render_widget(&widget1, 1.0);
    let bbox1 = covered_bbox(&mut surf1, dev1).expect("glyph painted SOMETHING at scale 1.0");

    // --- scale 2.0 ---
    let dev2 = (160.0_f32 * 2.0).ceil() as i32;
    let mut surf2 = render_widget(&widget2, 2.0);
    let bbox2 = covered_bbox(&mut surf2, dev2).expect("glyph painted SOMETHING at scale 2.0");

    // (a) The painted glyph lands WITHIN the widget's resolved DEVICE bounds at
    //     each scale (origin (16,16) + 48×48, scaled). The draw rect must not
    //     escape the widget's box.
    for (scale, (lx, ty, rx, by)) in [(1.0_f32, bbox1), (2.0_f32, bbox2)] {
        let dev_left = (BOUNDS_ORIGIN.x * scale).floor() as i32;
        let dev_top = (BOUNDS_ORIGIN.y * scale).floor() as i32;
        let dev_right = ((BOUNDS_ORIGIN.x + GLYPH_W) * scale).ceil() as i32;
        let dev_bottom = ((BOUNDS_ORIGIN.y + GLYPH_H) * scale).ceil() as i32;
        // Allow 1px AA slack on each edge.
        assert!(
            lx >= dev_left - 1 && ty >= dev_top - 1 && rx <= dev_right + 1 && by <= dev_bottom + 1,
            "scale {scale}: painted glyph bbox ({lx},{ty},{rx},{by}) must fall within the \
             resolved device bounds ({dev_left},{dev_top},{dev_right},{dev_bottom})"
        );
    }

    // (b) Resolution-independence: the covered LINEAR extent at scale 2.0 must
    //     be ~2× the extent at scale 1.0 — proving the widget handed
    //     `ctx.scale_factor` to the resource (a scale-ignoring paint would carry
    //     the SAME extent at both scales). This is the band-aid that AP#18
    //     re-REDs by hard-coding `scale = 1.0`.
    let lin1 = (bbox1.2 - bbox1.0) as f64;
    let lin2 = (bbox2.2 - bbox2.0) as f64;
    assert!(lin1 > 0.0 && lin2 > 0.0, "non-degenerate covered extents");
    let ratio = lin2 / lin1;
    assert!(
        (1.7..=2.3).contains(&ratio),
        "the widget must hand ctx.scale_factor to the resolution-independent resource: \
         scale-2.0 covered linear extent must be ~2× scale-1.0 (lin1={lin1}, lin2={lin2}, \
         ratio={ratio:.3})"
    );

    // (c) The glyph's device ORIGIN doubles between scales too (a real device
    //     position, not just an extent) — the draw rect is positioned at
    //     `bounds.origin × scale`.
    assert!(
        (bbox2.0 as i64 - 2 * bbox1.0 as i64).abs() <= 3,
        "scale-2.0 left device edge must be ~2× scale-1.0 (lx1={}, lx2={})",
        bbox1.0,
        bbox2.0
    );
    assert!(
        (bbox2.1 as i64 - 2 * bbox1.1 as i64).abs() <= 3,
        "scale-2.0 top device edge must be ~2× scale-1.0 (ty1={}, ty2={})",
        bbox1.1,
        bbox2.1
    );

    // (d) CRISPNESS — the band-aid-immune resolution-independence proof. The
    //     covered-extent assertions above pass under EITHER a real 2× raster OR
    //     a 1×-baked raster the canvas bilinearly upscales (the canvas scale
    //     matrix stretches the blit either way). What distinguishes them is the
    //     AA-band width at the glyph's edges: a genuine per-(size, scale) raster
    //     is CRISP at scale 2.0 (~1 partial-alpha px per edge); a scale-ignoring
    //     paint hands the resource a 1× device extent → a 48-px raster smeared
    //     across the 96-px device box → ~2 partial-alpha px per edge. A 2-edge
    //     scanline therefore sees ~2 partial-alpha px when crisp vs ~4 when
    //     smeared. AP#18: hard-coding `scale = 1.0` in `Icon::paint` re-REDs this.
    let aa2 = edge_aa_pixel_count(&mut surf2, dev2);
    assert!(
        aa2 <= 2,
        "the widget must hand ctx.scale_factor to the resource so the scale-2.0 raster is \
         CRISP (≤2 partial-alpha px across both vertical edges of the scanline). Got {aa2} — \
         a 1×-baked raster upscaled by the canvas would smear each edge into ≥2 px (≈4 total). \
         This re-REDs if Icon::paint ignores ctx.scale_factor."
    );
}

/// Count the partial-alpha (anti-aliased: `1..=254`) pixels along a horizontal
/// device scanline through the glyph's vertical centre — the width of the AA
/// transition band at the rect's edges.
///
/// This is the band-aid-immune resolution-independence distinguisher: a CRISP
/// per-(size, scale) raster (the production path handing `ctx.scale_factor` to
/// the resource) produces a sharp 1-px AA band at scale 2.0; a 1×-baked raster
/// the canvas then bilinearly UPSCALES (the scale-ignoring band-aid) smears each
/// edge across ≥2 device px — so the partial-alpha count roughly DOUBLES. The
/// covered-extent assertion alone cannot see this (the canvas scale matrix
/// stretches the blit either way); the AA-band width can.
fn edge_aa_pixel_count(surface: &mut skia_safe::Surface, device_extent: i32) -> usize {
    let info = canonical_rgba_info(device_extent, device_extent);
    let row_bytes = (device_extent as usize) * 4;
    let mut buf = vec![0u8; (device_extent as usize) * row_bytes];
    let ok = surface.read_pixels(&info, &mut buf, row_bytes, (0, 0));
    assert!(ok, "scanline read_pixels failed");
    // The bbox's vertical centre, so the scanline crosses both vertical edges
    // of the rect (and no corner rounding).
    let (lx, ty, rx, by) =
        covered_bbox(surface, device_extent).expect("glyph painted for scanline");
    let y = (ty + by) / 2;
    let mut partial = 0usize;
    // Scan a band a few px wider than the covered rect to catch both edges.
    let x0 = (lx - 3).max(0);
    let x1 = (rx + 3).min(device_extent - 1);
    for x in x0..=x1 {
        let i = (y as usize) * row_bytes + (x as usize) * 4;
        let a = buf[i + 3];
        if (1..=254).contains(&a) {
            partial += 1;
        }
    }
    partial
}

// ── (2) The widget's ink renders monochrome in the given colour. ────────────

#[test]
fn tint_propagates_through_widget_to_monochrome_mask() {
    // The centre of the resolved bounds in DEVICE pixels at scale 1.0 — deep
    // inside the filled 80%-of-viewBox rect, away from AA edges.
    let cx = (BOUNDS_ORIGIN.x + GLYPH_W / 2.0) as i32;
    let cy = (BOUNDS_ORIGIN.y + GLYPH_H / 2.0) as i32;

    // --- An `Icon::original` resource, no widget ink: authored GREEN must be
    // PRESERVED at the centre (the cascade's ink never flattens it). ---
    let untinted = icon(green_resource()).width(GLYPH_W).height(GLYPH_H);
    let mut surf_u = render_widget(&untinted, 1.0);
    let (ur, ug, ub, ua) = read_pixel(&mut surf_u, cx, cy);
    assert!(ua > 0, "untinted glyph centre must be opaque (a={ua})");
    assert!(
        ug > 120 && ur < 80,
        "an Original resource must preserve the authored GREEN fill (NOT masked) — \
         centre rgba=({ur},{ug},{ub},{ua}); expected green-dominant"
    );

    // --- Widget ink RED: the centre must render in the ink colour. ---
    let red = Color::rgb(0xFF, 0x00, 0x00);
    let tinted = icon(green_resource())
        .width(GLYPH_W)
        .height(GLYPH_H)
        .color(red);
    let mut surf_t = render_widget(&tinted, 1.0);
    let (tr, tg, tb, ta) = read_pixel(&mut surf_t, cx, cy);
    assert!(ta > 0, "tinted glyph centre must be opaque (a={ta})");
    assert!(
        tr > 120 && tg < 80,
        "the widget must hand its `.color(RED)` to the resource's monochrome mask — \
         the centre must render RED-dominant (NOT the authored green); \
         centre rgba=({tr},{tg},{tb},{ta})"
    );
}
