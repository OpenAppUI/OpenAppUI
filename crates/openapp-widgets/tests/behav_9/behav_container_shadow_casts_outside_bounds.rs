//! **Container `.shadow()` casts real ink OUTSIDE its box (behavioral pixel
//! witness).**
//!
//! `Container::shadow(Shadow)` is a public builder that reads as working, but
//! the P0.9 paint stub handed the Skia `draw_shadow` an EMPTY `Path::new()`,
//! and the Skia backend early-returns on a geometry-less path
//! (`skia/painter.rs::draw_shadow`, `path.skia == None`). So a container with
//! a `.shadow(..)` compiled, laid out, and painted its background — but cast
//! ZERO shadow pixels. `examples/model-chat` even documents the no-op in
//! `src/tokens.rs` and builds depth from layered surfaces instead.
//!
//! The fix builds the container's REAL rounded-rect silhouette
//! (`Path::rounded_rect(bounds, corner_radius)`, the same `RRect::new_rect_xy`
//! that `fill_rrect` uses) and casts the shadow from THAT.
//!
//! This witness rasterizes a `Container` — solid background + corner radius +
//! a downward-offset shadow — into a real Skia surface over a white backdrop,
//! at an INSET rect so there is room around it, and reads the pixels back. It
//! asserts:
//!
//!   * WITH `.shadow(..)`: a pixel BELOW the box (in the shadow's `dy`-offset
//!     band, clear of the opaque fill) is NON-white — real shadow ink outside
//!     the box.
//!   * WITHOUT `.shadow(..)`: that SAME pixel is white — nothing is painted
//!     outside the box, proving the positive probe reads shadow ink, not fill
//!     bleed or an off-box artifact.
//!
//! Both cases also assert the box interior is the solid fill, so a "the
//! container painted nothing" degenerate cannot false-green the no-shadow leg.
//!
//! # Why RED at the pre-fix HEAD (right reason)
//!
//! At HEAD `draw_shadow` receives `Path::new()` (empty) → the Skia impl
//! no-ops → no shadow pixels → the below-box probe is white → the
//! `!is_white(below)` assertion in `shadow_casts_ink_below_the_box` fails.
//!
//! # Load-bearing (AP#18)
//!
//! Revert the container fix (pass `Path::new()` again) and the shadow ink
//! vanishes → `shadow_casts_ink_below_the_box` goes RED. Revert
//! `Path::rounded_rect` to an empty path and the same arm goes RED. The test
//! pins the shadow WIRING, not a draw-call count.

#![forbid(unsafe_code)]

use openapp_widgets::Styled;
use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter, Shadow};
use openapp_widget::{Renderable, WidgetArena};
use openapp_widgets::{container, Container};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const W: i32 = 240;
const H: i32 = 200;

/// The container is painted at this INSET rect so there is white margin on
/// every side for the shadow to fall into. Box spans x∈[60,180], y∈[40,130].
const BOX: openapp_geo::space::Rect<openapp_geo::space::Committed> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(60.0, 40.0),
    size: Size {
        width: 120.0,
        height: 90.0,
    },
};

/// Opaque, unmistakably-blue fill — distinct from BOTH the white backdrop and
/// the grey shadow, so any non-white pixel OUTSIDE the box is unambiguously
/// shadow (never fill bleed).
const FILL: Color = Color::rgba(0x20, 0x60, 0xF0, 0xFF);

/// A strong, mostly-opaque, DOWNWARD-offset shadow. `dy = 12` pushes the
/// casting silhouette below the box; `blur = 4` keeps the band solid a few
/// pixels in; `spread = 0` isolates the offset as the only footprint mover.
const SHADOW: Shadow = Shadow::new(
    openapp_geo::space::Point::new(0.0, 12.0),
    4.0,
    Color::from_rgba_u32(0x00_00_00_C0),
);

/// Probe INSIDE the box (over the opaque fill), well clear of every edge.
const IN_X: u32 = 120;
const IN_Y: u32 = 85;

/// Probe BELOW the box: 5px under the box bottom (130) and 7px inside the
/// `dy`-offset shadow band (bottom edge ≈ 130+12 = 142). Outside the fill,
/// inside the shadow.
const BELOW_X: u32 = 120;
const BELOW_Y: u32 = 135;

