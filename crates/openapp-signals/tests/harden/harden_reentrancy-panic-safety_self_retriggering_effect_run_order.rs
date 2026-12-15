//! HARDEN — Reentrancy & panic-safety — W4.
//!
//! Property (G2): an effect that reads dep `A` and, in its body, writes `A`
//! (re-marking itself dirty) re-runs SAFELY across flush iterations — no
//! `RefCell` double-borrow — and the ORDERED sequence of re-triggered runs
//! is the expected monotonic series, converging within `FLUSH_ITER_CAP`.
//!
//! # Mechanism witnessed
//!
//! The effect body re-enters the runtime from inside `flush()`:
//!   - the outer `RefCell<Option<SignalRuntime>>` re-entry
//!     (runtime.rs:838-850 — the lazy-init takes `borrow_mut` only when the
//!     slot is empty; every subsequent `with_runtime` uses `borrow()` and is
//!     reentrant-safe), and
//!   - `run_computation` clones the closure `Rc` OUT of the graph borrow and
//!     drops the borrow before invoking the body (graph.rs:505-508,561), so
//!     the body's `A.get()` / `A.update()` take fresh, non-conflicting graph
//!     borrows.
//!
//! Each `A.update(...)` inside the body marks `A` dirty (graph.rs:213-217),
//! which re-marks the effect dirty (graph.rs:218-224). The flush outer loop
//! (graph.rs:340-444) picks up the re-marked effect and re-runs it. The
//! effect keeps incrementing `A` until it reaches a threshold, at which
//! point it stops writing and the flush converges — strictly under
//! `FLUSH_ITER_CAP == 8` (graph.rs:104) so the cycle panic
//! (runtime.rs:159) never fires.
//!
//! # Why this is band-aid-immune (AP#15)
//!
//! The observable is an ordered `Rc<RefCell<Vec<i32>>>` the effect pushes
//! its observed `A` value into on EACH run. The assertion pins the exact
//! ordered series `[0, 1, 2, 3]` — a real ordered Vec, not a count, not a
//! bool. This complements `seam_d2_l1_..::pattern_e` which witnesses
//! re-entrancy but does NOT assert run ORDER.
//!
//! # Classification expectation
//!
//! GREEN — pins the documented re-entry-safe self-retrigger ordering.
//!
//! # Harness
//!
//! Singleton-worker `on_main` harness; `--test-threads=1`.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// A self-retriggering effect re-runs in the expected monotonic order and
/// converges under the iteration cap.
#[test]
fn self_retriggering_effect_run_order_is_monotonic_and_converges() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let a = Signal::new(0_i32);

            // Ordered run log — one push per effect run, recording the
            // value of `A` observed on that run.
            let runs: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));

            let a_eff = a.clone();
            let runs_for_effect = Rc::clone(&runs);
            let _e = guarded_effect(move || {
                // Subscribe to A and record the value seen this run.
                let v = a_eff.get();
                runs_for_effect.borrow_mut().push(v);
                // Self-retrigger: while below the threshold, bump A. This
                // re-marks A dirty → re-marks this effect dirty → the flush
                // outer loop re-runs us. Stop at 3 so we converge after the
                // run that observes 3 (4 runs total: 0,1,2,3), well under
                // FLUSH_ITER_CAP == 8.
                if v < 3 {
                    a_eff.update(|x| *x += 1);
                }
            });

            // The effect ran once on installation (observed A==0, then bumped
            // A to 1 — but the install-time write is enqueued, not yet
            // flushed). Drive the convergence with one flush.
            SignalRuntime::flush();

            // LOAD-BEARING: the ordered run log must be exactly the
            // monotonic series the self-retrigger produces. Each run reads
            // the just-incremented A and stops once it sees 3.
            assert_eq!(
                *runs.borrow(),
                vec![0, 1, 2, 3],
                "self-retriggering effect must re-run in monotonic order \
                 [0,1,2,3] (real ordered Vec) and then converge"
            );

            // The cell settled at 3 — the run that observed 3 did not write.
            assert_eq!(
                a.peek(),
                3,
                "A converged at 3 (the threshold run did not write)"
            );

            // A second flush with no new writes is a no-op: no extra runs.
            SignalRuntime::flush();
            assert_eq!(
                *runs.borrow(),
                vec![0, 1, 2, 3],
                "a no-op flush must not produce extra runs (idempotent flush)"
            );
        });
    });
}
