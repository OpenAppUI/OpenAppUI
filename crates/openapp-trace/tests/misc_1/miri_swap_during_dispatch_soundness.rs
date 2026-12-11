//! **trace-airtight T1 — swap-during-dispatch soundness (the last open hole
//! from the 2026-06-09 audit's C4).**
//!
//! ## What this pins
//!
//! `dispatch` (subscriber.rs) forms a unique
//! `let bx: &mut Box<dyn Subscriber + Send> = unsafe { &mut *raw }` and holds
//! it across `bx.on_trace(trace)`. A subscriber whose `on_trace` calls
//! [`set_subscriber`] or [`clear_subscriber`] passes the same-thread
//! `assert_main_thread()` check (it IS the main thread), swaps the global
//! slot, and `Box::from_raw(old_raw)` reconstructs + moves out of the very
//! allocation `bx` still mutably borrows:
//!
//!   - the OUTER `Box<Box<dyn Subscriber>>` cell `bx` points into is freed
//!     while a live `&mut` aliases it — Tree/Stacked Borrows UB; and
//!   - dropping the returned inner `Box` frees the subscriber (= `self`)
//!     while its own `&mut self` `on_trace` frame is still executing — a
//!     use-after-free the instant any field of `self` is touched after the
//!     swap returns.
//!
//! The dispatch SAFETY comment used to argue "any subsequent installer can
//! only swap on this same thread, which is currently executing inside this
//! dispatch, so the box behind `raw` cannot be freed under us" — treating a
//! BUSY thread as mutual exclusion. Same-thread REENTRANCY defeats that: the
//! swap runs ON this very thread, nested inside the `on_trace` call. The
//! `IN_DISPATCH` reentrancy guard stops a nested EMIT re-entering `dispatch`,
//! but it does NOT stop a nested `set_subscriber`/`clear_subscriber` — those
//! two functions checked only `assert_main_thread`, never `IN_DISPATCH`.
//!
//! ## is_red + why
//!
//! **is_red = true** pre-fix. The teeth are miri's pointer model:
//!
//!   - PRE-FIX, under miri, the in-`on_trace` swap reconstructs the box `bx`
//!     borrows and (arm A) drops the displaced prior box while `bx` is live;
//!     miri reports **undefined behavior** — a Tree-Borrows "attempting a
//!     read/write access … but that tag does not exist in the borrow stack"
//!     / use-after-free verdict (process exits non-zero). That diagnostic IS
//!     the RED.
//!   - PRE-FIX, under PLAIN `cargo test` (no miri), the use-after-free may
//!     pass SILENTLY — the freed allocation often still holds valid-looking
//!     bytes and the read returns stale-but-not-crashing data. We say so
//!     honestly: plain cargo is NOT the band-aid-immune oracle here; miri is.
//!     (Post-fix the production functions PANIC inside `on_trace`, which this
//!     test catches via `catch_unwind` — so post-fix the test is meaningful
//!     under plain cargo too.)
//!
//! AP#18 revert-replay: reverting the `IN_DISPATCH` reject-guard added to
//! `set_subscriber`/`clear_subscriber` makes the in-`on_trace` swap go
//! through again → miri re-reports the UB → RED. Re-applying the guard makes
//! the swap panic before touching the slot → no UB, the panic is caught →
//! GREEN.
//!
//! ## Observable (band-aid-immune)
//!
//! Two genuine downstream observables, neither a return-value proxy:
//!
//!   1. **miri's UB verdict** — pre-fix, the nested swap forms a write/free
//!      against the allocation a live `&mut` aliases; miri's Tree-Borrows
//!      model traps it. No band-aid that merely tweaks a return value can
//!      satisfy miri's aliasing checker.
//!   2. **the panic, caught from INSIDE `on_trace`** — post-fix, both
//!      `set_subscriber` and `clear_subscriber` panic with the documented
//!      contract message BEFORE any swap. We wrap each in `catch_unwind` and
//!      assert it unwound (`Err`). A panic message check + a slot-untouched
//!      check (the original subscriber is still installed and still the one
//!      dispatched to afterward) pin that the swap NEVER happened — so the
//!      slot was not corrupted and no box was reclaimed mid-borrow.
//!
//! ## Anchors (file:line + spec refs)
//!
//!   - Production hole: `crates/openapp-trace/src/subscriber.rs`
//!     `set_subscriber` / `clear_subscriber` (the `IN_DISPATCH` reject-guard
//!     added by T1) + the `dispatch` `&mut *raw` and its SAFETY comment.
//!   - Spec: `docs/ARCHITECTURE.md` §15.2 (main-thread emission contract);
//!     the §15.2 contract treats a busy main thread as mutual exclusion —
//!     true against CONCURRENCY, false against same-thread REENTRANCY.
//!   - Sibling witness: `tests/miri_subscriber_dispatch_aliasing.rs` (the
//!     install/replace/clear accounting OUTSIDE dispatch — must stay green).
//!
//! ## Invocation (RED pre-fix, GREEN post-fix)
//!
//! ```text
//! rustup toolchain install nightly --component miri
//! export CARGO_TARGET_DIR=$REPO/.claude/p50h-cache-miri  # SEPARATE miri target dir
//! MIRIFLAGS="-Zmiri-strict-provenance -Zmiri-tree-borrows" \
//!   cargo +nightly miri test -p openapp-trace \
//!   --test miri_swap_during_dispatch_soundness -- --test-threads=1
//! ```
//!
//! The SEPARATE miri target dir is mandatory — miri rebuilds std and must not
//! poison the normal cache (the stale-`.rmeta` E0599 class). `--test-threads=1`
//! keeps the process-global `SUBSCRIBER` slot single-threaded.
//!
//! ## Hygiene: DO NOT #[ignore], DO NOT weaken
//!
//! SINGLE `#[test]` for the whole binary — DELIBERATE. `subscriber.rs`'s
//! (now unconditional, debug-AND-release) `assert_main_thread()` pins the
//! FIRST caller's `ThreadId` in a process-global `OnceLock<ThreadId>` and
//! asserts every later `set_subscriber`/`clear_subscriber`/`dispatch` runs on
//! that SAME thread.
//! cargo's libtest runs each `#[test]` on its OWN worker thread (even under
//! `--test-threads=1`), so two test fns in one binary would trip that
//! assert on the second fn's thread. Both arms therefore live in ONE
//! test fn (one thread) — same rationale as
//! `miri_subscriber_dispatch_aliasing.rs:124-133` and
//! `dispatch_reentrancy_guard.rs`.
//!
//! DO NOT `#[ignore]` this test. DO NOT weaken the panic-arm asserts or
//! delete the slot-untouched check — they pin the genuine reentrancy-reject
//! contract that closes the audit's C4 use-after-free.

