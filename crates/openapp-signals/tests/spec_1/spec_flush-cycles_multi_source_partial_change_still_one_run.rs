//! SPEC — Flush, coalescing & cycles (exhaustive) — W-D2.
//!
//! **Gap closed (partial-subset fan-in coalescing).** Companion to W-D1.
//! W-D1 writes ALL deps; W-D2 pins that ANY non-empty SUBSET of changed
//! deps still coalesces to exactly one run, and the run count tracks the
//! number of FLUSHES (with ≥1 changed dep), NOT the number of changed
//! deps.
//!
//! **Property.** Same 3-source shared effect.
//!   - Frame 1: write only `x` (leave `y, z`) → flush → exactly ONE run.
//!   - Frame 2: write `y` AND `z` (no `x`) → flush → exactly ONE more run.
//! Mechanism: the effect's single dirty bool (graph.rs:223-228) is set by
//! whichever dep changed; the effects-drain runs it once per outer pass
//! (graph.rs:420-432).
//!
//! **Band-aid-immunity (AP#15).** Ordered `Rc<RefCell<Vec<(i32,i32,i32)>>>`
//! of observed tuples. After frame 1, `len == 1` with the partial-change
//! tuple; after frame 2, `len == 2` (grew by exactly one) with the next
//! tuple. Real ordered tuples, not a count.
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

/// W-D2 — a partial subset of changed deps coalesces to one run per flush;
/// run count tracks flushes-with-a-change, not changed-dep count.
#[test]
fn multi_source_partial_change_still_one_run() {
    let (after_frame1, after_frame2) = on_main(|| {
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
                    let t = (x.get(), y.get(), z.get());
                    spy.borrow_mut().push(t);
                }
            });
            log.borrow_mut().clear(); // drop registration run

            // Frame 1: write only x.
            x.set(7);
            SignalRuntime::flush();
            let f1 = log.borrow().clone();

            // Frame 2: write y AND z (no x).
            y.set(11);
            z.set(13);
            SignalRuntime::flush();
            let f2 = log.borrow().clone();

            (f1, f2)
        })
    });

    // Frame 1: a single changed dep → exactly one run with the partial tuple.
    assert_eq!(
        after_frame1,
        vec![(7, 0, 0)],
        "W-D2 (LOAD-BEARING): writing ONE of three deps then flushing MUST \
         run the shared effect exactly once observing (7,0,0). Observed \
         {after_frame1:?}."
    );
    // Frame 2: two changed deps in one flush → exactly ONE more run
    // (length grows by exactly 1, not 2).
    assert_eq!(
        after_frame2,
        vec![(7, 0, 0), (7, 11, 13)],
        "W-D2 (LOAD-BEARING): writing TWO deps in one frame then flushing \
         MUST add exactly ONE more run (total 2), observing (7,11,13). \
         The run count tracks flushes-with-a-change, NOT changed-dep \
         count. Observed {after_frame2:?}."
    );
}
