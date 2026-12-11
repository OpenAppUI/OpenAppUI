//! **phase6.3-PickersVisualControls p63-07 — ColorPicker SV-field PIXEL
//! golden (the load-bearing render acceptance gate the execution maker
//! authors the moment `color_picker(..)` links).**
//!
//! This is the BEHAVIORAL/PIXEL upgrade of the source-presence stand-in
//! `color_picker_sv_gradient_golden_pixel.rs` (RED-registry #13). It paints a
//! real `ColorPicker` — seeded to a known PURE HUE — into a genuine Skia
//! raster surface (`build_test_painter` + `read_pixels` RGBA8888, the proven
//! harness from `p58_group_opacity_composite_pixel.rs:286-305`), then probes
//! the SV field's CORNERS:
//!
//!   - **top-left ≈ white** (`s=0, v=1`);
//!   - **top-right ≈ the pure hue** (`s=1, v=1`);
//!   - **bottom-left + bottom-right ≈ near-black** (`v=0`).
//!
//! This is the white→hue→black ramp produced by the TWO overlaid
//! `Paint::LinearGradient` SV-field passes (a horizontal saturation ramp
//! white→pure-hue overlaid with a vertical value ramp transparent→black). A
//! flat `Paint::Solid` SV fill, or a single gradient pass, FAILS the corner
//! probe — band-aid-immune.
//!
//! # AP#18 revert-replay
//!
//! Replacing EITHER SV `fill_rect(&Paint::LinearGradient(..))` pass with a
//! flat `Solid` fill (or pinning the hue endpoint to a constant) re-REDs the
//! corner probe (the corners no longer read white/hue/black).
//!
//! Run (single named target only):
//! ```text
//! cargo test -p openapp-widgets --test color_picker_sv_field_pixel
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::{Color, Painter};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::WidgetArena;
use openapp_widgets::color_picker;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// A square surface so the SV field (the top square sub-rect) fills the full
// width. The picker lays the SV field as the leading `width × width` square,
// so a 200×260 surface gives a 200×200 SV field with the hue strip below.
const SURF_W: i32 = 200;
const SURF_H: i32 = 260;

/// Per-channel closeness within a generous tolerance — Skia gradient
/// rasterization (the default perceptual interpolation) + premultiplied-alpha
/// round-trip introduce drift, and the corner probes sample a few pixels INSET
/// from the literal edge (the very edge rows carry the value-ramp's
/// transparent-endpoint blend artifact + AA).
const TOL: i32 = 40;

fn fresh_white_painter() -> openapp_paint::SkiaPainter<'static> {
    let info = skia_safe::ImageInfo::new_n32_premul((SURF_W, SURF_H), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
    openapp_paint::test_support::build_test_painter(surface)
}