// T5 (feature-matrix airtightness): this witness drives the swap-during-dispatch
// path through a real `event!` emit, so it requires the emit macros to expand to
// real work — gated on `instrumentation`. (It runs under miri with default
// features.)
use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use openapp_trace::{clear_subscriber, event, is_active, set_subscriber, Subscriber, Trace};

thread_local! {
    /// Set true once the swap-attempting subscriber has fired its in-dispatch
    /// swaps, so we attempt the swap exactly ONCE per arm and don't recurse if
    /// the production guard is broken in a way that still lets re-entry slip
    /// through. A test-side latch — NOT the thing under test.
    static FIRED: Cell<bool> = const { Cell::new(false) };
}

/// The arm under test, threaded into the swap-attempting subscriber so a
/// single `on_trace` body can drive both the `set_subscriber` arm and the
/// `clear_subscriber` arm across two top-level emits.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Arm {
    /// Call `set_subscriber(Box::new(_))` from inside `on_trace` and drop the
    /// returned prior box.
    SetDuringDispatch,
    /// Call `clear_subscriber()` from inside `on_trace` and drop the result.
    ClearDuringDispatch,
}

/// A replacement subscriber installed by the SetDuringDispatch arm. Drop-
/// counted only so the post-fix slot-untouched assertion can confirm it was
/// NEVER actually installed (because the swap panics before touching the
/// slot). Pre-fix under miri the test never reaches the assertion — the UB
/// verdict fires first.
struct Replacement {
    installed_marker: Arc<AtomicUsize>,
}
impl Subscriber for Replacement {
    fn on_trace(&mut self, _t: Trace<'_>) {
        // Bumps a marker so we can observe IF this subscriber ever becomes the
        // live one. Post-fix it must stay 0 (the swap that would install it
        // panicked).
        self.installed_marker.fetch_add(1, Ordering::SeqCst);
    }
}

/// The swap-attempting subscriber. Its `on_trace` is the exact shape the
/// audit's C4 describes: a subscriber that re-installs / clears the slot from
/// inside its own dispatch frame.
///
/// PRE-FIX: `set_subscriber`/`clear_subscriber` only check `assert_main_thread`
/// (we ARE the main thread), so the swap goes through, `Box::from_raw`
/// reconstructs the box `dispatch`'s `&mut *raw` still borrows, and dropping
/// the result frees `self` mid-`on_trace`. miri traps it.
///
/// POST-FIX: those two functions reject the swap (panic) because `IN_DISPATCH`
/// is set — the panic propagates out of the `catch_unwind` wrapper the test
/// installed around the emit, the slot is untouched, and `self` lives.
struct SwapAttacker {
    arm: Arm,
    /// Counts entries to our own `on_trace`, so a vacuous pass (the emit never
    /// reached us) is detectable.
    entered: Arc<AtomicUsize>,
    /// Set Ok(()) by the swap arm when the swap SUCCEEDED (pre-fix path), or
    /// observed via the caught panic post-fix. Used to drive the cross-check.
    swap_returned_normally: Arc<AtomicUsize>,
    /// Passed through to the Replacement installed by the Set arm.
    replacement_marker: Arc<AtomicUsize>,
}

