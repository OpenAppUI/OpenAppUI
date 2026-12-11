//! BEHAVIORAL witness for the icon-only button glyph-centering fix — an
//! `button("").icon(x)` / `toggle_button("").icon(x)` (an EMPTY label, so the
//! icon is the button's ONLY visible content) must center its glyph on the
//! button's center, NOT `ICON_LABEL_GAP / 2` off toward where the (nonexistent)
//! label would sit. The band-aid-immune downstream observable is read from REAL
//! painted pixels on a Skia raster surface — NOT a return value, NOT a config
//! getter, NOT source text, NOT a trace proxy:
//!
//! 1. **Leading icon-only Button:** a `Button::new("").icon(glyph)` (default
//!    `Leading`) painted through its GENUINE production `Renderable::paint` into
//!    a square bounds lays the icon glyph's horizontal ink center ON the
//!    button's horizontal center.
//! 2. **Trailing icon-only Button:** the same for
//!    `.icon_position(Trailing)` — a trailing-icon-only button is ALSO centered
//!    (the pre-fix bug shifted it the OTHER way by `GAP/2`).
//! 3. **Icon-only ToggleButton:** the same for `ToggleButton::new("").icon(g)`
//!    (ToggleButton ships only a Leading icon).
//!
//! # Why these are band-aid-immune (REAL pixels, not a proxy)
//!
//! The observable is the actual Skia surface the production `Renderable::paint`
//! drew into, read back pixel-by-pixel via `surface.read_pixels`. `Button` /
//! `ToggleButton` expose NO "icon rect" getter; the assertion reads painted
//! output downstream of `Painter::draw_image`. The button's full opaque extent
//! (`fill_rrect(bounds, …)`, button.rs) gives the button center; the RED-tinted
//! glyph gives the icon center; the two must coincide.
//!
//! # The defect these pin (pre-fix RED)
//!
//! Both paint bodies reserved `button_icon_box + ICON_LABEL_GAP` for the icon
//! group even with an EMPTY label (`ls.width == 0`), so the centered group was
//! `GAP` (4px) too wide and the lone glyph landed `GAP/2` (2px) off-center — a
//! Leading glyph 2px LEFT, a Trailing glyph 2px RIGHT. Restoring that
//! unconditional `+ ICON_LABEL_GAP` reservation drives all three tests RED
//! (`|glyph_center - button_center| ≈ 2.0`, past the `< 1.0` tolerance);
//! gating the gap on `ls.width > 0.0` makes them GREEN (`≈ 0`).
//!
//! Vertical placement (`icon_y`) is unchanged by the fix and is not asserted
//! here — the defect and its fix are purely horizontal.
//!
//! Run (single named target only — never the whole-crate suite, which carries
//! an intentional RED-spec backlog):
//!
//! ```text
//! cargo test -p openapp-widgets --test behav_icon_only_button_glyph_centered
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Icon as IconResource, Paint, Painter};
use openapp_style::ComputedStyle;
use openapp_widget::{Renderable, WidgetArena};
use openapp_widgets::{Button, IconPosition, ToggleButton};

use common::on_main;

/// A single solid-fill rect covering most of a 100×100 viewBox, CENTERED in the
/// box (`x=5 width=90` ⇒ spans [5,95], center 50). `.tint(RED)` masks the
/// authored fill to solid RED so the glyph's painted ink is a centered red block
/// whose horizontal center == the icon box center — i.e. the glyph center the
/// paint body computes.
const SOLID_RECT_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
  <rect x="5" y="5" width="90" height="90" fill="#FFFFFF"/>
</svg>"##;

/// Surface the button paints into (logical == device at scale 1.0). Comfortably
/// larger than the square bounds so nothing clips at the edge.
const SURFACE_W: i32 = 80;
const SURFACE_H: i32 = 80;

/// A fixed SQUARE bounds (mirrors the circular send-button repro: a small square
/// icon-only button). Origin offset inside the surface; center at (32, 32).
const BOUNDS: openapp_geo::space::Rect<openapp_geo::space::Committed> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(12.0, 12.0),
    size: Size {
        width: 40.0,
        height: 40.0,
    },
};

/// Build a fresh RED-tinted icon RESOURCE (the type `Button::icon` takes).
fn red_icon() -> IconResource {
    IconResource::template(SOLID_RECT_SVG)
        .expect("parse solid-rect SVG fixture")
        .tint(Color::rgb(0xFF, 0x00, 0x00))
}

/// Canonical platform-independent RGBA8888/Unpremul ImageInfo (`[R,G,B,A]` per
/// pixel regardless of the surface's native kN32 byte order, which differs by
/// arch — a red-vs-background assertion exposes that ambiguity, so we read
/// canonical).
fn canonical_rgba_info(w: i32, h: i32) -> skia_safe::ImageInfo {
    skia_safe::ImageInfo::new(
        (w, h),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    )
}

/// Read the whole surface back as canonical RGBA bytes.
fn read_surface(surface: &mut skia_safe::Surface) -> Vec<u8> {
    let info = canonical_rgba_info(SURFACE_W, SURFACE_H);
    let row_bytes = (SURFACE_W as usize) * 4;
    let mut buf = vec![0u8; (SURFACE_H as usize) * row_bytes];
    let ok = surface.read_pixels(&info, &mut buf, row_bytes, (0, 0));
    assert!(ok, "whole-surface read_pixels failed");
    buf
}

