//! **trace-airtight T4 — the subscriber slot's writers enforce thread
//! affinity in BOTH profiles; an off-thread emit is dropped, never a panic.**
//!
//! ## What this pins
//!
//! The thread that installs the first subscriber owns the slot.
//! `set_subscriber` (and `clear_subscriber` / `take_subscriber_if_current`)
//! from any other thread PANICS, in debug AND release: a foreign-thread swap
//! would silently act on an empty thread-local slot of its own. A trace
//! EMITTED off the owner thread (`event!` reaching `dispatch`) is DROPPED and
//! counted (`off_thread_dropped_traces`), never a panic: a worker-thread
//! `event!` must not become a crash that appears only when tracing is on.
//!
//! ## Observable (band-aid-immune)
//!
//! The writer arm's observable is the PANIC itself, captured as
//! `JoinHandle::join() == Err`. The emit arm's observable is `join() == Ok`
//! plus the drop counter moving.
//!
//! SINGLE `#[test]` for the whole binary — DELIBERATE: the test fn's own thread
//! installs first and becomes the owner; a second `#[test]` fn in this binary
//! would run on a different libtest worker.
//!
//! ## Hygiene: DO NOT #[ignore], DO NOT weaken
//!
//! DO NOT gate the test `#[cfg(debug_assertions)]`: enforcement holds in
//! RELEASE too.

// T5 (feature-matrix airtightness): this witness asserts trace DELIVERY, so it
// requires the emit macros to expand to real work — gated on `instrumentation`.
#![deny(unsafe_code)]

use std::thread;

use openapp_trace::{clear_subscriber, event, is_active, set_subscriber, Subscriber, Trace};

/// Inert subscriber — installs without side effects. We only care WHETHER the
/// cross-thread install panics, not what it would observe.
struct Inert;
impl Subscriber for Inert {
    fn on_trace(&mut self, _t: Trace<'_>) {}
}

#[test]
fn cross_thread_slot_write_panics_and_emit_drops() {
    // ── Make THIS test fn's thread the slot's owner by installing first. Every
    // later slot WRITE from a different thread must panic (debug AND release).
    let prior = set_subscriber(Box::new(Inert));

    // ── Arm 1 — the set_subscriber path. A freshly-spawned thread calls
    // `set_subscriber` (a slot write from the WRONG thread). The owner check
    // panics there; the panic surfaces as `JoinHandle::join() == Err`.
    let set_arm = thread::spawn(|| {
        // This call must panic on the wrong thread; if it does NOT, the thread
        // returns normally and `join()` yields Ok — failing the assert below.
        let _ = set_subscriber(Box::new(Inert));
    });
    let set_result = set_arm.join();
    assert!(
        set_result.is_err(),
        "set_subscriber from a spawned (non-owner) thread MUST panic — in RELEASE too. \
         join() returned {set_result:?}"
    );

    // ── Arm 2 — the emit path. A subscriber IS installed (this thread's
    // `Inert` above), so `is_active()` is true and an `event!` on a spawned
    // thread reaches `dispatch`, which drops it off the owner thread instead
    // of panicking. (With no subscriber `is_active()` would short-circuit
    // before `dispatch` and this arm would be vacuous — so it runs while the
    // slot is OCCUPIED.)
    let dropped_before = openapp_trace::off_thread_dropped_traces();
    let dispatch_arm = thread::spawn(|| {
        event!("trace_airtight::t4::cross_thread_dispatch");
    });
    let dispatch_result = dispatch_arm.join();
    assert!(
        dispatch_result.is_ok(),
        "event!/dispatch from a spawned (non-owner) thread must be dropped, not panic; \
         join() returned {dispatch_result:?}"
    );
    assert!(
        openapp_trace::off_thread_dropped_traces() > dropped_before,
        "the dropped off-thread trace is counted"
    );

    // ── Restore the slot to the state we found it in, on THIS (main) thread, so
    // we do not pollute the shared process slot for sibling tests in the binary
    // and end with `is_active()` exactly as we found it. (This binary has a
    // single #[test], but "restore exactly as found" is the house discipline,
    // matching the sibling miri/oracle witnesses which clear to EMPTY.)
    //
    // AL2 gap 2: `clear_subscriber()` is a public primitive (audit-fix
    // 2026-06-10) — the slot CAN be returned to genuinely empty. The previous
    // `else` arm left an `Inert` occupant, leaving `is_active() == true` at
    // process end, a weaker "restore as found" than the siblings. Tightened to
    // clear when the slot was empty before us.
    match prior {
        Some(prev) => {
            // Slot was occupied before us — put the exact prior subscriber back,
            // so `is_active()` stays true exactly as found.
            let _ = set_subscriber(prev);
            assert!(
                is_active(),
                "restoring a non-empty prior subscriber must leave is_active() == true"
            );
        }
        None => {
            // Slot was EMPTY before us — return it to genuinely empty via the
            // public `clear_subscriber` primitive, so `is_active()` is false
            // exactly as found (not left true under a leaked Inert occupant).
            let removed = clear_subscriber();
            assert!(
                removed.is_some(),
                "we installed our own Inert at test start, so clear_subscriber must remove it"
            );
            assert!(
                !is_active(),
                "the slot was empty before this test — clearing restores it to EMPTY \
                 (is_active() == false), exactly as found"
            );
        }
    }
}
