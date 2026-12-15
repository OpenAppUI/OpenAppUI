//! **w5-131 — the DevTools bridge's theme request reaches every look in the
//! frame it wakes.** The Environment pane's "Theme" segment sends
//! `InspectRequest::SystemTheme`, which reaches the window's theme edge like a
//! system appearance change. This row lives here, not with w5-131's roster in
//! openapp-widgets' behav_24: that crate's tests do not build the bridge.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, WindowConfig, WindowId};
use openapp_style::platform_bridge::force_system_theme_for_test;
use openapp_style::Theme;
use openapp_text::EditHistory;
use openapp_widget::devtools_bridge::{self, InspectRequest};
use openapp_widget::WidgetApp;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const VIEWPORT: Size = Size {
    width: 360.0,
    height: 240.0,
};

fn mount() -> HeadlessHarness<WidgetApp> {
    let mut app = WidgetApp::new(|| {
        WidgetApp::root(
            openapp_widgets::column()
                .child(openapp_widgets::text("A label in the theme's ink"))
                .child(
                    openapp_widgets::text_field(EditHistory::new(openapp_text::GapBuffer::from(
                        "typed text",
                    )))
                    .build(),
                ),
        )
    });
    let handle = empty_window_handle_for_test_support(WindowId::MAIN);
    app.window_created(
        WindowId::MAIN,
        &WindowConfig::default().title("w5131-bridge"),
        &handle,
    );
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = VIEWPORT;
        let __w606_mount_scale = 1.0;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .scale_factor(__w606_mount_scale)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

fn differing(a: &[u8], b: &[u8]) -> usize {
    a.chunks_exact(4)
        .zip(b.chunks_exact(4))
        .filter(|(p, q)| p.iter().zip(q.iter()).any(|(x, y)| x.abs_diff(*y) > 8))
        .count()
}

// SEAM-TEST-TAXONOMY: cell=DEVTOOLS-BRIDGE × L8; kind=mechanism-witness; mechanism=a Text and a TextField in a window that follows a dark system show the light look in the ONE frame the bridge's SystemTheme(light) request wakes (the request, the frame's flush, one tick), equal to a fresh mount in a light system; precondition: the two looks differ
#[test]
fn the_bridge_theme_request_reaches_every_look_in_the_frame_it_wakes() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        openapp_text::test_font::install_test_font();
        let target = {
            let _g = force_system_theme_for_test(Theme::light());
            mount().framebuffer_rgba()
        };
        let _g = force_system_theme_for_test(Theme::dark());
        let mut h = mount();
        let origin = h.framebuffer_rgba();
        assert_ne!(
            differing(&origin, &target),
            0,
            "precondition: the dark and the light look differ"
        );
        devtools_bridge::request(InspectRequest::SystemTheme(Some(Box::new(Theme::light()))));
        let _ = h.app_mut().about_to_wait();
        let _ = h.tick();
        let n = differing(&h.framebuffer_rgba(), &target);
        assert_eq!(n, 0, "[w5-131] the bridge's theme request: the woken frame differs from a fresh light mount by {n} px");
    });
}
