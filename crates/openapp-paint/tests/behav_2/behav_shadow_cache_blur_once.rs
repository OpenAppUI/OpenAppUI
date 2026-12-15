//! **GAPS G73 — `Container::shadow` re-rasterizes its blur on every paint.**
//!
//! The consumer's book-scale keystroke decomposition (pin `205144a4a`) found
//! a STATIC header-band drop shadow (`Shadow { blur: 8, offset: (0,2) }` on a
//! 1400×108 container whose geometry never changes) re-running Skia's Gaussian
//! `ThreeBoxApproxPass::blurSegment` on every whole-window repaint — 4.15 ms
//! of pure blur, 47% of the frame at 299 pages.
//!
//! This witness drives the REAL `Painter::draw_shadow` (the production trait
//! method) repeatedly with an UNCHANGED shadow and asserts the per-window
//! [`ShadowCache`] blurred it exactly ONCE — every subsequent paint is a
//! cache HIT that blits the rasterized layer instead of re-filtering. It then
//! asserts a genuine appearance / geometry change RE-blurs (the key is not
//! degenerate) and that a fresh painter's cache is cold (falsifiable floor).
//!
//! # Load-bearing mutation (AP#18)
//!
//! Revert the caching consult in `draw_shadow` (always call the direct
//! `draw_shadow_direct`): the blur runs every paint, so `blur_build_count()`
//! climbs to N and `repeated_paint_blurs_once` goes RED (N != 1). Tamper
//! `ShadowKey::build` to return a constant key and `distinct_shadows_reblur`
//! goes RED (the second, genuinely-different shadow would falsely hit).

#![forbid(unsafe_code)]

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Painter, Path, Shadow};
use skia_safe::{surfaces, ImageInfo};

const W: i32 = 240;
const H: i32 = 160;

/// A header-band-like casting box: wide, short, offset well clear of the
/// surface edges so the blurred halo never clips against the bounds.
const BAND: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(40.0, 40.0),
    size: Size {
        width: 160.0,
        height: 24.0,
    },
};

/// The consumer's header-band shadow shape (blur 8, offset (0,2)),
/// semi-transparent black.
fn band_shadow() -> Shadow {
    Shadow::new(
        openapp_geo::space::Point::new(0.0, 2.0),
        8.0,
        Color::rgba(0x00, 0x00, 0x00, 0x66),
    )
}

fn transparent_surface() -> skia_safe::Surface {
    let info = ImageInfo::new_n32_premul((W, H), None);
    let mut surface = surfaces::raster(&info, None, None).expect("alloc raster surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(0x00, 0x00, 0x00, 0x00));
    surface
}

// ── The G73 gate: repeated paints of an unchanged shadow blur ONCE ────

#[test]
fn repeated_paint_blurs_once() {
    let mut painter = build_test_painter(transparent_surface());
    let path = Path::rounded_rect(BAND, 6.0);
    let shadow = band_shadow();

    // Cold cache — nothing blurred yet.
    assert_eq!(
        painter.shadow_cache().blur_build_count(),
        0,
        "a fresh painter must have blurred zero shadows"
    );

    const PAINTS: u64 = 12;
    for _ in 0..PAINTS {
        painter.draw_shadow(&path, &shadow);
    }

    let sc = painter.shadow_cache();
    assert_eq!(
        sc.blur_build_count(),
        1,
        "G73: {PAINTS} paints of an UNCHANGED shadow rasterized the blur \
         {} times — it must blur exactly ONCE and blit the cached raster \
         thereafter.",
        sc.blur_build_count()
    );
    assert_eq!(
        sc.hit_count(),
        PAINTS - 1,
        "the {} paints after the first must every one be a cache HIT (got {})",
        PAINTS - 1,
        sc.hit_count()
    );
    assert_eq!(
        sc.miss_count(),
        1,
        "exactly one MISS (the first, cold paint) — got {}",
        sc.miss_count()
    );
    // Drain so the surface is reclaimed cleanly (no assertion on pixels here;
    // pixel identity is its own witness file).
    let _ = drain_test_painter(painter);
}

// ── A genuinely different shadow RE-blurs (the key is not degenerate) ─

#[test]
fn distinct_shadows_reblur() {
    let mut painter = build_test_painter(transparent_surface());
    let path = Path::rounded_rect(BAND, 6.0);

    // Same geometry, three DIFFERENT appearances — each must blur once.
    painter.draw_shadow(&path, &band_shadow());
    painter.draw_shadow(
        &path,
        &// different blur
        band_shadow()
            .with_blur(16.0),
    );
    painter.draw_shadow(
        &path,
        &// different color
        band_shadow()
            .with_color(Color::rgba(0x00, 0x00, 0x00, 0xAA)),
    );

    assert_eq!(
        painter.shadow_cache().blur_build_count(),
        3,
        "three DISTINCT shadows must each rasterize once (a degenerate key \
         would collapse them to a single blur + false hits)"
    );

    // Re-drawing the FIRST shadow again must still HIT (it was cached, not
    // evicted by the two later distinct keys — three small templates sit far
    // inside the byte budget).
    let hits_before = painter.shadow_cache().hit_count();
    painter.draw_shadow(&path, &band_shadow());
    assert_eq!(
        painter.shadow_cache().blur_build_count(),
        3,
        "re-drawing the first shadow must HIT the cache, not re-blur"
    );
    assert_eq!(
        painter.shadow_cache().hit_count(),
        hits_before + 1,
        "the re-draw of the first shadow must register as a hit"
    );
    let _ = drain_test_painter(painter);
}

// ── A resize by whole pixels REUSES the template; a sub-pixel resize RE-blurs ──

#[test]
fn resized_box_reuses_template_and_subpixel_resize_reblurs() {
    let mut painter = build_test_painter(transparent_surface());
    let shadow = band_shadow();

    painter.draw_shadow(&Path::rounded_rect(BAND, 6.0), &shadow);
    // Widen the band by 1px: the generated nine-slice template is exact for
    // any box it stretches to, so the same corners/edges are reused.
    let resized = |dw: f32| openapp_geo::space::Rect {
        size: Size {
            width: BAND.size.width + dw,
            ..BAND.size
        },
        ..BAND
    };
    painter.draw_shadow(&Path::rounded_rect(resized(1.0), 6.0), &shadow);
    assert_eq!(
        painter.shadow_cache().blur_build_count(),
        1,
        "a whole-pixel resize must reuse the template (its key names the \
         template box, not the casting box)"
    );
    // A half-pixel resize moves the right edge's sub-pixel phase: new corners.
    painter.draw_shadow(&Path::rounded_rect(resized(1.5), 6.0), &shadow);
    assert_eq!(
        painter.shadow_cache().blur_build_count(),
        2,
        "a sub-pixel resize must re-key + re-build (the right edge's phase \
         is part of the template)"
    );
    let _ = drain_test_painter(painter);
}
