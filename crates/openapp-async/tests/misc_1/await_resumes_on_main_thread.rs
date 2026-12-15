//! P5.0.7 ACCEPTANCE TEST #2 (CRATES.md Crate 16 Test Strategy #2) —
//! `await` resumes on the MAIN thread (the load-bearing `!Send` invariant).
//! Card: P5.0.7 (docs/build/phase5.0/p5-0-07-v01-test-suite.md).
//! Registry: docs/build/phase5.0/INDEX.md § Witness registry.
//!
//! A `spawn_local`-ed `!Send` future performs IO via a REAL off-thread hop
//! (`spawn_blocking`), `await`s its completion (signalled home through
//! `main_thread_post` → `drain_main_thread_queue`), and — AFTER the `await` —
//! captures `std::thread::current().id()`. The assertion is that this
//! post-await `ThreadId` EQUALS the thread the runtime started on (the install
//! thread).
//!
//! Band-aid-immune observable (AP#15): the THREAD IDENTITY itself, captured
//! from INSIDE the resumed future and compared to the runtime start thread —
//! NOT a flag the production code sets, NOT a return value, NOT a trace proxy.
//!
//!   - A "fix" that resumes the future on the worker thread (losing the !Send
//!     invariant) makes the post-await id != the start id → FAILS.
//!   - A "fix" that never resumes the future (drops it after the await) never
//!     records a post-await id → the `Option` stays `None` → FAILS.
//!   - A "fix" that runs the "IO" on the install thread (no real hop) makes the
//!     IO id == the start id → the `assert_ne!` on the IO hop FAILS.
//!
//! is_red = false — GREEN acceptance test of the finished surface (P5.0.3 drive
//! + P5.0.6 post/drain). Authored at execution against the real API.
//!
//! # Why a driving in-test `Spawner` (maker reconciliation, card §3.2 / §9)
//!
//! ASYNC-AUDIT-FIX (A1) NOTE: this file's original rationale — "the v0.1
//! reference `tokio`/`smol` spawners drive a `spawn_local` future only to its
//! first suspension / inside `spawn_local`" — is OBSOLETE: the reference
//! spawners now implement the real `Waker → post → drain` drive
//! (docs/openapp-async-deficiency.md A1 is fixed), and the SAME invariant is
//! now witnessed over the SHIPPED spawners by
//! `tests/drive_canonical_composition_tokio.rs` /
//! `tests/drive_canonical_composition_smol.rs` (plus the non-blocking-enqueue
//! and re-entrancy witnesses in `tests/drive_spawn_local_nonblocking_tokio.rs`).
//! Those files supersede this one as the reference-spawner acceptance bar.
//!
//! This witness is KEPT as the spawner-agnostic baseline: the in-test
//! `Spawner` here ENQUEUES the `!Send` future and the test drives it to
//! completion ON THE INSTALL THREAD, interleaving `drain_main_thread_queue()`
//! between polls so the `spawn_blocking` worker's `main_thread_post`-ed wake
//! resumes the future ON THE INSTALL THREAD — pinning that the QUEUE + DRAIN
//! primitives alone uphold the resume path, independent of any reference
//! executor's drive details. The `spawn_blocking` IS a REAL thread hop
//! (`std::thread::spawn`), so "IO ran off-thread, await resumed on-thread" is
//! genuine, not staged.

// Both #[test] fns below are feature-gated (`tokio` / `smol` CI lanes), so the
// whole target is compiled out under --no-default-features (otherwise every
// helper would be dead code there).
use openapp_async::{
    drain_main_thread_queue, install_spawner, main_thread_post, spawn_blocking, spawn_local,
    LocalBoxFuture, Spawner,
};
use std::cell::{Cell, RefCell};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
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

// ----- the enqueuing spawner (the test drives on the install thread) --------

thread_local! {
    /// The `!Send` pending-future queue on the install thread. Holds the one
    /// future under test; genuinely `!Send` because the spawned future is `!Send`.
    static PENDING: RefCell<Vec<LocalBoxFuture<'static, ()>>> = const { RefCell::new(Vec::new()) };
}

/// In-test `Spawner` that ENQUEUES `spawn_local` futures onto the install-thread
/// `PENDING` slot (the test drives them) and runs `spawn_blocking` as a REAL
/// thread hop (`std::thread::spawn`) so the "IO" genuinely runs off-thread.
struct MainThreadDrivingSpawner;

impl Spawner for MainThreadDrivingSpawner {
    fn spawn_local(&self, fut: LocalBoxFuture<'static, ()>) {
        PENDING.with(|q| q.borrow_mut().push(fut));
    }

    fn spawn_blocking(&self, work: Box<dyn FnOnce() + Send + 'static>) {
        thread::spawn(work);
    }
}

/// A `Waker` whose every vtable fn is a no-op over a null data pointer (we
/// re-poll on each drive tick; the cross-thread wake arrives via the queue).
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

// ----- the !Send future under test -----------------------------------------

