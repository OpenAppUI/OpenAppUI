//! P5.0.7 ACCEPTANCE TEST #1 (CRATES.md Crate 16 Test Strategy #1) —
//! spawn correctness across ALL reference impls: `tokio_spawner()` /
//! `smol_spawner()` / `noop_spawner()` each receive **1000** spawns and the
//! aggregate accumulates correctly; `noop_spawner` runs `spawn_blocking`
//! SYNCHRONOUSLY-on-caller and PANICS (does NOT silently no-op) on
//! `spawn_local`.
//! Card: P5.0.7 (docs/build/phase5.0/p5-0-07-v01-test-suite.md).
//! Registry: docs/build/phase5.0/INDEX.md § Witness registry.
//!
//! Band-aid-immune observable (AP#15): the GENUINELY-ACCUMULATED shared real
//! state — `Arc<Mutex<Vec<u32>>>` (identity/sum) and `Arc<AtomicUsize>`
//! (count) — equals the expected aggregate after 1000 spawns, NOT the return
//! value of `spawn_local`/`spawn_blocking`. For `noop`, the band-aid-immune
//! facts are (a) `spawn_blocking` flips the aggregator BEFORE returning, on the
//! CALLER `ThreadId` (a real thread-identity compare, not a flag the code sets),
//! and (b) `spawn_local` produces a GENUINE unwind (caught as `Err`) — proving
//! it does NOT silently no-op.
//!
//! is_red = false — GREEN acceptance test of the finished v0.1 surface
//! (P5.0.3 spawners). Authored at execution against the freshly-landed real API.
//!
//! # Feature split (card §3.1)
//!
//! The `tokio` + `noop` arms run under the `default` (`tokio`) feature. The
//! `smol` arm is gated `#[cfg(feature = "smol")]` and runs under
//! `--no-default-features --features smol`.
//!
//! # Thread discipline
//!
//! `install_spawner` writes the main-thread-only `thread_local!` `Spawner` slot
//! AND the process-global `MainThreadProxy` `OnceLock`; the slot's debug guard
//! asserts every resolve happens on the install thread. So — exactly as the
//! seam witnesses do — every install + spawn + drive body runs on a SINGLETON
//! worker thread via [`with_main_thread`], serialized by [`shared_lock`]. (The
//! `tokio`/`smol` spawners run `!Send` futures at `drain_main_thread_queue()`
//! on the install thread, so the drain loop must run there too.) Run with
//! `--test-threads=1`.
//!
//! # ASYNC-AUDIT-FIX (A1) — updated drive contract
//!
//! This file previously documented (and relied on) the reference spawners
//! DRIVING the `!Send` future to completion INSIDE `spawn_local` — the exact
//! broken semantics deficiency A1 (docs/openapp-async-deficiency.md) calls
//! out. Under the fixed contract `spawn_local` is a NON-BLOCKING ENQUEUE and
//! futures run at drains, so the spawn_local arm now plays the frame loop: a
//! bounded `drain_main_thread_queue()` loop after the spawns. The aggregate
//! assertions (all N futures ran; sum correct) are unchanged — only WHEN the
//! work happens moved, per the spec'd §13.2 invariant.

#[cfg(any(feature = "tokio", feature = "smol"))] // the #1a real-spawner arms only
use openapp_async::{drain_main_thread_queue, Spawner};
use openapp_async::{install_spawner, spawn_blocking, spawn_local};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::thread;
#[cfg(any(feature = "tokio", feature = "smol"))] // the #1a real-spawner arms only
use std::time::{Duration, Instant};

// ----- thread + serialization harness (mirrors the seam witnesses) ---------

/// Process-wide lock serializing the spawner-touching tests (shared global
/// slots: the `Spawner` thread_local on the worker thread, the process-global
/// `MainThreadProxy` OnceLock).
fn shared_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

/// Run `f` on the singleton worker thread; propagate its panic back so test
/// failures (and the intentional `noop` `spawn_local` panic, when asserted via
/// an inner `catch_unwind`) still surface correctly.
use openapp_test_worker::on_main as with_main_thread;

const N: usize = 1000;

