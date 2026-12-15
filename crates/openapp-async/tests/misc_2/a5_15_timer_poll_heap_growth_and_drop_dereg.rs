//! Card **T5** / finding **A5-15** — `Timer::poll` pushes a fresh wheel entry
//! (and clones the `Waker`) on EVERY poll, and a dropped `Timer` never
//! deregisters. Under repeated polling the wheel's heap grows without bound and
//! stale wakers pin cancelled tasks until their (possibly hours-away) deadline.
//!
//! Report §7 Card T5, auditor 4: "timer wheel heap len == 1 after 10k polls and
//! 0 after drop."
//!
//! # Observable — non-intrusive, no production seam
//! Each armed wheel entry OWNS a clone of the poll's `Waker`. We poll the REAL
//! public `Timer` future with a `Waker` built from an `Arc`, so the number of
//! live wheel entries equals `Arc::strong_count(&counter) - (locally-held
//! clones)`. This reads the genuine registration cardinality through a real
//! `Waker` — not a test-only accessor — and needs no edit to production code.
//!
//!   - After N polls of ONE `Timer`, a correct wheel holds exactly ONE armed
//!     entry for it (register-once + `will_wake` update-in-place); the buggy
//!     wheel holds N.
//!   - After the `Timer` is dropped, a correct wheel holds ZERO entries for it
//!     (Drop deregisters); the buggy wheel still holds all N until the deadline.
//!
//! The deadline is one hour out, so the background wheel thread never pops the
//! entries during the test — every registration stays resident and countable.
//!
//! Scaling: poll count divided by `OPENAPP_STRESS_DIVISOR` (workspace default
//! 10; `--full` = 1). The bound (≤ 1 live entry / 0 after drop) is absolute, so
//! the dialed-down run is exactly as sharp as `--full`.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::time::{Duration, Instant};

use openapp_async::Timer;

/// `--full` poll count (report §7 Card T5: 10 000 polls).
const POLLS_FULL: usize = 10_000;

fn poll_count() -> usize {
    let divisor = std::env::var("OPENAPP_STRESS_DIVISOR")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|d| *d >= 1)
        .unwrap_or(1);
    (POLLS_FULL / divisor).max(64)
}

/// A no-op waker whose `Arc` strong count is the observable. `Wake::wake` /
/// `wake_by_ref` do nothing (we never actually want the timer to fire in the
/// test); `Waker::from(Arc<Self>)` uses `Arc`'s clone/drop for the `RawWaker`
/// vtable, so each `Waker::clone` the wheel performs bumps the strong count and
/// each dropped wheel entry lowers it.
struct WakeCounter;

// `clippy::manual_noop_waker` would have us replace this impl with
// `Waker::noop()`. That is exactly wrong here: a noop waker is a static
// singleton whose clone/drop touch no refcount, so it carries NO
// registration-cardinality signal. The whole witness is that
// `Arc::strong_count` on THIS waker's backing allocation equals the number of
// live wheel entries — the manual `Arc<WakeCounter>` impl is load-bearing, not
// an oversight.
#[allow(clippy::manual_noop_waker)]
impl Wake for WakeCounter {
    fn wake(self: Arc<Self>) {}
    fn wake_by_ref(self: &Arc<Self>) {}
}

#[test]
fn timer_poll_registers_once_and_drop_deregisters() {
    let polls = poll_count();

    // The strong-count anchor. `counter` is one strong ref; `waker` is a second
    // (the `.into()` consumes one clone of `counter`).
    let counter = Arc::new(WakeCounter);
    let waker: Waker = counter.clone().into();
    let base_refs = Arc::strong_count(&counter); // == 2 (counter + waker)

    // Poll ONE real `Timer` many times inside its own scope. At the close of the
    // scope the underlying `Timer` stack value is dropped by the ordinary
    // scope-exit path — NOT a `std::mem::drop` call — so the drop-deregister arm
    // observes a genuinely-dropped `Timer`. (A `drop(pinned_ref)` would be a
    // no-op on the referent, and Timer implements no `Drop` on the base, so an
    // explicit `drop(timer)` would only trip `drop_non_drop` without dropping
    // the value any sooner than scope exit does.)
    {
        // A far-future deadline so the wheel thread never pops our entries.
        let mut timer = Timer::at(Instant::now() + Duration::from_secs(3600));
        // SAFETY: `timer` lives on this stack for the whole poll loop and is
        // never moved after this pin (only polled through the pinned mutable
        // reference); it is dropped in place at the end of this block.
        let mut timer = unsafe { Pin::new_unchecked(&mut timer) };

        let mut cx = Context::from_waker(&waker);
        for i in 0..polls {
            match timer.as_mut().poll(&mut cx) {
                Poll::Pending => {}
                Poll::Ready(()) => panic!(
                    "poll {i}: a Timer with a 1-hour deadline must stay Pending; \
                     it resolved early"
                ),
            }
        }

        // Live wheel entries armed for this timer = strong_count - (counter + waker).
        let armed_after_polls = Arc::strong_count(&counter) - base_refs;
        assert!(
            armed_after_polls <= 1,
            "after {polls} polls of ONE Timer, the wheel must hold at most ONE armed \
             entry for it (register-once + will_wake update-in-place); it holds {armed_after_polls} \
             — Timer::poll pushed a fresh entry + Waker clone on every poll"
        );
    }
    // The underlying `Timer` (and the poll `Context`) have now been dropped by
    // scope exit. Drop our own held `waker` too and confirm the wheel
    // deregistered: zero entries armed for this timer remain.
    drop(waker);
    let armed_after_drop = Arc::strong_count(&counter) - 1; // only `counter` should remain
    assert_eq!(
        armed_after_drop, 0,
        "after the Timer is dropped, the wheel must hold ZERO armed entries for \
         it (Drop deregisters); it holds {armed_after_drop} stale waker(s) pinned \
         until the deadline"
    );
}

