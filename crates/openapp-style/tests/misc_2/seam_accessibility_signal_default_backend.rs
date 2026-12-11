//! AP#9 — when no platform backend is installed,
//! [`openapp_style::AccessibilityPreferences::signal`] returns
//! a signal seeded with [`AccessibilityPreferences::default`].
//!
//! This is the path of a process with no `WidgetApp` (whose constructors
//! install the OS-tracking backend) and of an app that called
//! `ignore_system_accessibility()` — the all-off + 1.0-text-scale defaults.

use openapp_style::AccessibilityPreferences;

#[test]
fn seam_accessibility_default_when_no_provider_installed() {
    // No backend installed → default backend → default values.
    let signal = AccessibilityPreferences::signal();
    let value = signal.peek();
    assert_eq!(
        value,
        AccessibilityPreferences::default(),
        "AccessibilityPreferences::signal() must seed with \
         Default::default() when no backend is installed; got {:?}",
        value
    );
    // Belt-and-braces: explicit field assertions for the four
    // documented baselines.
    assert!(!value.increase_contrast);
    assert!(!value.reduce_motion);
    assert!(!value.reduce_transparency);
    assert_eq!(value.text_scale, 1.0);
}
