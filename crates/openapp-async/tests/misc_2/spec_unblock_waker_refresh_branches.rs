//! Phase 7.4 · covD — DETERMINISTIC witnesses for the `Unblock::poll` waker-
//! refresh branch (`crates/openapp-async/src/unblock.rs:144`, the residual
//! uncovered edge the cross-thread stress witness cannot pin deterministically).
//!
//! The `None` (not-yet-ready) poll arm reads:
//!
//! ```ignore
//! if !matches!(&inner.waker, Some(w) if w.will_wake(cx.waker())) {
//!     inner.waker = Some(cx.waker().clone());
//! }
//! ```
//!
//! Two mutually-exclusive paths that the real reference-spawner stress witness
//! (`seam_unblock_wake_path_interleaving_stress`) drives non-deterministically
//! but never *pins*:
//!
//!   (i)  `will_wake` SHORT-CIRCUIT — re-poll with the *same* waker: the
//!        `matches!` is `true`, so the clone is SKIPPED (no per-poll waker
//!        churn). Observed via a clone-counting `RawWaker` vtable.
//!   (ii) `will_wake`-FALSE REPLACE — poll with waker A, then a *later* waker B:
//!        the stored waker is replaced, and on worker completion ONLY B fires
//!        (A is dropped, never woken). Observed via per-waker wake counters.
//!
//! Plus a documented poll-after-`Ready` assertion: a completed `Unblock`,
//! re-polled, returns `Pending` (its `slot.take()` left the cell empty) — the
//! std `Future` "do not poll after `Ready`" contract edge, which this impl
//! handles gracefully rather than panicking.
//!
//! ## Band-aid-immunity (AP#15/#18)
//!
//! Every assertion reads a REAL observable of the production `poll`:
//!   - the number of times the production code `.clone()`d the installed waker
//!     (a clone counter baked into the `RawWaker` vtable) — deleting the
//!     `will_wake` guard makes poll (i) clone twice → RED;
//!   - which concrete waker the worker's `w.wake()` actually fired (per-waker
//!     wake counters) — dropping the `inner.waker = Some(..)` REPLACE makes the
//!     stale waker A fire instead of B → RED.
//! Nothing here re-implements `poll`; the future is the real `unblock(..)`
//! future, polled through the real `spawn_blocking` dispatch seam.
//!
//! ## Hermetic drive seam (no executor, no real thread hop)
//!
//! A `DeferredPool` `Spawner` QUEUES `spawn_blocking` work instead of running it
//! (unlike `noop_spawner`, which runs it synchronously and would fill the cell
//! before the first poll — masking the `None` arm entirely). The test polls the
//! future while the cell is still empty (exercising the waker-refresh arm), then
//! runs the queued worker by hand to publish the outcome + fire the waker. All
//! on one thread; the future's `T: Send` payload never crosses a boundary.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::future::Future;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};

use openapp_async::{install_spawner, unblock, LocalBoxFuture, Spawner};

// ---------------------------------------------------------------------------
// Deferred blocking pool: QUEUES `spawn_blocking` work so the shared cell stays
// empty across polls (the seam that reaches the `None` waker-refresh arm).
// ---------------------------------------------------------------------------

type Job = Box<dyn FnOnce() + Send + 'static>;

#[derive(Clone, Default)]
struct DeferredPool {
    jobs: Rc<RefCell<VecDeque<Job>>>,
}

impl DeferredPool {
    /// Run exactly one queued worker (the `unblock` completion closure).
    fn run_one(&self) {
        let job = self
            .jobs
            .borrow_mut()
            .pop_front()
            .expect("a spawn_blocking worker must be queued (unblock dispatches eagerly)");
        job();
    }
}

impl Spawner for DeferredPool {
    fn spawn_local(&self, _fut: LocalBoxFuture<'static, ()>) {
        panic!("DeferredPool: spawn_local is unused by these witnesses");
    }

    fn spawn_blocking(&self, work: Job) {
        // DEFER: stash the (already `wrap_closure`-wrapped) worker instead of
        // running it, so the future's cell is unfilled when first polled.
        self.jobs.borrow_mut().push_back(work);
    }
}