/// Horizontal bounding box `(min_x, max_x)` of every pixel matching `pred`
/// (canonical `(r,g,b,a)`), or `None` when no pixel matches.
fn x_extent(buf: &[u8], pred: impl Fn(u8, u8, u8, u8) -> bool) -> Option<(i32, i32)> {
    let row_bytes = (SURFACE_W as usize) * 4;
    let mut min_x = i32::MAX;
    let mut max_x = -1;
    for y in 0..SURFACE_H {
        for x in 0..SURFACE_W {
            let i = (y as usize) * row_bytes + (x as usize) * 4;
            let (r, g, b, a) = (buf[i], buf[i + 1], buf[i + 2], buf[i + 3]);
            if pred(r, g, b, a) {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
            }
        }
    }
    (max_x >= 0).then_some((min_x, max_x))
}

/// Any painted (opaque-enough) pixel = the button's filled background rrect
/// (spanning the full `bounds` per `fill_rrect(bounds, …)`) UNION the glyph. The
/// glyph is a subset centered within the background, so the union's horizontal
/// extent == the full button width ⇒ its center == the button center.
fn is_painted(_r: u8, _g: u8, _b: u8, a: u8) -> bool {
    a > 40
}

/// RED-dominant opaque pixel = the tinted icon glyph.
fn is_icon_red(r: u8, g: u8, b: u8, a: u8) -> bool {
    a > 40 && r > 150 && g < 90 && b < 90
}

/// Run the genuine layout solve (state exercise) then paint through the REAL
/// production `Renderable::paint` into the fixed square `BOUNDS` at scale 1.0;
/// return the drained surface.
fn render_button(button: &Button) -> skia_safe::Surface {
    let _theme = ComputedStyle::from_theme(&openapp_style::Theme::light());

    let mut painter = fresh_painter();
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    let mut ctx = openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light())
        .clone()
        .scale_factor(1.0)
        .context(&mut painter, widget_id, &arena);
    button.paint(&mut ctx, BOUNDS);
    drain_test_painter(painter).expect("test-mode painter yields surface")
}

/// Paint `toggle` through its REAL production `Renderable::paint` into the fixed
/// square `BOUNDS` at scale 1.0; return the drained surface.
fn render_toggle(toggle: &ToggleButton) -> skia_safe::Surface {
    let mut painter = fresh_painter();
    let theme = openapp_style::Theme::light();
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    let mut ctx =
        openapp_widgets_testkit::themed_paint_ctx(&mut painter, &theme, 1.0, widget_id, &arena);
    toggle.paint(&mut ctx, BOUNDS);
    drain_test_painter(painter).expect("test-mode painter yields surface")
}

/// Fresh transparent surface + test painter (touched once so its trace counters
/// initialise before the widget paint body runs).
fn fresh_painter() -> openapp_paint::SkiaPainter<'static> {
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("test surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(0, 0, 0, 0));
    let mut painter = build_test_painter(surface);
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 0.0,
                height: 0.0,
            },
        },
        &Paint::Solid(Color::rgba(0, 0, 0, 0)),
    );
    painter
}

/// Shared assertion: the glyph's horizontal ink center coincides with the
/// button's horizontal center (within a sub-pixel tolerance that the pre-fix
/// `GAP/2 ≈ 2.0px` offset clears).
fn assert_glyph_centered(buf: &[u8], who: &str) {
    let (btn_min, btn_max) =
        x_extent(buf, is_painted).expect("the button must paint an opaque background rrect");
    let (glyph_min, glyph_max) =
        x_extent(buf, is_icon_red).expect("the tinted icon glyph must paint RED pixels");

    let btn_center = (btn_min + btn_max) as f32 / 2.0;
    let glyph_center = (glyph_min + glyph_max) as f32 / 2.0;
    let off = (glyph_center - btn_center).abs();

    assert!(
        off < 1.0,
        "{who}: an icon-only button must center its glyph on the button center — glyph x-center \
         {glyph_center:.1} (ink {glyph_min}..{glyph_max}) is {off:.1}px off the button x-center \
         {btn_center:.1} (extent {btn_min}..{btn_max}); the pre-fix ICON_LABEL_GAP/2 bug lands it \
         ~2.0px off"
    );
}

// ── (1) Leading icon-only Button centers its glyph. ──────────────────────────

#[test]
fn icon_only_leading_button_centers_glyph() {
    // `on_main` serializes each body onto ONE worker thread so the
    // main-thread-pinned `openapp-signals` runtime (reached via the reactive
    // label Signal) is not touched from cargo's parallel test threads — the
    // documented thread-affinity flake (task_7cb0d392). No assertion change.
    on_main(|| {
        let button = Button::new("")
            .icon(red_icon())
            .icon_position(IconPosition::Leading);
        let mut surf = render_button(&button);
        let buf = read_surface(&mut surf);
        assert_glyph_centered(&buf, "Leading Button");
    });
}

// ── (2) Trailing icon-only Button centers its glyph. ─────────────────────────

#[test]
fn icon_only_trailing_button_centers_glyph() {
    on_main(|| {
        let button = Button::new("")
            .icon(red_icon())
            .icon_position(IconPosition::Trailing);
        let mut surf = render_button(&button);
        let buf = read_surface(&mut surf);
        assert_glyph_centered(&buf, "Trailing Button");
    });
}

// ── (3) Icon-only ToggleButton centers its glyph. ────────────────────────────

#[test]
fn icon_only_toggle_button_centers_glyph() {
    on_main(|| {
        let toggle = ToggleButton::new("", openapp_signals::Signal::new(false)).icon(red_icon());
        let mut surf = render_toggle(&toggle);
        let buf = read_surface(&mut surf);
        assert_glyph_centered(&buf, "ToggleButton");
    });
}