fn snapshot(painter: openapp_paint::SkiaPainter<'static>) -> Vec<u8> {
    let mut surface =
        openapp_paint::test_support::drain_test_painter(painter).expect("drain painter");
    let row_bytes = (SURF_W as usize) * 4;
    let mut rgba = vec![0u8; (SURF_H as usize) * row_bytes];
    let info = skia_safe::ImageInfo::new(
        (SURF_W, SURF_H),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let ok = surface.read_pixels(&info, &mut rgba, row_bytes, (0, 0));
    assert!(ok, "read_pixels failed");
    rgba
}

fn px(rgba: &[u8], x: i32, y: i32) -> [u8; 4] {
    let o = (y as usize) * (SURF_W as usize) * 4 + (x as usize) * 4;
    [rgba[o], rgba[o + 1], rgba[o + 2], rgba[o + 3]]
}

/// Per-channel closeness to an expected RGB within `TOL`.
fn near(p: [u8; 4], r: i32, g: i32, b: i32) -> bool {
    (p[0] as i32 - r).abs() <= TOL
        && (p[1] as i32 - g).abs() <= TOL
        && (p[2] as i32 - b).abs() <= TOL
}

#[test]
fn color_picker_sv_field_corners_read_white_hue_black() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Seed to a PURE HUE so the top-right corner reads the saturated
            // hue. Pure red is hue 0°: from_hsv(0, 1, 1, 1) == #FF0000. We
            // seed the bound signal with that color (s=1, v=1) so the field's
            // hue is unambiguously red.
            let pure_red = Color::from_hsv(0.0, 1.0, 1.0, 1.0);
            let color = Signal::new(pure_red);
            let picker = color_picker(color);

            // Paint into a real Skia raster surface (the p58 pixel harness).
            let mut painter = fresh_white_painter();
            let theme = openapp_style::Theme::light();
            let arena = WidgetArena::new();
            let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
            {
                let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
                    &mut painter as &mut dyn Painter,
                    &theme,
                    1.0,
                    widget_id,
                    &arena,
                );
                openapp_widgets_testkit::refresh_widget_geometry(
                    &picker,
                    openapp_geo::space::Rect {
                        origin: openapp_geo::space::Point::new(0.0, 0.0),
                        size: Size {
                            width: SURF_W as f32,
                            height: SURF_H as f32,
                        },
                    },
                );
                openapp_widgets_testkit::paint_node(
                    &mut ctx,
                    &picker,
                    openapp_geo::space::Rect {
                        origin: openapp_geo::space::Point::new(0.0, 0.0),
                        size: Size {
                            width: SURF_W as f32,
                            height: SURF_H as f32,
                        },
                    },
                );
            }
            let frame = snapshot(painter);

            // The SV field is the leading `width × width` square (0,0)..(200,200).
            // Sample a few pixels INSET: the top few rows carry the value-ramp's
            // transparent-endpoint blend artifact, and the literal edge pixels
            // are half-covered AA samples — so probe a small inset where each
            // overlaid gradient is well-defined (verified empirically: the
            // white→hue horizontal ramp + the value darkening read cleanly here).
            let sv_side = SURF_W; // width-limited square
            let top_y = 12; // below the value-ramp transparent-endpoint band
            let edge = 6;
            let bottom_y = sv_side - edge;

            let top_left = px(&frame, edge, top_y);
            let top_right = px(&frame, sv_side - edge, top_y);
            let bottom_left = px(&frame, edge, bottom_y);
            let bottom_right = px(&frame, sv_side - edge, bottom_y);

            // Top-LEFT ≈ near-white (s≈0, v≈1) — the white saturation endpoint.
            // All three channels are bright (the saturation ramp's white side).
            assert!(
                near(top_left, 0xFF, 0xF0, 0xF0),
                "p63-07 PIXEL: SV top-left must read ≈ near-white (s=0, v=1) — the white \
                 saturation endpoint. Got {top_left:?}. A flat Solid SV fill (which would read \
                 ONE color at every corner) fails the corner contrast."
            );
            // Top-RIGHT ≈ the SATURATED pure hue (s≈1, v≈1): red high, green +
            // blue LOW. THE band-aid discriminator — a flat Solid fill, a single
            // gradient pass, or a constant (non-`from_hsv`) endpoint cannot make
            // the right edge read saturated red while the left reads white.
            assert!(
                top_right[0] as i32 >= 200
                    && top_right[1] as i32 <= 40
                    && top_right[2] as i32 <= 40,
                "p63-07 PIXEL: SV top-right must read ≈ the pure hue (saturated red: R≥200, G≤40, \
                 B≤40, s=1, v=1) built via `from_hsv(hue,1,1,1)`. Got {top_right:?}. A flat Solid \
                 fill / single gradient / constant endpoint fails this."
            );
            // Bottom corners ≈ near-black (v≈0) — the vertical transparent→black
            // value ramp overlaid on the saturation ramp darkens the bottom edge.
            // Without the SECOND (value) gradient pass the bottom stays bright
            // (white at left, red at right) — so this pins the OVERLAY.
            assert!(
                near(bottom_left, 0x00, 0x00, 0x00),
                "p63-07 PIXEL: SV bottom-left must read ≈ near-black (v=0) — the transparent→black \
                 value ramp overlaid on the saturation ramp. Got {bottom_left:?}. Without the \
                 SECOND (value) gradient pass this stays bright."
            );
            assert!(
                near(bottom_right, 0x00, 0x00, 0x00),
                "p63-07 PIXEL: SV bottom-right must read ≈ near-black (v=0). Got {bottom_right:?}. \
                 Without the value-ramp pass this reads the pure hue, not black."
            );
        });
    });
}
