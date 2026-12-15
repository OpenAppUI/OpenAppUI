//! Phase 7.4 · C1 WITNESS W1 — `unblock` dispatches `work` at the CALL, not at
//! first poll (ARCHITECTURE.md §13.3 / CRATES.md Crate 16 net-spec amendment).
//!
//! The spec is explicit: `work` is dispatched EAGERLY — at the `unblock` call,
//! not at first poll. This witness installs a `Spawner` whose `spawn_blocking`
//! runs AND joins the worker inline, so if (and only if) `unblock` hands `work`
//! to the blocking pool at the call site, the worker flips `RAN` BEFORE the
//! returned future is ever polled. The future is then dropped UNPOLLED, so the
//! only path by which `RAN` could be `true` is eager dispatch.
//!
//! Band-aid-immune observable (AP#15): a real effect (`RAN`) flipped by the
//! worker, read BEFORE any poll and with the future dropped unpolled — not a
//! flag the code sets, not a return value.
//!
//!   - A lazy (dispatch-at-first-poll) impl never runs `work` (the future is
//!     never polled) → `RAN == false` → RED.
//!
//! is_red = false after the fix (eager dispatch in `unblock`'s body). Run under
//! the singleton-worker + `shared_lock` idiom the seam witnesses use so the
//! `Spawner` thread-local slot is consistent (`--test-threads=1`).

use openapp_async::{install_spawner, unblock, LocalBoxFuture, Spawner};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::thread;

// ----- thread + serialization harness (mirrors the seam witnesses) ---------

fn shared_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

use openapp_test_worker::on_main as with_main_thread;

// ----- a spawner whose spawn_blocking runs+JOINS the worker inline ----------

/// In-test `Spawner` whose `spawn_blocking` runs the (already `wrap_closure`-
/// wrapped) worker on a real OS thread AND joins it, so the worker's effect is
/// visible the instant `spawn_blocking` returns. `spawn_local` is unused.
struct RunAndJoinSpawner;

impl Spawner for RunAndJoinSpawner {
    fn spawn_local(&self, _fut: LocalBoxFuture<'static, ()>) {
        panic!("RunAndJoinSpawner: spawn_local unused by this witness");
    }

    fn spawn_blocking(&self, work: Box<dyn FnOnce() + Send + 'static>) {
        thread::spawn(work)
            .join()
            .expect("worker thread must not unwind (wrap_closure catches the panic INSIDE)");
    }
}

// ----- the witness ----------------------------------------------------------

#[test]
fn work_is_dispatched_at_the_call_not_first_poll() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let ran_before_poll = with_main_thread(|| {
        install_spawner(Arc::new(RunAndJoinSpawner));

        let ran = Arc::new(AtomicBool::new(false));
        let r = ran.clone();

        // EAGER dispatch site: `RunAndJoinSpawner` runs+joins the worker inside
        // this call, so `work` flips `ran` BEFORE `unblock` returns.
        let fut = unblock(move || {
            r.store(true, Ordering::SeqCst);
        });

        // Read the effect BEFORE any poll, then drop the future UNPOLLED — the
        // only way `ran` can be true here is dispatch-at-the-call.
        let observed = ran.load(Ordering::SeqCst);
        drop(fut);
        observed
    });

    assert!(
        ran_before_poll,
        "unblock MUST dispatch `work` at the CALL (eager), before the returned \
         future is ever polled — a lazy (dispatch-at-first-poll) impl leaves \
         `work` unrun when the future is dropped unpolled"
    );
}
