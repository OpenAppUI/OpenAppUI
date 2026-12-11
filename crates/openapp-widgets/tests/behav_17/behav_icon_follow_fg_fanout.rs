//! BEHAVIORAL pixel witness (fan-out) — an UNTINTED icon glyph FOLLOWS the
//! control's resolved foreground on `Chip` and the `Toolbar` overflow
//! indicator, read from REAL Skia pixels the production paint drew.
//!
//! # The observable (theme-agnostic, no colour-control needed)
//!
//! The glyph fixture is authored a UNIQUE colour — pure MAGENTA (`#FF00FF`) —
//! that NEITHER control ever otherwise paints. So the presence of magenta
//! pixels means, and only means, the glyph rendered in its AUTHORED colour:
//!
//!   - `chip_untinted_glyph_no_longer_authored` — a `Chip` with an UNTINTED
//!     magenta-authored glyph paints ZERO magenta pixels: the glyph now follows
//!     the chip's `label_color` (via `rasterized_image_or_tinted(.., label_color)`).
//!   - `toolbar_overflow_untinted_glyph_no_longer_authored` — a `Toolbar` forced
//!     into overflow with `.overflow_icon(untinted magenta)` paints ZERO magenta
//!     pixels: the overflow glyph now follows the SAME `indicator_fg` the
//!     three-dots fallback uses (via `rasterized_image_or_tinted(.., indicator_fg)`).
//!
//! Each is paired with an explicit-tint GUARD that proves the glyph DOES render
//! at that site (so the "no magenta" assertion can never pass vacuously) AND
//! that the explicit-tint channel still wins:
//!
//!   - `chip_explicit_tint_glyph_still_renders_magenta`
//!   - `toolbar_overflow_explicit_tint_glyph_still_renders_magenta`
//!
//! Band-aid immunity: a paint body still calling `rasterized_image(..)` renders
//! the untinted glyph AUTHORED magenta → the "no magenta" assertions re-RED.
//! The explicit-tint guards stay green either way (magenta present).
//!
//! # AP#18 revert-replay (confirmed empirically by the maker)
//!
//! Reverting `chip/chip_widget.rs`'s blit re-REDs the chip "no magenta"
//! assertion; reverting `toolbar.rs`'s overflow-glyph blit re-REDs the toolbar
//! one.
//!
//! Run: `cargo test -p openapp-widgets --test behav_icon_follow_fg_fanout`

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::num::NonZeroU64;

use openapp_geo::{BoxConstraints, Size, WidgetId};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Icon as IconResource, Paint, Painter};
use openapp_widget::WidgetArena;
use openapp_widgets::{button, toolbar, ButtonVariant, Chip, Toolbar};

use common::on_main;

/// A solid rect covering most of a 100×100 viewBox. Authored MAGENTA — its
/// UNTINTED rasterization is a block of magenta pixels (a colour no themed
/// control paints), so magenta presence uniquely marks an AUTHORED render.
const MAGENTA_GLYPH_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
  <rect x="5" y="5" width="90" height="90" fill="#FF00FF"/>
</svg>"##;

const MAGENTA: Color = Color::rgb(0xFF, 0x00, 0xFF);

/// An UNTINTED magenta-authored glyph (renders authored-magenta until a
/// fallback tint is applied at paint time).
fn magenta_authored_glyph() -> IconResource {
    IconResource::template(MAGENTA_GLYPH_SVG).expect("parse magenta-glyph SVG fixture")
}

/// A glyph carrying an EXPLICIT magenta tint (the explicit channel — renders
/// magenta regardless of the control's foreground).
fn magenta_tinted_glyph() -> IconResource {
    // Authored black, but explicitly tinted magenta so the mask is magenta.
    IconResource::template(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
  <rect x="5" y="5" width="90" height="90" fill="#000000"/>
</svg>"##,
    )
    .expect("parse black-glyph SVG fixture")
    .tint(MAGENTA)
}