/// Block until `counter` reaches `target` or the deadline elapses. Used for the
/// `tokio`/`smol` `spawn_blocking` arm, whose closures run OFF the install
/// thread on a real blocking pool (a genuine thread hop) and complete
/// asynchronously. Returns the final observed count.
#[cfg(any(feature = "tokio", feature = "smol"))] // only the real-spawner #1a arms wait on a pool
fn wait_for(counter: &AtomicUsize, target: usize, max: Duration) -> usize {
    let deadline = Instant::now() + max;
    loop {
        let now = counter.load(Ordering::SeqCst);
        if now >= target || Instant::now() >= deadline {
            return now;
        }
        thread::sleep(Duration::from_millis(1));
    }
}

// ----- #1a: tokio / smol — 1000 spawn_local + 1000 spawn_blocking ----------

/// The shared parametric body: install `spawner`, issue 1000 `spawn_local` and
/// 1000 `spawn_blocking`, drive the drains, and assert BOTH aggregators reach
/// the expected total.
///
/// - `spawn_local`: the real `tokio`/`smol` spawner ENQUEUES the `!Send`
///   future (non-blocking) and runs it at `drain_main_thread_queue()` on the
///   install thread (the A1-fix drive seam) — the test drains in a bounded
///   loop, like a frame loop. Each future pushes its index into a
///   `Mutex<Vec<u32>>`; we assert the SUM of the collected indices equals
///   `0+1+..+(N-1)` and that exactly `N` items landed — the
///   genuinely-accumulated real state.
/// - `spawn_blocking`: routed to a REAL blocking pool OFF the install thread
///   (`tokio` multi-thread blocking pool / `smol::unblock`). Each closure adds
///   its index to an `AtomicUsize` sum; we wait for the count then assert the
///   sum. The observable is the accumulated atomic, never a return value.
///
/// `make` is a `Send` factory (`fn() -> Arc<dyn Spawner>`) — NOT a constructed
/// `Arc<dyn Spawner>`. The `Spawner` trait deliberately carries NO `Send + Sync`
/// bound (the `!Send` invariant), so an `Arc<dyn Spawner>` cannot cross to the
/// install thread; instead the factory is moved (a `fn` pointer is `Send`) and
/// the spawner is CONSTRUCTED on the install thread, where it is also resolved —
/// exactly the runtime-thread discipline the thread_local guard enforces.
#[cfg(any(feature = "tokio", feature = "smol"))] // shared body of the feature-gated #1a arms
fn assert_spawner_aggregates(make: fn() -> Arc<dyn Spawner>) {
    let expected_sum: u64 = (0..N as u64).sum();

    let local_vec = Arc::new(Mutex::new(Vec::<u32>::new()));
    let blocking_sum = Arc::new(AtomicUsize::new(0));
    let blocking_count = Arc::new(AtomicUsize::new(0));

    // Move everything to the install thread: `spawn_local`'s `!Send` futures are
    // driven there, and the `Spawner` thread_local guard requires it.
    let lv = local_vec.clone();
    let bs = blocking_sum.clone();
    let bc = blocking_count.clone();
    let (got_sum, got_len) = with_main_thread(move || {
        install_spawner(make()); // CONSTRUCT the spawner ON the install thread

        for i in 0..N as u32 {
            let lv = lv.clone();
            // The real spawner ENQUEUES this `!Send` future (non-blocking);
            // it runs at the drain loop below. On a no-op (future dropped)
            // stub the vec stays empty and the assertions below FIRE.
            drop(spawn_local(async move {
                lv.lock().expect("local vec poisoned").push(i);
            }));
        }

        for i in 0..N {
            let bs = bs.clone();
            let bc = bc.clone();
            // Routed to a REAL blocking pool off this thread (a genuine hop).
            spawn_blocking(move || {
                bs.fetch_add(i, Ordering::SeqCst);
                bc.fetch_add(1, Ordering::SeqCst);
            });
        }

        // Play the frame loop: drain until every spawn_local future has run
        // (the A1-fix drive contract — futures run at drains, possibly across
        // several budgeted ticks), bounded by a deadline so a stranded future
        // fails instead of hanging.
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            drain_main_thread_queue();
            if lv.lock().expect("local vec poisoned").len() >= N || Instant::now() >= deadline {
                break;
            }
            thread::sleep(Duration::from_millis(1));
        }

        let v = lv.lock().expect("local vec poisoned");
        let sum: u64 = v.iter().map(|&x| x as u64).sum();
        (sum, v.len())
    });

    // spawn_local aggregate — the genuinely accumulated real state.
    assert_eq!(
        got_len, N,
        "every one of the {N} spawn_local futures must run to completion (real aggregator), \
         not be dropped on the floor"
    );
    assert_eq!(
        got_sum, expected_sum,
        "the spawn_local aggregate (sum of pushed indices) must equal 0+1+..+(N-1)"
    );

    // spawn_blocking aggregate — wait for the off-thread pool, then assert.
    let final_count = wait_for(&blocking_count, N, Duration::from_secs(30));
    assert_eq!(
        final_count, N,
        "every one of the {N} spawn_blocking closures must run (real off-thread pool), \
         not be dropped"
    );
    assert_eq!(
        blocking_sum.load(Ordering::SeqCst) as u64,
        expected_sum,
        "the spawn_blocking aggregate (atomic sum) must equal 0+1+..+(N-1)"
    );
}

