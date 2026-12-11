//! Phase 7.4 · C1 WITNESS W2 — under `noop_spawner`, `unblock` degrades to
//! SYNCHRONOUS execution at the call site — no deadlock (ARCHITECTURE.md §13.3).
//!
//! `noop_spawner`'s `spawn_blocking` runs the closure synchronously on the
//! caller thread. Combined with `unblock`'s eager dispatch, the shared cell is
//! already filled before the returned future is first polled, so a SINGLE poll
//! with a no-op `Context` resolves `Ready` — with no wake and no drain. A real
//! runtime would otherwise hang here (no executor exists to deliver a wake).
//!
//! Band-aid-immune observables (AP#15):
//!   - the `Poll::Ready(7)` on the FIRST (and only) poll — a park-first impl
//!     returns `Pending`, awaiting a wake that never comes under noop → RED;
//!   - the worker `ThreadId` captured inside `work` equals the caller thread
//!     (no hop under noop's synchronous `spawn_blocking`).
//!
//! is_red = false after the fix (eager + poll-checks-slot-first). Singleton
//! worker + `shared_lock` (`--test-threads=1`).

use openapp_async::{install_spawner, noop_spawner, unblock};
use std::future::Future;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};
use std::thread::{self, ThreadId};

// ----- thread + serialization harness (mirrors the seam witnesses) ---------

fn shared_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

use openapp_test_worker::on_main as with_main_thread;

/// A `Waker` whose every vtable fn is a no-op over a null data pointer.
fn noop_waker() -> Waker {
    fn no_op(_: *const ()) {}
    fn clone(_: *const ()) -> RawWaker {
        RawWaker::new(std::ptr::null(), &VTABLE)
    }
    static VTABLE: RawWakerVTable = RawWakerVTable::new(clone, no_op, no_op, no_op);
    // SAFETY: every vtable fn is a no-op over the null data pointer (none
    // dereferences it), so the RawWaker contract is upheld.
    unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VTABLE)) }
}

// ----- the witness ----------------------------------------------------------

#[test]
fn noop_spawner_degrades_synchronous_ready_on_first_poll() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let (polled_ready, worker_tid, caller_tid) = with_main_thread(|| {
        install_spawner(noop_spawner());
        let caller = thread::current().id();

        let worker_tid = Arc::new(Mutex::new(None::<ThreadId>));
        let wt = worker_tid.clone();

        // Eager + noop-synchronous: `work` runs HERE, on the caller thread,
        // filling the cell before the first poll.
        let mut fut = Box::pin(unblock(move || {
            *wt.lock().expect("worker_tid poisoned") = Some(thread::current().id());
            7u32
        }));

        let waker = noop_waker();
        let mut cx = Context::from_waker(&waker);
        // A SINGLE poll with a no-op Context. No wake will ever arrive under
        // noop; readiness must already be in the cell.
        let polled = fut.as_mut().poll(&mut cx);
        let ready = matches!(polled, Poll::Ready(7));

        let wtid = *worker_tid.lock().expect("worker_tid poisoned");
        (ready, wtid, caller)
    });

    assert!(
        polled_ready,
        "under noop_spawner, unblock MUST be Poll::Ready(7) on the FIRST poll — \
         synchronous degradation, no wake, no drain, no deadlock (a park-first \
         impl would hang a real runtime here)"
    );
    assert_eq!(
        worker_tid,
        Some(caller_tid),
        "under noop_spawner's synchronous spawn_blocking, `work` runs ON the \
         caller thread (no thread hop)"
    );
}
