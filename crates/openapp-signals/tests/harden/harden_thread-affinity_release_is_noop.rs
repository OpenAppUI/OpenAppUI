//! W3 (gap G2) — HARDENING WITNESS: in RELEASE builds the thread-affinity
//! check is compiled to the no-op stand-in (`src/runtime.rs:55-58`), so a
//! second-thread call does NOT trip the affinity assert.
//!
//! This pins the debug-only contract a model author MUST internalize:
//! affinity enforcement is a debug-build belt-and-braces, NOT a release
//! guarantee. The compile-time `!Send` wall (W4) is the only enforcement
//! that survives `--release`.
//!
//! Observable (deliberate, documented exception to "never assert a
//! return value"): there is no other observable for "a no-op did
//! nothing." The no-PANIC is the property. The band-aid-immune form is
//! `catch_unwind(...).is_ok()` issued from a genuinely separate thread B
//! AFTER thread A seated the runtime — i.e. the exact scenario that
//! returns `Err` under W1/debug returns `Ok` here under release. We use
//! `has_pending()` specifically: it is read-only, allocates a per-thread
//! runtime via `thread_local!` (src/runtime.rs:826), and returns a real
//! `bool` derived from graph state — so reaching the `Ok` arm proves the
//! body actually ran on thread B without the affinity assert firing.
//!
//! Gated `#[cfg(not(debug_assertions))]` — under a debug build this file
//! compiles to an empty test that trivially passes; the assertion only
//! has teeth under `--release` (where `debug_assertions` is off; the
//! workspace release profile at Cargo.toml:705 does NOT re-enable them).
//!
//! Isolation: own binary (cargo per-file).
//!
//! Run: `cargo test -p openapp-signals --release --test \
//!   harden_thread-affinity_release_is_noop -- --test-threads=1`

#[cfg(not(debug_assertions))]
use openapp_signals::{SignalRuntime, SignalScope};

#[cfg(not(debug_assertions))]
#[test]
fn release_build_does_not_trip_affinity_assert_from_second_thread() {
    // Thread A (this thread) is the first to touch the runtime. In a
    // debug build this would seat the OnceLock; in release the seating
    // codepath is compiled out entirely.
    let _scope = SignalScope::new();

    let result = std::thread::Builder::new()
        .name("thread-B-release-probe".into())
        .spawn(|| {
            // In release this must NOT panic on the affinity assert.
            std::panic::catch_unwind(SignalRuntime::has_pending)
        })
        .expect("spawn thread B")
        .join()
        .expect("thread B join");

    // The call returned normally on the foreign thread: affinity is a
    // no-op in release. (Under debug this same shape returns Err — see
    // W1 / the in-src witness at runtime.rs:1121.)
    assert!(
        result.is_ok(),
        "release build unexpectedly tripped the affinity assert from a \
         second thread; the release stand-in (src/runtime.rs:55-58) was \
         expected to be a no-op"
    );
}

// In a debug build the affinity assert IS live; this file has no
// meaningful witness then (W1 covers debug). Provide a trivially-passing
// placeholder so the binary still has a test and the file documents the
// debug/release split at its own call site.
#[cfg(debug_assertions)]
#[test]
fn release_noop_witness_is_release_only() {
    // No-op under debug. The release contract is pinned by the
    // `cfg(not(debug_assertions))` test above; run with `--release`.
}
