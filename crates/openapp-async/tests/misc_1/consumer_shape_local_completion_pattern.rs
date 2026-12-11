//! K4′ — CONSUMER-SHAPE COMPOSITION WITNESS for the sanctioned `!Send`-completion
//! pattern (the CoWriter port's `spawn_local` + `unblock_cancellable` shape, NO
//! new API). The individual pieces are already witnessed
//! (`seam_unblock_await_resumes_on_main_thread.rs` = resume-on-install-thread,
//! `behav_p74sec5_unblock_cancellable_drop_fires_flag.rs` = drop-fires-flag,
//! `spec_unblock_noop_synchronous.rs` = noop synchronous degrade). This file
//! pins the COMPOSED end-to-end consumer contract those seams only imply:
//!
//!   1. `spawn_local(async { let v = unblock_cancellable(|c| work(c)).await;
//!      on_done(v) })` — the `on_done` completion runs ON THE MAIN (install)
//!      thread while capturing `!Send` state (an `Rc`), and the worker `work`
//!      runs OFF-thread (a real hop).
//!   2. Cancelling the `spawn_local` `CancelHandle` while the task is suspended
//!      at the `.await` SHEDS the task at the await → drops the awaited
//!      `unblock_cancellable` future → its `Drop` fires the worker's
//!      `CancelFlag` → the worker observes `is_cancelled()` and bails, and the
//!      `on_done` completion NEVER runs (late-delivery discard falls out for
//!      free — the shed happens before the after-await code).
//!   3. DEGRADED/INLINE (v2, honest): under `noop_spawner`, `spawn_local` of a
//!      `!Send` future PANICS BY DESIGN (pinned already by
//!      `seam_noop_spawner_panics_and_runs_sync.rs`; NOT re-pinned here). The
//!      degraded consumer therefore does NOT use `spawn_local` — it drives
//!      `unblock_cancellable(|c| work)` DIRECTLY and the blocking form lands
//!      synchronously/inline on the caller thread. (See the consequence comment
//!      on that test.)
//!
//! Band-aid-immune (AP#15): every arm asserts REAL executed-work observables —
//! the `Rc` completion slot's contents, the `ThreadId`s captured inside the
//! worker / after the await, and the `Arc<AtomicBool>` the worker itself sets
//! when it observes cancellation. NEVER an internal flag the production code
//! sets, NEVER a return value proxy.
//!
//! is_red = false — GREEN_COVERAGE: the sanctioned pattern is claimed to work
//! TODAY. A RED arm is a REAL FINDING (a hole in the composed contract), not a
//! band-aid target.
//!
//! Arms 1 + 2 use the manual-drive `MainThreadDrivingSpawner` (the test drives
//! the `!Send` future to completion on the install thread; `spawn_blocking` is a
//! REAL `std::thread::spawn` hop, so "work ran off-thread, completion resumed
//! on-thread" is genuine). Arm 3 uses `noop_spawner`. All run on the crate's
//! singleton pinned "main" worker thread (`with_main_thread`) with `shared_lock`
//! serialization — the exact harness the referenced seam witnesses use (nextest
//! also runs each `#[test]` in its own process, so the process-global spawner /
//! proxy slots are fresh per test regardless).
//!
//! (No `#![forbid(unsafe_code)]` here: the `noop_waker` helper below needs one
//! std `unsafe` block for `Waker::from_raw`, exactly as the referenced
//! resume-on-main-thread seam witnesses. The crate's own `src/` is unsafe-free;
//! this is a test-only std idiom.)

use openapp_async::{
    drain_main_thread_queue, install_spawner, noop_spawner, spawn_local, unblock_cancellable,
    CancelFlag, LocalBoxFuture, Spawner,
};
use std::cell::RefCell;
use std::future::Future;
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

/// A `Waker` whose every vtable fn is a no-op over a null data pointer (we
/// re-poll on each drive tick; the cross-thread wake arrives via the drive loop
/// re-polling, not the waker).
fn noop_waker() -> Waker {
    fn no_op(_: *const ()) {}
    fn clone(_: *const ()) -> RawWaker {
        RawWaker::new(std::ptr::null(), &VTABLE)
    }
    static VTABLE: RawWakerVTable = RawWakerVTable::new(clone, no_op, no_op, no_op);
    // SAFETY: every vtable fn is a no-op over the null data pointer (none
    // dereferences it), so the RawWaker contract is upheld — the same helper the
    // referenced resume-on-main-thread seam witnesses use.
    unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VTABLE)) }
}