// ---------------------------------------------------------------------------
// Instrumented waker: a `RawWaker` whose vtable counts clones AND wakes, backed
// by an `Arc<Counters>`. Clones reuse the SAME allocation pointer + the SAME
// static vtable, so `Waker::will_wake` between a waker and its clone is TRUE
// (data-ptr + vtable-ptr identity) — exactly the identity the production
// `will_wake` short-circuit keys on. Two distinct `Counters` allocations give
// two `will_wake`-DISTINCT wakers.
// ---------------------------------------------------------------------------

#[derive(Default)]
struct Counters {
    clones: AtomicUsize,
    wakes: AtomicUsize,
}

static VTABLE: RawWakerVTable = RawWakerVTable::new(cw_clone, cw_wake, cw_wake_by_ref, cw_drop);

// SAFETY (all four): `data` is always a `*const Counters` obtained from
// `Arc::into_raw`, so `Arc::from_raw` reconstitutes exactly one owned ref. Each
// fn balances the ref count it consumes (clone: +1 net; wake: -1 net;
// wake_by_ref: 0 net; drop: -1 net). The test holds an independent `Arc` clone
// for the whole test body, so the allocation outlives every derived waker.
unsafe fn cw_clone(data: *const ()) -> RawWaker {
    let arc = unsafe { Arc::from_raw(data as *const Counters) };
    arc.clones.fetch_add(1, Ordering::SeqCst);
    let cloned = Arc::clone(&arc); // same allocation → same data pointer
    let _ = Arc::into_raw(arc); // hand the caller's ref back
    RawWaker::new(Arc::into_raw(cloned) as *const (), &VTABLE)
}

unsafe fn cw_wake(data: *const ()) {
    let arc = unsafe { Arc::from_raw(data as *const Counters) };
    arc.wakes.fetch_add(1, Ordering::SeqCst);
    drop(arc); // `wake` consumes the waker
}

unsafe fn cw_wake_by_ref(data: *const ()) {
    let arc = unsafe { Arc::from_raw(data as *const Counters) };
    arc.wakes.fetch_add(1, Ordering::SeqCst);
    let _ = Arc::into_raw(arc); // `wake_by_ref` borrows — hand the ref back
}

unsafe fn cw_drop(data: *const ()) {
    drop(unsafe { Arc::from_raw(data as *const Counters) });
}

/// Build a `Waker` whose vtable increments `counters`. Building the waker itself
/// does NOT touch `clones` (that counter reflects only what `poll` clones).
fn instrumented_waker(counters: &Arc<Counters>) -> Waker {
    let raw = RawWaker::new(Arc::into_raw(Arc::clone(counters)) as *const (), &VTABLE);
    // SAFETY: `raw` pairs a valid `Arc::into_raw` pointer with `VTABLE`, whose
    // contract is upheld above.
    unsafe { Waker::from_raw(raw) }
}

// ---------------------------------------------------------------------------
// (i) will_wake SHORT-CIRCUIT — re-poll with the same waker skips the clone.
// ---------------------------------------------------------------------------

#[test]
fn same_waker_repoll_skips_the_clone() {
    let pool = DeferredPool::default();
    install_spawner(Arc::new(pool.clone()));

    let counters = Arc::new(Counters::default());
    let waker = instrumented_waker(&counters);
    let mut cx = Context::from_waker(&waker);

    // Deferred worker → the cell is EMPTY, so poll hits the `None` refresh arm.
    let mut fut = Box::pin(unblock(|| 7u64));

    // Poll #1: `inner.waker` is None → the `matches!` is false → INSTALL (clone).
    assert!(
        matches!(fut.as_mut().poll(&mut cx), Poll::Pending),
        "cell is unfilled (deferred worker) so the first poll must Park"
    );
    assert_eq!(
        counters.clones.load(Ordering::SeqCst),
        1,
        "first poll installs the waker with exactly one clone"
    );

    // Poll #2 with the SAME waker: `will_wake` is true → the branch is SKIPPED,
    // so NO second clone happens. This is the whole point of the guard at
    // unblock.rs:144 — deleting it would clone on every poll (churn).
    assert!(
        matches!(fut.as_mut().poll(&mut cx), Poll::Pending),
        "still unfilled → still Pending"
    );
    assert_eq!(
        counters.clones.load(Ordering::SeqCst),
        1,
        "re-poll with the SAME waker must NOT re-clone (will_wake short-circuit); \
         a count of 2 means the guard was bypassed"
    );

    // Sanity: completing still wakes the (single, un-churned) installed waker.
    pool.run_one();
    assert_eq!(
        counters.wakes.load(Ordering::SeqCst),
        1,
        "worker completion fires the one installed waker exactly once"
    );
    assert!(
        matches!(fut.as_mut().poll(&mut cx), Poll::Ready(7)),
        "after the worker publishes, the next poll is Ready(7)"
    );
}

