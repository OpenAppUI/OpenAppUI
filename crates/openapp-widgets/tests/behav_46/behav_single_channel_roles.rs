//! ===========================================================================
//! **A colour role reaches paint through the theme channel only — scoped and
//! adapted.**
//! ===========================================================================
//!
//! Card `single-channel-roles`. `ComputedStyle` no longer carries copies of
//! `error` / `primary` / `on_primary` / `surface`; every reader asks
//! `ctx.app_theme()`. These arms pin that the move changes no pixel where the
//! two channels could have disagreed:
//!
//! * a checked `Checkbox` inside `with_theme(brand B)` fills with brand B's
//!   `primary`, not the window's;
//! * an OPEN `Dropdown` declared inside `with_theme(brand B)` paints its popup
//!   panel (an overlay, cascaded from the declaring node) with brand B's
//!   `surface`, and no pixel of the window's `surface` appears;
//! * under increase-contrast a checked `Checkbox` fills with the ADAPTED
//!   `primary` (the theme is adapted once at ingestion, before either channel
//!   is built);
//! * the FIRST painted frame of a follow-system window on a DARK system fills
//!   an empty `Combobox` field with the dark `surface`, never the stock light
//!   one: `run_app` seeds the system signal from the real appearance before
//!   any window exists, and `window_created` (which runs before the first
//!   redraw) subscribes the theme synchronously, so no frame paints with the
//!   unseeded runtime's `Theme::light()`.
//!
//! Observed in the headless framebuffer.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::Point;
use openapp_paint::Color;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, WindowConfig, WindowId};
use openapp_signals::Signal;
use openapp_style::platform_bridge::force_system_theme_for_test;
use openapp_style::{AccessibilityPreferences, Theme, ThemeSpec};
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{checkbox, column, combobox, dropdown, spacer_of, with_theme};

use crate::common::on_main;

const WIN: openapp_geo::Size = openapp_geo::Size {
    width: 360.0,
    height: 360.0,
};

fn brand_a() -> Theme {
    let mut t = Theme::light();
    t.primary = Color::rgb(0x13, 0x57, 0x9B);
    t.surface = Color::rgb(0x46, 0x8A, 0xCE);
    t
}

fn brand_b() -> Theme {
    let mut t = Theme::light();
    t.primary = Color::rgb(0x9B, 0x13, 0x57);
    t.surface = Color::rgb(0xCE, 0x46, 0x8A);
    t
}

fn mount(
    theme: Theme,
    build: impl FnOnce() -> Box<dyn Widget> + 'static,
) -> HeadlessHarness<WidgetApp> {
    // Construction is SESSION-ONLY (phase 7.3): build inside the closure.
    let app = WidgetApp::new_once(move || WidgetApp::root(column().child(build())))
        .theme(Signal::new(theme));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

/// Framebuffer pixels within ±2 per channel of `c`.
fn count(h: &mut HeadlessHarness<WidgetApp>, c: Color) -> usize {
    h.framebuffer_rgba()
        .chunks_exact(4)
        .filter(|p| {
            p[0].abs_diff(c.r()) <= 2 && p[1].abs_diff(c.g()) <= 2 && p[2].abs_diff(c.b()) <= 2
        })
        .count()
}

/// A checked box fills at least this many pixels with its accent.
const MIN_FILL: usize = 60;

#[test]
fn a_checked_checkbox_in_a_theme_scope_fills_with_the_scoped_primary() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let mut h = mount(brand_a(), || {
            Box::new(column().child(spacer_of(8.0)).child(with_theme(
                ThemeSpec::from_roles(brand_b(), false),
                checkbox("Scoped", Signal::new(true)),
            )))
        });
        let (a, b) = (
            count(&mut h, brand_a().primary),
            count(&mut h, brand_b().primary),
        );
        assert!(
            b >= MIN_FILL && a == 0,
            "a checked checkbox inside `with_theme(brand B)` painted {b} px of brand B's primary \
             and {a} px of the window's — the lit box must read the SCOPED theme"
        );
    });
}

#[test]
fn an_open_popup_in_a_theme_scope_paints_the_scoped_surface() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut h = mount(brand_a(), || {
            Box::new(with_theme(
                ThemeSpec::from_roles(brand_b(), false),
                dropdown(Signal::new(0u8)).options(vec![
                    (0, "Alpha".into()),
                    (1, "Beta".into()),
                    (2, "Gamma".into()),
                ]),
            ))
        });
        let (sa, sb) = (brand_a().surface, brand_b().surface);
        let closed_b = count(&mut h, sb);
        h.click_at(Point::new(24.0, 12.0));
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let (open_a, open_b) = (count(&mut h, sa), count(&mut h, sb));
        assert!(
            open_b > closed_b + 2_000,
            "opening the scoped dropdown added {} px of brand B's surface (closed {closed_b}, \
             open {open_b}) — the popup panel did not paint the SCOPED surface (or the click \
             did not open it)",
            open_b.saturating_sub(closed_b)
        );
        assert_eq!(
            open_a, 0,
            "the open popup of a dropdown inside `with_theme(brand B)` painted {open_a} px of \
             the WINDOW's surface"
        );
    });
}

#[test]
fn increase_contrast_reaches_the_theme_read_accent() {
    let mut theme = Theme::light();
    theme.primary = Color::rgb(0x66, 0xB2, 0xFF);
    let mut prefs = AccessibilityPreferences::default();
    prefs.increase_contrast = true;
    let adapted = theme.adapted_for_accessibility(&prefs).primary;
    assert_ne!(
        (adapted.r(), adapted.g(), adapted.b()),
        (0x66, 0xB2, 0xFF),
        "precondition: increase-contrast strengthens a light primary"
    );
    on_main(move || {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let raw = theme.primary;
        let mut h = mount(theme, || {
            Box::new(
                column()
                    .child(spacer_of(8.0))
                    .child(checkbox("Adapted", Signal::new(true))),
            )
        });
        h.env().set_accessibility_prefs(prefs);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let (a, r) = (count(&mut h, adapted), count(&mut h, raw));
        assert!(
            a >= MIN_FILL && r * 20 < a,
            "under increase-contrast a checked checkbox painted {a} px of the adapted primary \
             and {r} px of the raw one — the lit box must read the ADAPTED theme"
        );
    });
}

#[test]
fn the_first_frame_of_a_dark_follow_system_window_paints_the_dark_surface() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let _dark = force_system_theme_for_test(Theme::dark());
        // `WidgetApp::new` follows the system theme by default; the platform
        // calls `window_created` right after creating the window, before the
        // first redraw — mirrored here before the harness paints anything.
        let mut app = WidgetApp::new_once(|| {
            WidgetApp::root(
                column()
                    .child(spacer_of(8.0))
                    .child(combobox::<String>(Signal::new(String::new()))),
            )
        });
        let handle = empty_window_handle_for_test_support(WindowId::MAIN);
        app.window_created(
            WindowId::MAIN,
            &WindowConfig::default().title("single-channel-roles"),
            &handle,
        );
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let (dark, light) = (
            count(&mut h, Theme::dark().surface),
            count(&mut h, Theme::light().surface),
        );
        assert!(
            dark >= 2_000 && light < 400,
            "the first frame of a follow-system window on a dark system painted {dark} px of \
             the dark surface and {light} px of the light one — an empty combobox field \
             must fill with the dark surface from the very first frame"
        );
    });
}