/// MAGENTA-dominant opaque pixel = an authored (or explicitly magenta-tinted)
/// glyph. Distinct from blue (r=0), the chip fill, and the toolbar dots.
fn is_magenta(r: u8, g: u8, b: u8, a: u8) -> bool {
    a > 40 && r > 150 && b > 150 && g < 90
}

// ───────────────────────────── Chip ─────────────────────────────────────────

const CHIP_SURFACE_W: i32 = 400;
const CHIP_SURFACE_H: i32 = 80;

fn resolve_chip_bounds<W: openapp_widget::Widget + 'static>(
    w: impl FnOnce() -> W,
) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    let size = openapp_widgets_testkit::Solve::new(BoxConstraints {
        min: Size {
            width: 0.0,
            height: 0.0,
        },
        max: Size {
            width: CHIP_SURFACE_W as f32,
            height: CHIP_SURFACE_H as f32,
        },
    })
    .size(w);
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(12.0, 12.0),
        size,
    }
}

fn render_chip<W: openapp_widget::Widget>(
    w: &W,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> skia_safe::Surface {
    let info = skia_safe::ImageInfo::new_n32_premul((CHIP_SURFACE_W, CHIP_SURFACE_H), None);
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
    let theme = openapp_style::Theme::light();
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    let mut ctx =
        openapp_widgets_testkit::themed_paint_ctx(&mut painter, &theme, 1.0, widget_id, &arena);
    let mut owner = openapp_widgets_testkit::FixtureGeometry::default();
    owner.publish_with_theme(
        w,
        bounds,
        ctx.theme.clone(),
        ctx.app_theme_handle(),
        ctx.direction,
        ctx.arena.pseudo_state_bits(ctx.widget_id()),
    );
    openapp_signals::SignalRuntime::settle_derived();
    let geometry = openapp_widget::GeometryCtx::new_detached(
        &ctx.theme,
        ctx.app_theme(),
        ctx.arena,
        ctx.widget_id(),
        openapp_geo::Rect::new(0.0, 0.0, CHIP_SURFACE_W as f32, CHIP_SURFACE_H as f32),
        ctx.scale_factor,
        ctx.direction,
    );
    geometry.prepare_detached(w, bounds);
    openapp_signals::SignalRuntime::settle_derived();
    owner.paint_body(&mut ctx, w);
    drain_test_painter(painter).expect("test-mode painter yields surface")
}

fn chip_magenta_count(capture_case: &str, chip: impl Fn() -> Chip) -> u32 {
    let bounds = resolve_chip_bounds(&chip);
    let mut surface = render_chip(&chip(), bounds);
    crate::w414_pixel_capture::with_rgba8888_unpremul_count(
        capture_case,
        CHIP_SURFACE_W,
        CHIP_SURFACE_H,
        is_magenta,
        |predicate| count_pixels(&mut surface, CHIP_SURFACE_W, CHIP_SURFACE_H, predicate),
    )
}

#[test]
fn chip_untinted_glyph_no_longer_authored() {
    let magenta = on_main(|| {
        chip_magenta_count(
            "behav_icon_follow_fg_fanout::chip_untinted_glyph_no_longer_authored",
            || Chip::new("Tag").icon(magenta_authored_glyph()),
        )
    });
    assert_eq!(
        magenta, 0,
        "a Chip's UNTINTED leading glyph must follow the chip `label_color` (via \
         `rasterized_image_or_tinted(.., label_color)`), NOT render its authored magenta. Got \
         {magenta} magenta pixels — the blit is still `rasterized_image(..)` (authored)."
    );
}

#[test]
fn chip_explicit_tint_glyph_still_renders_magenta() {
    let magenta = on_main(|| {
        chip_magenta_count(
            "behav_icon_follow_fg_fanout::chip_explicit_tint_glyph_still_renders_magenta",
            || Chip::new("Tag").icon(magenta_tinted_glyph()),
        )
    });
    assert!(
        magenta > 0,
        "a Chip whose glyph carries an EXPLICIT `.tint(MAGENTA)` must still paint magenta (the \
         explicit tint wins over the fg fallback, and this proves the glyph DOES render at this \
         site — the 'no magenta' witness is not vacuous). Got {magenta} magenta pixels."
    );
}

// ─────────────────────────── Toolbar overflow ───────────────────────────────

/// The stock toolbar band in whole pixels — the heading row pitch the widget
/// resolves (card api-tuning-consts; was the `DEFAULT_TOOLBAR_HEIGHT` constant).
fn toolbar_height() -> i32 {
    Toolbar::stock_bar_height_for_test() as i32
}
/// Narrow width so the 7 buttons genuinely overflow → the production
/// `show_overflow_indicator` self-flips true (the real overflow-forcing path).
const NARROW_W: i32 = 200;

fn seven_buttons() -> Toolbar {
    openapp_widget::build_arena::paint_build(|| {
        toolbar()
            .child(button("New").variant(ButtonVariant::Toolbar))
            .child(button("Open").variant(ButtonVariant::Toolbar))
            .child(button("Save").variant(ButtonVariant::Toolbar))
            .separator()
            .child(button("Cut").variant(ButtonVariant::Toolbar))
            .child(button("Copy").variant(ButtonVariant::Toolbar))
            .child(button("Paste").variant(ButtonVariant::Toolbar))
            .child(button("Find").variant(ButtonVariant::Toolbar))
    })
}

fn render_overflow_toolbar(tb: Toolbar) -> skia_safe::Surface {
    let info = skia_safe::ImageInfo::new_n32_premul((NARROW_W, toolbar_height()), None);
    let mut surface =
        skia_safe::surfaces::raster(&info, None, None).expect("test surface allocation");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
    let mut painter = build_test_painter(surface);
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: NARROW_W as f32,
                height: toolbar_height() as f32,
            },
        },
        &Paint::Solid(Color::rgba(255, 255, 255, 255)),
    );
    let theme_fixture = openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light());
    // Seed the overflow decision the connected solve publishes for seven
    // buttons @ 80 + the separator @ 9 at the narrow width.
    let mut measured = vec![80.0; 8];
    measured[3] = 9.0;
    tb.publish_overflow_for_test(theme_fixture.computed_style(), measured, NARROW_W as f32);
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    let mut ctx = theme_fixture
        .clone()
        .scale_factor(1.0)
        .context(&mut painter, widget_id, &arena);
    let bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: NARROW_W as f32,
            height: toolbar_height() as f32,
        },
    };
    let mut owner = openapp_widgets_testkit::FixtureGeometry::default();
    owner.publish_with_theme(
        &tb,
        bounds,
        ctx.theme.clone(),
        ctx.app_theme_handle(),
        ctx.direction,
        ctx.arena.pseudo_state_bits(ctx.widget_id()),
    );
    openapp_signals::SignalRuntime::settle_derived();
    let geometry = openapp_widget::GeometryCtx::new_detached(
        &ctx.theme,
        ctx.app_theme(),
        ctx.arena,
        ctx.widget_id(),
        openapp_geo::Rect::new(0.0, 0.0, NARROW_W as f32, toolbar_height() as f32),
        ctx.scale_factor,
        ctx.direction,
    );
    geometry.prepare_detached(&tb, bounds);
    openapp_signals::SignalRuntime::settle_derived();
    owner.paint_body(&mut ctx, &tb);
    drain_test_painter(painter).expect("test-mode painter yields surface")
}

