//! WF-3 airtight — `accessibility::backend::install`'s SIGNAL-ALREADY-EXISTS
//! arm (accessibility.rs lines 386-396): when a backend is installed AFTER the
//! process-global signal has already been constructed, `install` must push the
//! new backend's `current()` value into the live signal (via `set_if_changed`)
//! and install its change callback.
//!
//! The existing `seam_accessibility_*` files all install the backend BEFORE the
//! first `signal()` call, so they exercise only the seed-on-construct
//! path. This test constructs the signal FIRST (default backend → all-off
//! default), then installs a backend whose `current()` differs, and asserts the
//! live signal now `peek()`s the new value — the push-into-existing-signal
//! behavior.
//!
//! ONE Signal-touching test per file (Signal is `!Send`, main-thread-only).
//!
//! Observable (band-aid-immune): `signal.peek().reduce_motion` flipping from
//! the default `false` to the installed backend's `true` AFTER the late
//! install — a real preference field, not a return proxy.

use openapp_style::{
    __test_support_install_backend, AccessibilityBackend, AccessibilityPreferences,
};

/// A backend whose `current()` reports `reduce_motion: true` — distinct from
/// the all-off default the signal seeds with before this backend installs.
struct ReduceMotionBackend;

impl AccessibilityBackend for ReduceMotionBackend {
    fn current(&self) -> AccessibilityPreferences {
        // `AccessibilityPreferences` is `#[non_exhaustive]` — build via default
        // + public-field mutation (the struct-expression form is rejected
        // across the crate boundary).
        let mut prefs = AccessibilityPreferences::default();
        prefs.reduce_motion = true;
        prefs
    }

    fn install_change_callback(&self, _callback: Box<dyn Fn(AccessibilityPreferences)>) {
        // No live updates needed for this seam.
    }
}

#[test]
fn install_after_signal_constructed_pushes_new_value() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_style::accessibility"])
            .expect("reset after fixture teardown")
    };

    // (1) Construct the signal FIRST with the no-op default backend — seeds the
    //     all-off default (reduce_motion == false).
    let signal = AccessibilityPreferences::signal();
    assert!(
        !signal.peek().reduce_motion,
        "pre-install the signal seeds the all-off default (reduce_motion=false)."
    );

    // (2) Install a differing backend AFTER construction — exercises the
    //     `install`'s signal-already-exists push arm.
    __test_support_install_backend(Box::new(ReduceMotionBackend));

    // (3) The live signal now observes the late backend's current() value —
    //     `install` pushed it in (set_if_changed, since true != false).
    assert!(
        signal.peek().reduce_motion,
        "installing a backend after construction must push its current() value \
         into the live signal (the install-after-construct arm)."
    );

    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_style::accessibility"])
            .expect("reset after fixture teardown")
    };
}
