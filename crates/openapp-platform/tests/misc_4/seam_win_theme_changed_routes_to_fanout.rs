//! Windows-port Wave 3 (plat-05): winit's `WindowEvent::ThemeChanged` reaches
//! `openapp_style`'s system signal on Windows. The cross-platform arm pins
//! the wiring in `app.rs` by source presence (the arm is `cfg(windows)` and
//! the harness has no window-event injection seam); the `cfg(windows)` arm
//! drives the real backend: register → mint a system signal → notify → the
//! signal flips, and the registry reader answers without panicking.
//!
//! Plan: `docs/build/windows-port/INDEX.md` (Wave 3, plat-05).

use std::path::PathBuf;

fn app_rs() -> String {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/app.rs");
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("read {}: {e}", p.display()))
}

#[test]
fn run_app_registers_the_windows_appearance_hook_and_exiting_clears_it() {
    let src = app_rs();
    assert_eq!(
        src.matches("crate::windows::appearance::register_appearance_observer_hook();")
            .count(),
        2,
        "run_app AND run_app_pumped register the Windows appearance hook"
    );
    assert!(src.contains("crate::windows::appearance::uninstall_observers();"));
}

#[test]
fn window_event_arm_routes_theme_changed_into_the_fanout() {
    let src = app_rs();
    let at = src
        .find("winit::event::WindowEvent::ThemeChanged(theme)")
        .expect("window_event matches ThemeChanged");
    let arm = &src[at..at + 400];
    assert!(
        arm.contains("crate::windows::appearance::notify_theme_changed("),
        "ThemeChanged is fanned out through notify_theme_changed"
    );
    assert!(
        arm.contains("winit::window::Theme::Dark"),
        "Dark maps to is_dark = true"
    );
}

#[cfg(windows)]
mod live {
    use openapp_platform::windows::appearance::{
        notify_theme_changed, read_apps_use_dark_theme, register_appearance_observer_hook,
        retained_signal_count, uninstall_observers,
    };
    use openapp_signals::{SignalRuntime, SignalScope};
    use openapp_style::Theme;

    #[test]
    fn registered_hook_retains_system_signals_and_notify_flips_them() {
        let scope = SignalScope::new();
        scope.run(|| {
            openapp_style::platform_bridge::clear_appearance_observer_hook();
            register_appearance_observer_hook();
            let s = Theme::system_signal();
            assert_eq!(retained_signal_count(), 1);
            let _ = notify_theme_changed(false);
            assert!(notify_theme_changed(true));
            SignalRuntime::flush();
            assert!(s.get().is_dark());
            assert!(!notify_theme_changed(true), "repeat dropped");
            uninstall_observers();
            assert_eq!(retained_signal_count(), 0);
            // The registry reader answers for the current user without panicking.
            let _ = read_apps_use_dark_theme();
            openapp_style::platform_bridge::clear_appearance_observer_hook();
        });
    }
}