impl Subscriber for SwapAttacker {
    fn on_trace(&mut self, trace: Trace<'_>) {
        self.entered.fetch_add(1, Ordering::SeqCst);

        // Only attempt the swap on the top-level event, exactly once per arm.
        let is_top = matches!(trace, Trace::Event { name, .. } if name == "t1::top");
        if !is_top {
            return;
        }
        let already = FIRED.with(|f| f.replace(true));
        if already {
            return;
        }

        match self.arm {
            Arm::SetDuringDispatch => {
                // THE HOLE: install a NEW subscriber from inside on_trace and
                // drop the returned prior box. Pre-fix this swaps the slot and
                // `Box::from_raw(old_raw)` reconstructs the box `dispatch`'s
                // `&mut *raw` still borrows → miri UB. The dropped prior box
                // frees `self`'s allocation while this very frame runs.
                let prior = set_subscriber(Box::new(Replacement {
                    installed_marker: Arc::clone(&self.replacement_marker),
                }));
                // Drop the returned prior box explicitly (the audit's UAF
                // trigger: reclaiming the box that aliases `bx`).
                drop(prior);
                // If we get HERE pre-fix, the swap "succeeded"; record it.
                // (Touching `self` here is itself the use-after-free under
                // miri — the field write goes to the freed allocation.)
                self.swap_returned_normally.fetch_add(1, Ordering::SeqCst);
            }
            Arm::ClearDuringDispatch => {
                // THE HOLE, clear flavor: clear the slot from inside on_trace
                // and drop the returned box (= `self`). Pre-fix frees `self`
                // mid-frame.
                let cleared = clear_subscriber();
                drop(cleared);
                self.swap_returned_normally.fetch_add(1, Ordering::SeqCst);
            }
        }
    }
}