// ----- the enqueuing spawner (the test drives on the install thread) --------

thread_local! {
    /// The `!Send` pending-future queue on the install thread. The test drives it.
    static PENDING: RefCell<Vec<LocalBoxFuture<'static, ()>>> = const { RefCell::new(Vec::new()) };
}

/// In-test `Spawner` that ENQUEUES `spawn_local` futures onto the install-thread
/// `PENDING` slot (the test drives them) and runs `spawn_blocking` as a REAL
/// thread hop (`std::thread::spawn`) so the worker `work` genuinely runs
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

/// Poll the single pending `!Send` task ONCE (draining the main queue first).
/// Returns `Poll::Ready(())` when the task has completed/shed (PENDING empty),
/// `Poll::Pending` when it suspended and was re-queued.
fn poll_pending_once() -> Poll<()> {
    drain_main_thread_queue();
    let waker = noop_waker();
    let mut cx = Context::from_waker(&waker);
    let mut fut = match PENDING.with(|q| q.borrow_mut().pop()) {
        Some(f) => f,
        None => return Poll::Ready(()),
    };
    match fut.as_mut().poll(&mut cx) {
        Poll::Ready(()) => Poll::Ready(()),
        Poll::Pending => {
            PENDING.with(|q| q.borrow_mut().push(fut));
            Poll::Pending
        }
    }
}

/// Drive the pending `!Send` task to completion ON the install thread.
fn drive_pending_to_completion() {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if let Poll::Ready(()) = poll_pending_once() {
            return;
        }
        if Instant::now() >= deadline {
            panic!("task never completed within the deadline");
        }
        thread::sleep(Duration::from_millis(1));
    }
}

/// Spin (with a bounded deadline) until `cond` is observed true. Used to await an
/// OFF-thread worker's progress flag; no queue drain is involved (the worker runs
/// on its own thread).
fn wait_until(cond: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !cond() {
        if Instant::now() >= deadline {
            panic!("condition not observed within the deadline");
        }
        thread::sleep(Duration::from_millis(1));
    }
}

// ===========================================================================
// ARM 1 — completion runs ON MAIN with !Send captures; work runs OFF-thread.
// ===========================================================================

#[test]
fn completion_runs_on_main_with_not_send_captures_while_work_hops_off_thread() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    // Facts carried out of the install thread for the assertions.
    let install_out = Arc::new(Mutex::new(None::<ThreadId>));
    let worker_out = Arc::new(Mutex::new(None::<ThreadId>));
    // The completion's payload + the thread it ran on, recorded THROUGH a `!Send`
    // `Rc` slot that the async completion owns (proves the after-await code holds
    // and mutates non-Send state — the whole reason `spawn_local` exists).
    let completion_out = Arc::new(Mutex::new(None::<(String, ThreadId)>));

    let install_c = install_out.clone();
    let worker_c = worker_out.clone();
    let completion_c = completion_out.clone();

    with_main_thread(move || {
        let install_id = thread::current().id();
        *install_c.lock().unwrap() = Some(install_id);
        install_spawner(Arc::new(MainThreadDrivingSpawner));

        // `!Send` main-thread state the completion writes into.
        let done_slot: Rc<RefCell<Option<(String, ThreadId)>>> = Rc::new(RefCell::new(None));
        let done_for_task = Rc::clone(&done_slot);

        // The worker's captured `ThreadId` sink (Send — crosses to the worker).
        let worker_id_sink = worker_c.clone();

        // The sanctioned consumer shape, verbatim.
        let _handle = spawn_local(async move {
            let payload: String = unblock_cancellable(move |_cancel: CancelFlag| {
                // Runs OFF-thread (real spawn_blocking hop). Record the worker
                // thread + produce the payload.
                *worker_id_sink.lock().expect("worker_id sink poisoned") =
                    Some(thread::current().id());
                "cowriter-response-42".to_string()
            })
            .await;
            // AFTER the await — resumes on the MAIN thread. Mutates the `!Send`
            // `Rc` slot (a legal non-Send capture) with (payload, resume thread).
            *done_for_task.borrow_mut() = Some((payload, thread::current().id()));
        });

        drive_pending_to_completion();

        // Hand the `!Send` slot's contents out to the (Send) assertion sink.
        let recorded = done_slot.borrow().clone();
        *completion_c.lock().unwrap() = recorded;
    });

    let install_id = install_out
        .lock()
        .unwrap()
        .expect("install thread not captured");
    let worker_id = worker_out
        .lock()
        .unwrap()
        .expect("worker never ran (unblock_cancellable did not dispatch its work off-thread)");
    let (payload, completion_thread) = completion_out
        .lock()
        .unwrap()
        .clone()
        .expect("the after-await completion never ran (no (payload, thread) recorded)");

    // (a) the payload the worker produced is delivered intact to the completion.
    assert_eq!(
        payload, "cowriter-response-42",
        "the worker's payload must be delivered to the after-await completion"
    );
    // (b) the completion resumed on the MAIN (install) thread — the load-bearing
    // `!Send` invariant of the sanctioned shape.
    assert_eq!(
        completion_thread, install_id,
        "the `on_done` completion MUST run on the MAIN (install) thread (the !Send invariant)"
    );
    // (c) the worker genuinely ran OFF the main thread (a real hop) — otherwise
    // (b) is vacuous.
    assert_ne!(
        worker_id, install_id,
        "the worker `work` MUST run OFF the main thread (a real spawn_blocking hop)"
    );
}

