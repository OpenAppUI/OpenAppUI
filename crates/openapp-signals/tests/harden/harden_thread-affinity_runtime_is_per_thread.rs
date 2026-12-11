//! W7 (gap G7) — HARDENING WITNESS: the `thread_local! RUNTIME`
//! (src/runtime.rs:826) gives each thread an INDEPENDENT arena. A signal
//! created (and written) on thread A is structurally invisible to thread
//! B's runtime — the positive complement to the `!Send` proof (W4). This
//! is the invariant a model author MUST internalize: every worker thread
//! that touches signals gets its OWN runtime; they do not share state.
//!
//! Why release-only (`#[cfg(not(debug_assertions))]`): under debug, the
//! moment thread B touches any entry point it trips the process-global
//! affinity assert (src/runtime.rs:47) — W1's witness. Per-thread arena
//! independence can therefore only be exercised in release, where the
//! assert is the no-op stand-in (src/runtime.rs:55-58) and thread B is
//! permitted to seat its OWN thread-local runtime. (The workspace release
//! profile, Cargo.toml:705, does not re-enable debug_assertions.)
//!
//! Band-aid-immune observable: thread B's `SignalRuntime::has_pending()`
//! reflects ONLY thread B's graph state, NOT thread A's. Concretely:
//!   - Thread A creates a signal and `set`s it (WITHOUT flushing), so
//!     thread A's graph has a non-empty dirty queue -> `has_pending()`
//!     is `true` on thread A.
//!   - Thread B, freshly seated, observes `has_pending() == false`
//!     (pristine arena) despite thread A's outstanding writes.
//! `has_pending()` derives its bool from real graph state
//! (src/runtime.rs:200-205: `pending_paint || !dirty_signals.is_empty()
//! || any computation dirty`) — it is NOT a bool the API under test
//! flips for our benefit. The DIVERGENCE between the two threads' graph
//! states is the observable.
//!
//! `Signal` is `!Send`, so thread A's signal cannot be moved to thread B
//! (that is W4's contract) — this witness establishes arena isolation
//! via the per-thread `has_pending()` divergence instead.
//!
//! Isolation: own binary. Two genuinely separate spawned threads, each
//! joined.
//!
//! Run: `cargo test -p openapp-signals --release --test \
//!   harden_thread-affinity_runtime_is_per_thread -- --test-threads=1`

#[cfg(not(debug_assertions))]
use openapp_signals::{Signal, SignalRuntime, SignalScope};

#[cfg(not(debug_assertions))]
#[test]
fn each_thread_has_an_independent_runtime_arena() {
    use std::sync::mpsc;

    // -- Thread A: create a signal, write it, DO NOT flush. Report its
    //    has_pending() (must be true: outstanding dirty write) back, and
    //    block until thread B has finished its observation so A's runtime
    //    stays alive the whole time.
    let (a_ready_tx, a_ready_rx) = mpsc::channel::<bool>();
    let (release_a_tx, release_a_rx) = mpsc::channel::<()>();
    let thread_a = std::thread::Builder::new()
        .name("arena-thread-A".into())
        .spawn(move || {
            let scope = SignalScope::new();
            let a_pending = scope.run(|| {
                let s = Signal::new(0_i32);
                s.set(123); // enqueue a dirty write; no flush()
                            // Thread A's own graph now has a pending write.
                SignalRuntime::has_pending()
            });
            a_ready_tx.send(a_pending).expect("A->main ready");
            // Keep this thread (and its thread-local runtime) alive until
            // thread B has observed, so we are comparing two LIVE,
            // concurrent arenas.
            let _ = release_a_rx.recv();
            // Re-check after B is done: A's write is still pending (we
            // never flushed), proving B's existence didn't touch A.
            scope.run(SignalRuntime::has_pending)
        })
        .expect("spawn thread A");

    let a_pending_before = a_ready_rx.recv().expect("A ready");
    assert!(
        a_pending_before,
        "thread A should have a pending dirty write after set() without \
         flush() — its own arena's has_pending() must be true"
    );

    // -- Thread B: a fresh, independent thread. Its runtime is pristine.
    let thread_b = std::thread::Builder::new()
        .name("arena-thread-B".into())
        .spawn(|| {
            // First touch on thread B seats a BRAND-NEW thread-local
            // runtime (src/runtime.rs:826). It has never seen thread A's
            // signal or its write.
            let _scope = SignalScope::new();
            SignalRuntime::has_pending()
        })
        .expect("spawn thread B")
        .join()
        .expect("thread B join");

    // The load-bearing observable: thread B's arena is independent of
    // thread A's outstanding write.
    assert!(
        !thread_b,
        "thread B's runtime reported has_pending()==true, but thread B \
         never created or wrote any signal — its arena must be independent \
         of thread A's enqueued write (thread_local RUNTIME, \
         src/runtime.rs:826)"
    );

    // Let thread A finish; confirm A's write is STILL pending (B did not
    // drain it) — the divergence persists in both directions.
    release_a_tx.send(()).expect("release A");
    let a_pending_after = thread_a.join().expect("thread A join");
    assert!(
        a_pending_after,
        "thread A's pending write disappeared after thread B ran — the \
         two arenas are NOT independent"
    );
}

// Under a debug build the per-thread witness cannot run (thread B would
// trip the affinity assert). Provide a release-only marker test so the
// binary still reports a test and documents the gating.
#[cfg(debug_assertions)]
#[test]
fn runtime_per_thread_witness_is_release_only() {
    // No-op under debug; run with `--release`.
}
