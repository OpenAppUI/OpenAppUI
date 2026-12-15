//! AIRTIGHT — the INSTALL-path `set_if_changed` guard
//! (accessibility.rs `backend::install`, the
//! `if signal.peek() != new_value { signal.set(new_value) }` arm that
//! runs when a backend is installed AFTER the process-global signal was
//! already constructed).
//!
//! ROOT GAP (by-hand mutation survivor): the existing
//! `seam_accessibility_signal_set_if_changed_drops_duplicate` +
//! `harden_accessibility_nan_text_scale_dedup` cover only the
//! CHANGE-CALLBACK path's dedup guard. The INSTALL path has its OWN
//! identical guard (when `signal_opt` is `Some`), and dropping IT to an
//! unconditional `signal.set(new_value)` was NOT killed by any test — a
//! no-op late install (a second backend whose `current()` equals the
//! value already in the signal) would spuriously re-run every subscriber.
//!
//! This witness pins the INSTALL-path dedup BEHAVIOR: a late install
//! whose value is unchanged must NOT re-run subscribers. The POSITIVE
//! control (a late install whose value DIFFERS re-runs exactly once)
//! proves the install path still pushes real changes — so the test
//! cannot be band-aid-greened by simply never pushing on install.
//!
//! # Observable (AP#15)
//!
//! Subscriber-run COUNT (effect re-runs), not a `peek()` proxy: a
//! duplicate-value install with the mutant calls `signal.set` → an
//! enqueue_write → the effect re-runs (RED under the mutant); with the
//! guard the set is suppressed → the effect does NOT re-run (GREEN).
//!
//! ONE signal-touching `#[test]` (Signal is `!Send`, main-thread-only;
//! one-test-per-file convention).

use openapp_signals::{guarded_effect, SignalRuntime};
use openapp_style::{
    __test_support_install_backend, AccessibilityBackend, AccessibilityPreferences,
};
use std::cell::Cell;
use std::rc::Rc;

/// A backend that reports a fixed `current()` snapshot and never fires
/// live updates. Used to drive the install-time seed/push.
struct FixedBackend(AccessibilityPreferences);

impl AccessibilityBackend for FixedBackend {
    fn current(&self) -> AccessibilityPreferences {
        self.0
    }
    fn install_change_callback(&self, _callback: Box<dyn Fn(AccessibilityPreferences)>) {
        // No live updates: this seam exercises the install push, not the
        // change-callback path.
    }
}

#[test]
fn late_install_with_unchanged_value_does_not_rerun_subscribers() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_style::accessibility"])
            .expect("reset after fixture teardown")
    };

    // (1) Construct the signal with a first backend reporting
    //     reduce_transparency=true. The signal now stores that value.
    let mut prefs_a = AccessibilityPreferences::default();
    prefs_a.reduce_transparency = true;
    __test_support_install_backend(Box::new(FixedBackend(prefs_a)));

    let signal = AccessibilityPreferences::signal();
    assert!(
        signal.peek().reduce_transparency,
        "the signal must seed from the first backend (reduce_transparency=true)"
    );

    // Subscriber-run-count instrument.
    let runs = Rc::new(Cell::new(0usize));
    let _eff = guarded_effect({
        let runs = runs.clone();
        let signal = signal.clone();
        move || {
            let _ = signal.get();
            runs.set(runs.get() + 1);
        }
    });
    SignalRuntime::flush();
    let base = runs.get();

    // (2) Install a SECOND backend whose current() value is BIT-IDENTICAL
    //     to what the signal already holds. The install-path
    //     set_if_changed guard must short-circuit: `peek() == new_value`
    //     => NO signal.set => NO subscriber re-run. Under the dropped-guard
    //     mutant the unconditional set enqueues a write and the effect
    //     re-runs => RED.
    __test_support_install_backend(Box::new(FixedBackend(prefs_a)));
    SignalRuntime::flush();
    assert_eq!(
        runs.get(),
        base,
        "a late install whose current() EQUALS the stored value must NOT \
         re-run subscribers — the install-path set_if_changed guard \
         suppresses the spurious enqueue_write (if this fires, the \
         install-path guard was dropped to an unconditional signal.set)"
    );

    // (3) POSITIVE CONTROL — a late install whose value DIFFERS must
    //     push the change and re-run the subscriber EXACTLY once. This
    //     proves the install path still propagates real changes, so the
    //     test cannot be band-aid-greened by never pushing on install.
    let mut prefs_b = AccessibilityPreferences::default();
    prefs_b.reduce_transparency = true;
    prefs_b.reduce_motion = true; // differs from prefs_a
    __test_support_install_backend(Box::new(FixedBackend(prefs_b)));
    SignalRuntime::flush();
    assert_eq!(
        runs.get(),
        base + 1,
        "a late install whose current() DIFFERS must push the change and \
         re-run the subscriber exactly once (install-path positive control)"
    );
    assert!(
        signal.peek().reduce_motion,
        "the differing late install must be reflected in the live signal value"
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
