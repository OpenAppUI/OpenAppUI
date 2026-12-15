//! P4.25 — `avatar_image_paint_path_hits_image_cache` mechanism-witness
//! (FALSIFIABILITY) seam.
//!
//! Per `docs/build/phase4/p4-25-v23-ship-gate-behavioral-upgrade.md`
//! § 5, the helper is the artifact being repaired (#AP15-P45-2); the
//! mechanism witness lives at the helper layer.
//!
//! # The falsifiability shape
//!
//! 1. **Avatar with no image source** — helper returns `false`. The
//!    initials-fallback path does not consult `ImageCache`.
//! 2. **Avatar with image source, painter with no draws** — helper
//!    returns `false`. Construction-time hash derivation alone is not
//!    load-bearing (this is the precise pre-P4.25 fraud).
//! 3. **Avatar with image source, painter with ≥1 draw_image_cached
//!    call** — helper returns `true`. The cache-counter increment is
//!    the sufficient condition.

// SEAM-TEST-TAXONOMY: cell=D6×L4; kind=mechanism-witness; mechanism=p4_25_avatar_helper_falsifiability — avatar_image_paint_path_hits_image_cache returns false on (no image) and (no draws) and true after draw_image_cached

use std::sync::Arc;

use openapp_geo::Size as GeoSize;
use openapp_paint::test_support::build_test_painter;
use openapp_paint::{ImageHash, ImageSource, Painter};
use openapp_widgets::{avatar, test_support};
use skia_safe::{surfaces, ImageInfo};

const SURFACE_W: i32 = 64;
const SURFACE_H: i32 = 64;

fn raster_surface() -> skia_safe::Surface {
    let info = ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    surfaces::raster(&info, None, None)
        .expect("P4.25 falsifiability: macOS raster surface must allocate")
}

#[test]
fn p4_25_avatar_helper_returns_false_on_initials_only_avatar() {
    let av = avatar("Alice Cooper"); // no .image(...) call
    let painter = build_test_painter(raster_surface());
    assert!(
        !test_support::avatar_image_paint_path_hits_image_cache(&av, &painter),
        "FALSIFIABILITY (no-image): an Avatar built without .image(...) \
         must yield helper == false. The initials-fallback path does \
         not consult ImageCache."
    );
}

#[test]
fn p4_25_avatar_helper_returns_false_on_unpainted_painter() {
    let bytes: Arc<[u8]> = Arc::from(&[0u8, 1, 2, 3, 4, 5, 6, 7][..]);
    let av = avatar("Alice Cooper").image(ImageSource::Bytes(bytes));
    // Fresh painter — no draw_image_cached has run.
    let painter = build_test_painter(raster_surface());
    assert!(
        !test_support::avatar_image_paint_path_hits_image_cache(&av, &painter),
        "FALSIFIABILITY (no-draws): Avatar with image source but \
         painter with zero draws MUST yield helper == false. \
         Pre-P4.25 the helper compared ImageHash to itself \
         (tautology) and would have returned true — the redesign's \
         cache-counter check catches this."
    );
}

#[test]
fn p4_25_avatar_helper_returns_true_after_real_paint() {
    let bytes: Arc<[u8]> = Arc::from(&[0u8, 1, 2, 3, 4, 5, 6, 7][..]);
    let av = avatar("Alice Cooper").image(ImageSource::Bytes(bytes.clone()));
    let mut painter = build_test_painter(raster_surface());
    let key = ImageHash::from_source(&ImageSource::Bytes(bytes.clone()));
    let decoder_bytes = bytes.clone();
    painter.draw_image_cached(
        key,
        &move || openapp_paint::Image::from_encoded_bytes(&decoder_bytes),
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: GeoSize {
                width: 32.0,
                height: 32.0,
            },
        },
    );
    assert!(
        test_support::avatar_image_paint_path_hits_image_cache(&av, &painter),
        "FALSIFIABILITY (true-half): Avatar with image source AND \
         painter driven through draw_image_cached MUST yield helper \
         == true."
    );
}
