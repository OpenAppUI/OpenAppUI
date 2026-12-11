//! P5.0H — DEEP THREAD-AFFINITY across 1000 await checkpoints (PLAN.md §8.5b
//! `:1604`): "asserts thread ID at await-resume points equals main-thread ID
//! across 1000 await checkpoints."
//!
//! The v0.1 acceptance test (`await_resumes_on_main_thread.rs`) captures the
//! resume `ThreadId` ONCE, after a single await. §8.5b is stronger: a `!Send`
//! future that yields ~1000 times, each await checkpoint re-capturing
//! `std::thread::current().id()` and asserting it equals the runtime start
//! thread. An intermittent worker-thread resume (a `LocalSet`/waker bug that
//! resumes 1-in-N polls off the main thread) is invisible to a 1-checkpoint
//! test but caught here.
//!
//! Band-aid-immune observable (AP#15): the SEQUENCE of 1000 real
//! `std::thread::current().id()` captures, taken from INSIDE the resumed future
//! at each checkpoint, recorded into a `!Send` `Rc<RefCell<Vec<ThreadId>>>` that
//! only the install thread can touch. The assertion is `captures.len() == 1000`
//! AND every element equals the install (runtime start) thread. It is NOT a
//! flag the production code sets, NOT a return value, NOT a trace proxy, NOT a
//! `NextWake` value. A "fix" that resumes any single checkpoint on a worker
//! thread puts a foreign `ThreadId` in the vec → the `all-equal` assertion
//! FAILS at that index. A "fix" that stops resuming after K<1000 checkpoints
//! (drops the future) records fewer than 1000 captures → the length assertion
//! FAILS. Each off-thread "IO" hop additionally asserts the worker id != the
//! install id (the hop is genuine, not staged).
//!
//! RUN: `cargo test -p openapp-async --test phase5_spawn_local_thread_affinity
//!       -- --test-threads=1` (the install-thread harness + the global proxy are
//! process-wide; serialize the two witnesses).

use openapp_async::{
    drain_main_thread_queue, install_spawner, main_thread_post, spawn_blocking, spawn_local,
    LocalBoxFuture, Spawner,
};
use std::cell::RefCell;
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

/// Number of await checkpoints (PLAN.md §8.5b `:1604`).
const CHECKPOINTS: usize = 1000;

// ----- thread + serialization harness (mirrors the v0.1 #2 witness) ---------

fn shared_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

use openapp_test_worker::on_main as with_main_thread;

// ----- the enqueuing spawner (the test drives on the install thread) --------

thread_local! {
    /// The `!Send` pending-future queue on the install thread.
    static PENDING: RefCell<Vec<LocalBoxFuture<'static, ()>>> = const { RefCell::new(Vec::new()) };
}

/// In-test `Spawner` that ENQUEUES `spawn_local` futures onto the install-thread
/// `PENDING` slot (the test drives them) and runs `spawn_blocking` as a REAL
/// thread hop so the per-checkpoint "IO" genuinely runs off-thread.
struct MainThreadDrivingSpawner;

impl Spawner for MainThreadDrivingSpawner {
    fn spawn_local(&self, fut: LocalBoxFuture<'static, ()>) {
        PENDING.with(|q| q.borrow_mut().push(fut));
    }
    fn spawn_blocking(&self, work: Box<dyn FnOnce() + Send + 'static>) {
        thread::spawn(work);
    }
}

/// A no-op `Waker` (we re-poll each drive tick; the cross-thread wake arrives
/// via the main-thread queue).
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

// ----- the !Send future under test: 1000 await checkpoints ------------------

/// State machine: for each of `CHECKPOINTS` iterations it
///   (1) launches a REAL off-thread `spawn_blocking` hop that records the worker
///       `ThreadId`, flips a `Send` per-checkpoint wake, and posts a frame tick
///       home (so the install-thread drive loop re-polls — the resume), then
///   (2) on resume, captures `std::thread::current().id()` into the `!Send`
///       `captures` vec (this runs WHEREVER the future is resumed) and advances.
/// Holds an `Rc` so it is genuinely `!Send` — exactly the future `spawn_local`
/// exists for.
struct AffinityFuture {
    next: usize,
    in_flight: bool,
    woke: Arc<AtomicBool>,
    captures: Rc<RefCell<Vec<ThreadId>>>,
    io_distinct: Rc<RefCell<bool>>,
    install_id: ThreadId,
    _not_send: Rc<()>,
}

