//! **C1 (runtime-effect fill) — a degenerate shader degrades to the visible
//! fallback fill without panicking (fail-loud, degrade-gracefully).**
//!
//! Drives the public `Painter::fill_rect_effect` on the real Skia backend with
//! SkSL that CANNOT compile, and asserts:
//!   - the process does NOT panic (the whole test running IS that assertion);
//!   - the rect is painted with the `EffectParams::fallback` color (a VISIBLE
//!     representative fill — NOT a silent no-op, mirroring the gradient
//!     base-color / glass opaque-frost degrades);
//!   - the compile failure is NOT cached (cache stays empty, miss increments)
//!     — the `EffectCache` totality contract.
//!
//! **Band-aid immunity.** Revert the `None`-arm fallback fill in the blanket
//! `fill_rect_effect` (leave it a no-op on compile failure) → the rect center
//! stays transparent → the "center reads the fallback color" assertion goes RED.
//! Independently, if a failed compile were negatively cached, `len()` would be
//! non-zero — failing the totality assertion.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, EffectParams, Painter};

const W: i32 = 80;
const H: i32 = 80;

// Garbage that the SkSL compiler must reject.
const BAD_SKSL: &str = "this is definitely not a valid runtime shader ))))";

fn transparent_surface() -> skia_safe::Surface {
    let info = skia_safe::ImageInfo::new_n32_premul((W, H), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("alloc raster surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(0x00, 0x00, 0x00, 0x00));
    surface
}

fn read_rgba(surface: &mut skia_safe::Surface) -> Vec<u8> {
    let row_bytes = (W as usize) * 4;
    let mut rgba = vec![0u8; (H as usize) * row_bytes];
    let info = skia_safe::ImageInfo::new(
        (W, H),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    assert!(
        surface.read_pixels(&info, &mut rgba, row_bytes, (0, 0)),
        "read_pixels failed"
    );
    rgba
}

#[test]
fn degenerate_sksl_paints_fallback_color_and_does_not_cache() {
    let rect = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(10.0, 10.0),
        size: Size {
            width: 60.0,
            height: 60.0,
        },
    };
    // Distinct fallback: pure RED.
    let fallback = Color::rgba(0xFF, 0x00, 0x00, 0xFF);
    let params = EffectParams::new(BAD_SKSL, vec![], fallback);

    let surface = transparent_surface();
    let mut painter = build_test_painter(surface);
    // Must not panic on a wrong/degenerate shader.
    painter.fill_rect_effect(rect, &params);

    // Totality: the failed compile was NOT negatively cached; the miss counted.
    assert_eq!(
        painter.effect_cache().len(),
        0,
        "a failed compile must not populate the effect cache"
    );
    assert!(
        painter.effect_cache().miss_count() >= 1,
        "a compile attempt must count as a miss"
    );

    let mut surface = drain_test_painter(painter).expect("test-mode painter must yield surface");
    let rgba = read_rgba(&mut surface);

    // Center of the rect reads the fallback RED (a VISIBLE degrade, not a no-op).
    let cx = (10.0 + 30.0) as i32;
    let cy = (10.0 + 30.0) as i32;
    let idx = ((cy as usize) * (W as usize) + (cx as usize)) * 4;
    let (r, g, b, a) = (rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3]);
    assert_eq!(a, 0xFF, "fallback fill must be opaque at the rect center");
    assert!(
        r > 240 && g < 16 && b < 16,
        "rect center is ({r},{g},{b}), expected the RED fallback — the compile \
         failure did not degrade to the visible fallback fill"
    );
}
