//! HARDEN — Flush, coalescing & dependency cycles — Witness W4 (DEBUG).
//!
//! **GAP-C (H6): the cycle cap value / boundedness is weakly pinned.**
//! `cycle_detection.rs::debug_panics_on_cycle` proves only that a cycle
//! panics (via `#[should_panic(expected="cycle detected")]`); it does NOT
//! count the actual re-runs, so a regression bumping `FLUSH_ITER_CAP` from
//! 8 to 800, or removing the per-flush `iter_count = 0` reset
//! (`graph.rs:334-335`), would keep that test green. This witness upgrades
//! the cycle pin to a COUNTED observable: the cycle body executes a
//! BOUNDED number of times tied to the cap, proving the cap actually halts
//! re-runs (not 1, not ∞).
//!
//! **Property pinned (debug builds).** A 2-node feedback loop
//! (`b = derived(|| a.get()+1)` + effect reading `b`, writing `a`) panics
//! with `"cycle detected"` during `flush()`, AND the effect body ran a
//! bounded number of times: `1 < runs <= FLUSH_ITER_CAP + small_margin`.
//!
//! **Cap arithmetic.** `FLUSH_ITER_CAP = 8` (`graph.rs:104`). The effect
//! is bumped + cap-checked at `graph.rs:435-437`: it runs while
//! `iter_count <= 8` and the flush aborts when `iter_count` would exceed
//! 8. So the effect body executes at most ~8 times in the cyclic flush.
//! We assert `runs <= 2 * FLUSH_ITER_CAP` (margin = cap) to stay robust to
//! the exact off-by-one of the bump/check ordering while still catching a
//! cap-bump regression (which would make `runs` ~800).
//!
//! **Band-aid-immunity (AP#15).** The COUNT is the load-bearing
//! observable: a `Rc<RefCell<Vec<()>>>` the effect pushes into on each
//! run, cloned OUTSIDE the `flush()` closure so it survives unwind. The
//! caught-panic message substring is corroborating, not load-bearing.
//!
//! **Profile.** Reachable under default `cargo test` (dev profile,
//! debug-assertions ON). The release arm is W5
//! (`..._cycle_cap_release_terminates_counted.rs`), cfg-mutually-exclusive
//! with this one.
//!
//! **Harness.** Singleton-worker mirror (`runtime.rs:869-916`); run with
//! `-- --test-threads=1`.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{derived, guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// `FLUSH_ITER_CAP` is `pub(crate)`, so the test re-declares its value.
/// If a regression bumps the real cap, the `runs` count below blows past
/// `2 * CAP_MIRROR` and this test turns RED — which is exactly the
/// cap-bump regression we want to catch.
const CAP_MIRROR: usize = 8;

/// W4 (debug) — a cycle panics AND the body ran a bounded (~cap) number
/// of times.
#[cfg(debug_assertions)]
#[test]
fn cycle_cap_debug_panics_with_bounded_reruns() {
    let (runs, panicked, msg) = on_main(|| {
        let scope = SignalScope::new();
        // Spy cloned OUT of the flush closure so it survives the unwind.
        let runs: Rc<RefCell<Vec<()>>> = Rc::new(RefCell::new(Vec::new()));
        let runs_out = Rc::clone(&runs);

        let (panicked, msg) = scope.run(|| {
            let a = Signal::new(0_i32);
            let b = derived({
                let a = a.clone();
                move || a.get() + 1
            });

            let spy = Rc::clone(&runs);
            let _eff = guarded_effect({
                let a = a.clone();
                move || {
                    // Each cyclic re-run pushes a marker — the REAL count
                    // observable.
                    spy.borrow_mut().push(());
                    let new_b = b.get();
                    a.set(new_b); // re-arms the cycle; memo gate cannot break it
                }
            });

            // Drop the registration-run marker(s).
            runs.borrow_mut().clear();

            // Trigger the cycle. The debug flush panics on cap overflow.
            a.set(1);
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

    // The cycle was detected (debug panic fired).
    assert!(
        panicked,
        "W4 (debug): the cyclic flush MUST panic on cap overflow."
    );
    // Corroborating (NOT load-bearing): the panic names the cycle.
    assert!(
        msg.as_deref().unwrap_or("").contains("cycle detected"),
        "W4 (debug): the cycle panic SHOULD carry the \"cycle detected\" \
         diagnostic; got {:?}.",
        msg
    );

    // LOAD-BEARING: the body ran MORE than once (it's a real cycle, not a
    // single no-op) and FEWER than a runaway (the cap halted it).
    assert!(
        runs > 1,
        "W4 (debug, LOAD-BEARING): the cycle body MUST run more than once \
         — a real re-triggering loop, not a single run. Observed {runs} \
         runs."
    );
    assert!(
        runs <= 2 * CAP_MIRROR,
        "W4 (debug, LOAD-BEARING): the cycle body MUST run a BOUNDED \
         number of times (~FLUSH_ITER_CAP = {CAP_MIRROR}), proving the \
         cap halts re-runs. Observed {runs} runs. A regression bumping \
         the cap (or removing the per-flush `iter_count = 0` reset at \
         graph.rs:334) would blow past this bound."
    );
}