// ===========================================================================
// ARM 2 — cancel sheds the task at the await, fires the worker's flag, and the
// completion NEVER runs (no late delivery).
// ===========================================================================

#[test]
fn cancel_sheds_at_await_fires_worker_flag_and_completion_never_runs() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    // Worker-set observables (Send — cross to the worker thread).
    let worker_parked = Arc::new(AtomicBool::new(false));
    let worker_saw_cancel = Arc::new(AtomicBool::new(false));
    // Whether the after-await completion ran, carried out through the `!Send`
    // `Rc` slot (the band-aid-immune "no late delivery" observable).
    let completion_ran_out = Arc::new(Mutex::new(true)); // start `true`; the test must PROVE it stayed false

    let parked_out = worker_parked.clone();
    let saw_out = worker_saw_cancel.clone();
    let completion_ran_c = completion_ran_out.clone();

    with_main_thread(move || {
        install_spawner(Arc::new(MainThreadDrivingSpawner));

        // `!Send` slot the completion would flip if it (wrongly) ran.
        let completion_ran: Rc<RefCell<bool>> = Rc::new(RefCell::new(false));
        let completion_for_task = Rc::clone(&completion_ran);

        let parked_for_worker = parked_out.clone();
        let saw_for_worker = saw_out.clone();

        let handle = spawn_local(async move {
            let _v: u32 = unblock_cancellable(move |cancel: CancelFlag| {
                // Worker parks polling the cooperative flag (the SEC-5 idiom).
                parked_for_worker.store(true, Ordering::SeqCst);
                let deadline = Instant::now() + Duration::from_secs(30);
                loop {
                    if cancel.is_cancelled() {
                        // Observed the drop-fired flag → bail cooperatively.
                        saw_for_worker.store(true, Ordering::SeqCst);
                        return 7u32;
                    }
                    if Instant::now() >= deadline {
                        // Safety bail so a broken build cannot hang forever; the
                        // assertion on `worker_saw_cancel` still fails loudly.
                        return 0u32;
                    }
                    thread::sleep(Duration::from_millis(1));
                }
            })
            .await;
            // AFTER the await — MUST NOT run: the task is shed at the await when
            // the handle is cancelled while suspended here.
            *completion_for_task.borrow_mut() = true;
        });

        // (1) Poll once → the task suspends at the `.await`; the worker is
        //     dispatched off-thread and starts parking.
        assert!(
            matches!(poll_pending_once(), Poll::Pending),
            "the task must SUSPEND at the unblock_cancellable await (worker still running)"
        );
        // (2) Ensure the worker is genuinely parked before we cancel, so the
        //     cancellation observably races the LIVE worker.
        wait_until(|| parked_out.load(Ordering::SeqCst));

        // (3) Cancel the TASK (not armed cancel_on_drop — an explicit cancel).
        handle.cancel();

        // (4) Drive → the CancellableFuture sees suspended+cancelled and SHEDS
        //     without re-polling: it drops the awaited unblock_cancellable
        //     future, whose Drop fires the worker's CancelFlag.
        drive_pending_to_completion();
        drop(handle);

        // (5) The worker (off-thread) observes the flag and bails.
        wait_until(|| saw_out.load(Ordering::SeqCst));

        // Carry the `!Send` completion-ran bit out.
        *completion_ran_c.lock().unwrap() = *completion_ran.borrow();
    });

    // (a) the worker OBSERVED the cooperative flag the shed fired — the drop→
    //     cancel→cooperative-bail chain end-to-end.
    assert!(
        worker_saw_cancel.load(Ordering::SeqCst),
        "the worker MUST observe is_cancelled() — cancelling the task at the await drops the \
         unblock_cancellable future, whose Drop fires the worker's CancelFlag"
    );
    // (b) the after-await completion NEVER ran — the task was shed at the await,
    //     so late delivery is impossible (falls out for free).
    assert!(
        !*completion_ran_out.lock().unwrap(),
        "the after-await completion MUST NOT run — the task is shed at the await, so the \
         `on_done` closure (and any late delivery) never fires"
    );
}

