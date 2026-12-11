//! SPEC — Flush, coalescing & cycles (exhaustive) — W-D1.
//!
//! **Gap closed (multi-source fan-in coalescing — the headline gap).**
//! Every coalescing witness in the floor is ONE source → ONE subscriber
//! (`coalesce_n_writes_one_notify`, `derived_coalesces_m_mutations`, …).
//! The canonical fan-in shape — one effect subscribed to MULTIPLE distinct
//! signals — is untested. This witness pins it.
//!
//! **Property.** One effect subscribes to THREE distinct signals
//! `x, y, z`. Writing all three (each possibly multiple times) before a
//! single `flush()` produces EXACTLY ONE effect run — not one-per-changed-
//! dep, not one-per-write. Mechanism: each write marks the shared effect's
//! single `dirty` bool (graph.rs:223-228); the effects-drain collects each
//! dirty effect ONCE per outer pass (graph.rs:420-432) and clears the bit
//! before running it (graph.rs:444).
//!
//! **Band-aid-immunity (AP#15).** The observable is an ordered
//! `Rc<RefCell<Vec<(i32,i32,i32)>>>` the effect pushes its read
//! `(x, y, z)` tuple into. We assert `len() == 1` (exactly one run) AND
//! the single entry is the FINAL written tuple (coalescing reads the
//! latest values, not an intermediate). A real ordered Vec of tuples, not
//! a count or bool.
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

/// W-D1 — three distinct sources into one shared effect; many writes
/// before one flush coalesce to exactly ONE run observing the final tuple.
#[test]
fn multi_source_one_shared_effect_one_run() {
    let log = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let x = Signal::new(0_i32);
            let y = Signal::new(0_i32);
            let z = Signal::new(0_i32);

            let log: Rc<RefCell<Vec<(i32, i32, i32)>>> = Rc::new(RefCell::new(Vec::new()));
            let spy = Rc::clone(&log);
            let _eff = guarded_effect({
                let x = x.clone();
                let y = y.clone();
                let z = z.clone();
                move || {
                    // Reads all three → subscribes to all three.
                    let t = (x.get(), y.get(), z.get());
                    spy.borrow_mut().push(t);
                }
            });

            // Drop the registration run.
            log.borrow_mut().clear();

            // Many writes across all three sources in ONE frame, NO flush
            // between. Includes repeats so we also prove it isn't
            // one-per-write.
            x.set(1);
            y.set(10);
            z.set(100);
            x.set(2);
            y.set(20);
            z.set(200);
            x.set(3); // final x
            y.set(30); // final y
            z.set(300); // final z

            // ONE flush for the whole frame.
            SignalRuntime::flush();

            log.borrow().clone()
        })
    });

    assert_eq!(
        log.len(),
        1,
        "W-D1 (LOAD-BEARING): a shared effect subscribed to 3 sources MUST \
         run EXACTLY ONCE per flush regardless of how many of its deps \
         changed or how many writes landed — fan-in coalescing. Observed \
         {} runs: {log:?}.",
        log.len()
    );
    assert_eq!(
        log[0],
        (3, 30, 300),
        "W-D1 (LOAD-BEARING): the single coalesced run MUST observe the \
         FINAL written tuple (3, 30, 300), not an intermediate. Observed \
         {:?}.",
        log[0]
    );
}
