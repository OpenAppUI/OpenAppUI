//! HARDEN — Flush, coalescing & dependency cycles — Witness W8.
//!
//! **GAP-E: intra-flush effect cascade convergence unpinned.** An effect
//! that writes a DIFFERENT signal during a flush must have that downstream
//! write picked up and converged WITHIN the SAME `flush()` call. The
//! `flush_graph` outer `loop` (`graph.rs:340`, "Loop back to (2a)" at
//! `graph.rs:443`) re-drains signals written by effects, so a 2-hop effect
//! cascade (E1 writes B, E2 reads B) should leave the graph quiescent in
//! one flush call.
//!
//! **Property pinned.** `E1` reads A and writes `B = A + 1`; `E2` reads B
//! and records it. After `a.set(x)` + a SINGLE `flush()`:
//! - E2's ordered spy got exactly ONE new entry == `x + 1` (the
//!   propagated value), AND
//! - `has_pending() == false` (converged in ONE flush — no second flush
//!   needed).
//!
//! **Band-aid-immunity (AP#15).** The spy entry (an
//! `Rc<RefCell<Vec<i32>>>` E2 pushes the propagated value into) is the
//! load-bearing observable. The `has_pending() == false` is a
//! corroborating convergence check (and here `has_pending` IS legitimately
//! a convergence-surface read, not a stand-in for the cascade value).
//!
//! **Classification: GREEN, watch for RED.** If effect→effect propagation
//! within one flush were NOT guaranteed (E2 needing a second flush to see
//! E1's write), E2's spy would be EMPTY after the single flush and/or
//! `has_pending()` would be true — a real ordering bug. The re-drain
//! condition (`graph.rs:346-352`) re-enters the outer loop after effects
//! run, so it should converge; a RED here means the re-drain missed the
//! effect-written signal. Repro is this test; do NOT fix src/ per HARD
//! RULE 1.
//!
//! **Harness.** Singleton-worker mirror (`runtime.rs:869-916`); run with
//! `-- --test-threads=1`.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// W8 — an effect's write to a different signal converges in ONE flush;
/// the 2-hop downstream effect fires within the same flush.
#[test]
fn effect_write_to_other_signal_converges_in_one_flush() {
    on_main(|| {
        let scope = SignalScope::new();

        let e2_observed: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));

        scope.run(|| {
            let a = Signal::new(0_i32);
            let b = Signal::new(0_i32);

            // E1: reads A, writes B = A + 1.
            let _e1 = guarded_effect({
                let a = a.clone();
                let b = b.clone();
                move || {
                    let av = a.get();
                    b.set(av + 1);
                }
            });

            // E2: reads B, records the propagated value.
            let e2_spy = Rc::clone(&e2_observed);
            let _e2 = guarded_effect({
                let b = b.clone();
                move || {
                    let bv = b.get();
                    e2_spy.borrow_mut().push(bv);
                }
            });

            // Settle the registration runs, then clear so the asserted
            // sequence is the single-flush cascade only.
            SignalRuntime::flush();
            e2_observed.borrow_mut().clear();

            // ONE write to A, ONE flush. E1 must run (A changed), write B;
            // E2 must then run within the SAME flush observing B = A + 1.
            a.set(41);
            SignalRuntime::flush();

            // LOAD-BEARING: E2 fired exactly once within the single flush
            // and observed the propagated value 42.
            assert_eq!(
                *e2_observed.borrow(),
                vec![42],
                "W8 intra-flush cascade (LOAD-BEARING): a 2-hop effect \
                 cascade (E1 writes B, E2 reads B) MUST converge within \
                 ONE flush() — E2 fires exactly once observing the \
                 propagated value 42 (= 41 + 1). An EMPTY sequence here \
                 means E1's write to B was NOT re-drained within the same \
                 flush (graph.rs:443 outer-loop re-entry missed the \
                 effect-written signal) — a real intra-flush ordering bug \
                 to SURFACE. Observed: {:?}.",
                e2_observed.borrow()
            );

            // Corroborating convergence: no second flush was needed.
            assert!(
                !SignalRuntime::has_pending(),
                "W8 convergence: after the single flush the graph MUST be \
                 quiescent (has_pending() == false) — the effect-written \
                 downstream signal was fully drained in one flush call. A \
                 true here would mean B's write is still pending, \
                 requiring a second flush."
            );

            // Settled cell value of B matches the propagation.
            assert_eq!(
                b.peek(),
                42,
                "W8: signal B's settled value MUST be the propagated \
                 A + 1 = 42."
            );
        });
    });
}
