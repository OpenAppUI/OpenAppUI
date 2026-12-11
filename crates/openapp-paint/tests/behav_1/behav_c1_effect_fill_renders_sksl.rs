//! **C1 (runtime-effect fill) — the SkSL genuinely compiles + rasterizes, at
//! rect-local coordinates (behavioral, pixel-readback).**
//!
//! Drives the REAL public API end-to-end on the Skia raster backend:
//! `Painter::fill_rect_effect(rect, &EffectParams { sksl, uniforms, fallback })`
//! with a left→right red/blue *ramp* shader keyed on the rect's own width, into
//! a transparent raster surface via `build_test_painter`, then reads the pixels
//! back and asserts a GENUINE per-pixel gradient — not a flat fill.
//!
//! This pins TWO properties at once:
//!   1. **The SkSL executed.** A ramp (`red` rises left→right, `blue` falls) can
//!      only appear if the runtime shader ran per pixel. The `fallback` color is
//!      deliberately pure GREEN — utterly unlike any pixel the ramp produces —
//!      so if the op degraded to the fallback fill (shader build reverted /
//!      never wired) every interior pixel would read green and every ramp
//!      assertion would fail.
//!   2. **`coord` is rect-local.** The shader divides `coord.x` by the rect
//!      width uniform; the near-left-edge pixel reads `red ≈ 0` and the
//!      near-right-edge pixel reads `red ≈ 255` ONLY when `coord` runs
//!      `0..rect.width` regardless of the rect's on-canvas origin. If the
//!      backend fed device-absolute coordinates instead, the left pixel would
//!      read `red ≈ origin/width * 255` (≈ 51 for our origin) and the left-edge
//!      assertion would fail.
//!
//! **Band-aid immunity (AP#18).** Revert the `effect.make_shader(...)` build in
//! `paint_convert::build_effect_paint` (return `None`) → the blanket
//! `fill_rect_effect` paints the GREEN fallback → interior red is flat ~0 and
//! blue flat ~0 while green pins ~255 → BOTH the "red rises left→right" and the
//! "left edge red ≈ 0 / right edge red ≈ 255" assertions go RED. This test
//! cannot be satisfied by a flat fill of any single color.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, EffectParams, Painter};
use skia_safe::{surfaces, ImageInfo};

const W: i32 = 160;
const H: i32 = 160;

// The filled rect — offset well away from the surface origin so a rect-local vs
// device-absolute coordinate convention is distinguishable.
const RX: f32 = 20.0;
const RY: f32 = 20.0;
const RW: f32 = 100.0;
const RH: f32 = 100.0;

// A left→right ramp keyed on the rect's own width (passed as a float2 uniform).
// red = coord.x / width (0 at left, 1 at right); blue = 1 - red; green = 0.
const RAMP_SKSL: &str = "\
uniform float2 size;\n\
half4 main(float2 coord) {\n\
    float t = coord.x / size.x;\n\
    return half4(t, 0.0, 1.0 - t, 1.0);\n\
}";

fn transparent_surface() -> skia_safe::Surface {
    let info = ImageInfo::new_n32_premul((W, H), None);
    let mut surface = surfaces::raster(&info, None, None).expect("alloc raster surface");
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
    let ok = surface.read_pixels(&info, &mut rgba, row_bytes, (0, 0));
    assert!(ok, "read_pixels failed for {W}x{H}");
    rgba
}

fn px(rgba: &[u8], x: i32, y: i32) -> [u8; 4] {
    let idx = ((y as usize) * (W as usize) + (x as usize)) * 4;
    [rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3]]
}

fn fill_ramp() -> Vec<u8> {
    let rect = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(RX, RY),
        size: Size {
            width: RW,
            height: RH,
        },
    };
    // float2 uniform `size` = (width, height); fallback = pure GREEN (a color
    // the ramp never produces, so a degrade is unmistakable).
    let params = EffectParams::new(RAMP_SKSL, vec![RW, RH], Color::rgba(0x00, 0xFF, 0x00, 0xFF));

    let surface = transparent_surface();
    let mut painter = build_test_painter(surface);
    painter.fill_rect_effect(rect, &params);
    let mut surface = drain_test_painter(painter).expect("test-mode painter must yield surface");
    read_rgba(&mut surface)
}

#[test]
fn ramp_rises_left_to_right_proving_sksl_executed() {
    let rgba = fill_ramp();

    // Row through the vertical middle of the rect.
    let y = (RY + RH / 2.0) as i32;
    // Near-left interior pixel (rect-local x ≈ 2) and near-right (x ≈ 97).
    let left = px(&rgba, (RX + 2.0) as i32, y);
    let mid = px(&rgba, (RX + RW / 2.0) as i32, y);
    let right = px(&rgba, (RX + RW - 3.0) as i32, y);

    // Interior is opaque (the shader returns alpha 1).
    assert_eq!(left[3], 0xFF, "left interior must be opaque");
    assert_eq!(right[3], 0xFF, "right interior must be opaque");

    // GREEN channel is ~0 everywhere the ramp painted — proves the GREEN
    // fallback fill did NOT run (a degrade would flood green ~255).
    assert!(
        left[1] < 20 && mid[1] < 20 && right[1] < 20,
        "green channel is high (left {}, mid {}, right {}) — the op degraded to \
         the GREEN fallback fill instead of running the SkSL ramp",
        left[1],
        mid[1],
        right[1]
    );

    // Red rises strictly left→right; blue falls — a genuine per-pixel gradient.
    assert!(
        right[0] as i32 - left[0] as i32 > 150,
        "red did not rise left→right (left {}, right {}) — the SkSL ramp did not \
         execute (a flat fill of any color cannot satisfy this)",
        left[0],
        right[0]
    );
    assert!(
        left[2] as i32 - right[2] as i32 > 150,
        "blue did not fall left→right (left {}, right {})",
        left[2],
        right[2]
    );
}

#[test]
fn coord_is_rect_local_not_device_absolute() {
    let rgba = fill_ramp();
    let y = (RY + RH / 2.0) as i32;

    // Rect-local x ≈ 1 ⇒ t ≈ 0.01 ⇒ red ≈ 2. Device-absolute would give
    // t = (RX+1)/RW ≈ 0.21 ⇒ red ≈ 53, failing this bound — so this pins the
    // rect-local coordinate contract.
    let left = px(&rgba, (RX + 1.0) as i32, y);
    assert!(
        left[0] < 20,
        "near-left-edge red is {} — expected ≈0 for rect-local coords; a value \
         near 53 means the shader received device-absolute coordinates",
        left[0]
    );

    // Rect-local x ≈ 98 ⇒ t ≈ 0.98 ⇒ red ≈ 250.
    let right = px(&rgba, (RX + RW - 2.0) as i32, y);
    assert!(
        right[0] > 235,
        "near-right-edge red is {} — expected ≈250 for rect-local coords",
        right[0]
    );
}

#[test]
fn fill_is_shaped_to_the_rect_exterior_stays_transparent() {
    let rgba = fill_ramp();
    // Points well outside the [20,120]² rect must stay fully transparent — the
    // effect fill is clipped to the rect, not a full-surface flood.
    for (x, y) in [(5, 5), (W - 6, 5), (5, H - 6), (W - 6, H - 6), (140, 70)] {
        assert_eq!(
            px(&rgba, x, y)[3],
            0,
            "exterior point ({x},{y}) is not transparent — the effect fill \
             leaked beyond the rect"
        );
    }
}
