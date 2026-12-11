//! **A default app follows the OS accessibility preferences.**
//!
//! Increase contrast, reduce motion, reduce transparency and the text scale
//! are the user's settings, so a `WidgetApp` follows them without a builder
//! call: the constructor installs the operating system's reader, and every
//! change the OS reports reaches `AccessibilityPreferences::signal()`.
//! Before, only an app that called an opt-in builder followed them, and no
//! example did.
//!
//! The OS change is delivered through the platform's installed observer
//! (`deliver_snapshot_for_test`, the same registration a real notification
//! reaches), so the witness does not depend on this machine's settings.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp::{container, AccessibilityPreferences, WidgetApp};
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

#[test]
fn a_plain_widget_app_tracks_os_accessibility_changes() {
    on_main(|| {
        reset_style_accessibility();
        uninstall_change_observers();

        // No accessibility builder: the default.
        let app = WidgetApp::new(|| WidgetApp::root(container()));
        let system = AccessibilityPreferences::signal();

        let snapshot = AccessibilityPreferencesSnapshot {
            reduce_motion: true,
            increase_contrast: true,
            text_scale: 1.5,
            ..Default::default()
        };
        deliver_snapshot_for_test(snapshot);
        SignalRuntime::flush();
        let seen = system.get();
        assert!(
            seen.reduce_motion && seen.increase_contrast && seen.text_scale == 1.5,
            "a WidgetApp built without any accessibility builder must follow the OS: a reported \
             reduce-motion / increase-contrast / 1.5x text change must reach signal(); \
             got {seen:?} (no OS reader was installed)"
        );

        // A second change arrives too: a standing subscription, not a seed.
        deliver_snapshot_for_test(AccessibilityPreferencesSnapshot::default());
        SignalRuntime::flush();
        let back = system.get();
        assert!(
            !back.reduce_motion && !back.increase_contrast && back.text_scale == 1.0,
            "the OS turning the settings off again must reach signal(); got {back:?}"
        );

        uninstall_change_observers();
        drop(app);
        reset_style_accessibility();
    });
}