/// Inert helper to restore a known-good slot occupant between arms / at the end.
struct Inert;
impl Subscriber for Inert {
    fn on_trace(&mut self, _t: Trace<'_>) {}
}

#[test]
fn swap_during_dispatch_is_rejected_not_use_after_free() {
    // Capture and stash whatever the slot held coming in, so we leave the
    // shared process slot exactly as we found it for sibling tests.
    let incoming = set_subscriber(Box::new(Inert));

    // ── Arm A: set_subscriber INSIDE on_trace ───────────────────────────────
    FIRED.with(|f| f.set(false));
    let entered_a = Arc::new(AtomicUsize::new(0));
    let swap_ok_a = Arc::new(AtomicUsize::new(0));
    let replacement_marker = Arc::new(AtomicUsize::new(0));

    let displaced = set_subscriber(Box::new(SwapAttacker {
        arm: Arm::SetDuringDispatch,
        entered: Arc::clone(&entered_a),
        swap_returned_normally: Arc::clone(&swap_ok_a),
        replacement_marker: Arc::clone(&replacement_marker),
    }));
    drop(displaced); // drop the Inert we just displaced

    // Emit the top-level event. The SwapAttacker's on_trace calls
    // set_subscriber from inside dispatch.
    //
    // PRE-FIX: under miri this triggers the UAF and miri aborts the process
    // with a Tree-Borrows verdict — the `catch_unwind` never returns because
    // miri's UB is not a Rust panic; the process exits non-zero = RED.
    //
    // POST-FIX: set_subscriber panics (IN_DISPATCH reject). The panic unwinds
    // out of `dispatch`'s `bx.on_trace(trace)` call; `catch_unwind` catches it
    // here. `dispatch`'s `_reset: InDispatchReset` drop guard still runs on the
    // unwind path, so IN_DISPATCH is cleared for the rest of the test.
    let caught_a = catch_unwind(AssertUnwindSafe(|| {
        event!("t1::top");
    }));

    // The emit DID reach our subscriber (no vacuous pass).
    assert!(
        entered_a.load(Ordering::SeqCst) >= 1,
        "the top-level emit must have dispatched to SwapAttacker (arm A); \
         entered = {}",
        entered_a.load(Ordering::SeqCst)
    );

    // POST-FIX OBSERVABLE 1: the in-dispatch set_subscriber PANICKED.
    assert!(
        caught_a.is_err(),
        "set_subscriber() called from inside on_trace MUST panic (reentrancy \
         reject) — calling it during dispatch was the audit-C4 use-after-free"
    );
    if let Err(payload) = caught_a {
        let msg = panic_message(&payload);
        assert!(
            msg.contains("dispatch") || msg.contains("on_trace") || msg.contains("reentr"),
            "the reentrancy-reject panic must name the contract (dispatch / \
             on_trace / reentrancy); got: {msg:?}"
        );
    }

    // POST-FIX OBSERVABLE 2: the swap NEVER happened — the SwapAttacker is
    // still the installed subscriber, and the Replacement was never installed.
    assert_eq!(
        swap_ok_a.load(Ordering::SeqCst),
        0,
        "the swap must have been rejected BEFORE returning — the code after \
         set_subscriber() inside on_trace must never run (it would be the UAF)"
    );
    assert_eq!(
        replacement_marker.load(Ordering::SeqCst),
        0,
        "the Replacement subscriber must NEVER be installed (the rejected swap \
         left the slot pointing at the original SwapAttacker)"
    );

    // Cross-check the slot is INTACT: a fresh emit must still reach the
    // SwapAttacker (entered bumps again), and the Replacement still untouched.
    // Reset FIRED so this emit does NOT re-attempt the swap.
    FIRED.with(|f| f.set(true));
    let before = entered_a.load(Ordering::SeqCst);
    event!("t1::probe"); // not "t1::top" → no swap attempt; just dispatches
    assert!(
        entered_a.load(Ordering::SeqCst) > before,
        "after the rejected swap, the ORIGINAL subscriber must still be the \
         installed one (slot untouched) — a follow-up emit must still reach it"
    );
    assert_eq!(
        replacement_marker.load(Ordering::SeqCst),
        0,
        "the Replacement must still be uninstalled after the probe emit"
    );

    // Reclaim the SwapAttacker we installed (outside dispatch — sound).
    let reclaimed_attacker_a = set_subscriber(Box::new(Inert));
    drop(reclaimed_attacker_a);

    // ── Arm B: clear_subscriber INSIDE on_trace ─────────────────────────────
    FIRED.with(|f| f.set(false));
    let entered_b = Arc::new(AtomicUsize::new(0));
    let swap_ok_b = Arc::new(AtomicUsize::new(0));

    let displaced_b = set_subscriber(Box::new(SwapAttacker {
        arm: Arm::ClearDuringDispatch,
        entered: Arc::clone(&entered_b),
        swap_returned_normally: Arc::clone(&swap_ok_b),
        replacement_marker: Arc::new(AtomicUsize::new(0)),
    }));
    drop(displaced_b);

    let caught_b = catch_unwind(AssertUnwindSafe(|| {
        event!("t1::top");
    }));

    assert!(
        entered_b.load(Ordering::SeqCst) >= 1,
        "the top-level emit must have dispatched to SwapAttacker (arm B); \
         entered = {}",
        entered_b.load(Ordering::SeqCst)
    );

    // POST-FIX OBSERVABLE: clear_subscriber from inside on_trace PANICKED, and
    // the slot is intact (still active — the clear was rejected).
    assert!(
        caught_b.is_err(),
        "clear_subscriber() called from inside on_trace MUST panic (reentrancy \
         reject) — clearing during dispatch frees `self` mid-on_trace (UAF)"
    );
    if let Err(payload) = caught_b {
        let msg = panic_message(&payload);
        assert!(
            msg.contains("dispatch") || msg.contains("on_trace") || msg.contains("reentr"),
            "the reentrancy-reject panic must name the contract; got: {msg:?}"
        );
    }
    assert_eq!(
        swap_ok_b.load(Ordering::SeqCst),
        0,
        "the rejected clear must never return into on_trace's continuation"
    );
    assert!(
        is_active(),
        "clear_subscriber was REJECTED inside on_trace, so the slot must still \
         be occupied (is_active() == true) — a rejected clear leaves the slot \
         untouched"
    );

    // Reclaim the arm-B SwapAttacker.
    let reclaimed_attacker_b = set_subscriber(Box::new(Inert));
    drop(reclaimed_attacker_b);

    // ── Restore the slot exactly as we found it ─────────────────────────────
    match incoming {
        Some(orig) => {
            let _ = set_subscriber(orig);
        }
        None => {
            let _ = clear_subscriber();
        }
    }
}

/// Extract a `&str` message from a caught panic payload for the contract
/// assertion. Panics commonly carry `&'static str` or `String`.
fn panic_message(payload: &Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = payload.downcast_ref::<&'static str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "<non-string panic payload>".to_string()
    }
}
