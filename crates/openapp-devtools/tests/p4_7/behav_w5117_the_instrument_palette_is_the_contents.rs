//! **w5-117 — the instrument palette is a property of DevTools' CONTENT.**
//!
//! DevTools paints its own palette. Its stock widgets (the Event Log's find
//! field and buttons, the toolbar's REC switch, the Environment pane's
//! controls) must resolve from that palette wherever the content is mounted —
//! not from the window's theme, which in a plain (non-framework-chrome) window
//! follows the host. Measured on 6dc5697eb: in the production DevTools window
//! (framework chrome, pinned to Graphite) a light and a dark host render the
//! same; mounted in a plain window, 12 129 px differ between the hosts (a white
//! find field in a light host).
//!
//!
//! The paint check (test builds only): every DevTools surface — the shell's
//! ground and every pane card (`paint_pane_surface`) — asserts that its painting
//! context's app theme IS the instrument palette. The last three legs keep the
//! check alive: a shell or a pane painted without the door fails with the
//! check's message; the same through the door passes.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, Modifiers, MouseButton, WindowConfig, WindowId, WindowKind};
use openapp_style::platform_bridge::force_system_theme_for_test;
use openapp_style::Theme;
use openapp_widget::WidgetApp;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const VIEWPORT: Size = Size {
    width: 1000.0,
    height: 650.0,
};

/// The DevTools content (its canonical body) mounted in a window of `kind`, in
/// a light or dark host, on the Input workspace; its frame.
fn render(dark: bool, kind: WindowKind) -> (Vec<u8>, bool) {
    let _theme = force_system_theme_for_test(if dark { Theme::dark() } else { Theme::light() });
    let mut app =
        WidgetApp::new_once(|| WidgetApp::root(crate::common::devtools_same_window_fixture()));
    let handle = empty_window_handle_for_test_support(WindowId::MAIN);
    app.window_created(
        WindowId::MAIN,
        &WindowConfig::default().title("w5117").kind(kind),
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
    // The Input workspace (the rail's third item): the Event Log's find field
    // and buttons, the REC switch.
    let at = Point::new(80.0, 129.0);
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: at,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build(),
    );
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::MouseUp {
            pos: at,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    {
        let __w606_frame_count: u64 = 6;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let window_dark = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN")
        .app_theme_for_test()
        .is_dark();
    (h.framebuffer_rgba(), window_dark)
}

fn differing(a: &[u8], b: &[u8]) -> usize {
    a.chunks_exact(4)
        .zip(b.chunks_exact(4))
        .filter(|(p, q)| p.iter().zip(q.iter()).any(|(x, y)| x.abs_diff(*y) > 8))
        .count()
}

// SEAM-TEST-TAXONOMY: cell=THEME-SCOPE × L8; kind=mechanism-witness; mechanism=DevTools' content mounted in a PLAIN window renders the same in a light and a dark host, and the same as in the framework-chrome window — its stock widgets resolve from the instrument palette the content carries, not from the window's theme; precondition: the plain window's own theme follows the host (light in the light host, dark in the dark one)
#[test]
fn devtools_content_renders_the_instrument_palette_in_any_window() {
    on_main(|| {
        let (plain_light, light_window_dark) = render(false, WindowKind::AppContent);
        let (plain_dark, dark_window_dark) = render(true, WindowKind::AppContent);
        assert!(
            !light_window_dark && dark_window_dark,
            "precondition: the plain window's theme follows the host (light host dark={light_window_dark}, dark host dark={dark_window_dark})"
        );
        let (chrome, _) = render(false, WindowKind::FrameworkChrome);
        let mut failures = Vec::new();
        let hosts = differing(&plain_light, &plain_dark);
        if hosts != 0 {
            failures.push(format!(
                "a plain window: {hosts} px differ between a light and a dark host"
            ));
        }
        let vs_chrome = differing(&plain_light, &chrome);
        if vs_chrome != 0 {
            failures.push(format!("a plain window in a light host: {vs_chrome} px differ from the framework-chrome window"));
        }
        assert!(
            failures.is_empty(),
            "[w5-117] DevTools' content does not carry its palette:\n{}",
            failures.join("\n")
        );
    });
}

/// `build`'s widget as the root of a plain window in a light host, painted.
fn paint_in_a_plain_window<W: openapp_widget::Widget + 'static>(
    build: impl FnOnce() -> W + 'static,
) {
    let _theme = force_system_theme_for_test(Theme::light());
    let mut app = WidgetApp::new_once(move || WidgetApp::root(build()));
    let handle = empty_window_handle_for_test_support(WindowId::MAIN);
    app.window_created(
        WindowId::MAIN,
        &WindowConfig::default()
            .title("w5117-check")
            .kind(WindowKind::AppContent),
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
}

// SEAM-TEST-TAXONOMY: cell=THEME-SCOPE × L8; kind=mechanism-witness; mechanism=the w5-117 paint check is alive for the shell: DevTools' shell painted in a plain window WITHOUT the door fails with the check's message
#[test]
#[should_panic(expected = "[w5-117] a DevTools surface painted outside the instrument palette")]
fn the_check_fails_a_shell_painted_outside_the_palette() {
    on_main(|| {
        paint_in_a_plain_window(|| {
            openapp_devtools::DevToolsRoot::new_for_test(
                openapp_platform::WindowId::MAIN,
                openapp_platform::WindowId::MAIN,
            )
        })
    });
}

// SEAM-TEST-TAXONOMY: cell=THEME-SCOPE × L8; kind=mechanism-witness; mechanism=the w5-117 paint check is alive for a pane card: the Environment pane painted in a plain window WITHOUT the door fails with the check's message
#[test]
#[should_panic(expected = "[w5-117] a DevTools surface painted outside the instrument palette")]
fn the_check_fails_a_pane_painted_outside_the_palette() {
    on_main(|| {
        paint_in_a_plain_window(|| {
            openapp_devtools::EnvironmentPane::new(openapp_platform::WindowId::MAIN)
        })
    });
}

// SEAM-TEST-TAXONOMY: cell=THEME-SCOPE × L8; kind=mechanism-witness; mechanism=the w5-117 paint check passes the same shell and pane through `with_instrument_palette` in the same plain window of a light host
#[test]
fn the_check_passes_the_shell_and_a_pane_through_the_door() {
    on_main(|| {
        paint_in_a_plain_window(|| {
            openapp_devtools::with_instrument_palette(openapp_devtools::DevToolsRoot::new_for_test(
                openapp_platform::WindowId::MAIN,
                openapp_platform::WindowId::MAIN,
            ))
        });
        paint_in_a_plain_window(|| {
            openapp_devtools::with_instrument_palette(openapp_devtools::EnvironmentPane::new(
                openapp_platform::WindowId::MAIN,
            ))
        });
    });
}