// ─────────────────────────── edge arms (X6 additions) ───────────────────────
// The base arm pins the single-timer register-once + drop-deregister invariant.
// These two deterministic arms (both 1-hour deadlines, so the wheel thread never
// fires during the test) extend it to the two axes the base arm omits: (A) that
// distinct timers register independently and a drop is isolated to its own slot,
// and (B) that a re-poll carrying a DIFFERENT waker updates the entry in place —
// releasing the old clone and keeping exactly ONE entry — rather than leaking the
// superseded waker or growing a second entry.

/// A: two live `Timer`s each hold exactly one armed entry, keyed on their own
/// waker's `Arc`; dropping one deregisters ONLY its slot and leaves the other's
/// entry resident. (Register-once is per-slot, and `Drop` is slot-scoped.)
#[test]
fn distinct_timers_register_independently_and_drop_is_isolated() {
    let a = Arc::new(WakeCounter);
    let b = Arc::new(WakeCounter);
    let wa: Waker = a.clone().into();
    let wb: Waker = b.clone().into();
    let base_a = Arc::strong_count(&a); // counter + wa
    let base_b = Arc::strong_count(&b); // counter + wb

    {
        let mut t1 = Timer::at(Instant::now() + Duration::from_secs(3600));
        // SAFETY: `t1` lives on this stack for the whole block and is only ever
        // polled through the pinned mutable reference; dropped in place at block end.
        let mut t1 = unsafe { Pin::new_unchecked(&mut t1) };
        let mut cxa = Context::from_waker(&wa);
        {
            let mut t2 = Timer::at(Instant::now() + Duration::from_secs(3600));
            // SAFETY: as above for `t2` — never moved after this pin.
            let mut t2 = unsafe { Pin::new_unchecked(&mut t2) };
            let mut cxb = Context::from_waker(&wb);
            for _ in 0..8 {
                assert!(matches!(t1.as_mut().poll(&mut cxa), Poll::Pending));
                assert!(matches!(t2.as_mut().poll(&mut cxb), Poll::Pending));
            }
            assert_eq!(
                Arc::strong_count(&a) - base_a,
                1,
                "t1 must hold exactly one armed entry after repeated polls"
            );
            assert_eq!(
                Arc::strong_count(&b) - base_b,
                1,
                "t2 must hold exactly one armed entry after repeated polls"
            );
        }
        // t2 dropped by scope exit → its slot deregisters; t1 untouched.
        assert_eq!(
            Arc::strong_count(&b) - base_b,
            0,
            "dropping t2 must deregister ONLY t2's slot"
        );
        assert_eq!(
            Arc::strong_count(&a) - base_a,
            1,
            "t1's entry must survive t2's drop (slot isolation)"
        );
    }
    drop(wa);
    drop(wb);
    assert_eq!(
        Arc::strong_count(&a) - 1,
        0,
        "dropping t1 deregisters its slot"
    );
    assert_eq!(Arc::strong_count(&b) - 1, 0);
}

/// B: re-polling a `Timer` with a waker that does NOT `will_wake` the armed one
/// updates the entry IN PLACE — the superseded waker clone is released and the
/// wheel still holds exactly one entry (now armed with the new waker), never a
/// second entry and never a leaked stale clone.
#[test]
fn repoll_with_a_new_waker_updates_in_place_keeping_one_entry() {
    let a = Arc::new(WakeCounter);
    let b = Arc::new(WakeCounter);
    let wa: Waker = a.clone().into();
    let wb: Waker = b.clone().into();
    let base_a = Arc::strong_count(&a);
    let base_b = Arc::strong_count(&b);

    {
        let mut t = Timer::at(Instant::now() + Duration::from_secs(3600));
        // SAFETY: `t` lives on this stack for the whole block, only polled through
        // the pinned reference, dropped in place at block end.
        let mut t = unsafe { Pin::new_unchecked(&mut t) };

        let mut cxa = Context::from_waker(&wa);
        assert!(matches!(t.as_mut().poll(&mut cxa), Poll::Pending));
        assert_eq!(
            Arc::strong_count(&a) - base_a,
            1,
            "the first arm registers waker A"
        );

        // Re-poll many times with a DIFFERENT waker (a distinct `Arc`, so it does
        // not `will_wake` A). The first such poll swaps A out for B in place; the
        // rest `will_wake` B and are no-ops.
        let mut cxb = Context::from_waker(&wb);
        for _ in 0..8 {
            assert!(matches!(t.as_mut().poll(&mut cxb), Poll::Pending));
        }
        assert_eq!(
            Arc::strong_count(&a) - base_a,
            0,
            "waker A's clone must be released when the entry is updated in place"
        );
        assert_eq!(
            Arc::strong_count(&b) - base_b,
            1,
            "exactly one entry remains, now armed with waker B (no second entry)"
        );
    }
    drop(wa);
    drop(wb);
    assert_eq!(
        Arc::strong_count(&b) - 1,
        0,
        "dropping the timer deregisters the in-place-updated entry"
    );
}
