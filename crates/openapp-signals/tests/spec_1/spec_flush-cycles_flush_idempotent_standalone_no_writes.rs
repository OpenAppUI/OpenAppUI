//! SPEC — Flush, coalescing & cycles (exhaustive) — W-C1.
//!
//! **Gap closed (S7 idempotent flush, STANDALONE).** Idempotence is
//! documented (runtime.rs:142-144) but only ever asserted as a TAIL of
//! `harden_reentrancy-panic-safety_self_retriggering_effect_run_order`
//! (a 2nd flush adds no effect runs after a self-retrigger). There is no
//! dedicated standalone idempotence witness, and none with a
//! DERIVED-recompute spy. This is that witness.
//!
//! **Property.** After a fully-settled graph (signal + derived + effect,
//! one flush), repeated `flush()` calls with ZERO intervening writes fire
//! NOTHING — the derived does not recompute, the effect does not run.
//! Mechanism: the empty-queue early return at graph.rs:355-357 (dirty
//! drained + no dirty computation → Converged immediately).
//!
//! **Band-aid-immunity (AP#15).** TWO independent spies:
//!   - `derived_recomputes : Rc<Cell<u64>>` bumped inside the DERIVED
//!     closure on every recompute,
//!   - `effect_runs : Rc<Cell<u64>>` bumped inside the EFFECT body on
//!     every run.
//! After settle + clear, we call `flush()` THREE times and assert BOTH
//! counters stay 0. These are real recompute/run records, not a bool the
//! code flips or a `has_pending()` proxy.
//!
//! **Classification.** GREEN-coverage — pure tests-only addition; no src
//! change.
//!
//! **Harness.** Singleton-worker `on_main`; run with `-- --test-threads=1`.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use openapp_signals::{derived, guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// W-C1 — three back-to-back no-write `flush()` calls recompute no derived
/// and run no effect.
#[test]
fn flush_idempotent_standalone_no_writes() {
    let (derived_after, effect_after) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let a = Signal::new(0_i32);

            let derived_recomputes: Rc<Cell<u64>> = Rc::new(Cell::new(0));
            let effect_runs: Rc<Cell<u64>> = Rc::new(Cell::new(0));

            let d_spy = Rc::clone(&derived_recomputes);
            let d = derived({
                let a = a.clone();
                move || {
                    d_spy.set(d_spy.get() + 1);
                    a.get() * 2
                }
            });

            let e_spy = Rc::clone(&effect_runs);
            let _eff = guarded_effect(move || {
                e_spy.set(e_spy.get() + 1);
                // Subscribe to the derived's output so an idempotent flush
                // re-run would be observable here too.
                let _ = d.get();
            });

            // Settle the graph once.
            a.set(1);
            SignalRuntime::flush();

            // Clear the spies: we count ONLY the post-settle no-write
            // flushes below.
            derived_recomputes.set(0);
            effect_runs.set(0);

            // Three back-to-back flushes, ZERO intervening writes.
            SignalRuntime::flush();
            SignalRuntime::flush();
            SignalRuntime::flush();

            (derived_recomputes.get(), effect_runs.get())
        })
    });

    assert_eq!(
        derived_after, 0,
        "W-C1 (LOAD-BEARING): no-write flushes MUST NOT recompute the \
         derived (empty-queue early return, graph.rs:355-357). Observed \
         {derived_after} recomputes."
    );
    assert_eq!(
        effect_after, 0,
        "W-C1 (LOAD-BEARING): no-write flushes MUST NOT run the effect. \
         Observed {effect_after} runs."
    );
}