// ===========================================================================
// ARM 3 — DEGRADED/INLINE (v2). Under noop_spawner the sanctioned `spawn_local`
// shape PANICS BY DESIGN (a !Send future cannot be driven — pinned already by
// `seam_noop_spawner_panics_and_runs_sync.rs`, NOT re-pinned here). The honest
// degraded contract: drive `unblock_cancellable(|c| work)` DIRECTLY; under
// noop's synchronous spawn_blocking the cell is filled before the first poll, so
// the result lands SYNCHRONOUSLY/INLINE on the caller thread.
//
// CONSEQUENCE (documented, not tested): the sanctioned completion pattern
// REQUIRES a DRIVING spawner (a real app runtime, or a driveable test spawner
// like arms 1+2's MainThreadDrivingSpawner). A degraded / bare-runtime consumer
// CANNOT `spawn_local` a `!Send` future under noop_spawner — it keeps a
// `spawner_installed()` branch (or installs a driveable test spawner) and runs
// the blocking form inline, as below. The v1 "uniform CancelHandle even under
// noop_spawner" claim is DROPPED as incorrect.
// ===========================================================================

#[test]
fn degraded_noop_runs_unblock_cancellable_inline_on_caller() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let (polled_ready, worker_tid, caller_tid) = with_main_thread(|| {
        install_spawner(noop_spawner());
        let caller = thread::current().id();

        let worker_tid = Arc::new(Mutex::new(None::<ThreadId>));
        let wt = worker_tid.clone();

        // The degraded shape: NO spawn_local (it would panic under noop). Drive
        // the blocking form directly. Under noop's synchronous spawn_blocking the
        // `work` runs inline HERE, filling the cell before the first poll.
        let mut fut = Box::pin(unblock_cancellable(move |_cancel: CancelFlag| {
            *wt.lock().expect("worker_tid poisoned") = Some(thread::current().id());
            7u32
        }));

        let waker = noop_waker();
        let mut cx = Context::from_waker(&waker);
        // A SINGLE poll with a no-op Context — no wake, no drain, no deadlock.
        let ready = matches!(fut.as_mut().poll(&mut cx), Poll::Ready(7));

        let wtid = *worker_tid.lock().expect("worker_tid poisoned");
        (ready, wtid, caller)
    });

    assert!(
        polled_ready,
        "under noop_spawner, the degraded unblock_cancellable form MUST be Poll::Ready(7) on the \
         FIRST poll — synchronous inline execution, no wake, no drain, no deadlock"
    );
    assert_eq!(
        worker_tid,
        Some(caller_tid),
        "under noop_spawner's synchronous spawn_blocking, `work` runs INLINE on the caller thread \
         (no hop) — the degraded consumer's fallback"
    );
}
