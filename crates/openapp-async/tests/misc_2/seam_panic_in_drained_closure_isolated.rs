//! P5.0-HARDENING WITNESS — a posted closure that PANICS during
//! `drain_main_thread_queue()` must be ISOLATED: the drain `catch_unwind`s it,
//! the REMAINING posted closures still run, the queue is NOT poisoned, and the
//! runtime SURVIVES (a second drain still works).
//!
//! Card: p50h-NN-panic-in-drained-closure (docs/build/phase5.0-hardening/).
//!
//! WHY THIS GAP EXISTS: the v0.1 panic-isolation suite catches panics at
//! spawn/poll time (`wrap_future`/`wrap_closure`), which marshal a NON-panicking
//! `emit_async_panic` closure home. NO existing test posts a closure that itself
//! panics *inside* the drain loop. `main_thread.rs::drain()` runs `job()` with
//! NO `catch_unwind` (see `while let Ok(job) = rx.try_recv() { job(); }`), so a
//! user-posted closure that panics unwinds straight out of `drain`, abandoning
//! every still-queued closure and (because the unwind crosses the held `rx`
//! `MutexGuard`) POISONING the queue mutex — every subsequent drain then panics
//! on `rx.lock().expect("...")`. This witness pins that down.
//!
//! Band-aid-immune observable (AP#15): a REAL ordered buffer
//! (`Mutex<Vec<&'static str>>`) the surviving closures push into + a real
//! "runtime-alive" probe (a SECOND, independent post+drain after the panicking
//! drain). NOT a return value of post/drain, NOT a bool the code flips, NOT a
//! trace/NextWake proxy.
//!
//!   - A "fix" that swallows the panic but stops draining after it is caught by
//!     the `good_B` assertion (good_B is queued AFTER the panicker).
//!   - A "fix" that drains but leaves the rx mutex poisoned is caught by the
//!     second-frame liveness probe (`drain` would re-panic on `rx.lock()`).
//!   - A "fix" that runs closures inline at post time is caught by the
//!     post-must-DEFER snapshot (buffer EMPTY before the first drain).
//!
//! STATUS: FIXED — GREEN regression seam. Was RED_RIGHT_REASON (is_red = true)
//! against the v0.1 crate — `drain()` had no per-job `catch_unwind`, so `good_B`
//! never ran and the mutex was poisoned. FIXED by the drain rewrite in
//! `crates/openapp-async/src/main_thread.rs::drain` (snapshot the batch out of
//! the receiver into a local `Vec`, release the rx lock, then run each job in
//! `catch_unwind`). AP#18 revert-replay: reverting that drain re-REDs this.
//!
//! RUN with `--test-threads=1`: `install_spawner` writes the process-global
//! `MainThreadProxy` `OnceLock` (first install wins); serializing keeps a
//! sibling from racing on that shared global slot.

use openapp_async::{drain_main_thread_queue, install_spawner, main_thread_post, Spawner};
use std::sync::{Arc, Mutex};

/// Minimal in-test `Spawner` — `install_spawner` needs SOME `Arc<dyn Spawner>`
/// to also install the `MainThreadProxy` this witness exercises. The `spawn_*`
/// methods are never called here (only the proxy/queue/drain path is tested).
struct QueueOnlySpawner;
impl Spawner for QueueOnlySpawner {
    fn spawn_local(&self, _fut: openapp_async::LocalBoxFuture<'static, ()>) {
        unreachable!("drain-isolation witness never spawns a future");
    }
    fn spawn_blocking(&self, _work: Box<dyn FnOnce() + Send + 'static>) {
        unreachable!("drain-isolation witness never spawns a closure");
    }
}

#[test]
fn panicking_drained_closure_is_isolated_and_runtime_survives() {
    install_spawner(Arc::new(QueueOnlySpawner)); // also installs the MainThreadProxy

    // REAL ordered buffer — the surviving closures push their tag into this.
    let log: Arc<Mutex<Vec<&'static str>>> = Arc::new(Mutex::new(Vec::new()));

    // Post [good_A, panic, good_B]. good_B is queued AFTER the panicker, so it
    // only runs if the drain ISOLATES the panic and keeps going.
    {
        let log = log.clone();
        main_thread_post(move || log.lock().unwrap().push("A"));
    }
    main_thread_post(|| panic!("boom in a drained closure"));
    {
        let log = log.clone();
        main_thread_post(move || log.lock().unwrap().push("B"));
    }

    // Band-aid-immune: post DEFERS — nothing ran before the drain.
    assert!(
        log.lock().unwrap().is_empty(),
        "main_thread_post must DEFER: no closure may run before drain"
    );

    // Drain MUST NOT unwind out of the test, even though a queued closure panics.
    // `drain_main_thread_queue` is a free fn over the panicking drain; isolate it
    // here so we can assert on the post-drain state rather than abort the test.
    let drain_result = std::panic::catch_unwind(drain_main_thread_queue);
    assert!(
        drain_result.is_ok(),
        "a panic in ONE drained closure must NOT unwind out of drain_main_thread_queue() \
         (the drain must catch_unwind each job)"
    );

    // ISOLATION: both the BEFORE (A) and the AFTER (B) closures ran. B is the
    // load-bearing one — it proves the drain kept going past the panicker.
    {
        let got = log.lock().unwrap().clone();
        assert!(
            got.contains(&"A"),
            "closure posted BEFORE the panicker must have run; got {got:?}"
        );
        assert!(
            got.contains(&"B"),
            "closure posted AFTER the panicker MUST still run — the drain must \
             isolate the panic and continue; got {got:?}"
        );
    }

    // RUNTIME SURVIVES + queue NOT poisoned: a SECOND, independent post + drain
    // still works. If the first drain unwound across the held rx MutexGuard, the
    // queue mutex is poisoned and THIS drain re-panics on `rx.lock().expect(..)`.
    {
        let log = log.clone();
        main_thread_post(move || log.lock().unwrap().push("C"));
    }
    let second_drain = std::panic::catch_unwind(drain_main_thread_queue);
    assert!(
        second_drain.is_ok(),
        "the main-thread queue must NOT be poisoned by a panicking closure — a \
         later drain must still run (the rx Mutex must survive the unwind)"
    );
    assert!(
        log.lock().unwrap().contains(&"C"),
        "a closure posted AFTER the panic frame must still drain on a later frame"
    );
}