fn overflow_toolbar_magenta_count(capture_case: &str, tb: Toolbar) -> u32 {
    let mut surface = render_overflow_toolbar(tb);
    crate::w414_pixel_capture::with_rgba8888_unpremul_count(
        capture_case,
        NARROW_W,
        toolbar_height(),
        is_magenta,
        |predicate| count_pixels(&mut surface, NARROW_W, toolbar_height(), predicate),
    )
}

#[test]
fn toolbar_overflow_untinted_glyph_no_longer_authored() {
    let magenta = on_main(|| {
        overflow_toolbar_magenta_count(
            "behav_icon_follow_fg_fanout::toolbar_overflow_untinted_glyph_no_longer_authored",
            seven_buttons().overflow_icon(magenta_authored_glyph()),
        )
    });
    assert_eq!(
        magenta, 0,
        "the Toolbar overflow indicator's UNTINTED glyph must follow the SAME `indicator_fg` the \
         three-dots fallback uses (via `rasterized_image_or_tinted(.., indicator_fg)`), NOT render \
         its authored magenta. Got {magenta} magenta pixels — the overflow blit is still \
         `rasterized_image(..)` (authored)."
    );
}

#[test]
fn toolbar_overflow_explicit_tint_glyph_still_renders_magenta() {
    let magenta = on_main(|| {
        overflow_toolbar_magenta_count("behav_icon_follow_fg_fanout::toolbar_overflow_explicit_tint_glyph_still_renders_magenta", seven_buttons().overflow_icon(magenta_tinted_glyph()))
    });
    assert!(
        magenta > 0,
        "a Toolbar overflow glyph with an EXPLICIT `.tint(MAGENTA)` must still paint magenta (the \
         explicit tint wins, and this proves the overflow glyph DOES render — the 'no magenta' \
         witness is not vacuous). Got {magenta} magenta pixels."
    );
}

