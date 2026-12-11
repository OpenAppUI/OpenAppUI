//! Idempotent inspector open, pinned through the production dispatcher.
//!
//! The native focus / move / z-order readbacks moved to the harness-less
//! `native_lifecycle` target (card `w5-68`): they need the real process main
//! thread, and no test spawns cargo to reach one.

use openapp_devtools::{
    install_devtools_with, open_devtools_window, DevToolsConfig, DevToolsWindowId,
};

/// Best-effort reset of the install global by running ALL tests
/// against the same idempotent OnceLock-backed install. The tests
/// here intentionally rely on idempotency — re-calling
/// `install_devtools` returns the same handle.
fn install_handle() -> DevToolsWindowId {
    install_devtools_with(DevToolsConfig::default())
}

// ───────────────────────────────────────────────────────────────────
// Test 4 — Multiple install_devtools calls — canonical design
// ───────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=the production dispatcher opens exactly one secondary window for two idempotent install handles
#[test]
fn repeated_install_handles_open_one_devtools_window() {
    crate::common::on_main(|| {
        use openapp_platform::window::{
            install_production_dispatcher_for_test_support,
            notify_window_close_observers_for_test_support,
            open_window_request_count_for_test_support,
        };
        if let Some(window) = openapp_devtools::devtools_opened_window_id() {
            notify_window_close_observers_for_test_support(window);
        }
        openapp_platform::window::take_open_window_request_count_for_test_support();
        let _dispatcher = install_production_dispatcher_for_test_support();
        let _inspected = openapp_widget::WidgetApp::new(|| {
            openapp_widget::WidgetApp::root(openapp_widgets::text("actual inspected app"))
        });
        let h1 = install_handle();
        let h2 = install_handle();
        assert_eq!(
            h1, h2,
            "installation must retain its canonical session handle"
        );
        assert_eq!(
            open_devtools_window(h1, openapp_platform::WindowId::MAIN),
            Ok(())
        );
        let first = openapp_devtools::devtools_opened_window_id()
            .expect("real dispatcher allocated a window");
        assert_ne!(first, openapp_platform::WindowId::MAIN);
        assert_eq!(
            open_devtools_window(h2, openapp_platform::WindowId::MAIN),
            Ok(())
        );
        assert_eq!(openapp_devtools::devtools_opened_window_id(), Some(first));
        assert_eq!(
            open_window_request_count_for_test_support(),
            1,
            "repeated opens must not allocate duplicate inspector windows"
        );
        notify_window_close_observers_for_test_support(first);
    });
}