impl Future for AffinityFuture {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<()> {
        loop {
            if self.next >= CHECKPOINTS {
                return Poll::Ready(());
            }
            if !self.in_flight {
                // Launch the off-thread hop for this checkpoint.
                self.in_flight = true;
                self.woke.store(false, Ordering::SeqCst);
                let woke = self.woke.clone();
                let install_id = self.install_id;
                // "Was the IO off-thread?" is recorded by the worker as a Send
                // bool flip; the install thread folds it into the !Send
                // `io_distinct` cell at capture time (the resume arm), keeping
                // the worker closure Send.
                let io_off = Arc::new(AtomicBool::new(false));
                let io_off_w = io_off.clone();
                spawn_blocking(move || {
                    let worker = thread::current().id();
                    io_off_w.store(worker != install_id, Ordering::SeqCst);
                    woke.store(true, Ordering::SeqCst);
                    // A frame tick home guarantees the drive loop wakes + re-polls
                    // (the resume) on the install thread.
                    main_thread_post(move || { /* frame tick — intentionally empty */ });
                });
                // Stash io_off so the resume arm (below) can read it on the
                // install thread. We park it in a thread-local keyed slot via the
                // captures-adjacent cell: fold "all hops off-thread" AND-wise.
                IO_OFF.with(|slot| *slot.borrow_mut() = Some(io_off));
                return Poll::Pending;
            }
            // Resume arm: only proceed once the wake landed (mirrored by the
            // drive loop). If not yet woken, stay Pending.
            if !self.woke.load(Ordering::SeqCst) {
                return Poll::Pending;
            }
            // POST-AWAIT (checkpoint `self.next`): runs wherever the future is
            // RESUMED. Capture the thread identity — the band-aid-immune fact.
            let here = thread::current().id();
            self.captures.borrow_mut().push(here);
            // Fold this checkpoint's off-thread-ness into the AND accumulator.
            if let Some(io_off) = IO_OFF.with(|slot| slot.borrow_mut().take()) {
                let off = io_off.load(Ordering::SeqCst);
                let mut d = self.io_distinct.borrow_mut();
                *d = *d && off;
            }
            self.in_flight = false;
            self.next += 1;
            // Continue the loop: launch the next checkpoint's hop on this same
            // poll if we can, else fall through to Pending on the next iteration.
        }
    }
}

thread_local! {
    /// The most-recent checkpoint's "was the IO off-thread?" Send flag, parked so
    /// the resume arm can fold it on the install thread.
    static IO_OFF: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) };
}

/// Drive the pending `!Send` future to completion ON the install thread. Each
/// tick: drain the main queue (frame ticks), then re-poll the future HERE.
fn drive_to_completion() {
    let waker = noop_waker();
    let mut cx = Context::from_waker(&waker);
    let deadline = Instant::now() + Duration::from_secs(120);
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
                    panic!("affinity future never completed within the deadline");
                }
                // Brief yield so the per-checkpoint worker can flip its wake +
                // post the frame tick before we re-poll.
                thread::sleep(Duration::from_micros(50));
            }
        }
    }
}

// ----- WITNESS 1: 1000 checkpoints via the install-thread driving spawner ----

#[test]
fn resume_thread_id_equals_install_thread_across_1000_checkpoints() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let install_id = Arc::new(Mutex::new(None::<ThreadId>));
    let captured = Arc::new(Mutex::new(Vec::<ThreadId>::new()));
    let io_all_off = Arc::new(Mutex::new(true));

    let iid = install_id.clone();
    let cap = captured.clone();
    let ioff = io_all_off.clone();
    with_main_thread(move || {
        let install = thread::current().id();
        *iid.lock().unwrap() = Some(install);
        install_spawner(Arc::new(MainThreadDrivingSpawner));

        let captures: Rc<RefCell<Vec<ThreadId>>> = Rc::new(RefCell::new(Vec::new()));
        let io_distinct = Rc::new(RefCell::new(true));

        drop(spawn_local(AffinityFuture {
            next: 0,
            in_flight: false,
            woke: Arc::new(AtomicBool::new(false)),
            captures: captures.clone(),
            io_distinct: io_distinct.clone(),
            install_id: install,
            _not_send: Rc::new(()),
        }));

        drive_to_completion();

        // Marshal the !Send captures out to the Send mutexes.
        *cap.lock().unwrap() = captures.borrow().clone();
        *ioff.lock().unwrap() = *io_distinct.borrow();
    });

    let install = install_id
        .lock()
        .unwrap()
        .expect("install thread not captured");
    let captures = captured.lock().unwrap().clone();
    let all_io_off = *io_all_off.lock().unwrap();

    // (a) length: we resumed at EVERY checkpoint (no dropped future).
    assert_eq!(
        captures.len(),
        CHECKPOINTS,
        "expected {CHECKPOINTS} resume captures (one per checkpoint); got {} — \
         the future stopped being resumed early",
        captures.len()
    );
    // (b) affinity: EVERY checkpoint resumed on the install (runtime start)
    //     thread. Report the first divergent index for diagnosis.
    if let Some((i, bad)) = captures.iter().enumerate().find(|(_, id)| **id != install) {
        panic!(
            "checkpoint {i}/{CHECKPOINTS} resumed on {bad:?}, not the install \
             thread {install:?} — !Send affinity violated at an await checkpoint"
        );
    }
    // (c) the hops were genuine: every checkpoint's IO ran OFF the install thread.
    assert!(
        all_io_off,
        "every checkpoint's spawn_blocking IO must run OFF the install thread \
         (a real hop) — at least one ran on the install thread (staged, not real)"
    );
}

