//! SPEC — Flush, coalescing & cycles (exhaustive) — W-F2.
//!
//! **Gap probed (nested-flush no-double-fire — the strongest novel
//! probe).** Effect E1 (subscribed to `a`) writes `b` and then calls
//! `flush()` internally. The inner flush drains `b`'s subscriber E2.
//! When the OUTER flush resumes, does it observe a quiescent queue for
//! `b` — i.e. E2 fires EXACTLY ONCE total across the nested + outer
//! flush, not twice?
//!
//! **Mechanism (why it SHOULD be once).** The outer effects-drain
//! snapshots its `dirty_effects` set BEFORE running E1 (graph.rs:420-432);
//! the inner flush (invoked from E1's body) clears E2's dirty bit
//! (graph.rs:444) and runs it; when control returns to the outer loop it
//! re-enters at (2a) and re-snapshots (graph.rs:345/448) — by then E2's
//! dirty bit is clear, so it is NOT re-collected. Net: E2 runs once.
//!
//! **Classification.** RED-watch — LIKELY GREEN, but if E2 double-fires
//! that is a genuine nested-flush reentrancy ORDERING defect. Per HARD
//! RULE 1 the author/verify phases do NOT patch src/; a double-fire is
//! SURFACED + flagged (a Wire-phase scheduler-reentrancy change, touching
//! the snapshot/re-entry path graph.rs:420-448, would be substantial —
//! recommend leave-RED + flag). The witness is authored as a HARD
//! assertion (NOT `#[ignore]`) so the suite reports the true state today;
//! if the verify run shows a double-fire it must be downgraded to
//! `#[ignore]` + flagged rather than relaxed.
//!
//! **Band-aid-immunity (AP#15).** An ordered `Rc<RefCell<Vec<i32>>>` E2
//! pushes its observed `b` value into on each run. We assert E2 ran
//! EXACTLY ONCE total. A real ordered Vec, not a count flag.
//!
//! **Harness.** Singleton-worker `on_main`; run with `-- --test-threads=1`.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// W-F2 — E1 writes `b` then flushes internally; E2 (subscribed to `b`)
/// must fire exactly ONCE total across the nested + outer flush.
#[test]
fn nested_flush_inner_drains_outer_sees_quiescent() {
    let e2_runs = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let a = Signal::new(0_i32);
            let b = Signal::new(0_i32);

            // E2's run log — observes `b`.
            let e2_log: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
            let e2_spy = Rc::clone(&e2_log);
            let _e2 = guarded_effect({
                let b = b.clone();
                move || {
                    e2_spy.borrow_mut().push(b.get());
                }
            });

            // E1 subscribes to `a`; on run it writes `b` then flushes
            // internally (which should drain E2 once).
            let _e1 = guarded_effect({
                let a = a.clone();
                move || {
                    let _ = a.get();
                    // PEEK-IN-SCOPE-OK: reads b's current value to self-increment; E1 subscribes to `a`, not `b`, so peek must NOT add a dep
                    b.set(b.peek() + 1);
                    SignalRuntime::flush(); // nested flush — drains E2
                }
            });

            // Drop all registration-run records.
            e2_log.borrow_mut().clear();

            // Outer flush: E1 runs (re-armed by the write below), writes
            // `b`, nested-flushes E2; the outer loop then resumes.
            a.set(1);
            SignalRuntime::flush();

            e2_log.borrow().clone()
        })
    });

    assert_eq!(
        e2_runs.len(),
        1,
        "W-F2 (LOAD-BEARING): when E1 writes `b` and nested-flushes, E2 \
         (subscribed to `b`) MUST fire EXACTLY ONCE total across the \
         nested + outer flush — the outer drain must observe a quiescent \
         `b` queue on resume (graph.rs:420-448 re-snapshot). Observed {} \
         E2 runs: {e2_runs:?}. A double-fire is a real nested-flush \
         reentrancy ordering defect to SURFACE (do NOT patch src/ in \
         author/verify).",
        e2_runs.len()
    );
}
