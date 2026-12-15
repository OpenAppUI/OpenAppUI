//! dr-03: the du-02/du-03 Graphite inspector supersedes host-theme inheritance.
//!
//! The former open-window sentinels never observed theme or painted a widget.
//! Pin the replacement contract through the real runtime: Graphite chrome is
//! present at mount and stays fixed when the host appearance changes. Native
//! second-window lifecycle coverage is tracked separately in RESULTS-dr-03.md.

use openapp_devtools::{devtools_palette as dp, DirtyDiffPaneWidget};
use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, WindowConfig, WindowId};
use openapp_style::platform_bridge::force_system_theme_for_test;
use openapp_style::Theme;
use openapp_widget::{Widget, WidgetApp};

fn mount(build: impl FnOnce() -> Box<dyn Widget>) -> HeadlessHarness<WidgetApp> {
    let mut app = WidgetApp::new_once(|| WidgetApp::root(build()));
    app.window_created(
        WindowId::MAIN,
        &WindowConfig::default(),
        &empty_window_handle_for_test_support(WindowId::MAIN),
    );
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: 900.0,
            height: 600.0,
        };
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
    harness
}

fn graphite_ground() -> [u8; 4] {
    [dp::BG.r(), dp::BG.g(), dp::BG.b(), dp::BG.a()]
}

// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=mechanism-witness; mechanism=the mounted inspector paints the fixed Graphite ground under either host appearance (du-03 supersedes inherited chrome)
#[test]
fn devtools_window_mounts_graphite_chrome_under_either_host_theme() {
    crate::common::on_main(|| {
        for theme in [Theme::dark(), Theme::light()] {
            let _theme = force_system_theme_for_test(theme);
            let mut h = mount(crate::common::devtools_same_window_fixture);
            assert_eq!(
                h.pixel_at(2, 2),
                graphite_ground(),
                "the runtime must paint the fixed inspector ground at mount"
            );
        }
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=mechanism-witness; mechanism=real host appearance updates leave the mounted inspector's Graphite ground unchanged
#[test]
fn devtools_window_keeps_graphite_chrome_across_host_theme_changes() {
    crate::common::on_main(|| {
        let _theme = force_system_theme_for_test(Theme::dark());
        let mut h = mount(crate::common::devtools_same_window_fixture);
        assert_eq!(h.pixel_at(2, 2), graphite_ground());
        h.env().set_system_theme(Theme::light());
        assert_eq!(
            h.pixel_at(2, 2),
            graphite_ground(),
            "light host appearance must not replace Graphite chrome"
        );
        h.env().set_system_theme(Theme::dark());
        assert_eq!(
            h.pixel_at(2, 2),
            graphite_ground(),
            "the reverse host transition must retain Graphite chrome"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=mechanism-witness; mechanism=the production pane renderer paints the fixed Graphite card surface under either host appearance
#[test]
fn devtools_pane_renderer_paints_graphite_card_under_either_host_theme() {
    crate::common::on_main(|| {
        for theme in [Theme::dark(), Theme::light()] {
            let _theme = force_system_theme_for_test(theme);
            let mut h = mount(|| {
                Box::new(openapp_devtools::with_instrument_palette(
                    DirtyDiffPaneWidget::new(),
                ))
            });
            assert_eq!(
                h.pixel_at(450, 580),
                [
                    dp::SURFACE.r(),
                    dp::SURFACE.g(),
                    dp::SURFACE.b(),
                    dp::SURFACE.a()
                ],
                "pane chrome must paint its Graphite card surface through the runtime"
            );
        }
    });
}
