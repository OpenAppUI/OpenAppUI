//! AP#9 — installing a custom [`openapp_style::AccessibilityBackend`]
//! seeds the [`openapp_style::AccessibilityPreferences::signal`]
//! with the backend's `current()` value.
//!
//! Producer: `__test_support_install_backend`.
//! Consumer: `AccessibilityPreferences::signal()`.
//! Boundary: post-install, `signal.peek()` returns the backend's
//! `current()` value (rather than the no-backend Default).
//!
//! # Mutation resistance
//!
//! Reverting `seed_value()`'s "use installed backend if present"
//! branch (so it always returns `DefaultBackend::current()`) makes
//! this test fail.

use openapp_style::{
    __test_support_install_backend, AccessibilityBackend, AccessibilityPreferences,
};

struct FixedBackend(AccessibilityPreferences);

impl AccessibilityBackend for FixedBackend {
    fn current(&self) -> AccessibilityPreferences {
        self.0
    }

    fn install_change_callback(&self, _callback: Box<dyn Fn(AccessibilityPreferences)>) {
        // no-op
    }
}

#[test]
fn seam_install_backend_seeds_signal_with_current_value() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_style::accessibility"])
            .expect("reset after fixture teardown")
    };

    let mut initial = AccessibilityPreferences::default();
    initial.reduce_motion = true;
    initial.text_scale = 1.5;
    initial.increase_contrast = true;

    __test_support_install_backend(Box::new(FixedBackend(initial)));

    let signal = AccessibilityPreferences::signal();
    let value = signal.peek();
    assert_eq!(
        value, initial,
        "installed backend's current() must seed the signal; got {:?}, expected {:?}",
        value, initial,
    );
}
