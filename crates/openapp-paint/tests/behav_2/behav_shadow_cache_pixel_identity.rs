//! **GAPS G73 — the cached shadow raster is byte-identical to a fresh blur.**
//!
//! The G73 fix rasterizes a drop shadow once into an offscreen device-
//! resolution layer and blits it on subsequent paints. This witness proves
//! the blit reproduces the EXACT pixels a direct `draw_shadow` would — not a
//! blurry resample, not a mis-registered halo. It renders one surface through
//! the UNCACHED direct path (`draw_shadow_uncached_for_test`) and another
//! through the production cached `Painter::draw_shadow`, then asserts the two
//! readbacks are byte-for-byte equal.
//!
//! Three arms cover the load-bearing correctness dimensions the card names:
//!
//!   * a plain rectangle with a blurred, offset shadow;
//!   * a ROUNDED-CORNER box with positive SPREAD (the morphology-input +
//!     rounded-silhouette path);
//!   * a 2× (Retina) scale — the raster is built at device resolution and
//!     the key includes scale, so a scaled frame reproduces it 1:1.
//!
//! # Load-bearing mutation (AP#18)
//!
//! Drop the `translate(-out_origin)` step in `build_shadow_raster` (or the
//! `-bounds` normalize, or divide the blit size by the wrong factor): the
//! cached halo shifts / rescales and every arm's byte-equality goes RED. The
//! direct reference is unaffected, so the witness pins the offscreen render +
//! blit geometry, not a tautology.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Painter, Path, Shadow};
use skia_safe::{surfaces, ImageInfo};

/// Allocate a transparent raster surface of `w × h` DEVICE px, optionally
/// pre-scaling its canvas by `scale` (so the test painter renders at that
/// HiDPI factor, exactly as `begin_frame` would).
fn transparent_surface(w: i32, h: i32, scale: f32) -> skia_safe::Surface {
    let info = ImageInfo::new_n32_premul((w, h), None);
    let mut surface = surfaces::raster(&info, None, None).expect("alloc raster surface");
    let canvas = surface.canvas();
    canvas.clear(skia_safe::Color::from_argb(0x00, 0x00, 0x00, 0x00));
    if (scale - 1.0).abs() > f32::EPSILON {
        canvas.scale((scale, scale));
    }
    surface
}

fn read_rgba(surface: &mut skia_safe::Surface, w: i32, h: i32) -> Vec<u8> {
    let row_bytes = (w as usize) * 4;
    let mut rgba = vec![0u8; (h as usize) * row_bytes];
    let info = skia_safe::ImageInfo::new(
        (w, h),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    let ok = surface.read_pixels(&info, &mut rgba, row_bytes, (0, 0));
    assert!(ok, "read_pixels failed for {w}x{h}");
    rgba
}

/// Render `shadow` over `path` through the UNCACHED direct path and return
/// the RGBA readback.
fn render_direct(w: i32, h: i32, scale: f32, path: &Path, shadow: &Shadow) -> Vec<u8> {
    let mut painter = build_test_painter(transparent_surface(w, h, scale));
    painter.draw_shadow_uncached_for_test(path, shadow);
    let mut surface = drain_test_painter(painter).expect("test painter must yield surface");
    read_rgba(&mut surface, w, h)
}

/// Render `shadow` over `path` through the production CACHED path (a cold
/// cache — this is the MISS that builds the offscreen raster then blits it)
/// and return the RGBA readback.
fn render_cached(w: i32, h: i32, scale: f32, path: &Path, shadow: &Shadow) -> (Vec<u8>, u64) {
    let mut painter = build_test_painter(transparent_surface(w, h, scale));
    painter.draw_shadow(path, shadow);
    let builds = painter.shadow_cache().blur_build_count();
    let mut surface = drain_test_painter(painter).expect("test painter must yield surface");
    (read_rgba(&mut surface, w, h), builds)
}

/// Count non-transparent pixels — a floor guard so a "both blank" pass can't
/// sneak a false-green past the byte-equality assertion.
fn non_blank(rgba: &[u8]) -> usize {
    rgba.chunks_exact(4).filter(|px| px[3] != 0).count()
}

fn assert_identical(w: i32, h: i32, scale: f32, path: &Path, shadow: &Shadow, arm: &str) {
    let direct = render_direct(w, h, scale, path, shadow);
    let (cached, builds) = render_cached(w, h, scale, path, shadow);

    assert_eq!(
        builds, 1,
        "[{arm}] the cached render must have BUILT its raster exactly once \
         (the cold miss) — got {builds}"
    );
    let blank = non_blank(&direct);
    assert!(
        blank >= 500,
        "[{arm}] the direct reference rasterized only {blank} non-transparent \
         px — too few for the byte-equality comparison to be meaningful"
    );
    assert_eq!(
        cached.len(),
        direct.len(),
        "[{arm}] readback length mismatch"
    );
    // Byte-for-byte identity: the cached blit reproduces the fresh blur.
    if cached != direct {
        let diffs = cached
            .chunks_exact(4)
            .zip(direct.chunks_exact(4))
            .filter(|(a, b)| a != b)
            .count();
        panic!(
            "[{arm}] cached shadow raster is NOT byte-identical to a fresh \
             blur: {diffs} of {} pixels differ. The offscreen render or blit \
             geometry is wrong (halo shift / rescale).",
            cached.len() / 4
        );
    }
}

// ── Arm 1: plain rect, blurred + offset shadow, 1× ────────────────────

#[test]
fn plain_rect_blur_offset_identical() {
    let rect = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(60.0, 60.0),
        size: Size {
            width: 80.0,
            height: 40.0,
        },
    };
    let path = Path::rect_for_test(rect);
    let shadow = Shadow::new(
        openapp_geo::space::Point::new(3.0, 4.0),
        6.0,
        Color::rgba(0x00, 0x00, 0x00, 0x80),
    );
    assert_identical(240, 200, 1.0, &path, &shadow, "plain-1x");
}

