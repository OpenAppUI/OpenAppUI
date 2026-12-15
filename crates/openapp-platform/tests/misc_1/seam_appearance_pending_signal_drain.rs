//! **Appearance producer-edge queue-drain seam** (ARCH §8.5 pre-hook-queue
//! contract) — relocated from `src/macos/appearance.rs`'s unit-test module to
//! its own integration binary by the openapp-platform airtightness audit.
//!
//! ## Why an isolated integration binary
//!
//! This test routes every signal op through a singleton worker thread so the
//! `Signal::new` + `PENDING_SIGNALS` / `APPEARANCE_HOOK` thread-locals all
//! touch ONE stable thread (the P0.3 main-thread-affinity pattern). But
//! `openapp-signals` pins its global "main thread" to whichever thread FIRST
//! touches the runtime, via an unresettable `OnceLock<ThreadId>`
//! (`runtime.rs:44`, `assert_main_thread`). In the shared `--lib` test binary
//! many sibling tests (`window.rs`, `find_bar.rs`, `ime_registry.rs`) call
//! `Signal::new` on arbitrary cargo-test pool threads; whichever runs first
//! wins the pin, and this test's worker thread then trips the debug assert —
//! a cross-test thread-pin contamination, NOT a production defect (the drain
//! itself is correct, and the test is green in isolation).
//!
//! Hoisting it to a dedicated integration binary makes the worker the sole
//! runtime-toucher in its process, so it deterministically wins the pin. This
//! matches how `openapp-style` isolates its signal-affine seam tests.
//!
//! Gated `#![cfg(feature = "__test-support")]` because the diagnostic accessors
//! (`openapp_style::platform_bridge::appearance_pending_queue_len`, etc.) are
//! `#[cfg(any(test, feature = "__test-support"))]` in `openapp-style`; this
//! crate's `__test-support` feature activates `openapp-style/__test-support`.
use openapp_signals::Signal;
use openapp_style::Theme;

// SEAM-TEST-TAXONOMY: cell=D8 × L7; kind=mechanism-witness; mechanism=register_appearance_observer_hook drains a pre-enqueued PENDING_SIGNALS entry into the freshly-installed hook (producer-edge queue-drain), exercised on a stable worker thread

/// Registering a hook MUST drain a signal that was enqueued in
/// `PENDING_SIGNALS` *before* any hook existed (ARCH §8.5 producer-edge
/// queue-drain). A missing drain leaves the capture count at 0 and the queue
/// at 1 — both assertions fail RED.
///
/// Routes through a singleton worker thread because `Signal::new` (via
/// `install_appearance_observer`'s captured signal) and the `PENDING_SIGNALS`
/// / `APPEARANCE_HOOK` thread-locals must all touch the same main-thread-
/// affine thread (P0.3 pattern). As the sole runtime-toucher in this binary,
/// that worker also wins the `openapp-signals` global main-thread pin.
#[test]
fn pending_signals_are_drained_into_hook_on_registration() {
    use openapp_style::platform_bridge::{
        appearance_pending_queue_len, clear_appearance_observer_hook, install_appearance_observer,
        register_appearance_observer_hook,
    };
    use std::cell::Cell;
    use std::rc::Rc;

    // ── Singleton worker thread (P0.3 main-thread-affinity) ──
    use openapp_test_worker::on_main;

    on_main(|| {
        // Clean slate: no hook installed, queue empty.
        clear_appearance_observer_hook();
        assert_eq!(
            appearance_pending_queue_len(),
            0,
            "PRE: pending queue must be empty after clear"
        );

        // Enqueue a signal BEFORE any hook is registered — it lands in
        // PENDING_SIGNALS (no hook present yet).
        let signal: Signal<Theme> = Signal::new(Theme::light());
        install_appearance_observer(signal);
        assert_eq!(
            appearance_pending_queue_len(),
            1,
            "a signal installed before any hook MUST be queued in \
             PENDING_SIGNALS (ARCH §8.5 pre-hook-queue contract)"
        );

        // Register a capture hook. This MUST drain the queue into the hook
        // (platform_bridge.rs:166-174).
        let captured = Rc::new(Cell::new(0u32));
        let captured_for_hook = captured.clone();
        register_appearance_observer_hook(Box::new(move |_signal: Signal<Theme>| {
            captured_for_hook.set(captured_for_hook.get() + 1);
        }));

        assert_eq!(
            captured.get(),
            1,
            "register_appearance_observer_hook MUST drain the pre-enqueued \
             signal into the freshly-installed hook (the producer-edge \
             queue-drain mechanism). Got {} — the drain loop is missing.",
            captured.get()
        );
        assert_eq!(
            appearance_pending_queue_len(),
            0,
            "after registration the pending queue MUST be empty — the drain \
             consumed it"
        );

        // Teardown: clear the hook so a clean slate is left behind.
        clear_appearance_observer_hook();
    });
}
