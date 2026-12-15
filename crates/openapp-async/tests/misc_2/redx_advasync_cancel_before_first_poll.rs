//! RED witness (AP#15 behavioural diagnostic) — a cancel that lands **before a
//! task's first poll** never sheds the future, so its captured `Drop`s never run.
//!
//! `lib.rs:255-258` documents the contract: a cancelled task's "future is
//! dropped, running its captured `Drop`s exactly once". That holds only when the
//! cancel arrives **after** the first poll.
//!
//! # Mechanism (`cancel.rs:145-184`)
//!
//! ```text
//! // poll():
//! if this.suspended_once && this.state.is_cancelled() { this.inner = None; return Ready }
//! this.state.record_waker(cx.waker());          // <-- waker recorded ONLY here
//! match inner.poll(cx) { Pending => { this.suspended_once = true; Pending } }
//! ```
//!
//! and `request_cancel` (`cancel.rs:85-98`) sets the bit then wakes **the recorded
//! waker, if any**. So for a cancel that lands before the first poll:
//!
//! 1. `request_cancel` sets `cancelled = true`; the waker slot is still `None`,
//!    so it wakes nothing.
//! 2. The first poll runs: `suspended_once` is `false`, so the shed branch is
//!    skipped. The waker is recorded, the inner future suspends, and
//!    `suspended_once` becomes `true`.
//! 3. Nothing will ever wake it again — the cancel already fired and found no
//!    waker, and the inner future is parked on something that never completes.
//!    The task stays resident, `cancelled == true`, forever; its captured `Drop`s
//!    run only at executor teardown, if ever.
//!
//! # Reachability: plain documented API
//!
//! `spawn_local(fut).cancel_on_drop()` where the handle is dropped before the
//! first `drain_main_thread_queue` — i.e. a widget that spawns work and is torn
//! down in the same frame. `spawn_local` is documented as a **non-blocking
//! enqueue** whose future "is first polled … at subsequent
//! `drain_main_thread_queue` calls", so cancel-before-first-poll is not an
//! exotic interleaving: it is what happens whenever the owner outlives the
//! spawn by less than one frame.
//!
//! # Band-aid-immune observable
//!
//! Real `Drop` accounting on captured state (the same shape as the sibling
//! `cancellation_drop_clean.rs` witness): a `DropOnce` guard that increments a
//! process-static counter in `Drop` and panics if dropped twice. Not a return
//! value, not a flag the production code could set without actually dropping the
//! future. (b) The **waker protocol**: the driver re-polls a still-`Pending`
//! task only when it actually requested a wake, so "parked with no pending wake"
//! — the real failure — is observable rather than papered over. An earlier
//! revision of this witness polled in a bounded loop instead, which manufactured
//! the missing wake and false-greened every test; that is the trap this shape
//! exists to avoid.
//!
//! `b_control_*` pins the cancel-AFTER-first-poll path, which works
//! today and must keep working — so a "fix" that sheds unconditionally (breaking
//! the documented no-await fire-and-forget rule) is caught by `c_control_*`.
//!
//! Greens when the poll path handles cancel-before-first-poll: on `Pending`, if
//! `is_cancelled()` is already true, shed immediately (or self-wake) rather than
//! depending on `request_cancel` having found a waker.
//!
//! Run with `--test-threads=1` (the `Spawner` slot is main-thread-only; every
//! body runs on a singleton worker via `with_main_thread`, as the sibling
//! witnesses do).

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};

use openapp_async::{install_spawner, spawn_local, LocalBoxFuture, Spawner};

// ───────────────── thread + serialization harness (sibling pattern) ──────────

// w4-02: the one shared worker.
use openapp_test_worker::on_main as with_main_thread;

// ───────────────── Drop accounting: the load-bearing observable ──────────────

/// Per-test drop accounting. Deliberately NOT process statics: a task this
/// witness leaves parked (the defect!) is dropped later, whenever its spawner
/// `Arc` finally dies — which lands in a LATER test and corrupted its totals
/// (observed: `dropped == 2` in the control). Each test owns its own counters,
/// so a leaked future can only ever affect its own.
#[derive(Default)]
struct Counters {
    alive: AtomicI64,
    dropped: AtomicUsize,
}

/// Captured task state whose `Drop` is the real observable. Panics if dropped
/// twice, so a shed that double-drops is caught at the source.
struct DropOnce {
    counters: Arc<Counters>,
    poisoned: bool,
}

impl DropOnce {
    fn new(counters: Arc<Counters>) -> Self {
        counters.alive.fetch_add(1, Ordering::SeqCst);
        DropOnce {
            counters,
            poisoned: false,
        }
    }
}

