//! Phase 7.4 · SEC-5 (card 05a) BEHAVIORAL companion to the source-presence
//! witness `spec_red_p74sec5_unblock_cancellable_surface.rs`.
//!
//! The source-presence witness pins the SHAPE of `unblock_cancellable` (a
//! flag-receiving worker + a `Drop`-fires-`cancel` guard + the re-export) — it
//! cannot run the runtime behavior, because a behavioral test could not even
//! compile while the symbol was absent (a compile error is a wrong-reason RED).
//! Now that the symbol exists, THIS test observes the two REAL runtime
//! observables the shape only implies:
//!
//!   1. The worker genuinely RECEIVES a live, pollable [`CancelFlag`] (it stashes
//!      a clone; the flag starts un-cancelled).
//!   2. DROPPING the returned future genuinely FIRES `cancel()` on THAT SAME flag
//!      — the load-bearing SEC-5 wiring (a disposed fetch stops leaking its
//!      worker: the worker observes `is_cancelled()` at its next cooperative poll
//!      and bails). Stashing the worker's own flag clone proves the guard fires
//!      the flag the WORKER received, not some unrelated fresh flag.
//!
//! Band-aid-immune observable: a real `AtomicBool`-backed flag flipping from
//! `false` → `true` across the `drop`, read through a clone the WORKER handed
//! back. Reverting card 05a's `Drop` guard (or its `.cancel()` call) → the flag
//! stays `false` after drop → RED. `is_red = false` (a real green behavioral
//! test, NOT an intentional-RED witness — do not confuse it with the spec-red
//! source-presence gate).
//!
//! Runs on the crate's singleton pinned "main" worker thread (mirrors
//! `spec_unblock_drop_abandons_await.rs`): the free-fn `install_spawner` /
//! `spawn_blocking` resolve a thread-local spawner slot with an owner-ThreadId
//! debug guard, so install + offload must share one thread; `shared_lock`
//! serializes across the binary's tests.

#![forbid(unsafe_code)]

use openapp_async::{install_spawner, noop_spawner, unblock_cancellable, CancelFlag};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;

// ----- thread + serialization harness (mirrors the unblock witnesses) -------

fn shared_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

use openapp_test_worker::on_main as with_main_thread;

// ----- the behavioral observable --------------------------------------------

#[test]
fn dropping_the_future_fires_cancel_on_the_workers_flag() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let (before_drop, after_drop) = with_main_thread(|| {
        install_spawner(noop_spawner());

        // The worker stashes a clone of the flag it receives, so the test can
        // read that exact flag's state before + after dropping the future.
        let stash: Arc<Mutex<Option<CancelFlag>>> = Arc::new(Mutex::new(None));
        let stash_w = Arc::clone(&stash);

        let fut = unblock_cancellable(move |cancel: CancelFlag| {
            // (1) The worker RECEIVES a live, pollable flag — un-cancelled here.
            assert!(
                !cancel.is_cancelled(),
                "the worker's CancelFlag must start un-cancelled"
            );
            *stash_w.lock().expect("stash poisoned") = Some(cancel.clone());
            7u32
        });

        // Under noop_spawner the worker already ran synchronously at the call
        // above, so it has stashed its flag clone.
        let worker_flag = stash
            .lock()
            .expect("stash poisoned")
            .clone()
            .expect("worker ran and stashed the CancelFlag it received");

        let before_drop = worker_flag.is_cancelled(); // not dropped yet → false
        drop(fut); // (2) the Drop guard fires cancel() on the worker's flag
        let after_drop = worker_flag.is_cancelled(); // dropped → true

        (before_drop, after_drop)
    });

    assert!(
        !before_drop,
        "the worker's flag is NOT cancelled before the returned future is dropped"
    );
    assert!(
        after_drop,
        "dropping the `unblock_cancellable` future FIRES cancel() on the SAME flag \
         the worker received — the SEC-5 drop→cooperative-cancel wiring. If this is \
         RED, card 05a's `impl Drop for UnblockCancellable` guard (or its `.cancel()` \
         call) is missing, so a disposed fetch would leak its worker for the full \
         timeout."
    );
}
