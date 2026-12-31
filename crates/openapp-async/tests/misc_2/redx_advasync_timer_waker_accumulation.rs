//! RED witness (AP#15 behavioural diagnostic) — the timer wheel arms **one new
//! `(deadline, Waker)` heap entry per poll**, with no dedup and no removal, so a
//! pending `Timer` accumulates cloned wakers for as long as it is polled and
//! keeps holding them after it is dropped.
//!
//! # Mechanism
//!
//! `Timer::poll` (`timer.rs:96-107`) registers unconditionally on every poll:
//!
//! ```text
//! if Instant::now() >= self.deadline { return Poll::Ready(()); }
//! wheel().register(self.deadline, cx.waker().clone());
//! Poll::Pending
//! ```
//!
//! and `Wheel::register` (`timer.rs:145-158`) is a bare push:
//!
//! ```text
//! let mut heap = self.heap.lock()...;
//! heap.push(Entry { deadline, waker });
//! ```
//!
//! There is no "is this waker already armed for this deadline" check and no
//! `Drop` path that retracts an entry. Entries leave the heap only when the wheel
//! thread pops them at the deadline.
//!
//! Two consequences, pinned separately:
//!
//! * **A — per-poll growth.** A pending timer sharing a task with a
//!   frequently-woken sibling (`join!`/`select!`, or simply a task re-polled each
//!   frame) arms one more entry per wake. At 120 fps against a 5 s deadline that
//!   is ~600 resident entries, each holding a `Waker` clone, for one logical
//!   timer.
//! * **B — no retraction on drop.** Dropping the `Timer` leaves its armed entries
//!   in the heap, still holding waker clones, until the deadline passes. For a
//!   real executor's waker that is a live `Arc` on the task, so a cancelled or
//!   dropped timer keeps task state reachable until its deadline. The structural
//!   cause is stark: **`Timer` implements no `Drop` at all** (clippy confirms it —
//!   a `drop(timer)` call is flagged as a no-op on a type with no `Drop`), so
//!   there is no hook from which retraction could happen even in principle.
//!
//! # The fix pattern already exists in this crate
//!
//! `CancelState::record_waker` (`cancel.rs:104-111`) does exactly the right
//! thing — `if existing.will_wake(w) { /* keep */ } else { replace }` — so the
//! dedup idiom is established one file over and simply was not applied to the
//! wheel. Fix: a per-timer slot with in-place waker refresh, plus retraction on
//! `Timer::Drop`.
//!
//! # Band-aid-immune observable
//!
//! The wheel's heap is a private field of a `Box::leak`'d global, so its length
//! cannot be read. Instead this witness counts **outstanding waker clones**
//! directly, via a `Waker` whose vtable is backed by a real `Arc`: `clone`
//! increments the strong count and `drop` decrements it, so
//! `Arc::strong_count` is exactly "1 (our handle) + however many clones the
//! wheel is holding". That is a property of the production code's own retention,
//! not a counter it could satisfy without actually holding the clones.
//!
//! Severity LOW: bounded by wake-rate × time-to-deadline, self-heals at the
//! deadline, and no in-tree consumer polls a long-lived timer at frame rate
//! today. Filed because it is the "append-only registry with no owner-keyed
//! removal" shape, and because the in-crate fix pattern makes it cheap.

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};
use std::time::Duration;

use openapp_async::Timer;

/// Backing state for an `Arc`-refcounted `Waker`. `WOKEN` is incidental; the
/// load-bearing observable is the `Arc` strong count.
struct WakeState {
    woken: AtomicUsize,
}

/// Build a `Waker` whose clone/drop move a real `Arc` strong count, so the
/// number of clones the wheel retains is directly observable.
fn arc_waker(state: &Arc<WakeState>) -> Waker {
    unsafe fn clone_raw(p: *const ()) -> RawWaker {
        // SAFETY: `p` is a leaked-from-Arc pointer created below; incrementing
        // the strong count for the new clone keeps it valid.
        unsafe { Arc::increment_strong_count(p as *const WakeState) };
        RawWaker::new(p, &VTABLE)
    }
    unsafe fn wake_raw(p: *const ()) {
        // SAFETY: `p` is a valid Arc pointer; wake-by-value consumes one count.
        let arc = unsafe { Arc::from_raw(p as *const WakeState) };
        arc.woken.fetch_add(1, Ordering::SeqCst);
        // consumed: dropping `arc` releases this clone's count
    }
    unsafe fn wake_by_ref_raw(p: *const ()) {
        // SAFETY: borrow without consuming the count.
        let arc = std::mem::ManuallyDrop::new(unsafe { Arc::from_raw(p as *const WakeState) });
        arc.woken.fetch_add(1, Ordering::SeqCst);
    }
    unsafe fn drop_raw(p: *const ()) {
        // SAFETY: releases exactly the count this clone owned.
        drop(unsafe { Arc::from_raw(p as *const WakeState) });
    }
    static VTABLE: RawWakerVTable =
        RawWakerVTable::new(clone_raw, wake_raw, wake_by_ref_raw, drop_raw);

    let raw = Arc::into_raw(Arc::clone(state));
    // SAFETY: `raw` owns one strong count, which this Waker now owns and will
    // release through `drop_raw`.
    unsafe { Waker::from_raw(RawWaker::new(raw as *const (), &VTABLE)) }
}

