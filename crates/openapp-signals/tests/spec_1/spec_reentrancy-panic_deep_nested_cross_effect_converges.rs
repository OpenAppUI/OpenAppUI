//! SPEC — Reentrancy & panic-safety — exhaustive — W-a.
//!
//! Property: a genuine multi-node A→B→A ping-pong converges within
//! `FLUSH_ITER_CAP` and produces a deterministic ordered run series.
//!
//! Effect A reads `x`, writes `y` (mirrors `x`); Effect B reads `y`, writes
//! `x` (advances `x` by one while below a threshold). Each write re-marks
//! the OTHER effect dirty, so the flush outer loop ping-pongs A↔B until `x`
//! reaches the threshold and B stops writing. This extends W4
//! (`harden_..._self_retriggering_effect_run_order`), which only
//! self-retriggers ONE effect — here the convergence + ordering of a real
//! cross-effect cascade is pinned.
//!
//! # Mechanism witnessed
//!
//! `run_computation` (graph.rs:452+) clones the closure `Rc` OUT of the
//! graph borrow and drops the borrow before invoking the body, so each
//! effect body's `.get()` / `.set()` take fresh, non-conflicting graph
//! borrows even while re-entered from inside `flush()`. The effect-loop in
//! `flush_graph` (graph.rs:419-448) collects dirty effects, clears each
//! dirty bit + bumps `iter_count` BEFORE running it, then loops back to
//! (2a) so a sibling effect re-marked dirty by the just-run effect is
//! picked up on the next outer-loop round. Convergence is bounded by
//! `FLUSH_ITER_CAP == 8` per computation (graph.rs:109).
//!
//! # Why this is band-aid-immune (AP#15)
//!
//! The observable is one ordered `Rc<RefCell<Vec<(&str, i32)>>>` spy into
//! which each effect pushes `(node_name, observed_value)` on EVERY run. The
//! assertion pins the exact ordered series AND the settled `x.peek()` /
//! `y.peek()` cell values — real ordered Vec + real cell reads, never a
//! count, bool, or `has_pending` proxy. A `catch_unwind` Ok around the
//! driving flush proves the cascade did NOT hit the cycle cap.
//!
//! # Classification expectation
//!
//! GREEN-coverage — the spec surface (re-entry-safe cross-effect cascade
//! converging under the cap) already exists; this exhaustively pins it. No
//! src/ change required.
//!
//! # Harness
//!
//! Singleton-worker `on_main` harness; `--test-threads=1`; own binary.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// A→B→A cross-effect ping-pong converges in deterministic order under the
/// flush iteration cap.
#[test]
fn deep_nested_cross_effect_ping_pong_converges_in_order() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let x = Signal::new(0_i32);
            let y = Signal::new(-1_i32);

            // Ordered spy: (node, value observed by that node this run).
            let spy: Rc<RefCell<Vec<(&'static str, i32)>>> = Rc::new(RefCell::new(Vec::new()));

            // Effect A: reads x, mirrors it into y. Pure transform — A never
            // advances x, so A on its own does not loop; it only re-runs
            // when B advances x.
            let x_a = x.clone();
            let y_a = y.clone();
            let spy_a = Rc::clone(&spy);
            let _ea = guarded_effect(move || {
                let vx = x_a.get();
                spy_a.borrow_mut().push(("A", vx));
                // Mirror x into y (only writes when it differs, but set
                // always enqueues; the ping-pong is bounded by B's guard).
                // PEEK-IN-SCOPE-OK: guard reads y's current value to avoid a redundant write; effect A subscribes to x only, peek must NOT add y as a dep
                if y_a.peek() != vx {
                    y_a.set(vx);
                }
            });

            // Effect B: reads y, advances x by one while below the
            // threshold. The advance re-marks A dirty (A reads x); A then
            // re-mirrors into y, re-marking B dirty. Bounded at x==3.
            let x_b = x.clone();
            let y_b = y.clone();
            let spy_b = Rc::clone(&spy);
            let _eb = guarded_effect(move || {
                let vy = y_b.get();
                spy_b.borrow_mut().push(("B", vy));
                if (0..3).contains(&vy) {
                    x_b.set(vy + 1);
                }
            });

            // Install runs already happened (A saw x==0, B saw y==-1). Drive
            // the cascade to convergence with one flush. It must NOT hit the
            // cycle cap.
            let flush = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                SignalRuntime::flush();
            }));
            assert!(
                flush.is_ok(),
                "the A→B→A cross-effect cascade must converge within \
                 FLUSH_ITER_CAP (graph.rs:109) — flush() must not panic at \
                 the cycle cap. Spy: {:?}",
                spy.borrow()
            );

            // LOAD-BEARING: the exact ordered run series of the ping-pong.
            //
            // `set` writes the cell SYNCHRONOUSLY (signal.rs:297) and only
            // defers the dirty-flush — so a later install-time read observes
            // the already-written cell, NOT the stale initializer. That is
            // why B's install run observes y==0 (A's install `set(0)` already
            // wrote the cell), never the -1 initializer.
            //
            // Install A: observes x==0 → set y=0 (cell written now, y enqueued).
            // Install B: observes y==0 (the just-written cell) → set x=1
            //            (cell written now, x enqueued).
            // Flush (2a): both x and y dirty. A reads x → re-marked; B reads
            //   y → re-marked.
            //   A runs: observes x==1 → set y=1.
            //   B runs: observes y==1 → set x=2.
            //   A runs: observes x==2 → set y=2.
            //   B runs: observes y==2 → set x=3.
            //   A runs: observes x==3 → set y=3.
            //   B runs: observes y==3 → guard `vy<3` false, STOP.
            assert_eq!(
                *spy.borrow(),
                vec![
                    ("A", 0),
                    ("B", 0),
                    ("A", 1),
                    ("B", 1),
                    ("A", 2),
                    ("B", 2),
                    ("A", 3),
                    ("B", 3),
                ],
                "the cross-effect ping-pong must produce exactly this ordered \
                 run series (real ordered Vec) and then converge"
            );

            // Settled cell values (real reads): the cascade stopped at x==3,
            // y==3.
            assert_eq!(
                x.peek(),
                3,
                "x converged at 3 (B's threshold run did not write)"
            );
            assert_eq!(y.peek(), 3, "y converged at 3 (mirror of x)");

            // A no-op flush produces no extra runs (idempotent quiescence).
            SignalRuntime::flush();
            assert_eq!(
                spy.borrow().len(),
                8,
                "a no-op flush must not produce extra cross-effect runs"
            );
        });
    });
}