impl Drop for DropOnce {
    fn drop(&mut self) {
        assert!(
            !self.poisoned,
            "DropOnce dropped TWICE — double-drop of captured task state"
        );
        self.poisoned = true;
        self.counters.dropped.fetch_add(1, Ordering::SeqCst);
        self.counters.alive.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Wakes are COUNTED, not ignored. This is load-bearing: the defect is that a
/// cancelled-before-first-poll task gets neither a shed nor a wake, so an
/// executor never re-polls it. A test that just polls again in a loop
/// MANUFACTURES the missing wake and false-greens — so the observable here is
/// the waker protocol itself: after each poll, a still-Pending task may only be
/// re-polled if it actually asked to be.
static WAKES: AtomicUsize = AtomicUsize::new(0);

fn counting_waker() -> Waker {
    fn wake(_: *const ()) {
        WAKES.fetch_add(1, Ordering::SeqCst);
    }
    fn drop_fn(_: *const ()) {}
    fn clone(_: *const ()) -> RawWaker {
        RawWaker::new(std::ptr::null(), &VTABLE)
    }
    static VTABLE: RawWakerVTable = RawWakerVTable::new(clone, wake, wake, drop_fn);
    // SAFETY: every vtable fn only touches the static counter and never
    // dereferences the null data pointer, so the RawWaker contract holds.
    unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VTABLE)) }
}

// ───────────────── a spawner that PARKS the future for manual polling ────────

/// Holds the framework-wrapped future instead of driving it, so the test
/// controls the exact poll timing relative to the cancel — the whole point of
/// this witness. Mirrors what the reference spawners do (enqueue, poll later at
/// a drain), just with the drain under test control.
#[derive(Default)]
struct ParkingSpawner {
    parked: Mutex<Option<LocalBoxFuture<'static, ()>>>,
}

impl Spawner for ParkingSpawner {
    fn spawn_local(&self, fut: LocalBoxFuture<'static, ()>) {
        *self.parked.lock().expect("parked poisoned") = Some(fut);
    }
    fn spawn_blocking(&self, work: Box<dyn FnOnce() + Send + 'static>) {
        // Not exercised by this witness; run inline so the trait is honoured.
        work();
    }
}

impl ParkingSpawner {
    /// Drive the parked future the way a real executor does: poll it, and
    /// re-poll ONLY while it has asked to be woken. Returns `true` if it ran to
    /// completion (for a cancelled task: it was SHED); `false` means it is parked
    /// with **no pending wake** — an executor would never touch it again.
    ///
    /// This is the corrected driver. An earlier revision of this witness simply
    /// polled in a bounded loop, which manufactured the very wake whose ABSENCE
    /// is the defect, and false-greened all four tests.
    fn drive_to_quiescence(&self) -> bool {
        // The first poll is unconditional (the executor's initial poll).
        WAKES.store(0, Ordering::SeqCst);
        if self.poll_once() {
            return true;
        }
        // Thereafter: re-poll only while the task actually requested a wake.
        // Bounded purely as a runaway guard; the loop exits on quiescence.
        for _ in 0..64 {
            if WAKES.swap(0, Ordering::SeqCst) == 0 {
                return false; // parked with no pending wake — permanently lost
            }
            if self.poll_once() {
                return true;
            }
        }
        false
    }

    /// One raw poll. Returns `true` when the wrapper finished.
    fn poll_once(&self) -> bool {
        let mut slot = self.parked.lock().expect("parked poisoned");
        let Some(fut) = slot.as_mut() else {
            return true; // already finished/shed and dropped
        };
        let waker = counting_waker();
        let mut cx = Context::from_waker(&waker);
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(()) => {
                *slot = None; // drop the wrapper, as an executor would
                true
            }
            Poll::Pending => false,
        }
    }
}

/// A future that suspends forever on its first poll — models an `await` on
/// something that never resolves (a pending fetch, a never-signalled channel).
/// Its captured `DropOnce` is what must be dropped on cancellation.
struct ParkForever {
    _guard: DropOnce,
}

