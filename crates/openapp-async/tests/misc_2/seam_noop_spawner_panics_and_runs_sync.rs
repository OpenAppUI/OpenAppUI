//! E2 WITNESS — noop_spawner: spawn_local PANICS; spawn_blocking is SYNCHRONOUS.
//! Card: P5.0.3 (docs/build/phase5.0/p5-0-03-reference-spawners.md).
//! Registry: docs/build/phase5.0/INDEX.md § Witness registry.
//!
//! Band-aid-immune (AP#15): a spy `AtomicBool` flipped by `spawn_blocking`
//! running SYNCHRONOUSLY ON THE CALLER — asserted via a real `ThreadId`
//! comparison + the flag already being set the instant `spawn_blocking` returns;
//! and `spawn_local` panicking via a genuine unwind caught by
//! `catch_unwind`. The observable is the REAL flag + REAL thread identity + a
//! REAL panic — NEVER a return value, NEVER a trace event, NEVER a NextWake
//! proxy.
//!
//! A "fix" that posts the closure to a worker thread fails the same-`ThreadId`
//! assert; a "fix" that defers it fails the set-on-return assert; a "fix" that
//! makes `spawn_local` silently no-op fails the `catch_unwind` → `Err` assert.
//!
//! is_red = false — compile-then-behave. The `noop_spawner` impl does not exist
//! until P5.0.3 lands; this witness is authored against the freshly-landed real
//! API and is GREEN once the surface behaves to spec.
//!
//! Reconciliation with P5.0.5 (per the card §4): P5.0.5's free-fn `catch_unwind`
//! + `async::panic` wrapper has NOT landed at the time this card is built — the
//! free fn `spawn_local` is the bare dispatch into `dyn Spawner`, so the `noop`
//! impl's `panic!` unwinds out of the free fn and `catch_unwind` around the call
//! observes `Err` (the shape below). The load-bearing fact either way is "noop
//! `spawn_local` does NOT silently no-op."
//!
//! RUN with `--test-threads=1`: both tests install the spawner into the
//! main-thread-only `thread_local!` slot on the test-runner thread; serializing
//! keeps the two installs from racing on the shared global proxy slot.

use openapp_async::{install_spawner, noop_spawner, spawn_blocking, spawn_local};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[test]
fn noop_spawn_blocking_runs_synchronously_on_caller() {
    install_spawner(noop_spawner());

    let ran = Arc::new(AtomicBool::new(false));
    let caller = std::thread::current().id();
    let r2 = ran.clone();

    spawn_blocking(move || {
        // Band-aid-immune part 1: the closure must run on the CALLER's thread —
        // a "fix" that hops to a worker pool fails this exact assert.
        assert_eq!(
            std::thread::current().id(),
            caller,
            "noop spawn_blocking must run the closure ON THE CALLER thread (no thread hop)"
        );
        r2.store(true, Ordering::SeqCst);
    });

    // Band-aid-immune part 2: SYNCHRONOUS — the flag is ALREADY set the instant
    // `spawn_blocking` returns. A "fix" that defers the closure fails here.
    assert!(
        ran.load(Ordering::SeqCst),
        "noop spawn_blocking must run the closure SYNCHRONOUSLY (set before return)"
    );
}

#[test]
fn noop_spawn_local_panics() {
    install_spawner(noop_spawner());

    // Band-aid-immune: a GENUINE unwind, caught as `Err`. The observable is "noop
    // spawn_local does NOT silently no-op" — a real panic, not a sentinel return.
    let r = std::panic::catch_unwind(|| spawn_local(async {}));
    assert!(
        r.is_err(),
        "noop_spawner().spawn_local must PANIC, not silently no-op"
    );
}
