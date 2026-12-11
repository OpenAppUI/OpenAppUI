//! AIRTIGHT — the `current_signal` already-constructed FAST PATH
//! (accessibility.rs: `if let Some(existing) = cell.borrow().as_ref() {
//! return *existing; }`).
//!
//! ROOT GAP (by-hand mutation survivor): forcing `current_signal` to
//! ALWAYS reconstruct (skip the cached-handle return) was NOT killed.
//! The existing
//! `seam_accessibility_install_backend_default_and_cached_handle` compares
//! `peek()` VALUES across two `signal()` calls, but an
//! always-reconstruct mutant seeds each fresh signal identically, so the
//! peek values still match — the value check cannot tell "cached handle"
//! from "fresh signal with the same seed."
//!
//! The process-global singleton contract is IDENTITY, not value: every
//! `signal()` must return the SAME signal cell so a subscriber
//! wired on one handle observes writes made through any later-fetched
//! handle (and the OS observer's single callback feeds one signal). This
//! witness pins that with two band-aid-immune observables:
//!   1. `signal.id()` is bit-identical across two calls (the strongest
//!      "same cell" proof — a fresh signal has a distinct SignalId);
//!   2. a subscriber attached to the FIRST handle re-runs when a value is
//!      pushed through a SECOND, separately-fetched handle (cross-handle
//!      coherence — impossible if the two handles were distinct signals).
//!
//! Under the always-reconstruct mutant the second fetch is a different
//! signal: the id differs AND the first-handle subscriber never sees the
//! second-handle write → RED on both.
//!
//! ONE signal-touching `#[test]` (Signal is `!Send`, main-thread-only;
//! one-test-per-file convention).

use openapp_signals::{guarded_effect, SignalRuntime};
use openapp_style::AccessibilityPreferences;
use std::cell::Cell;
use std::rc::Rc;

#[test]
fn signal_returns_the_same_cached_handle_on_every_call() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_style::accessibility"])
            .expect("reset after fixture teardown")
    };

    // First fetch — constructs the singleton.
    let first = AccessibilityPreferences::signal();
    let first_id = first.id();

    // Second fetch — MUST be the cached handle (fast path), not a fresh
    // signal. Identity is the load-bearing check: an always-reconstruct
    // mutant allocates a new SignalId here.
    let second = AccessibilityPreferences::signal();
    assert_eq!(
        second.id(),
        first_id,
        "every signal() call MUST return the SAME cached handle \
         (process-global singleton): the SignalId must be stable across \
         calls. If this differs, current_signal's fast-path cached return \
         was bypassed and each call reconstructs a fresh signal."
    );

    // Cross-handle coherence: a subscriber on the FIRST handle must
    // re-run when a value is written to the system cell, and the SECOND
    // handle must read it. This is only possible if both handles (and the
    // writer door) name the same underlying signal —
    // distinct signals (the mutant) would leave the first-handle
    // subscriber untouched.
    let runs = Rc::new(Cell::new(0usize));
    let _eff = guarded_effect({
        let runs = runs.clone();
        let first = first.clone();
        move || {
            let _ = first.get();
            runs.set(runs.get() + 1);
        }
    });
    SignalRuntime::flush();
    let base = runs.get();

    let mut changed = AccessibilityPreferences::default();
    changed.reduce_motion = true;
    // The system cell's writer is the named test door (w5-191: the handle is
    // read-only); the SECOND handle must read what it wrote.
    AccessibilityPreferences::set_system_for_test(changed);
    SignalRuntime::flush();
    assert_eq!(
        second.peek(),
        changed,
        "the second handle reads the written cell"
    );

    assert_eq!(
        runs.get(),
        base + 1,
        "a write to the system cell must re-run a subscriber \
         attached to the FIRST handle — proving both name the same singleton \
         signal (cross-handle coherence). An always-reconstruct fast path \
         would leave them distinct and this subscriber unfired."
    );
    assert_eq!(
        first.peek(),
        changed,
        "the first handle must observe the value written through the second \
         handle (same signal cell)."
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
