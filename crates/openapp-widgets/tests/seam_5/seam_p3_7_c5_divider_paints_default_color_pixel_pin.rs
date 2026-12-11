//! **P3.7.9 — Divider × Paint Matrix-1 closure (T3).**
//!
//! Audit Matrix-1 cell `Divider × Paint` was `◐ 1 [64]` pre-Phase-3.7
//! (the existing `spacer_divider.rs` test asserted a fill_rect was
//! emitted, but did NOT sample painted pixels). The P3.7.9 closure
//! lifts the cell to `✓` via this offscreen-Skia raster sample of the
//! central pixel of the painted hairline.
//!
//! # AP#15 disposition
//!
//! GREEN-on-landing per Phase 3.7 D1. The default color is a constant
//! `Color::rgba(0x80, 0x80, 0x80, 0xFF)` per
//! `crates/openapp-widgets/src/divider.rs:65`; no production change
//! required for this cell. Test asserts the central pixel matches.
//!
//! # AP#18 load-bearing analysis
//!
//! Revert `Divider::new()`'s default color literal from
//! `Color::rgba(0x80, 0x80, 0x80, 0xFF)` to any other RGB → the pixel
//! sample mismatches → tests RED.
//!
//! # Post-Wave-A1 palette migration
//!
//! Wave A.A1 (palette promotion) lands a `palette::DIVIDER_DEFAULT`
//! (or similar) constant containing `(0x80, 0x80, 0x80, 0xFF)`. The
//! literal assertions in this test will then reference the palette
//! constant. Per the card §6 Pitfall 3 + the closure-sharing protocol
//! §5, this update is atomic with the A1 production refactor.
//!
//! # hairline-parts (re-pointed, contract unchanged)
//!
//! The default is no longer a constant: it is THE derived rule color,
//! `openapp_style::defaults::rule(theme)` (`on_background` at `RULE_ALPHA`).
//! The pin still samples the central pixel of the painted hairline, now
//! against that color composited over the white backdrop under the stock
//! light theme the bare `PaintCtx` carries; the thickness override goes
//! through the `rule_style` part.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_style::Theme;
use openapp_widget::{HairlineStyle, Renderable, WidgetArena};
use openapp_widgets::{divider_horizontal, divider_vertical};

/// Surface dimensions. Wide enough that the hairline + background gap
/// give a clean central-pixel sample for both orientations.
const SURFACE_W: i32 = 80;
const SURFACE_H: i32 = 80;

/// Bounds rect inside which the divider paints. We give the horizontal
/// divider a thickness > 1.0 (3.0) so the central pixel of the
/// painted line is unambiguous under per-pixel sampling (a 1.0
/// thickness on a non-integer y-anchor lands on the boundary between
/// rows and Skia anti-aliases the fill). Production-default thickness
/// stays at 1.0; we override for the test only to avoid the
/// anti-alias ambiguity at the sample point.
const H_DIVIDER_THICKNESS: f32 = 3.0;
const V_DIVIDER_THICKNESS: f32 = 3.0;

/// The default divider color — `defaults::rule(Theme::light())` — as it
/// lands on the opaque white backdrop (straight-alpha "over" white).
fn expected_rgba() -> (u8, u8, u8, u8) {
    let c = openapp_style::defaults::rule(&Theme::light());
    let over_white = |ch: u8| -> u8 {
        let a = c.a() as i32;
        (255 + (ch as i32 - 255) * a / 255) as u8
    };
    (
        over_white(c.r()),
        over_white(c.g()),
        over_white(c.b()),
        0xFF,
    )
}

/// Per-channel tolerance for Skia anti-alias drift at sample-point
/// edges. With a 3.0-px thickness sampled at the row's vertical
/// center, the central pixel is interior to the filled rect (no
/// edge-AA contamination); however, alpha-compositing onto opaque
/// white can introduce ~1 LSB of premultiplied rounding so we admit
/// a 2-LSB tolerance to absorb that.
const RGB_EPS: i32 = 2;