#[test]
fn w414_translucent_counter_is_unpremul_and_not_premul() {
    on_main(|| {
        let info = skia_safe::ImageInfo::new_n32_premul((3, 2), None);
        let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("alpha fixture");
        surface.canvas().clear(skia_safe::Color::TRANSPARENT);
        let mut paint = skia_safe::Paint::default();
        paint.set_anti_alias(false);
        for (x, y, color) in [
            (0.0, 0.0, skia_safe::Color::from_argb(128, 255, 0, 0)),
            (2.0, 0.0, skia_safe::Color::from_argb(64, 0, 255, 0)),
            (0.0, 1.0, skia_safe::Color::from_rgb(0, 0, 255)),
            (2.0, 1.0, skia_safe::Color::from_rgb(19, 37, 83)),
        ] {
            paint.set_color(color);
            surface
                .canvas()
                .draw_rect(skia_safe::Rect::from_xywh(x, y, 1.0, 1.0), &paint);
        }
        let mut premul = [0u8; 24];
        let premul_info = skia_safe::ImageInfo::new(
            (3, 2),
            skia_safe::ColorType::RGBA8888,
            skia_safe::AlphaType::Premul,
            None,
        );
        assert!(surface.read_pixels(&premul_info, &mut premul, 12, (0, 0)));
        assert_eq!(
            premul,
            [
                128, 0, 0, 128, 0, 0, 0, 0, 0, 64, 0, 64, 0, 0, 255, 255, 0, 0, 0, 0, 19, 37, 83,
                255
            ]
        );
        let red = crate::w414_pixel_capture::with_rgba8888_unpremul_count(
            "w414-translucent-counter",
            3,
            2,
            |r, g, b, a| (r, g, b, a) == (255, 0, 0, 128),
            |predicate| count_pixels(&mut surface, 3, 2, predicate),
        );
        assert_eq!(red, 1, "the counter must expose straight red at alpha128");
        assert_eq!(
            count_pixels(&mut surface, 3, 2, |r, g, b, a| (r, g, b, a)
                == (128, 0, 0, 128)),
            0,
            "premultiplied channels must not silently reach the Unpremul predicate"
        );
        assert_eq!(count_pixels(&mut surface, 3, 2, |_, _, _, _| true), 6);
        assert_eq!(count_pixels(&mut surface, 3, 2, |_, _, _, _| false), 0);
        assert_eq!(
            count_pixels(&mut surface, 3, 2, |r, g, b, a| (r, g, b, a)
                == (0, 0, 0, 0)),
            2
        );
    });
}

use openapp_widgets_testkit::count_surface_rgba8888_unpremul as count_pixels;
