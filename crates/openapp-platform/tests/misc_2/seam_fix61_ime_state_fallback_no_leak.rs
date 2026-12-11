//! **fix61 / IME-LEAK** — the no-runtime IME-state fallback must reuse ONE
//! shared process-global sentinel, not mint a fresh `Signal` cell per call.
//!
//! ## The leak (bug #14)
//!
//! Both no-runtime fallback paths used to read:
//!
//! ```ignore
//! window_ime_state_for(window_id).unwrap_or_else(|| Signal::new(ImeState::Idle))
//! ```
//!
//! at [`openapp_platform::ime_state_for`] (`ime_registry.rs:179`) and
//! [`openapp_platform::WindowHandle::ime_state`] (`window.rs:845`). Every call
//! on an UNREGISTERED window (closed window, or a bare __test-support handle that
//! never booted a runtime) allocates a brand-new `Signal<ImeState>` cell in the
//! never-disposed default scope. The accessibility-preferences singleton
//! (`openapp-style/src/accessibility.rs:368`) solved the identical hazard with
//! a cached `Signal::new_process_global` — the IME fallback never adopted it.
//!
//! A long-lived consumer that polls IME state on a window that has closed (a
//! perfectly legal read per the `window.rs:811` "stale-safe after window close"
//! doctrine, and the `ime_state_for(WindowId::MAIN)` demo path before the main
//! window's runtime registers) leaks one signal cell per poll, unbounded, for
//! the process lifetime.
//!
//! ## Band-aid immunity
//!
//! The witness pins TWO independent, redundant facts that the leaky code
//! violates and the shared-sentinel fix satisfies:
//!
//! 1. **Identity** — every fallback call returns the SAME [`SignalId`]
//!    (`Signal::id()`). A fresh `Signal::new` per call returns a DISTINCT id
//!    each time (per the `SignalId` rustdoc: distinct allocations are never
//!    equal). A fix that merely *bounded* allocation differently (e.g. a small
//!    object pool) would still fail the cross-call identity check.
//! 2. **Cell count** — looping the fallback N times grows the live signal-cell
//!    count (`SignalRuntime::signal_count`) by AT MOST ONE (the sentinel,
//!    minted lazily on first read). The leaky code grows it by N.
//!
//! Both paths AND both axes are pinned, so reverting EITHER production site
//! turns the witness RED.
//!
//! Gated `#![cfg(feature = "__test-support")]` because `signal_count` /
//! `id_for_test_support` are `cfg(any(test, feature = "__test-support"))` in
//! `openapp-signals`; this crate's `__test-support` feature activates
//! `openapp-signals/__test-support` (Cargo.toml `[features].__test-support`).

use std::num::NonZeroU64;

use openapp_platform::ime::ImeState;
use openapp_platform::ime_state_for;
use openapp_platform::window::{empty_window_handle_for_test_support, WindowId};
use openapp_signals::SignalRuntime;

// ── Singleton worker thread (P0.3 main-thread-affinity) ──
//
// `openapp-signals` pins its global "main thread" to the FIRST thread that
// touches the runtime (an unresettable `OnceLock<ThreadId>`). Every signal op
// in this binary must touch ONE stable thread or `assert_main_thread`
// debug-panics. Routing all bodies through a single worker (the sole
// runtime-toucher in this isolated integration binary) makes that worker win
// the pin deterministically. Mirrors
// `tests/seam_appearance_pending_signal_drain.rs`.

use openapp_test_worker::on_main;

/// A window id guaranteed never to have a runtime registered (so every read
/// takes the no-runtime fallback). Uses the high end of the id space to avoid
/// colliding with `WindowId::MAIN` (1) or any allocated id.
fn unregistered_id(raw: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(raw).expect("non-zero raw window id"))
}

const SOAK_ITERS: usize = 64;

/// Free-fn path (`ime_state_for`): N fallback reads on a never-registered
/// window must NOT leak — the live signal-cell count grows by at most one
/// (the lazily-minted sentinel), and every call returns the same id.
#[test]
fn ime_state_for_unregistered_window_reuses_one_sentinel() {
    on_main(|| {
        let id = unregistered_id(0xF1_0000_0001);

        // Prime the sentinel + baseline the cell count AFTER first mint.
        let first = ime_state_for(id);
        let first_id = first.id_for_test_support();
        let baseline = SignalRuntime::signal_count();

        for n in 0..SOAK_ITERS {
            let again = ime_state_for(id);
            assert_eq!(
                again.id_for_test_support(),
                first_id,
                "ime_state_for() fallback iter {n}: must return the SAME shared \
                 sentinel signal — a fresh Signal::new() per call returns a \
                 distinct SignalId (the unbounded leak)."
            );
        }

        let after = SignalRuntime::signal_count();
        assert_eq!(
            after,
            baseline,
            "ime_state_for() fallback leaked {} signal cells over {SOAK_ITERS} \
             reads of an unregistered window (baseline {baseline} -> {after}). \
             The no-runtime fallback must reuse ONE process-global sentinel.",
            after.saturating_sub(baseline),
        );
    });
}