fn read_rgba(surface: &mut skia_safe::Surface, x: i32, y: i32) -> (u8, u8, u8, u8) {
    let info = skia_safe::ImageInfo::new_n32_premul((1, 1), None);
    let mut buf = [0u8; 4];
    let ok = surface.read_pixels(&info, &mut buf, 4, (x, y));
    assert!(ok, "read_pixels failed at ({x},{y})");
    // n32 premul: BGRA on little-endian targets → return RGBA tuple.
    (buf[2], buf[1], buf[0], buf[3])
}

fn channel_match(actual: u8, expected: u8) -> bool {
    (actual as i32 - expected as i32).abs() <= RGB_EPS
}

fn assert_central_pixel_matches(
    surface: &mut skia_safe::Surface,
    sample_x: i32,
    sample_y: i32,
    orientation_label: &str,
) {
    let (r, g, b, a) = read_rgba(surface, sample_x, sample_y);
    let (exp_r, exp_g, exp_b, exp_a) = expected_rgba();
    assert!(
        channel_match(r, exp_r)
            && channel_match(g, exp_g)
            && channel_match(b, exp_b)
            && channel_match(a, exp_a),
        "P3.7.9 T3 — {orientation_label} divider central pixel at \
         ({sample_x},{sample_y}) must match the default rule color \
         (defaults::rule over white: R={exp_r:#04x}, G={exp_g:#04x}, \
         B={exp_b:#04x}, A={exp_a:#04x}) within {RGB_EPS} LSB. \
         Got (R={r:#04x}, G={g:#04x}, B={b:#04x}, A={a:#04x}). \
         The Divider's default ink is `defaults::rule(theme)`; paint any \
         other color → this assertion flips RED (the AP#18 load-bearing \
         property).",
    );
}

fn render_divider<W: Renderable + ?Sized>(widget: &W, bounds: Rect) -> skia_safe::Surface {
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("test surface");
    // Clear to opaque white so any non-painted region reads as white;
    // the central pixel of the painted hairline must differ.
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
    let mut painter = build_test_painter(surface);
    // Belt-and-suspenders white background via the painter API too.
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
        },
        &Paint::Solid(Color::rgba(0xFF, 0xFF, 0xFF, 0xFF)),
    );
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
        widget.paint(&mut ctx, bounds);
    }
    drain_test_painter(painter).expect("test-mode painter yields surface")
}

// SEAM-TEST-TAXONOMY: cell=D3×L5; kind=mechanism-witness; mechanism=Divider paints its default color (defaults::rule — on_background at RULE_ALPHA; was the 0x80 grey DIVIDER_DEFAULT) at the central pixel of the painted hairline — direct offscreen-Skia sample
#[test]
fn divider_horizontal_paints_default_color_at_central_pixel() {
    // Bounds anchored at (10, 30) — divider paints horizontally across
    // 60px (10..70) at y=30..33 (thickness 3.0). Central sample point:
    // (40, 31) — interior to the filled rect, away from the AA edge.
    let bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(10.0, 30.0),
        size: Size {
            width: 60.0,
            height: H_DIVIDER_THICKNESS,
        },
    };
    let d = divider_horizontal().rule_style(HairlineStyle::new().thickness(H_DIVIDER_THICKNESS));
    let mut surface = render_divider(&d, bounds);
    assert_central_pixel_matches(&mut surface, 40, 31, "horizontal");
}

// SEAM-TEST-TAXONOMY: cell=D3×L5; kind=mechanism-witness; mechanism=divider_vertical paints the default rule color at the central pixel — vertical orientation parity with horizontal
#[test]
fn divider_vertical_paints_default_color_at_central_pixel() {
    // Bounds anchored at (30, 10) — divider paints vertically down 60px
    // (10..70) at x=30..33 (thickness 3.0). Central sample point:
    // (31, 40) — interior to the filled rect.
    let bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(30.0, 10.0),
        size: Size {
            width: V_DIVIDER_THICKNESS,
            height: 60.0,
        },
    };
    let d = divider_vertical().rule_style(HairlineStyle::new().thickness(V_DIVIDER_THICKNESS));
    let mut surface = render_divider(&d, bounds);
    assert_central_pixel_matches(&mut surface, 31, 40, "vertical");
}
