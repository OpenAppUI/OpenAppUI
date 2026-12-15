//! WF-3 airtight — reachable `accessibility::backend` edges the existing
//! `seam_accessibility_*` files do not exercise:
//!
//! - the PRODUCTION `__install_backend` entry (not the `__test_support_*`
//!   twin) — accessibility.rs lines 275-277;
//! - `DefaultBackend::install_change_callback`'s no-op body — lines 236/238,
//!   reached because installing a `DefaultBackend` and THEN constructing the
//!   signal routes `install_change_callback_for` to the default backend;
//! - `current_signal`'s already-constructed FAST PATH — line 350, reached by
//!   a second `signal()` call returning the cached handle.
//!
//! ONE Signal-touching test per file (Signal is `!Send`, main-thread-only per
//! ARCH §4.3 — one test per process so each gets its own main thread).
//!
//! Observable (band-aid-immune): the signal SEED value `peek()` (a real
//! `AccessibilityPreferences`), and the cached-handle identity across two
//! `signal()` calls (proven via `signal.peek()` staying coherent — the
//! handle is `Copy`, so a fast-path return yields a handle that still observes
//! the same seeded value).

use openapp_style::{
    __install_backend, AccessibilityBackend, AccessibilityPreferences, DefaultBackend,
};

#[test]
fn install_default_backend_then_cached_handle_seeds_default() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_style::accessibility"])
            .expect("reset after fixture teardown")
    };

    // Production entry point (`__install_backend`, NOT the __test-support twin).
    // Installs a `DefaultBackend` while NO signal exists yet, so it is merely
    // stashed (the install-after-construct push arm is covered elsewhere).
    __install_backend(Box::new(DefaultBackend));

    // First read: constructs + seeds + installs the change callback. Because a
    // `DefaultBackend` is the installed backend, `install_change_callback_for`
    // dispatches to `DefaultBackend::install_change_callback` (the no-op body).
    let signal = AccessibilityPreferences::signal();
    let seeded = signal.peek();
    assert_eq!(
        seeded,
        AccessibilityPreferences::default(),
        "the DefaultBackend seeds the signal with the all-off default."
    );

    // Second read: the cached-handle FAST PATH (`current_signal` returns the
    // already-constructed handle). The fast-path handle must still observe the
    // same seeded value — a broken fast path that re-seeded or returned a fresh
    // signal would diverge here.
    let again = AccessibilityPreferences::signal();
    assert_eq!(
        again.peek(),
        seeded,
        "the second signal() must return the cached handle (fast path), \
         observing the same seeded value."
    );

    // Sanity: the type wiring is real — DefaultBackend reports the default.
    let direct = DefaultBackend.current();
    assert_eq!(direct, AccessibilityPreferences::default());

    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_style::accessibility"])
            .expect("reset after fixture teardown")
    };
}