impl Future for ParkForever {
    type Output = ();
    fn poll(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<()> {
        Poll::Pending
    }
}

// ───────────────────────────────── witnesses ─────────────────────────────────

/// **RED (A).** Cancel BEFORE the first poll must still shed the future and run
/// its captured `Drop`s.
#[test]
fn a_cancel_before_first_poll_must_shed_the_future() {
    let (dropped, alive, completed) = with_main_thread(|| {
        let counters = Arc::new(Counters::default());
        let spawner = Arc::new(ParkingSpawner::default());
        install_spawner(spawner.clone());

        // Enqueue, then cancel BEFORE the executor's first poll.
        let handle = spawn_local(ParkForever {
            _guard: DropOnce::new(counters.clone()),
        });
        handle.cancel();

        // Now the executor gets to it. A cancelled task must not be resumed —
        // it must be shed, dropping the inner future and its captured state.
        // A fix may take one extra round trip, but it must then SCHEDULE A WAKE;
        // the driver re-polls only if it does.
        let completed = spawner.drive_to_quiescence();
        (
            counters.dropped.load(Ordering::SeqCst),
            counters.alive.load(Ordering::SeqCst),
            completed,
        )
    });

    assert!(
        completed,
        "the cancelled task is parked with NO pending wake — an executor would \
         never poll it again. `request_cancel` set the bit but found no recorded \
         waker (the first poll had not happened yet), and the first poll skipped \
         the shed because `suspended_once` was still false, then suspended \
         without scheduling a wake (cancel.rs:145-184)."
    );
    assert_eq!(
        dropped, 1,
        "the cancelled future's captured Drop must run exactly once \
         (lib.rs:255-258: \"the future is dropped, running its captured Drops \
         exactly once\"); it ran {dropped} time(s)"
    );
    assert_eq!(
        alive, 0,
        "no captured state may be left resident after a shed"
    );
}

/// **RED (A2).** The same defect through the documented `cancel_on_drop`
/// ergonomic form — a handle armed and dropped before the first drain, i.e. a
/// widget torn down in the frame that spawned the work.
#[test]
fn a2_cancel_on_drop_before_first_poll_must_shed_the_future() {
    let (dropped, completed) = with_main_thread(|| {
        let counters = Arc::new(Counters::default());
        let spawner = Arc::new(ParkingSpawner::default());
        install_spawner(spawner.clone());

        {
            let _h = spawn_local(ParkForever {
                _guard: DropOnce::new(counters.clone()),
            })
            .cancel_on_drop();
            // `_h` drops here — before any poll — which requests cancellation.
        }

        let completed = spawner.drive_to_quiescence();
        (counters.dropped.load(Ordering::SeqCst), completed)
    });

    assert!(
        completed,
        "a cancel_on_drop handle dropped before the first drain left the task \
         parked forever"
    );
    assert_eq!(
        dropped, 1,
        "captured Drop must run exactly once; ran {dropped} time(s)"
    );
}

/// **CONTROL (must stay GREEN).** Cancel AFTER the first poll works today. This
/// is what makes A/A2 a real gap rather than a missing feature, and it must not
/// regress.
#[test]
fn b_control_cancel_after_first_poll_sheds_today() {
    let (dropped, alive, completed) = with_main_thread(|| {
        let counters = Arc::new(Counters::default());
        let spawner = Arc::new(ParkingSpawner::default());
        install_spawner(spawner.clone());

        let handle = spawn_local(ParkForever {
            _guard: DropOnce::new(counters.clone()),
        });
        // First poll happens BEFORE the cancel: the waker gets recorded and
        // `suspended_once` is set.
        WAKES.store(0, Ordering::SeqCst);
        assert!(
            !spawner.poll_once(),
            "the future suspends on its first poll"
        );
        // The cancel now finds a recorded waker and wakes it, so the executor
        // legitimately re-polls and the shed branch fires.
        handle.cancel();
        let completed = spawner.drive_to_quiescence();
        (
            counters.dropped.load(Ordering::SeqCst),
            counters.alive.load(Ordering::SeqCst),
            completed,
        )
    });

    assert!(completed, "cancel-after-suspend sheds");
    assert_eq!(dropped, 1, "captured Drop ran exactly once");
    assert_eq!(alive, 0);
}

/// **CONTROL (must stay GREEN).** A future with no await still completes even
/// when a cancel is pending — the documented statement-form fire-and-forget
/// safety (`cancel.rs:122-126`). A fix for A/A2 that sheds unconditionally
/// before the first poll would break this.
#[test]
fn c_control_no_await_future_still_completes_under_a_pending_cancel() {
    let (ran, dropped) = with_main_thread(|| {
        let counters = Arc::new(Counters::default());
        let spawner = Arc::new(ParkingSpawner::default());
        install_spawner(spawner.clone());

        let ran = Arc::new(AtomicUsize::new(0));
        let ran_in = ran.clone();
        let c_in = counters.clone();
        let handle = spawn_local(async move {
            let _guard = DropOnce::new(c_in);
            ran_in.fetch_add(1, Ordering::SeqCst);
        });
        handle.cancel(); // cancel BEFORE the first poll
        spawner.drive_to_quiescence();
        (
            ran.load(Ordering::SeqCst),
            counters.dropped.load(Ordering::SeqCst),
        )
    });

    assert_eq!(
        ran, 1,
        "a future that never awaits must still run to completion despite a \
         pending cancel (documented statement-form fire-and-forget safety)"
    );
    assert_eq!(dropped, 1, "and its captured state drops exactly once");
}
