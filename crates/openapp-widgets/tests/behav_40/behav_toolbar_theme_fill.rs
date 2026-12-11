//! toolbar-theme-fill — the Toolbar backdrop tracks the ACTIVE app `Theme`.
//!
//! Regression witness for the reported defect: on a custom dark theme the
//! `Toolbar` band rendered as a LIGHT grey strip clashing with the themed
//! (dark) panes below it. Root cause: `Toolbar::paint` picked its fill from a
//! hardcoded `is_dark ? NEUTRAL_BACKDROP_DARK : NEUTRAL_BACKDROP_LIGHT` lookup
//! that ignored the theme's actual `background` color — so any theme whose
//! colors (or `is_dark` bit) diverged from the two built-in pins mis-painted.
//!
//! The fix derives the default fill from `ctx.app_theme().background` (the
//! runtime-threaded app `Theme`), and exposes `Toolbar::background(...)` for an
//! explicit override. These tests assert:
//!
//! 1. Under `Theme::dark()` the band is DARK, not light (the core bug).
//! 2. Under `Theme::light()` the band is LIGHT (contrast — proves the
//!    discriminator is real, not always-dark).
//! 3. A CUSTOM dark theme with a re-tinted `background` paints its OWN color,
//!    not the generic `NEUTRAL_BACKDROP_DARK` pin (proves it reads
//!    `theme.background`, not just the `is_dark` mode bit).
//! 4. `Toolbar::background(paint)` overrides the theme-derived fill entirely.
//! 5. The default-appearance byte-identity pin: `Theme::{light,dark}()`'s
//!    `background` EQUALS the historical `NEUTRAL_BACKDROP_{LIGHT,DARK}`
//!    constants, so the fix does not re-bless the built-in-theme goldens.

#![forbid(unsafe_code)]

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::SignalScope;
use openapp_style::{palette, Theme};
use openapp_widget::{Widget, WidgetArena};
use openapp_widgets::Styled;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const SURFACE_W: i32 = 240;
const SURFACE_H: i32 = 120;

// Toolbar band rect inside the surface. The bottom hairline sits at
// `y = origin.y + height - 1`, so a sample well inside the band avoids it.
const BAND: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(10.0, 10.0),
    size: Size {
        width: 200.0,
        height: 80.0,
    },
};
// A point comfortably inside the band, above the bottom hairline.
const SAMPLE: (usize, usize) = (60, 40);

/// Render `widget` into a raster surface with `app_theme` attached as the
/// resolved app `Theme`, then read back the RGBA of one band pixel. When
/// `attach_app_theme` is false the `app_theme` argument is ignored and the
/// `PaintCtx` keeps its `LazyLock` LIGHT default (used only to prove the
/// harness discriminates).
fn band_rgba<W>(widget: W, app_theme: &Theme, attach_app_theme: bool) -> [u8; 4]
where
    W: Widget + 'static,
{
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let surface = skia_safe::surfaces::raster(&info, None, None).expect("surface");
    let mut painter = build_test_painter(surface);
    // Clear to opaque magenta so an UN-painted band would be unmistakable
    // (neither light-grey nor dark-grey), keeping the assertions honest.
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
        },
        &Paint::Solid(Color::rgba(0xFF, 0x00, 0xFF, 0xFF)),
    );
    let mut arena = WidgetArena::new();
    let (widget_id, _h) = arena.insert(Box::new(widget));
    {
        let selected_theme = if attach_app_theme {
            app_theme.clone()
        } else {
            Theme::light()
        };
        let mut ctx = openapp_widgets_testkit::PaintFixture::new(&selected_theme).context(
            &mut painter as &mut dyn Painter,
            widget_id,
            &arena,
        );
        let w = arena.get(widget_id).expect("widget");
        w.paint(&mut ctx, BAND);
    }
    let mut surface = drain_test_painter(painter).expect("surface");

    // Deterministic RGBA readback (Unpremul, fixed channel order).
    let w = surface.width();
    let h = surface.height();
    let row = (w as usize) * 4;
    let mut buf = vec![0u8; (h as usize) * row];
    let rgba_info = skia_safe::ImageInfo::new(
        (w, h),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    let ok = surface.read_pixels(&rgba_info, &mut buf, row, (0, 0));
    assert!(ok, "read_pixels failed");
    let (sx, sy) = SAMPLE;
    let off = sy * row + sx * 4;
    [buf[off], buf[off + 1], buf[off + 2], buf[off + 3]]
}

/// Max of the three color channels — a mode-agnostic "brightness" probe for
/// the neutral-grey backdrops (whose channels are ~equal).
fn max_chan(rgba: [u8; 4]) -> u8 {
    rgba[0].max(rgba[1]).max(rgba[2])
}