// ── Arm 2: rounded corners + positive spread, 1× ──────────────────────

#[test]
fn rounded_spread_identical() {
    let rect = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(60.0, 50.0),
        size: Size {
            width: 90.0,
            height: 40.0,
        },
    };
    let path = Path::rounded_rect(rect, 12.0);
    let shadow = Shadow::new(
        openapp_geo::space::Point::new(0.0, 2.0),
        5.0,
        Color::rgba(0x10, 0x20, 0x40, 0x99),
    )
    .with_spread(4.0);
    assert_identical(260, 200, 1.0, &path, &shadow, "rounded-spread-1x");
}

// ── Arm 3: 2× (Retina) scale — the scale is in the key + the raster ───

#[test]
fn retina_scale_identical() {
    // Logical 80×40 box at (40,40); the shadow halo stays clear of the
    // (device) surface edges. Surface is 2× the logical extent.
    let rect = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(40.0, 40.0),
        size: Size {
            width: 80.0,
            height: 40.0,
        },
    };
    let path = Path::rounded_rect(rect, 8.0);
    let shadow = Shadow::new(
        openapp_geo::space::Point::new(0.0, 2.0),
        7.0,
        Color::rgba(0x00, 0x00, 0x00, 0x70),
    );
    // Logical region ~ 160×120; device surface 2× → 320×240.
    assert_identical(320, 240, 2.0, &path, &shadow, "rounded-2x");
}

// ── Arm 4: a box at a sub-pixel position (a centred odd-width popup) ──

#[test]
fn sub_pixel_position_identical() {
    // A phase-0 raster blitted at `x.5` snapped the whole shadow half a pixel
    // one way: a menu panel centred at 144.5 and its RTL mirror cast
    // different halos (conf_w308). The raster is drawn at the box's
    // sub-pixel phase, so every position reproduces the fresh blur.
    for (arm, x, y, scale) in [
        ("half-1x", 60.5, 50.5, 1.0),
        ("quarter-1x", 60.25, 50.75, 1.0),
        ("quarter-2x", 40.25, 40.75, 2.0),
    ] {
        let rect = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(x, y),
            size: Size {
                width: 81.0,
                height: 40.0,
            },
        };
        let path = Path::rounded_rect(rect, 8.0);
        let shadow = Shadow::new(
            openapp_geo::space::Point::new(0.0, 2.0),
            10.0,
            Color::rgba(0x00, 0x00, 0x00, 0x33),
        );
        assert_identical(
            (220.0 * scale) as i32,
            (160.0 * scale) as i32,
            scale,
            &path,
            &shadow,
            arm,
        );
    }
}

// ── Nine-slice templates: rounded-rect entries are composed from corners
// and stretched one-pixel strips; every composition must reproduce the
// direct blur byte for byte. ─────────────────────────────────────────

type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;

/// Large rounded boxes (both axes stretched), with positive and negative
/// spread, an off-axis offset, at 1×, 2× and 1.5×.
#[test]
fn nine_slice_rounded_spread_identical() {
    for (arm, spread, scale) in [
        ("spread+3-1x", 3.0, 1.0),
        ("spread-3-1x", -3.0, 1.0),
        ("spread+2-2x", 2.0, 2.0),
        ("spread+2-1.5x", 2.0, 1.5),
    ] {
        let path = Path::rounded_rect(Rect::new(40.0, 40.0, 320.0, 220.0), 12.0);
        let shadow = Shadow::new(
            openapp_geo::space::Point::new(3.0, 5.0),
            9.0,
            Color::rgba(0x10, 0x20, 0x40, 0x99),
        )
        .with_spread(spread);
        assert_identical(
            (420.0 * scale) as i32,
            (320.0 * scale) as i32,
            scale,
            &path,
            &shadow,
            arm,
        );
    }
}

