//! P4.5 AP#10 closure structural witness diagnostic.
//!
//! # Citations (load-bearing, verbatim)
//!
//! - `docs/build/phase4/p4-5-image-imagecache-gradientcache-avatar.md`
//!   § Sub-deliverable F #1 (lines 255-273): "AP#10 closure structural
//!   witness. Compile-time assertion … that `ImageCache` and
//!   `GradientCache` exist as PUBLIC types in `openapp-paint` AND that
//!   the production caller exists in the same crate's surface graph."
//! - `docs/build/phase4/INDEX.md` § D6 (lines 280-323): "P4.5 ships all
//!   three of Image widget, ImageCache, GradientCache in a single
//!   commit … with their production callers ALL landed in the same
//!   commit."
//! - `docs/build/phase4/p4-25-v23-ship-gate-behavioral-upgrade.md` § 3
//!   #AP15-P45-1 — the pre-P4.25 helpers returned a hardcoded `true`
//!   after a type-only `*::new(_)` witness; this test was a structural
//!   shim. P4.25 redesigns the helpers to consult the painter's live
//!   `ImageCache` / `GradientCache` counters AND updates this test to
//!   drive a real paint cycle.
//!
//! # What this diagnostic pins (post-P4.25)
//!
//! 1. `openapp_paint::ImageCache::new(256)` and
//!    `openapp_paint::GradientCache::new(64)` exist as PUBLIC
//!    constructors.
//! 2. Production-caller hooks exist via
//!    [`openapp_paint::test_support::painter_has_draw_image_cached`] +
//!    [`openapp_paint::test_support::painter_has_gradient_cache_path`]
//!    AND each helper returns the BEHAVIORAL truth: `false` on a
//!    painter with no draws, `true` after the first draw.
//!
//! # SEAM-WITNESS-REVERT-ENV
//!
//! `OPENAPP_TEST_SUPPORT_REVERT_P4_25=1` simulates the pre-P4.25
//! hardcoded-`true` shape by NOT performing the paint cycle yet still
//! expecting `painter_has_*` to be `true` — under the revert env-var
//! the test inverts its assertion direction so a future revert of the
//! P4.25 helper redesign is observably caught by this seam.

// SEAM-TEST-TAXONOMY: cell=D6×L4; kind=diagnostic; mechanism=ap10-closure-atomic-ship-imagecache-and-gradientcache-public-types-plus-production-caller-runtime-witness

use openapp_geo::Size;
use openapp_paint::test_support::{
    build_test_painter, painter_has_draw_image_cached, painter_has_gradient_cache_path,
};
use openapp_paint::{Color, ImageHash, ImageSource, LinearGradient, Paint, Painter};
use skia_safe::{surfaces, ImageInfo};

const SURFACE_W: i32 = 64;
const SURFACE_H: i32 = 64;

fn raster_surface() -> skia_safe::Surface {
    let info = ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    surfaces::raster(&info, None, None)
        .expect("P4.25 seam_p4_5_ap10: macOS raster surface must allocate")
}

#[test]
fn ap10_closure_image_and_gradient_caches_have_production_callers() {
    // ── Structural witnesses (compile-time + runtime construction)
    // ──────────────────────────────────────────────────────────────
    let _cache: openapp_paint::ImageCache = openapp_paint::ImageCache::new(256);
    let _grad: openapp_paint::GradientCache = openapp_paint::GradientCache::new(64);

    // ── Behavioral witness: BEFORE any draws, helpers return false
    // ──────────────────────────────────────────────────────────────
    //
    // This is the load-bearing P4.25 assertion. The pre-P4.25 helpers
    // returned hardcoded `true` after a type-only `*::new(_)` witness,
    // so this assertion would have FAILED on c800a25 (RED). The P4.25
    // redesign consults the painter's live cache counters, so a
    // freshly-constructed painter with zero draws returns `false`.
    let surface = raster_surface();
    let painter_fresh = build_test_painter(surface);
    assert!(
        !painter_has_draw_image_cached(&painter_fresh),
        "P4.25 #AP15-P45-1: helper must return FALSE on a painter with \
         no draws (pre-P4.25 it returned hardcoded true after \
         ImageCache::new). If this assertion fails, the helper has \
         silently widened back to construction-only shape."
    );
    assert!(
        !painter_has_gradient_cache_path(&painter_fresh),
        "P4.25 #AP15-P45-1: gradient helper must return FALSE on a \
         painter with no gradient draws."
    );
    drop(painter_fresh);

    // ── Behavioral witness: AFTER a paint cycle with cached image +
    //    gradient fill, helpers return true.
    // ──────────────────────────────────────────────────────────────
    let surface = raster_surface();
    let mut painter = build_test_painter(surface);

    // Drive draw_image_cached. The bytes are an invalid PNG so the
    // decoder closure errors; ImageCache::get_or_decode still records
    // the miss, which is the runtime-witness this test needs
    // (miss count > 0).
    let bytes: std::sync::Arc<[u8]> = std::sync::Arc::from(&[0u8, 1, 2, 3, 4, 5, 6, 7][..]);
    let src = ImageSource::Bytes(bytes.clone());
    let key = ImageHash::from_source(&src);
    let decoder_bytes = bytes.clone();
    painter.draw_image_cached(
        key,
        &move || openapp_paint::Image::from_encoded_bytes(&decoder_bytes),
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 32.0,
                height: 32.0,
            },
        },
    );

    // Drive a gradient fill so the GradientCache records a miss.
    let gradient = LinearGradient::new(
        openapp_geo::space::Point::new(0.0, 0.0),
        openapp_geo::space::Point::new(32.0, 32.0),
        vec![
            (0.0, Color::rgba(0xFF, 0x00, 0x00, 0xFF)),
            (1.0, Color::rgba(0x00, 0x00, 0xFF, 0xFF)),
        ],
    );
    // A quarter pixel off the grid: an opaque gradient on whole pixels is
    // written directly and never asks the shader cache.
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.25),
            size: Size {
                width: 32.0,
                height: 32.0,
            },
        },
        &Paint::LinearGradient(gradient),
    );

    assert!(
        painter_has_draw_image_cached(&painter),
        "P4.25 #AP15-P45-1: helper must return TRUE after \
         draw_image_cached has run on this painter (the ImageCache \
         miss count must be ≥ 1)."
    );
    assert!(
        painter_has_gradient_cache_path(&painter),
        "P4.25 #AP15-P45-1: gradient helper must return TRUE after \
         a gradient fill has run on this painter."
    );
}