/// Poll a still-pending `Timer` `n` times with the SAME waker.
fn poll_pending_timer(timer: &mut Timer, waker: &Waker, n: usize) {
    let mut cx = Context::from_waker(waker);
    for i in 0..n {
        match Pin::new(&mut *timer).poll(&mut cx) {
            Poll::Pending => {}
            Poll::Ready(()) => panic!(
                "the timer resolved after {i} polls — its deadline was supposed \
                 to be far enough away for this witness"
            ),
        }
    }
}

/// **RED (A).** Repeatedly polling ONE pending timer with the SAME waker must
/// not accumulate waker clones — the wheel should refresh a single armed entry
/// (the `will_wake` idiom `cancel.rs:104-111` already uses).
#[test]
fn a_repeated_polls_must_not_accumulate_waker_clones() {
    let state = Arc::new(WakeState {
        woken: AtomicUsize::new(0),
    });
    let waker = arc_waker(&state);

    // Far deadline so the timer never resolves during the loop, and the wheel
    // never pops our entries.
    let mut timer = Timer::after(Duration::from_secs(3600));

    const POLLS: usize = 200;
    poll_pending_timer(&mut timer, &waker, POLLS);

    // `state` (1) + `waker` (1) + however many clones the wheel retained.
    let held = Arc::strong_count(&state);
    println!("after {POLLS} polls: Arc strong_count = {held}");

    assert!(
        held <= 4,
        "the wheel retained ~{} waker clone(s) for ONE pending timer after \
         {POLLS} polls (Arc strong_count = {held}). `Timer::poll` calls \
         `register` unconditionally and `Wheel::register` is a bare `heap.push` \
         with no `will_wake` dedup (timer.rs:96-107, :145-158), so every poll \
         arms another entry. The sibling `CancelState::record_waker` \
         (cancel.rs:104-111) already implements the dedup this needs.",
        held.saturating_sub(2)
    );

    drop(waker);
    // NOTE: `drop(timer)` is deliberately absent — clippy flags it as a no-op
    // because `Timer` implements no `Drop` at all. That is exactly the structural
    // cause of finding B below: with no `Drop` impl there is no hook from which a
    // timer could retract the entries it armed.
}

/// **RED (B).** Dropping a pending `Timer` must retract its armed entries, so the
/// wheel stops holding waker clones (in a real executor those are live `Arc`s on
/// the task, keeping task state reachable until the deadline).
#[test]
fn b_dropping_a_pending_timer_must_retract_its_armed_entries() {
    let state = Arc::new(WakeState {
        woken: AtomicUsize::new(0),
    });
    let waker = arc_waker(&state);

    {
        let mut timer = Timer::after(Duration::from_secs(3600));
        poll_pending_timer(&mut timer, &waker, 5);
        // `timer` drops here — its armed entries should go with it.
    }

    let held_after_drop = Arc::strong_count(&state);
    println!("after dropping the timer: Arc strong_count = {held_after_drop}");

    assert!(
        held_after_drop <= 2,
        "the wheel still holds ~{} waker clone(s) after the Timer was DROPPED \
         (Arc strong_count = {held_after_drop}; expected 2 = our state handle + \
         the local waker). `Wheel` has no retraction path — entries leave the \
         heap only when the wheel thread pops them at the deadline \
         (timer.rs:138-158), so a dropped timer keeps its wakers — and in a real \
         executor the task state they reference — reachable for up to its full \
         duration.",
        held_after_drop.saturating_sub(2)
    );

    drop(waker);
}

/// **CONTROL (must stay GREEN).** A timer whose deadline has already passed
/// resolves immediately and arms nothing at all, so the readiness fast-path
/// (`timer.rs:100-102`) is not what a fix should disturb.
#[test]
fn c_control_an_already_elapsed_timer_arms_nothing() {
    let state = Arc::new(WakeState {
        woken: AtomicUsize::new(0),
    });
    let waker = arc_waker(&state);
    let mut cx = Context::from_waker(&waker);

    let mut timer = Timer::after(Duration::from_millis(0));
    std::thread::sleep(Duration::from_millis(5));

    assert_eq!(
        Pin::new(&mut timer).poll(&mut cx),
        Poll::Ready(()),
        "an elapsed timer resolves on its next poll"
    );
    assert_eq!(
        Arc::strong_count(&state),
        2,
        "the ready fast-path returns before `register`, so it arms no entry and \
         retains no waker clone"
    );

    drop(waker);
}

/// A delay past the end of the clock is a timer that never fires.
#[test]
fn a_timer_for_longer_than_the_clock_runs_waits() {
    let timer = Timer::after(Duration::MAX);
    assert!(timer.deadline() > std::time::Instant::now() + Duration::from_secs(1_000_000_000 / 2));
}
