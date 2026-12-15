//! W1 (gap G1) — HARDENING WITNESS: a call into the signals API from a
//! second thread trips the process-global `OnceLock<ThreadId>` debug
//! assert (H4).
//!
//! Property (verified `src/runtime.rs:41-53`, OnceLock at `:44`): the
//! FIRST thread to touch the runtime seats `MAIN`; every subsequent
//! public-API call asserts `cur == main` and panics in debug builds
//! otherwise. The panic message (`:47-52`) contains the phrase
//! "single-threaded".
//!
//! Band-aid immunity (AP#15): the observable is a CAUGHT PANIC
//! (`catch_unwind` -> `Err`) plus the panic payload string, NOT a
//! return value or a bool the code flips. A no-op or a silently-true
//! return could never satisfy both `is_err()` AND the message match.
//!
//! Isolation: cargo gives each `tests/*.rs` its own binary, so this
//! file is the ONLY code that seats the sentinel in this binary — the
//! binary boundary (not thread scheduling) provides isolation. We seat
//! thread A as the test's own thread (first API touch below), then
//! issue the offending call on a freshly spawned thread B.
//!
//! Gated `#[cfg(debug_assertions)]` because the affinity assert is
//! compiled out in release (`src/runtime.rs:55-58`); the release
//! contract is pinned by W3.
//!
//! Run: `cargo test -p openapp-signals --test \
//!   harden_thread-affinity_second_thread_trips_assert -- --test-threads=1`

use openapp_signals::{SignalRuntime, SignalScope};

#[test]
fn second_thread_trips_affinity_assert_with_named_panic() {
    // Thread A (this test's own thread) seats the process-global
    // `OnceLock<ThreadId>` with the FIRST public-API touch.
    let _scope = SignalScope::new();

    // Thread B: a genuinely separate spawned thread issues a public-API
    // call. It must trip the affinity debug-assert. We catch the panic
    // INSIDE thread B and ship the classification + message back across
    // the join boundary (a panic payload is not `Send`-friendly to
    // resume across threads, so we extract the string in-thread).
    let handle = std::thread::Builder::new()
        .name("thread-B-affinity-probe".into())
        .spawn(|| {
            let result = std::panic::catch_unwind(|| {
                // `flush()` runs `assert_main_thread()` first
                // (src/runtime.rs:150) — the same entry point the
                // in-src witness at runtime.rs:1121 probes, lifted here
                // into an isolated integration binary.
                SignalRuntime::flush();
            });
            match result {
                Ok(()) => (false, String::new()),
                Err(payload) => {
                    let msg = payload
                        .downcast_ref::<String>()
                        .cloned()
                        .or_else(|| payload.downcast_ref::<&str>().map(|s| s.to_string()))
                        .unwrap_or_default();
                    (true, msg)
                }
            }
        })
        .expect("spawn thread B");

    let (panicked, msg) = handle.join().expect("thread B join");

    // Observable 1: the call panicked (caught unwind -> Err).
    assert!(
        panicked,
        "expected the second thread's flush() to trip the affinity \
         debug-assert and panic; it returned normally instead"
    );
    // Observable 2: it was the AFFINITY assert specifically, not some
    // unrelated panic. The message must name the single-threaded
    // contract (src/runtime.rs:49-52).
    assert!(
        msg.contains("single-threaded"),
        "panic fired but was not the thread-affinity assert; \
         message was: {msg:?}"
    );
}