/// `WindowHandle::ime_state` path: identical no-leak / single-sentinel contract
/// for the canonical user-facing entry point.
#[test]
fn window_handle_ime_state_unregistered_reuses_one_sentinel() {
    on_main(|| {
        let id = unregistered_id(0xF1_0000_0002);
        let handle = empty_window_handle_for_test_support(id);

        let first = handle.ime_state();
        let first_id = first.id_for_test_support();
        let baseline = SignalRuntime::signal_count();

        for n in 0..SOAK_ITERS {
            let again = handle.ime_state();
            assert_eq!(
                again.id_for_test_support(),
                first_id,
                "WindowHandle::ime_state() fallback iter {n}: must return the \
                 SAME shared sentinel — distinct ids prove the per-call leak."
            );
        }

        let after = SignalRuntime::signal_count();
        assert_eq!(
            after,
            baseline,
            "WindowHandle::ime_state() fallback leaked {} signal cells over \
             {SOAK_ITERS} reads (baseline {baseline} -> {after}).",
            after.saturating_sub(baseline),
        );
    });
}

/// Cross-path coherence: BOTH entry points fall back to the SAME shared
/// sentinel. A one-sided fix (sentinel on one path, fresh `Signal::new` on the
/// other) re-creates the divergence and fails here — this is the
/// contract-mirror guard.
#[test]
fn both_fallback_paths_share_the_same_sentinel() {
    on_main(|| {
        let id_a = unregistered_id(0xF1_0000_0003);
        let id_b = unregistered_id(0xF1_0000_0004);

        let via_free_fn = ime_state_for(id_a).id_for_test_support();
        let via_handle = empty_window_handle_for_test_support(id_b)
            .ime_state()
            .id_for_test_support();

        assert_eq!(
            via_free_fn, via_handle,
            "ime_state_for() and WindowHandle::ime_state() must return the same \
             window-agnostic sentinel on the no-runtime path; got distinct ids \
             — one path still mints a fresh Signal."
        );
    });
}

/// Distinct unregistered window ids (incl. `WindowId::MAIN`) all resolve to the
/// same window-agnostic sentinel — the fallback identity value is not per-id,
/// so polling many never-booted windows cannot leak.
#[test]
fn distinct_unregistered_ids_share_one_sentinel() {
    on_main(|| {
        let baseline = {
            // Prime once.
            let _ = ime_state_for(WindowId::MAIN);
            SignalRuntime::signal_count()
        };
        let main_id = ime_state_for(WindowId::MAIN).id_for_test_support();

        let ids = [
            unregistered_id(0xF1_0000_0010),
            unregistered_id(0xF1_0000_0011),
            unregistered_id(0xF1_0000_0012),
            unregistered_id(u64::MAX), // max boundary id
        ];
        for id in ids {
            assert_eq!(
                ime_state_for(id).id_for_test_support(),
                main_id,
                "fallback sentinel must be window-agnostic (id {id:?}) — a \
                 per-id fresh Signal leaks one cell per distinct closed window."
            );
        }

        assert_eq!(
            SignalRuntime::signal_count(),
            baseline,
            "soaking the fallback across distinct unregistered ids must not \
             allocate any new signal cell."
        );
    });
}

/// Post-`unregister` edge: after a window's runtime has registered AND been
/// unregistered (the real window-close lifecycle), subsequent fallback reads
/// must take the shared sentinel — not mint fresh cells.
#[test]
fn fallback_after_unregister_takes_shared_sentinel_without_leaking() {
    use openapp_platform::ime_registry::{register_window, unregister_window};
    use openapp_signals::Signal;

    on_main(|| {
        let id = unregistered_id(0xF1_0000_0020);

        // Establish a registered-then-closed window.
        let runtime_sig: Signal<ImeState> = Signal::new(ImeState::Idle);
        register_window(id, runtime_sig);
        unregister_window(id);

        // Now the window is unregistered: every read is a fallback.
        let sentinel_id = ime_state_for(id).id_for_test_support();
        let baseline = SignalRuntime::signal_count();

        for _ in 0..SOAK_ITERS {
            assert_eq!(
                ime_state_for(id).id_for_test_support(),
                sentinel_id,
                "post-unregister fallback must reuse the shared sentinel."
            );
        }
        assert_eq!(
            SignalRuntime::signal_count(),
            baseline,
            "post-unregister fallback must not leak signal cells."
        );
    });
}

/// The shared sentinel reads `ImeState::Idle` — preserving the documented
/// no-runtime semantic ("reads always observe Idle", window.rs:807). The fix
/// must not change the observed value, only stop the per-call allocation.
#[test]
fn fallback_sentinel_reads_idle() {
    on_main(|| {
        let id = unregistered_id(0xF1_0000_0030);
        assert!(
            matches!(ime_state_for(id).peek(), ImeState::Idle),
            "no-runtime IME fallback must still observe ImeState::Idle."
        );
        assert!(
            matches!(
                empty_window_handle_for_test_support(id).ime_state().peek(),
                ImeState::Idle
            ),
            "WindowHandle::ime_state() no-runtime fallback must observe Idle."
        );
    });
}