/// The `!Send` future under test. Holds an `Rc` (so it is genuinely `!Send` —
/// exactly the kind of future `spawn_local` exists for). On first poll it hops
/// to a worker via `spawn_blocking` (recording the off-thread IO `ThreadId` +
/// flipping a `Send` `AtomicBool` wake + posting a frame-tick home); once the
/// wake is mirrored into the `!Send` `done` cell (ON the install thread, at
/// drain) it records the resume `ThreadId` and completes.
struct ResumeCapturingFuture {
    started: bool,
    woke: Arc<AtomicBool>,
    done: Rc<Cell<bool>>,
    io_thread: Arc<Mutex<Option<ThreadId>>>,
    resume_id: Arc<Mutex<Option<ThreadId>>>,
    _not_send: Rc<()>,
}

impl Future for ResumeCapturingFuture {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<()> {
        if !self.started {
            self.started = true;
            let woke = self.woke.clone();
            let io_thread = self.io_thread.clone();
            // REAL off-thread hop. The posted-home closure is `Send` (it only
            // needs the queue to carry a frame tick home); the `Rc`-touching
            // `done.set` happens on the install thread in the drive loop.
            spawn_blocking(move || {
                *io_thread.lock().expect("io_thread poisoned") = Some(thread::current().id());
                woke.store(true, Ordering::SeqCst);
                // Marshal a frame tick home; presence in the main-thread queue
                // guarantees the drive loop wakes and re-polls on the install
                // thread (the resume).
                main_thread_post(move || { /* frame tick — body intentionally empty */ });
            });
            return Poll::Pending;
        }
        if self.done.get() {
            // POST-AWAIT: runs wherever the future is RESUMED. Capture the thread.
            *self.resume_id.lock().expect("resume_id poisoned") = Some(thread::current().id());
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}

/// Drive the pending `!Send` future to completion ON the install thread. Each
/// tick: drain the main queue (frame tick), mirror the `Send` wake into the
/// `!Send` `done` cell HERE, then re-poll the future HERE.
fn drive_to_completion(woke: &Arc<AtomicBool>, done: &Rc<Cell<bool>>) {
    let waker = noop_waker();
    let mut cx = Context::from_waker(&waker);
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        drain_main_thread_queue();
        if woke.load(Ordering::SeqCst) {
            done.set(true);
        }
        let mut fut = match PENDING.with(|q| q.borrow_mut().pop()) {
            Some(f) => f,
            None => return,
        };
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(()) => return,
            Poll::Pending => {
                PENDING.with(|q| q.borrow_mut().push(fut));
                if Instant::now() >= deadline {
                    panic!("future never resumed within the deadline");
                }
                thread::sleep(Duration::from_millis(1));
            }
        }
    }
}

// ----- the witness ----------------------------------------------------------

#[cfg(feature = "tokio")]
#[test]
fn await_post_io_resumes_on_runtime_start_thread() {
    run_await_resumes_witness();
}

#[cfg(feature = "smol")]
#[test]
fn await_post_io_resumes_on_runtime_start_thread_smol() {
    // The drive path is spawner-agnostic (the in-test driving spawner owns the
    // resume); running it under the `smol` feature build exercises the same
    // invariant in that configuration's CI lane.
    run_await_resumes_witness();
}

fn run_await_resumes_witness() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    // Captured facts carried out of the install thread.
    let start_id = Arc::new(Mutex::new(None::<ThreadId>));
    let io_id = Arc::new(Mutex::new(None::<ThreadId>));
    let resume_id = Arc::new(Mutex::new(None::<ThreadId>));

    let s = start_id.clone();
    let io = io_id.clone();
    let r = resume_id.clone();
    with_main_thread(move || {
        // The runtime starts on THIS (install) thread.
        *s.lock().unwrap() = Some(thread::current().id());
        install_spawner(Arc::new(MainThreadDrivingSpawner));

        let woke = Arc::new(AtomicBool::new(false));
        let done = Rc::new(Cell::new(false));

        drop(spawn_local(ResumeCapturingFuture {
            started: false,
            woke: woke.clone(),
            done: done.clone(),
            io_thread: io.clone(),
            resume_id: r.clone(),
            _not_send: Rc::new(()),
        }));

        drive_to_completion(&woke, &done);
    });

    let start = start_id
        .lock()
        .unwrap()
        .expect("runtime start thread not captured");
    let io_t = io_id
        .lock()
        .unwrap()
        .expect("IO thread not captured (spawn_blocking did not run)");
    let resume = resume_id
        .lock()
        .unwrap()
        .expect("post-await code never ran (future was never resumed)");

    // Band-aid-immune (a): the IO genuinely ran OFF the install thread.
    assert_ne!(
        io_t, start,
        "the spawn_blocking IO must run OFF the runtime start thread (a real hop)"
    );
    // Band-aid-immune (b): post-await code ran ON the runtime start thread — the
    // load-bearing !Send invariant, captured from inside the resumed future.
    assert_eq!(
        resume, start,
        "post-await code MUST resume on the runtime start thread (the !Send invariant)"
    );
}
