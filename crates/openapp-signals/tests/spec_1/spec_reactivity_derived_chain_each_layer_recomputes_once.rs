//! SPEC WITNESS — Reactivity core / Gap A (W2): on the same depth-5
//! derived chain, EACH layer recomputes exactly once per `a.set` + flush.
//!
//! # Property
//!
//! The chain `a → d1 → … → d5` (same affine shape as W1). Every derived
//! closure bumps a per-layer `Rc<Cell<u64>>` recompute counter on each
//! invocation. After ONE `a.set` followed by ONE `flush`, the delta on
//! every layer's counter must be exactly 1 — the derived-to-fixpoint loop
//! (`src/graph.rs:371-417`) re-runs each dirty derived once, never twice
//! (no redundant churn), never zero (no missed layer).
//!
//! # Band-aid immunity (AP#15)
//!
//! The observable is five independent `Cell<u64>` counters, each bumped
//! from INSIDE the corresponding derived's user closure — i.e. they count
//! REAL closure invocations, not a __runtime-internal bool or a return
//! value. We snapshot the counters before the write and assert the delta
//! is exactly 1 per layer. A coalescing bug (a layer recomputing twice)
//! or a missed-propagation bug (a layer recomputing zero times) both
//! surface as a non-1 delta.
//!
//! # Classification: GREEN-coverage (no src change).
//!
//! Harness: singleton `on_main` worker; run with `-- --test-threads=1`.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use openapp_signals::{derived, guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

#[test]
fn each_chain_layer_recomputes_exactly_once_per_write() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let a = Signal::new(0_i32);

            let c1 = Rc::new(Cell::new(0_u64));
            let c2 = Rc::new(Cell::new(0_u64));
            let c3 = Rc::new(Cell::new(0_u64));
            let c4 = Rc::new(Cell::new(0_u64));
            let c5 = Rc::new(Cell::new(0_u64));

            let d1 = {
                let c = Rc::clone(&c1);
                derived({
                    let a = a.clone();
                    move || {
                        c.set(c.get() + 1);
                        a.get() + 1
                    }
                })
            };
            let d2 = {
                let c = Rc::clone(&c2);
                derived(move || {
                    c.set(c.get() + 1);
                    d1.get() * 2
                })
            };
            let d3 = {
                let c = Rc::clone(&c3);
                derived(move || {
                    c.set(c.get() + 1);
                    d2.get() + 3
                })
            };
            let d4 = {
                let c = Rc::clone(&c4);
                derived(move || {
                    c.set(c.get() + 1);
                    d3.get() * 2
                })
            };
            let d5 = {
                let c = Rc::clone(&c5);
                derived(move || {
                    c.set(c.get() + 1);
                    d4.get() + 5
                })
            };

            // An effect anchors the chain so the tail is actually demanded.
            let _eff = guarded_effect(move || {
                let _ = d5.get();
            });

            SignalRuntime::flush();

            // Snapshot the per-layer counters AFTER registration settles.
            let before = [c1.get(), c2.get(), c3.get(), c4.get(), c5.get()];

            // ── One write + one flush. ──
            a.set(42);
            SignalRuntime::flush();

            let after = [c1.get(), c2.get(), c3.get(), c4.get(), c5.get()];

            for (layer, (b, a_)) in before.iter().zip(after.iter()).enumerate() {
                let delta = a_ - b;
                assert_eq!(
                    delta,
                    1,
                    "W2: derived layer d{} must recompute EXACTLY once per \
                     a.set+flush (delta==1); observed delta {} (before {}, \
                     after {}). A delta of 2 is redundant churn; 0 is a \
                     missed propagation.",
                    layer + 1,
                    delta,
                    b,
                    a_
                );
            }
        });
    });
}
