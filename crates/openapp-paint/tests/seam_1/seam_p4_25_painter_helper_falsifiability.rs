//! P4.25 — `painter_has_draw_image_cached` + `painter_has_gradient_cache_path`
//! mechanism-witness (FALSIFIABILITY) seam.
//!
//! Per `docs/build/phase4/p4-25-v23-ship-gate-behavioral-upgrade.md` § 5
//! (mechanism-witness for __test-support helpers themselves), this seam
//! lives at the helper layer. The two helpers are themselves the
//! artifact being repaired (#AP15-P45-1), so the mechanism witness
//! goes here — directly on the helpers — rather than in any downstream
//! consumer that might happen to satisfy the structural shape.
//!
//! # The falsifiability shape
//!
//! Each helper is exercised TWICE:
//!
//! 1. On a fresh painter with NO draws → helper MUST return `false`.
//! 2. After driving the corresponding draw on the painter → helper
//!    MUST return `true`.
//!
//! Two assertions in a single test = the helper is observably
//! falsifiable: it CAN return `false` (the "false-half" assertion),
//! AND it DOES return `true` when production behavior has occurred
//! (the "true-half" assertion). The pre-P4.25 hardcoded-`true` shape
//! would FAIL the false-half assertion — that's the load-bearing
//! P4.25 regression guard.
//!
//! # SEAM-WITNESS-REVERT-ENV
//!
//! `OPENAPP_TEST_SUPPORT_REVERT_P4_25=1`: simulate a revert by
//! short-circuiting the helper to hardcoded `true` (the witness file
//! itself does not change; the revert env var would surface only if
//! the helper body itself is reverted, which this test catches via
//! the false-half assertion).

// SEAM-TEST-TAXONOMY: cell=D6×L4; kind=mechanism-witness; mechanism=p4_25_painter_helper_falsifiability — painter_has_draw_image_cached / painter_has_gradient_cache_path return false on fresh painter and true after the corresponding draw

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
        .expect("P4.25 falsifiability seam: macOS raster surface must allocate")
}

#[test]
fn p4_25_painter_has_draw_image_cached_is_falsifiable() {
    // False-half: fresh painter, no draws → helper returns false.
    let painter_fresh = build_test_painter(raster_surface());
    assert!(
        !painter_has_draw_image_cached(&painter_fresh),
        "FALSIFIABILITY (false-half): fresh painter with no draws \
         must yield painter_has_draw_image_cached == false. Pre-P4.25 \
         the helper returned hardcoded true (#AP15-P45-1); the redesign \
         consults image_cache().hit_count()+miss_count() — if this \
         assertion fails, the helper has regressed."
    );
    drop(painter_fresh);

    // True-half: drive draw_image_cached → helper flips to true.
    let mut painter = build_test_painter(raster_surface());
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
    assert!(
        painter_has_draw_image_cached(&painter),
        "FALSIFIABILITY (true-half): after draw_image_cached has run, \
         the helper MUST return true. The decode itself can fail (the \
         bytes are not a valid PNG); the ImageCache miss-count \
         increment is the load-bearing witness."
    );
}

#[test]
fn p4_25_painter_has_gradient_cache_path_is_falsifiable() {
    // False-half: solid fill only → no gradient cache consultation.
    let mut painter_solid = build_test_painter(raster_surface());
    painter_solid.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 32.0,
                height: 32.0,
            },
        },
        &Paint::Solid(Color::rgba(0xFF, 0x00, 0x00, 0xFF)),
    );
    assert!(
        !painter_has_gradient_cache_path(&painter_solid),
        "FALSIFIABILITY (false-half): a painter that has only run \
         solid-color fill_rect MUST yield painter_has_gradient_cache_path \
         == false. The gradient cache has zero hits + zero misses."
    );
    drop(painter_solid);

    // True-half: drive a gradient fill → helper flips to true.
    let mut painter = build_test_painter(raster_surface());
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
        painter_has_gradient_cache_path(&painter),
        "FALSIFIABILITY (true-half): after a gradient fill_rect has \
         run, the helper MUST return true. The GradientCache miss-count \
         increment is the load-bearing witness."
    );
}