#[test]
fn dark_theme_paints_a_dark_band_not_light() {
    on_main(|| {
        SignalScope::new().run(|| {
            let rgba = band_rgba(openapp_widgets::toolbar(), &Theme::dark(), true);
            // `#1E1E1E` → max channel 0x1E. A light strip (`#F5F5F7`) would be
            // ~0xF5. Assert unambiguously dark.
            assert!(
                max_chan(rgba) < 0x60,
                "toolbar-theme-fill: under Theme::dark() the toolbar band must be \
                 DARK, but sampled RGBA {rgba:?} (max channel {:#04x}) reads light. \
                 This is the reported 'light grey strip on a dark theme' clash.",
                max_chan(rgba),
            );
        });
    });
}

#[test]
fn light_theme_paints_a_light_band() {
    on_main(|| {
        SignalScope::new().run(|| {
            let rgba = band_rgba(openapp_widgets::toolbar(), &Theme::light(), true);
            // `#F5F5F7` → min channel ~0xF5. Assert unambiguously light so the
            // dark-band test above is a real discriminator, not always-true.
            let min_chan = rgba[0].min(rgba[1]).min(rgba[2]);
            assert!(
                min_chan > 0xC0,
                "toolbar-theme-fill: under Theme::light() the toolbar band must be \
                 LIGHT, but sampled RGBA {rgba:?} (min channel {min_chan:#04x})."
            );
        });
    });
}

#[test]
fn custom_dark_theme_paints_its_own_background_not_the_neutral_pin() {
    on_main(|| {
        SignalScope::new().run(|| {
            // A "Graphite & Amber"-style custom dark theme: dark mode bit set,
            // but a distinctive graphite `background` that is NOT the built-in
            // `#1E1E1E` neutral pin. The old is_dark-keyed lookup would have
            // painted `NEUTRAL_BACKDROP_DARK` regardless; the fix must paint the
            // theme's OWN color.
            let graphite = Color::rgb(0x2A, 0x2E, 0x33);
            let mut custom = Theme::dark();
            custom.background = graphite;

            let rgba = band_rgba(openapp_widgets::toolbar(), &custom, true);
            assert_eq!(
                [rgba[0], rgba[1], rgba[2]],
                [graphite.r(), graphite.g(), graphite.b()],
                "toolbar-theme-fill: the band must paint the custom theme's OWN \
                 background {graphite:?}, not the generic NEUTRAL_BACKDROP_DARK pin. \
                 Sampled RGBA {rgba:?}."
            );
            // And it must NOT be the neutral pin (the exact old-behavior bug).
            let pin = palette::NEUTRAL_BACKDROP_DARK;
            assert_ne!(
                [rgba[0], rgba[1], rgba[2]],
                [pin.r(), pin.g(), pin.b()],
                "toolbar-theme-fill: the band still painted the hardcoded \
                 NEUTRAL_BACKDROP_DARK pin instead of the custom theme background."
            );
        });
    });
}

#[test]
fn explicit_background_builder_overrides_theme_fill() {
    on_main(|| {
        SignalScope::new().run(|| {
            // Under a LIGHT theme, an explicit dark override must win.
            let override_col = Color::rgb(0x12, 0x34, 0x56);
            let tb = openapp_widgets::toolbar().background(Paint::Solid(override_col));
            let rgba = band_rgba(tb, &Theme::light(), true);
            assert_eq!(
                [rgba[0], rgba[1], rgba[2]],
                [override_col.r(), override_col.g(), override_col.b()],
                "toolbar-theme-fill: Toolbar::background(paint) must override the \
                 theme-derived fill. Sampled RGBA {rgba:?}."
            );
        });
    });
}

#[test]
fn harness_discriminates_default_app_theme_is_light() {
    // Guards the discriminator itself: WITHOUT an app_theme attach the
    // `PaintCtx` LazyLock default is LIGHT, so a bare toolbar reads light. This
    // proves the dark-band test's GREEN comes from the attached dark theme
    // flowing to the fill, not from an ambient dark default.
    on_main(|| {
        SignalScope::new().run(|| {
            let rgba = band_rgba(openapp_widgets::toolbar(), &Theme::dark(), false);
            let min_chan = rgba[0].min(rgba[1]).min(rgba[2]);
            assert!(
                min_chan > 0xC0,
                "toolbar-theme-fill: with no app_theme attach the toolbar should \
                 fall back to the LIGHT LazyLock default; sampled RGBA {rgba:?}."
            );
        });
    });
}

#[test]
fn builtin_theme_backgrounds_equal_the_neutral_pins_byte_identity() {
    // Default-appearance byte-identity: the fix swaps the is_dark-keyed constant
    // lookup for `theme.background`, and for the built-in themes these are the
    // SAME color — so the built-in-theme goldens are NOT re-blessed.
    assert_eq!(
        Theme::light().background,
        palette::NEUTRAL_BACKDROP_LIGHT,
        "Theme::light().background must equal NEUTRAL_BACKDROP_LIGHT for the \
         toolbar default fill to stay byte-identical."
    );
    assert_eq!(
        Theme::dark().background,
        palette::NEUTRAL_BACKDROP_DARK,
        "Theme::dark().background must equal NEUTRAL_BACKDROP_DARK for the \
         toolbar default fill to stay byte-identical."
    );
}
