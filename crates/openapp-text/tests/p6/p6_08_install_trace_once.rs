// Real providers: macOS NSSpellChecker, Linux Hunspell and Windows COM. Retain both zero-trace and once-only assertions.
//! INTENTIONAL RED — Phase 6 p6-08 (spell-check runtime/worker) BEHAVIORAL
//! acceptance witness, **deliverable #3** (the D5 one-time install trace).
//!
//! # What it pins (band-aid-immune observable, AP#15)
//!
//! D5 (DECISIONS.md): on a platform with no real spell-check backend, the inert
//! `NoOpSpellChecker` default must be *discoverable, never silently broken* — a
//! ONE-TIME diagnostic fires when the default provider is installed. The
//! observable is a real `AtomicUsize` count (`provider_install_trace_count()`),
//! NOT a bool / return-value proxy: across MANY `trace_provider_install()` calls
//! in one process the count is EXACTLY 1 (the process-once latch), and the FIRST
//! call is the one-and-only winner.
//!
//! # macOS note (D3/D5)
//!
//! With the real `NSSpellCheckerProvider` available (`target_os = "macos"` +
//! `spellcheck` feature) the inert no-op default is never silently in play, so
//! `trace_provider_install()` is a no-op (count stays 0 — there is a real
//! backend, nothing to warn about). The one-time DISCOVERABILITY contract is the
//! non-macOS / feature-off path; this test asserts the count semantics that hold
//! on the path where the trace actually fires, and the no-op semantics on macOS.
//!
//! # AP#18 revert-replay (stated for the maker)
//!
//! Removing the `std::sync::Once` latch (so the trace fires on every install)
//! makes the count climb past 1 → re-REDs the `== 1` assertion. Reverting the
//! install hook (no trace at all) makes the count 0 on the firing path → re-REDs.
//!
//! is_red = false — GREEN acceptance test authored AT EXECUTION against the
//! landed `trace_provider_install` / `provider_install_trace_count` API.
//!
//! Registry: docs/build/phase6-RichText/INDEX.md § Behavioral witnesses, card
//! p6-08 (D5 install-trace half). Spec: p6-08-spellcheck-runtime-worker.md
//! (Deliverable #3).

use openapp_text::{provider_install_trace_count, trace_provider_install};

#[test]
fn install_trace_fires_exactly_once_per_process() {
    // The count starts at 0 (no install has happened in this fresh process).
    assert_eq!(
        provider_install_trace_count(),
        0,
        "the install-trace count must be 0 before any provider is installed"
    );

    let first = trace_provider_install();
    let second = trace_provider_install();
    let third = trace_provider_install();

    #[cfg(all(
        any(target_os = "macos", target_os = "linux", windows),
        feature = "spellcheck"
    ))]
    {
        // Native spelling feature enabled on a supported host: a real backend exists, so the trace is a no-op —
        // no discoverability warning is needed, the count never moves.
        assert!(
            !first && !second && !third,
            "with a real native spelling backend the install trace must \
             be a no-op (the no-op default is never silently in play)"
        );
        assert_eq!(
            provider_install_trace_count(),
            0,
            "no install trace fires with a real native spelling backend (a real backend exists)"
        );
    }

    #[cfg(not(all(
        any(target_os = "macos", target_os = "linux", windows),
        feature = "spellcheck"
    )))]
    {
        // The firing path (non-macOS, or the feature-off build): exactly ONE
        // emit across the three installs — the process-once latch. The FIRST
        // call wins the latch; the rest are no-ops.
        assert!(
            first,
            "the FIRST trace_provider_install() must win the one-time latch"
        );
        assert!(
            !second && !third,
            "subsequent installs must NOT re-fire the trace (the once latch)"
        );
        assert_eq!(
            provider_install_trace_count(),
            1,
            "the D5 install trace must fire EXACTLY ONCE per process no matter how \
             many widgets install the default provider (band-aid-immune AtomicUsize)"
        );
    }
}
