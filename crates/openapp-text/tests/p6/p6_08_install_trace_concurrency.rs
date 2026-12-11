// Real providers: macOS NSSpellChecker, Linux Hunspell and Windows COM. Retain both zero-trace and once-only assertions.
//! HARDENING (airtight pass) — Phase 6 p6-08 D5 install-trace, CONCURRENCY arm.
//!
//! The landed `p6_08_install_trace_once` test calls `trace_provider_install()`
//! SEQUENTIALLY on one thread. This file pins the `std::sync::Once` latch is
//! exactly-once UNDER CONTENTION: many threads racing to install must yield a
//! `provider_install_trace_count()` of EXACTLY 1, with EXACTLY ONE caller
//! observing the winning `true`.
//!
//! Separate test binary ⇒ separate process ⇒ fresh latch (the count is
//! process-global; the sequential test in the sibling binary mustn't poison this
//! one). Mutation-kill: removing the `Once` so the trace fires per-call makes the
//! count climb past 1 (and >1 winners) → RED.
//!
//! On macOS+spellcheck the trace is a no-op (a real backend exists), so the
//! firing assertions are the non-macOS / feature-off path; on macOS we assert the
//! no-op (count stays 0, no winner) holds even under contention.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;

use openapp_text::{provider_install_trace_count, trace_provider_install};

#[test]
fn install_trace_is_exactly_once_under_thread_contention() {
    assert_eq!(
        provider_install_trace_count(),
        0,
        "fresh process: count starts at 0"
    );

    const THREADS: usize = 32;
    let winners = Arc::new(AtomicUsize::new(0));
    let mut handles = Vec::new();
    for _ in 0..THREADS {
        let winners = Arc::clone(&winners);
        handles.push(thread::spawn(move || {
            if trace_provider_install() {
                winners.fetch_add(1, Ordering::Relaxed);
            }
        }));
    }
    for h in handles {
        h.join().expect("install-trace thread panicked");
    }

    #[cfg(all(
        any(target_os = "macos", target_os = "linux", windows),
        feature = "spellcheck"
    ))]
    {
        // Native spelling feature enabled on a supported host: a real backend exists → the trace is a no-op, so no
        // thread wins and the count never moves, even under contention.
        assert_eq!(
            winners.load(Ordering::Relaxed),
            0,
            "with a real native spelling backend no thread wins the (no-op) install trace"
        );
        assert_eq!(
            provider_install_trace_count(),
            0,
            "with a real native spelling backend the install-trace count stays 0 under contention"
        );
    }

    #[cfg(not(all(
        any(target_os = "macos", target_os = "linux", windows),
        feature = "spellcheck"
    )))]
    {
        // The firing path: the Once latch admits EXACTLY ONE winner and the count
        // is EXACTLY 1 no matter how many threads raced.
        assert_eq!(
            winners.load(Ordering::Relaxed),
            1,
            "EXACTLY ONE thread must win the one-time latch under contention \
             (got {})",
            winners.load(Ordering::Relaxed)
        );
        assert_eq!(
            provider_install_trace_count(),
            1,
            "the D5 install trace must fire EXACTLY ONCE per process even when many \
             threads install concurrently (the Once latch is contention-safe)"
        );
    }
}