/// Rasterize a `Container` painted at [`BOX`] over a white backdrop and return
/// the RGBA8 (unpremul) framebuffer. Everything Skia stays on the signals
/// worker thread ([`on_main`]).
fn render(build: impl FnOnce() -> Container + Send + 'static) -> Vec<u8> {
    on_main(move || {
        let info = skia_safe::ImageInfo::new_n32_premul((W, H), None);
        let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
        surface
            .canvas()
            .clear(skia_safe::Color::from_argb(0xFF, 0xFF, 0xFF, 0xFF));
        let mut painter = build_test_painter(surface);

        let theme = openapp_style::Theme::light();
        let arena = WidgetArena::new();
        let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
        let widget = build();
        {
            let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
                &mut painter as &mut dyn Painter,
                &theme,
                1.0,
                widget_id,
                &arena,
            );
            widget.paint(&mut ctx, BOX);
        }

        let mut surface =
            drain_test_painter(painter).expect("test-mode painter must return its surface");
        read_rgba(&mut surface)
    })
}

/// Read the surface back as canonical RGBA8 (`Unpremul`, `W * 4`-byte rows).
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

fn px(rgba: &[u8], x: u32, y: u32) -> [u8; 4] {
    let o = (y as usize) * (W as usize) * 4 + (x as usize) * 4;
    [rgba[o], rgba[o + 1], rgba[o + 2], rgba[o + 3]]
}

/// Visibly white (the untouched backdrop) — every channel near 0xFF.
fn is_white(p: [u8; 4]) -> bool {
    p[0] >= 250 && p[1] >= 250 && p[2] >= 250
}

/// The opaque blue fill — high blue, low red/green (generous AA tolerance).
fn is_blue_fill(p: [u8; 4]) -> bool {
    p[2] >= 180 && p[0] <= 90 && p[1] <= 160
}

// ── The headline: `.shadow()` casts ink OUTSIDE the box ────────────────────

#[test]
fn shadow_casts_ink_below_the_box() {
    let frame = render(|| {
        container()
            .background(Paint::Solid(FILL))
            .corner_radius(16.0)
            .shadow(SHADOW)
    });

    // Sanity: the container actually painted its fill inside the box (guards
    // the below-box probe against a vacuous "nothing painted anywhere" pass).
    let inside = px(&frame, IN_X, IN_Y);
    assert!(
        is_blue_fill(inside),
        "fixture: the container's own fill must cover its box interior; got \
         RGBA {inside:?} at ({IN_X},{IN_Y}), expected ~blue \
         ({}, {}, {}).",
        FILL.r(),
        FILL.g(),
        FILL.b(),
    );

    // Headline: a pixel BELOW the box — outside the opaque fill, inside the
    // dy-offset shadow band — must be NON-white shadow ink. At the pre-fix
    // HEAD `draw_shadow` got an empty `Path::new()` → no-op → this reads white.
    let below = px(&frame, BELOW_X, BELOW_Y);
    assert!(
        !is_white(below),
        "Container::shadow cast NO ink: the pixel at ({BELOW_X},{BELOW_Y}) — \
         5px below the box (bottom y=130), inside the dy=12 shadow band — is \
         white {below:?}. The shadow must be cast from the container's real \
         rounded-rect silhouette (`Path::rounded_rect(bounds, corner_radius)`), \
         not an empty `Path::new()` (which the Skia `draw_shadow` no-ops on).",
    );
}

// ── The negative control: no `.shadow()` ⇒ NO ink outside the box ──────────

#[test]
fn no_shadow_leaves_the_outside_untouched() {
    let frame = render(|| {
        container()
            .background(Paint::Solid(FILL))
            .corner_radius(16.0)
        // NO .shadow(..)
    });

    // The container still paints its fill — proving it rendered at all, so the
    // white-outside assertion below is a genuine "no shadow", not "no paint".
    let inside = px(&frame, IN_X, IN_Y);
    assert!(
        is_blue_fill(inside),
        "the no-shadow container must still paint its fill; got RGBA {inside:?} \
         at ({IN_X},{IN_Y}).",
    );

    // With no shadow configured, the pixel below the box is untouched backdrop.
    // This pins the probe location as genuinely OUTSIDE the box, so the
    // positive test's non-white truly comes from the shadow.
    let below = px(&frame, BELOW_X, BELOW_Y);
    assert!(
        is_white(below),
        "a container with NO .shadow() call must not paint outside its box; the \
         pixel at ({BELOW_X},{BELOW_Y}) is {below:?}, expected white. (If this \
         is non-white, the box is casting ink it was never asked for, or the \
         probe is not actually outside the box.)",
    );
}
