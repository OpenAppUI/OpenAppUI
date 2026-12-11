//! SPEC — Flush, coalescing & cycles (exhaustive) — W-A2.
//!
//! **Gap closed.** Every cycle witness in the floor drives the loop
//! through the EFFECT arm of the flush (the bump+check at
//! graph.rs:440-442). The DERIVED arm has its OWN independent bump+check
//! (graph.rs:395-397) inside the "run dirty derived to a fixed point"
//! inner loop (graph.rs:371-417) — and that arm is never exercised as a
//! cycle by the floor. This witness pins the derived-arm cap path with
//! NO effect registered at all.
//!
//! **Construction.** A single derived whose closure both READS and WRITES
//! the same plain signal:
//!
//! ```text
//!   s : Signal<i32>
//!   d = derived(move || { let v = s.get(); s.set(v + 1); v })
//! ```
//!
//! Reading `s` subscribes the derived to `s`; writing `s` re-marks `s`
//! dirty (graph.rs:218-222) which re-marks the derived dirty
//! (graph.rs:223-229). The flush's inner derived-to-fixpoint loop
//! (graph.rs:371-417) re-collects the now-dirty derived each pass and
//! re-runs it — bumping `iter_count` on the DERIVED arm — until the cap
//! trips. There is no effect anywhere in the graph, so the effect arm
//! (graph.rs:419-447) is never reached: this isolates the derived-arm cap.
//!
//! **Band-aid-immunity (AP#15).** The observable is an ordered
//! `Rc<RefCell<Vec<i32>>>` the DERIVED CLOSURE pushes the value it read
//! into on each recompute, cloned OUT of the flush closure so it survives
//! the debug-panic unwind. We assert the closure ran a bounded (> 2,
//! <= 2*CAP) number of times. The caught-panic substring (debug) is
//! corroborating.
//!
//! **Classification.** GREEN-coverage — pins the currently-uncovered
//! derived-arm cap; no src change needed.
//!
//! **Harness.** Singleton-worker `on_main`; run with `-- --test-threads=1`.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{derived, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

const CAP_MIRROR: usize = 8;

/// W-A2 (DEBUG) — an effect-free derived self-feedback cycle panics on cap
/// overflow via the DERIVED arm AND the closure ran a bounded number of
/// times.
#[cfg(debug_assertions)]
#[test]
fn pure_derived_cycle_debug_panics_bounded() {
    let (runs, panicked, msg) = on_main(|| {
        let scope = SignalScope::new();
        let runs: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
        let runs_out = Rc::clone(&runs);

        let (panicked, msg) = scope.run(|| {
            let s = Signal::new(0_i32);
            let spy = Rc::clone(&runs);
            // Derived reads s (subscribes) then writes s (re-marks self).
            // No effect anywhere — the loop lives entirely in the
            // derived-to-fixpoint inner loop (graph.rs:371-417).
            let _d = derived(move || {
                let v = s.get();
                spy.borrow_mut().push(v);
                s.set(v + 1);
                v
            });

            // Drop the registration-run marker(s).
            runs.borrow_mut().clear();

            // Kick the derived dirty. The registration run already wrote s
            // once (enqueued); a flush drains it and triggers the loop.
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

        let len = runs_out.borrow().len();
        (len, panicked, msg)
    });

    assert!(
        panicked,
        "W-A2 (debug): an effect-free derived self-feedback cycle MUST \
         panic on cap overflow via the derived arm (graph.rs:395-397)."
    );
    assert!(
        msg.as_deref().unwrap_or("").contains("cycle detected"),
        "W-A2 (debug): the cycle panic SHOULD carry \"cycle detected\"; \
         got {:?}.",
        msg
    );
    assert!(
        runs > 2,
        "W-A2 (debug, LOAD-BEARING): the derived closure MUST re-run more \
         than twice — a real derived-arm loop. Observed {runs}."
    );
    assert!(
        runs <= 2 * CAP_MIRROR,
        "W-A2 (debug, LOAD-BEARING): the derived closure MUST run a \
         BOUNDED number of times (~FLUSH_ITER_CAP = {CAP_MIRROR}), proving \
         the DERIVED arm enforces the cap independent of any effect. \
         Observed {runs}."
    );
}

/// W-A2 (RELEASE) — the same effect-free derived cycle TERMINATES (no
/// panic) and the closure ran a bounded number of times.
#[cfg(not(debug_assertions))]
#[test]
fn pure_derived_cycle_release_terminates_bounded() {
    let runs = on_main(|| {
        let scope = SignalScope::new();
        let runs: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
        let runs_out = Rc::clone(&runs);

        scope.run(|| {
            let s = Signal::new(0_i32);
            let spy = Rc::clone(&runs);
            let _d = derived(move || {
                let v = s.get();
                spy.borrow_mut().push(v);
                s.set(v + 1);
                v
            });

            runs.borrow_mut().clear();
            SignalRuntime::flush();
        });

        runs_out.borrow().len()
    });

    assert!(
        runs > 2,
        "W-A2 (release, LOAD-BEARING): the derived closure MUST re-run \
         more than twice. Observed {runs}."
    );
    assert!(
        runs <= 2 * CAP_MIRROR,
        "W-A2 (release, LOAD-BEARING): the derived-arm cycle MUST \
         terminate bounded (~FLUSH_ITER_CAP = {CAP_MIRROR}). Observed \
         {runs}."
    );
}