#[cfg(feature = "tokio")]
#[test]
fn tokio_spawner_aggregates_1000_spawns_correctly() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());
    assert_spawner_aggregates(openapp_async::tokio_spawner);
}

#[cfg(feature = "smol")]
#[test]
fn smol_spawner_aggregates_1000_spawns_correctly() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());
    assert_spawner_aggregates(openapp_async::smol_spawner);
}

// ----- #1b: noop — spawn_blocking SYNC-on-caller, spawn_local NON-no-op -----

/// `noop_spawner`: `spawn_blocking` runs SYNCHRONOUSLY on the caller (the
/// aggregator is full BEFORE any drain, and every closure ran on the caller
/// `ThreadId`); `spawn_local` PANICS (does NOT silently no-op).
#[test]
fn noop_spawner_runs_blocking_sync_on_caller_and_panics_on_local() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let expected_sum: u64 = (0..N as u64).sum();

    let outcome = with_main_thread(move || {
        install_spawner(openapp_async::noop_spawner());

        let caller_id = thread::current().id();
        let sum = Arc::new(AtomicUsize::new(0));
        let count = Arc::new(AtomicUsize::new(0));
        let off_caller = Arc::new(AtomicUsize::new(0));

        for i in 0..N {
            let sum = sum.clone();
            let count = count.clone();
            let off_caller = off_caller.clone();
            spawn_blocking(move || {
                // Band-aid-immune: ran on the CALLER thread (no hop). A "fix"
                // that hops to a worker pool increments `off_caller` and fails
                // the assert below.
                if thread::current().id() != caller_id {
                    off_caller.fetch_add(1, Ordering::SeqCst);
                }
                sum.fetch_add(i, Ordering::SeqCst);
                count.fetch_add(1, Ordering::SeqCst);
            });
        }

        // Band-aid-immune: SYNCHRONOUS — the aggregator is ALREADY full the
        // instant the loop returns, BEFORE any drain. A "fix" that defers fails
        // this snapshot.
        let count_before_drain = count.load(Ordering::SeqCst);
        let sum_after = sum.load(Ordering::SeqCst) as u64;
        let off_caller_n = off_caller.load(Ordering::SeqCst);

        // `spawn_local` MUST panic (does NOT silently no-op). Catch the genuine
        // unwind here, on the worker thread, so it does not propagate out as a
        // test failure — the observable is `is_err()`.
        let local_panicked = std::panic::catch_unwind(|| spawn_local(async {})).is_err();

        (count_before_drain, sum_after, off_caller_n, local_panicked)
    });

    let (count_before_drain, sum_after, off_caller_n, local_panicked) = outcome;

    assert_eq!(
        off_caller_n, 0,
        "noop spawn_blocking must run every closure ON THE CALLER thread (no thread hop)"
    );
    assert_eq!(
        count_before_drain, N,
        "noop spawn_blocking is SYNCHRONOUS: all {N} closures ran before the loop returned \
         (no drain needed)"
    );
    assert_eq!(
        sum_after, expected_sum,
        "noop spawn_blocking aggregate (sum) must equal 0+1+..+(N-1)"
    );
    assert!(
        local_panicked,
        "noop_spawner spawn_local must PANIC (genuine unwind), not silently no-op"
    );
}
