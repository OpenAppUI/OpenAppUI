//! HARDEN — Flush, coalescing & dependency cycles — Witness W6.
//!
//! **GAP-D (H3): whole-graph `has_pending` hazard unpinned.**
//! `SignalRuntime::has_pending` (`runtime.rs:198-206`) ORs over the WHOLE
//! graph: `pending_paint || !dirty_signals.is_empty() ||
//! computations.iter().any(|c| c.dirty)`. It is NOT model-scoped — activity
//! on a signal the model does not care about flips it `true`. A model
//! author must therefore NOT gate its per-model tick on `has_pending()`.
//! `seam_d8` pins only the false→true→false lifecycle, never the
//! cross-contamination property.
//!
//! **Property pinned.** With model-relevant signal A quiescent, writing an
//! UNRELATED signal B (no flush) flips `has_pending()` to `true` even
//! though A had no write; a flush clears it back to `false`.
//!
//! **Legitimacy of asserting on `has_pending` (AP#15 carve-out).** This is
//! the ONE witness where `has_pending` is the legitimate observable
//! because it IS the surface under test (the documented hazard), NOT a
//! stand-in for hidden state. The contamination — B's write flipping the
//! GLOBAL flag while A is quiescent — is the real observable. To make the
//! observable unambiguous we corroborate with a real spy: an effect on A
//! pushes into an ordered `Rc<RefCell<Vec<i32>>>` and is shown to NOT run
//! across B's write (A truly is quiescent), so the `true` from
//! `has_pending` provably comes from B, not A.
//!
//! **State-leak caution.** `dirty_signals` is process-global per thread
//! and the worker thread persists across tests; we drain with a `flush()`
//! at the top before asserting the `false` baseline.
//!
//! **Harness.** Singleton-worker mirror (`runtime.rs:869-916`); run with
//! `-- --test-threads=1`.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// W6 — `has_pending()` is whole-graph: an unrelated signal's write flips
/// it true while the model-relevant signal stays quiescent.
#[test]
fn has_pending_is_whole_graph_not_model_scoped() {
    on_main(|| {
        // Drain any cross-test residue from the persistent worker thread
        // before measuring the baseline.
        SignalRuntime::flush();

        let scope = SignalScope::new();

        let a_runs: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));

        scope.run(|| {
            // Model-relevant signal A, with an effect that records every
            // run — the corroborating quiescence witness.
            let a = Signal::new(10_i32);
            let a_spy = Rc::clone(&a_runs);
            let _eff_a = guarded_effect(move || {
                let v = a.get();
                a_spy.borrow_mut().push(v);
            });

            // Unrelated signal B — the model does NOT care about it.
            let b = Signal::new(0_i32);

            // Drain the registration runs + settle the graph.
            SignalRuntime::flush();
            a_runs.borrow_mut().clear();

            // Baseline: graph fully quiescent.
            assert!(
                !SignalRuntime::has_pending(),
                "W6 baseline: after a flush with no outstanding writes, \
                 has_pending() MUST be false."
            );

            // Write the UNRELATED signal B — NO flush.
            b.set(99);

            // Contamination (LOAD-BEARING): has_pending() is now true even
            // though A had no write. This is the whole-graph hazard — a
            // model gating on has_pending() would see "work pending" for
            // a signal it does not care about.
            assert!(
                SignalRuntime::has_pending(),
                "W6 contamination (LOAD-BEARING): writing the UNRELATED \
                 signal B (no flush) MUST flip the WHOLE-GRAPH \
                 has_pending() to true. If this stayed false, \
                 has_pending() would be (wrongly) model-scoped — and the \
                 documented hazard would not exist. (runtime.rs:202-204 \
                 ORs over the entire dirty_signals queue.)"
            );

            // Corroboration (AP#15): A's effect did NOT run across B's
            // write — A genuinely is quiescent, so the `true` above
            // provably comes from B, not from stray A activity.
            assert!(
                a_runs.borrow().is_empty(),
                "W6 corroboration: the model-relevant signal A's effect \
                 MUST NOT have run while only B was written — confirming \
                 the has_pending() truth comes from the unrelated B. \
                 Observed A runs: {:?}.",
                a_runs.borrow()
            );

            // A flush drains B and returns the global flag to false.
            SignalRuntime::flush();
            assert!(
                !SignalRuntime::has_pending(),
                "W6: a flush drains the unrelated B write and clears the \
                 global has_pending() flag back to false."
            );
        });
    });
}