/// A header band: a plain wide rectangle stretched along x only (its height
/// is below the template's), and a tall narrow one stretched along y only.
#[test]
fn nine_slice_single_axis_identical() {
    let shadow = Shadow::new(
        openapp_geo::space::Point::new(0.0, 2.0),
        8.0,
        Color::rgba(0x00, 0x00, 0x00, 0x66),
    );
    let band = Path::rounded_rect(Rect::new(30.0, 30.0, 700.0, 40.0), 0.0);
    assert_identical(780, 120, 1.0, &band, &shadow, "band-x-only");
    let column = Path::rounded_rect(Rect::new(30.0, 30.0, 36.0, 500.0), 6.0);
    assert_identical(120, 580, 1.0, &column, &shadow, "column-y-only");
}

/// Sub-pixel position AND sub-pixel size: the right/bottom edges carry their
/// own phase, which the template must reproduce.
#[test]
fn nine_slice_sub_pixel_size_identical() {
    for (arm, scale) in [("subpx-1x", 1.0), ("subpx-2x", 2.0), ("subpx-1.5x", 1.5)] {
        let path = Path::rounded_rect(Rect::new(40.25, 30.5, 300.5, 200.75), 10.0);
        let shadow = Shadow::new(
            openapp_geo::space::Point::new(-2.0, 3.0),
            7.0,
            Color::rgba(0x00, 0x00, 0x00, 0x40),
        )
        .with_spread(1.0);
        assert_identical(
            (400.0 * scale) as i32,
            (300.0 * scale) as i32,
            scale,
            &path,
            &shadow,
            arm,
        );
    }
}

/// A general (non-rectangular) casting path keeps a full raster.
#[test]
fn general_path_identical() {
    let path = openapp_paint::PathBuilder::new()
        .move_to(openapp_geo::space::Point::new(40.0, 40.0))
        .line_to(openapp_geo::space::Point::new(200.0, 40.0))
        .line_to(openapp_geo::space::Point::new(240.0, 80.0))
        .line_to(openapp_geo::space::Point::new(240.0, 160.0))
        .line_to(openapp_geo::space::Point::new(40.0, 160.0))
        .close()
        .build();
    let shadow = Shadow::new(
        openapp_geo::space::Point::new(2.0, 4.0),
        6.0,
        Color::rgba(0x00, 0x00, 0x00, 0x80),
    )
    .with_spread(2.0);
    assert_identical(300, 220, 1.0, &path, &shadow, "general-path");
}

/// The cache HIT path: the same box at a second position (same sub-pixel
/// phase) and a third box of another whole-pixel size all blit the one cached
/// template, stretched. All three composed on one surface match three
/// uncached full-size builds byte for byte.
#[test]
fn nine_slice_template_hit_identical() {
    for scale in [1.0f32, 2.0] {
        let (w, h) = ((640.0 * scale) as i32, (560.0 * scale) as i32);
        let first = Path::rounded_rect(Rect::new(30.0, 30.0, 220.0, 160.0), 12.0);
        let moved = Path::rounded_rect(Rect::new(300.0, 40.0, 220.0, 160.0), 12.0);
        let other = Path::rounded_rect(Rect::new(40.0, 260.0, 300.0, 230.0), 12.0);
        let shadow = Shadow::new(
            openapp_geo::space::Point::new(0.0, 4.0),
            8.0,
            Color::rgba(0x00, 0x00, 0x00, 0x70),
        )
        .with_spread(2.0);

        let mut direct = build_test_painter(transparent_surface(w, h, scale));
        for path in [&first, &moved, &other] {
            direct.draw_shadow_uncached_for_test(path, &shadow);
        }
        let mut direct = drain_test_painter(direct).expect("test painter must yield surface");
        let direct = read_rgba(&mut direct, w, h);

        let mut cached = build_test_painter(transparent_surface(w, h, scale));
        for path in [&first, &moved, &other] {
            cached.draw_shadow(path, &shadow);
        }
        let cache = cached.shadow_cache();
        let (builds, hits, entries) = (cache.blur_build_count(), cache.hit_count(), cache.len());
        let mut cached = drain_test_painter(cached).expect("test painter must yield surface");
        let cached = read_rgba(&mut cached, w, h);

        assert!(
            non_blank(&direct) >= 500,
            "[hit-{scale}x] the direct reference is near blank"
        );
        let diffs = cached
            .chunks_exact(4)
            .zip(direct.chunks_exact(4))
            .filter(|(a, b)| a != b)
            .count();
        assert_eq!(
            diffs, 0,
            "[hit-{scale}x] {diffs} pixels differ between the template blits and the direct blurs"
        );
        assert_eq!(
            (builds, hits, entries),
            (1, 2, 1),
            "[hit-{scale}x] the moved box and the other whole-pixel size must reuse the first template"
        );
    }
}
