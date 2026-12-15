//! SPEC — Flush, coalescing & cycles (exhaustive) — W-B2.
//!
//! **Gap closed (EXACT cap boundary — trip side).** Complement of W-B1.
//! The floor only asserts a loose `runs <= 2 * CAP` band; this witness
//! tightens the UPPER bound to the exact off-by-one: a self-retriggering
//! effect that would re-arm PAST the cap trips on the would-be 9th run,
//! and the body ran EXACTLY `FLUSH_ITER_CAP` times first (not 7, not 800).
//!
//! **Cap arithmetic (grounding).** `FLUSH_ITER_CAP = 8` (graph.rs:109).
//! `iter_count` resets at flush-top (graph.rs:339-341), bumped THEN
//! checked `> 8` per effect run (graph.rs:440-442). The effect re-arms
//! UNBOUNDED (`while a < 100`). Trace with `initial = 0`:
//!   - registration: reads 0 → a=1
//!   - flush (iter resets):
//!     iter=1 reads 1 → a=2 ; iter=2 reads 2 → a=3 ; ...
//!     iter=7 reads 7 → a=8 ; iter=8 reads 8 → a=9 (still < 100)
//!     would-be iter=9 → 9 > 8 → CycleHit (trip).
//!   So the body runs EXACTLY 8 times, observing `[1,2,3,4,5,6,7,8]`,
//!   then trips. Debug panics "cycle detected"; release logs + breaks.
//!
//! **Band-aid-immunity (AP#15).** The observable is an ordered
//! `Rc<RefCell<Vec<i32>>>` cloned OUT of the flush closure so it survives
//! the debug-panic unwind. We assert the body ran EXACTLY `CAP` times
//! (TIGHT — not `2*CAP`) and the series is exactly `[1..=8]`. A cap drift
//! to 7 makes len 7; a drift to 9 makes len 9 → either turns RED. The
//! caught-panic substring (debug) is corroborating.
//!
//! **Classification.** GREEN-coverage — pure tests-only addition; no src
//! change.
//!
//! **Harness.** Singleton-worker `on_main`; run with `-- --test-threads=1`.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// `FLUSH_ITER_CAP` mirror — the load-bearing exact bound.
const CAP_MIRROR: usize = 8;

/// W-B2 (DEBUG) — an unbounded self-retrigger trips the cap on the
/// would-be 9th run; the body ran EXACTLY `CAP` times first, observing
/// `[1..=8]`.
#[cfg(debug_assertions)]
#[test]
fn cap_boundary_trips_at_cap_plus_one_debug() {
    let (series, panicked, msg) = on_main(|| {
        let scope = SignalScope::new();
        let runs: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
        let runs_out = Rc::clone(&runs);

        let (panicked, msg) = scope.run(|| {
            let a = Signal::new(0_i32);
            let spy = Rc::clone(&runs);
            let _eff = guarded_effect(move || {
                let v = a.get();
                spy.borrow_mut().push(v);
                // Unbounded re-arm — never converges; the cap is the only
                // thing that stops it.
                if v < 100 {
                    a.update(|x| *x += 1);
                }
            });
            runs.borrow_mut().clear();

            let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                SignalRuntime::flush();
            }));
            let msg = caught.as_ref().err().map(|e| {
                e.downcast_ref::<String>()
                    .cloned()
                    .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
                    .unwrap_or_default()
            });
            (caught.is_err(), msg)
        });

        let series = runs_out.borrow().clone();
        (series, panicked, msg)
    });

    assert!(
        panicked,
        "W-B2 (debug): an unbounded self-retrigger MUST trip the cap and \
         panic. Observed series {series:?}."
    );
    assert!(
        msg.as_deref().unwrap_or("").contains("cycle detected"),
        "W-B2 (debug): the cap-trip panic SHOULD carry \"cycle detected\"; \
         got {:?}.",
        msg
    );
    // LOAD-BEARING (TIGHT upper bound): exactly CAP runs before the trip.
    assert_eq!(
        series.len(),
        CAP_MIRROR,
        "W-B2 (debug, LOAD-BEARING): the body MUST run EXACTLY \
         FLUSH_ITER_CAP = {CAP_MIRROR} times before the would-be \
         (cap+1)th run trips. Observed {} runs: {series:?}. A cap drift \
         to 7 makes this 7; a drift to 9 makes it 9 — either turns RED.",
        series.len()
    );
    assert_eq!(
        series,
        vec![1, 2, 3, 4, 5, 6, 7, 8],
        "W-B2 (debug, LOAD-BEARING): the exact pre-trip series MUST be \
         [1,2,3,4,5,6,7,8]. Observed {series:?}."
    );
}

/// W-B2 (RELEASE) — the same unbounded self-retrigger breaks at the cap
/// (no panic); the body ran EXACTLY `CAP` times, observing `[1..=8]`.
#[cfg(not(debug_assertions))]
#[test]
fn cap_boundary_trips_at_cap_plus_one_release() {
    let series = on_main(|| {
        let scope = SignalScope::new();
        let runs: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
        let runs_out = Rc::clone(&runs);

        scope.run(|| {
            let a = Signal::new(0_i32);
            let spy = Rc::clone(&runs);
            let _eff = guarded_effect(move || {
                let v = a.get();
                spy.borrow_mut().push(v);
                if v < 100 {
                    a.update(|x| *x += 1);
                }
            });
            runs.borrow_mut().clear();
            // Release: breaks at cap, no panic.
            SignalRuntime::flush();
        });

        runs_out.borrow().clone()
    });

    assert_eq!(
        series.len(),
        CAP_MIRROR,
        "W-B2 (release, LOAD-BEARING): the body MUST run EXACTLY \
         FLUSH_ITER_CAP = {CAP_MIRROR} times before the release cap break. \
         Observed {} runs: {series:?}.",
        series.len()
    );
    assert_eq!(
        series,
        vec![1, 2, 3, 4, 5, 6, 7, 8],
        "W-B2 (release, LOAD-BEARING): the exact pre-break series MUST be \
         [1,2,3,4,5,6,7,8]. Observed {series:?}."
    );
}