// ----- WITNESS 2: the REAL tokio_spawner() drives a multi-await !Send future --

/// Drives a `!Send` future that awaits `CHECKPOINTS` times THROUGH the real
/// `tokio_spawner()`. This exercises the SHIPPED reference executor's resume
/// affinity, not just the in-test driving spawner.
///
/// ASYNC-AUDIT-FIX (A1): previously this asserted around the spawner's old
/// `block_on(run_until(handle))` — completion INSIDE `spawn_local`, the exact
/// broken semantics docs/openapp-async-deficiency.md A1 calls out. Under the
/// fixed drive contract `spawn_local` is a non-blocking enqueue and resumes
/// happen at `drain_main_thread_queue()` ticks on the install thread, so the
/// witness now plays the frame loop: a bounded drain loop after the spawn.
/// The yield resumes are pure on-runtime suspensions; every one of the 1000
/// resumes must still land on the install thread — the §8.5b affinity bound
/// is unchanged, only WHEN the polls happen moved.
#[cfg(feature = "tokio")]
#[test]
fn tokio_spawner_resumes_multi_await_future_on_install_thread() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let install_id = Arc::new(Mutex::new(None::<ThreadId>));
    let captured = Arc::new(Mutex::new(Vec::<ThreadId>::new()));

    let iid = install_id.clone();
    let cap = captured.clone();
    with_main_thread(move || {
        let install = thread::current().id();
        *iid.lock().unwrap() = Some(install);
        install_spawner(openapp_async::tokio_spawner());

        // The captures live in a !Send Rc the future closes over. The drive
        // seam polls this future at drains on THIS (install) thread, so every
        // yield-resume must land back here.
        let captures: Rc<RefCell<Vec<ThreadId>>> = Rc::new(RefCell::new(Vec::new()));
        let captures_fut = captures.clone();

        drop(spawn_local(async move {
            for _ in 0..CHECKPOINTS {
                // A pure on-runtime suspension: yields control back to the
                // LocalSet so the executor re-polls us (next tick round). The
                // resume runs wherever the tick polls — the install thread.
                YieldOnce::default().await;
                captures_fut.borrow_mut().push(thread::current().id());
            }
        }));

        // Frame loop: drain until all checkpoints captured (each budgeted
        // tick advances a bounded number of yield rounds), deadline-bounded.
        let deadline = Instant::now() + Duration::from_secs(60);
        while captures.borrow().len() < CHECKPOINTS && Instant::now() < deadline {
            drain_main_thread_queue();
            thread::sleep(Duration::from_micros(50));
        }

        *cap.lock().unwrap() = captures.borrow().clone();
    });

    let install = install_id
        .lock()
        .unwrap()
        .expect("install thread not captured");
    let captures = captured.lock().unwrap().clone();

    assert_eq!(
        captures.len(),
        CHECKPOINTS,
        "tokio_spawner: expected {CHECKPOINTS} resume captures; got {} — the \
         future was not driven to completion on the install thread",
        captures.len()
    );
    if let Some((i, bad)) = captures.iter().enumerate().find(|(_, id)| **id != install) {
        panic!(
            "tokio_spawner: checkpoint {i}/{CHECKPOINTS} resumed on {bad:?}, not \
             the install thread {install:?} — !Send affinity violated"
        );
    }
}

/// A future that returns `Pending` exactly once (waking itself immediately), so
/// `.await`-ing it is a single on-runtime suspension + resume.
#[cfg(feature = "tokio")]
#[derive(Default)]
struct YieldOnce {
    yielded: bool,
}

#[cfg(feature = "tokio")]
impl Future for YieldOnce {
    type Output = ();
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        if self.yielded {
            Poll::Ready(())
        } else {
            self.yielded = true;
            cx.waker().wake_by_ref();
            Poll::Pending
        }
    }
}
