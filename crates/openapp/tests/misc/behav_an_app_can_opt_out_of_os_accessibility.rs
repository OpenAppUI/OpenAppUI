//! **Following the OS accessibility preferences is the default; an app can opt out.**
//!
//! `WidgetApp::ignore_system_accessibility` keeps the default preferences
//! (everything off, text scale 1) whatever the OS reports, and an app that
//! supplies its own preferences signal is not overwritten by OS changes
//! either: both detach the OS observer the constructor installed.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp::{container, AccessibilityPreferences, Signal, WidgetApp};
use openapp_platform::accessibility::{
    deliver_snapshot_for_test, uninstall_change_observers, AccessibilityPreferencesSnapshot,
};
use openapp_signals::SignalRuntime;
use openapp_test_worker::on_main;

fn reset_style_accessibility() {
    let registry = &mut openapp_test_worker::reset_registry::Registry::new();
    openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
        .expect("register reset owners");
    registry
        .reset_selected(&["openapp_style::accessibility"])
        .expect("reset the accessibility slot");
}

fn os_reports_reduce_motion() {
    deliver_snapshot_for_test(AccessibilityPreferencesSnapshot {
        reduce_motion: true,
        text_scale: 2.0,
        ..Default::default()
    });
    SignalRuntime::flush();
}

#[test]
fn ignore_system_accessibility_keeps_the_defaults() {
    on_main(|| {
        reset_style_accessibility();
        uninstall_change_observers();
        let app = WidgetApp::new(|| WidgetApp::root(container())).ignore_system_accessibility();
        let system = AccessibilityPreferences::signal();
        os_reports_reduce_motion();
        let seen = system.get();
        assert!(
            !seen.reduce_motion && seen.text_scale == 1.0,
            "an app that opted out must keep the default preferences whatever the OS reports; got {seen:?}"
        );
        uninstall_change_observers();
        drop(app);
        reset_style_accessibility();
    });
}

#[test]
fn an_app_supplied_preferences_signal_is_not_overwritten_by_the_os() {
    on_main(|| {
        reset_style_accessibility();
        uninstall_change_observers();
        let mine = Signal::new(AccessibilityPreferences::default());
        let app = WidgetApp::new(|| WidgetApp::root(container())).accessibility_preferences(mine);
        let system = AccessibilityPreferences::signal();
        os_reports_reduce_motion();
        let seen = system.get();
        assert!(
            !seen.reduce_motion && seen.text_scale == 1.0,
            "an app that supplies its own preferences signal must not have the OS overwrite them; got {seen:?}"
        );
        uninstall_change_observers();
        drop(app);
        reset_style_accessibility();
    });
}
