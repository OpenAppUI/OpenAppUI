//! Phase 7.4 · C1 WITNESS W3 — `unblock`'s `work` runs OFF the install thread
//! and the `.await` RESUMES ON the install thread (the `!Send` invariant,
//! ARCHITECTURE.md §13.2 Critical invariant / §13.3).
//!
//! A `spawn_local`-ed task awaits `unblock(|| thread::current().id())`. The
//! worker runs on a REAL off-thread hop (`spawn_blocking` = `std::thread::spawn`),
//! and the code AFTER the `.await` captures `thread::current().id()`. The
//! assertions are the thread identities themselves (band-aid-immune, AP#15):
//!
//!   (a) the worker id != the install id — a genuine off-thread hop;
//!   (b) the post-await id == the install id — the `!Send` resume invariant.
//!
//! This runs under the manual-drive `MainThreadDrivingSpawner` (the test drives
//! the `!Send` future to completion on the install thread), so the worker's
//! `w.wake()` lands on a no-op waker and the drive loop re-polls on a timer —
//! the LOAD-BEARING cross-thread wake AP#18 lives in W6 (real reference
//! spawner), which this file deliberately does not carry.
//!
//! is_red = false after the fix. Singleton worker + `shared_lock`
//! (`--test-threads=1`).

use openapp_async::{
    drain_main_thread_queue, install_spawner, spawn_local, unblock, LocalBoxFuture, Spawner,
};
use std::cell::RefCell;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};
use std::thread::{self, ThreadId};
use std::time::{Duration, Instant};

// ----- thread + serialization harness (mirrors the seam witnesses) ---------

fn shared_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

use openapp_test_worker::on_main as with_main_thread;

/// A `Waker` whose every vtable fn is a no-op over a null data pointer (we
/// re-poll on each drive tick; the cross-thread wake is exercised in W6).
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

// ----- the enqueuing spawner (the test drives on the install thread) --------

thread_local! {
    /// The `!Send` pending-future queue on the install thread. The test drives it.
    static PENDING: RefCell<Vec<LocalBoxFuture<'static, ()>>> = const { RefCell::new(Vec::new()) };
}

/// In-test `Spawner` that ENQUEUES `spawn_local` futures onto the install-thread
/// `PENDING` slot (the test drives them) and runs `spawn_blocking` as a REAL
/// thread hop (`std::thread::spawn`) so `unblock`'s `work` genuinely runs
/// off-thread.
struct MainThreadDrivingSpawner;

impl Spawner for MainThreadDrivingSpawner {
    fn spawn_local(&self, fut: LocalBoxFuture<'static, ()>) {
        PENDING.with(|q| q.borrow_mut().push(fut));
    }

    fn spawn_blocking(&self, work: Box<dyn FnOnce() + Send + 'static>) {
        thread::spawn(work);
    }
}

/// Drive the pending `!Send` future to completion ON the install thread. Each
/// tick: drain the main queue, then re-poll the future HERE. The worker's
/// completion (off-thread) fills `unblock`'s cell; a subsequent re-poll reads it.
fn drive_pending_to_completion() {
    let waker = noop_waker();
    let mut cx = Context::from_waker(&waker);
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        drain_main_thread_queue();
        let mut fut = match PENDING.with(|q| q.borrow_mut().pop()) {
            Some(f) => f,
            None => return,
        };
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(()) => return,
            Poll::Pending => {
                PENDING.with(|q| q.borrow_mut().push(fut));
                if Instant::now() >= deadline {
                    panic!(
                        "unblock future never resumed within the deadline — the \
                         worker's completion did not make a subsequent poll ready"
                    );
                }
                thread::sleep(Duration::from_millis(1));
            }
        }
    }
}

// ----- the witness ----------------------------------------------------------

#[test]
fn worker_runs_off_thread_and_await_resumes_on_install_thread() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let (io_id, resume_id, install_id) = with_main_thread(|| {
        let install = thread::current().id();
        install_spawner(Arc::new(MainThreadDrivingSpawner));

        let io_slot = Arc::new(Mutex::new(None::<ThreadId>));
        let resume_slot = Arc::new(Mutex::new(None::<ThreadId>));
        let is = io_slot.clone();
        let rs = resume_slot.clone();

        drop(spawn_local(async move {
            let io = unblock(|| thread::current().id()).await;
            *is.lock().expect("io_slot poisoned") = Some(io);
            // POST-AWAIT: runs wherever the future is RESUMED.
            *rs.lock().expect("resume_slot poisoned") = Some(thread::current().id());
        }));

        drive_pending_to_completion();

        let io = *io_slot.lock().expect("io_slot poisoned");
        let resume = *resume_slot.lock().expect("resume_slot poisoned");
        (io, resume, install)
    });

    let io = io_id.expect("unblock's `work` never recorded its thread id (worker never ran)");
    let resume = resume_id.expect("post-await code never ran (the future never resumed)");

    assert_ne!(
        io, install_id,
        "unblock's `work` MUST run OFF the install thread (a real spawn_blocking hop)"
    );
    assert_eq!(
        resume, install_id,
        "post-await code MUST resume ON the install thread (the !Send invariant, §13.3)"
    );
}