// ---------------------------------------------------------------------------
// (ii) will_wake-FALSE REPLACE — a later, distinct waker B supersedes A, and
// only B fires on completion.
// ---------------------------------------------------------------------------

#[test]
fn later_distinct_waker_replaces_earlier_and_only_it_fires() {
    let pool = DeferredPool::default();
    install_spawner(Arc::new(pool.clone()));

    let ca = Arc::new(Counters::default());
    let cb = Arc::new(Counters::default());
    let waker_a = instrumented_waker(&ca);
    let waker_b = instrumented_waker(&cb);

    let mut fut = Box::pin(unblock(|| 99u64));

    // Poll with A → installs a clone of A.
    {
        let mut cx = Context::from_waker(&waker_a);
        assert!(matches!(fut.as_mut().poll(&mut cx), Poll::Pending));
    }
    assert_eq!(ca.clones.load(Ordering::SeqCst), 1, "A installed once");

    // Poll with a DISTINCT waker B → `will_wake` false → REPLACE: A is dropped,
    // B is installed.
    {
        let mut cx = Context::from_waker(&waker_b);
        assert!(matches!(fut.as_mut().poll(&mut cx), Poll::Pending));
    }
    assert_eq!(
        cb.clones.load(Ordering::SeqCst),
        1,
        "the later, distinct waker B is cloned in (installed)"
    );

    // Worker completes → it `take()`s the installed waker (B) and wakes it.
    pool.run_one();

    assert_eq!(
        cb.wakes.load(Ordering::SeqCst),
        1,
        "ONLY the latest installed waker (B) fires on completion"
    );
    assert_eq!(
        ca.wakes.load(Ordering::SeqCst),
        0,
        "the REPLACED waker (A) must never fire — a stale wake would strand the \
         real task on the runtime's current waker"
    );

    // And the value still arrives.
    {
        let mut cx = Context::from_waker(&waker_b);
        assert!(matches!(fut.as_mut().poll(&mut cx), Poll::Ready(99)));
    }
}

// ---------------------------------------------------------------------------
// Documented std-contract edge: poll-after-Ready returns Pending (graceful).
// ---------------------------------------------------------------------------

#[test]
fn poll_after_ready_returns_pending_not_panic() {
    let pool = DeferredPool::default();
    install_spawner(Arc::new(pool.clone()));

    let counters = Arc::new(Counters::default());
    let waker = instrumented_waker(&counters);
    let mut cx = Context::from_waker(&waker);

    let mut fut = Box::pin(unblock(|| 5u64));

    // Park (empty), publish, then observe Ready.
    assert!(matches!(fut.as_mut().poll(&mut cx), Poll::Pending));
    pool.run_one();
    assert!(matches!(fut.as_mut().poll(&mut cx), Poll::Ready(5)));

    // Ready's `slot.take()` emptied the cell. Per the std `Future` contract a
    // caller must not poll after `Ready`; this impl handles the misuse
    // GRACEFULLY — the extra poll re-enters the `None` arm and returns Pending
    // (it does NOT panic and does NOT re-yield the moved value).
    assert!(
        matches!(fut.as_mut().poll(&mut cx), Poll::Pending),
        "a completed Unblock, re-polled, returns Pending (empty cell) — never a \
         double-Ready or a panic"
    );
}
