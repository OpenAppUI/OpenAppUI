//! SPEC — Flush, coalescing & cycles (exhaustive) — W-B1.
//!
//! **Gap closed (EXACT cap boundary — converge side).** The floor's cap
//! witnesses assert a LOOSE band (`runs <= 2 * CAP`), and the
//! self-retrigger ordering test stops at 3 — well under the cap. Neither
//! pins where the cap actually sits. This witness pins the
//! near-boundary CONVERGE: a self-retriggering effect that re-arms right
//! up to the cap STILL converges in one flush (does not trip), observing
//! the FULL ordered series.
//!
//! **Cap arithmetic (grounding).** `FLUSH_ITER_CAP = 8` (graph.rs:109).
//! `iter_count` resets to 0 at flush-top (graph.rs:339-341) and is bumped
//! THEN checked `> 8` per effect run (graph.rs:440-442) — so a single
//! computation may run on `iter_count` 1..=8 (8 runs) within one flush;
//! the 9th attempt (`iter_count == 9 > 8`) trips.
//!
//! The effect reads `a` and, while `a < 8`, writes `a + 1`. Trace with
//! `initial = 0`:
//!   - registration run: reads 0, 0<8 → writes a=1 (enqueued, not flushed)
//!   - flush (iter resets):
//!     iter=1 reads 1 → a=2
//!     iter=2 reads 2 → a=3
//!     ...
//!     iter=7 reads 7 → a=8
//!     iter=8 reads 8, 8<8 is FALSE → no write → CONVERGES at iter=8.
//!
//! So the flush body runs EXACTLY 8 times (`iter_count` hits the cap but
//! does NOT exceed it) and converges. The downstream-observed ordered
//! series across the flush is `[1, 2, 3, 4, 5, 6, 7, 8]`. The cell
//! settles at 8.
//!
//! **Band-aid-immunity (AP#15).** The observable is an ordered
//! `Rc<RefCell<Vec<i32>>>` the effect pushes its observed `a` into on each
//! run — a real ordered Vec. We assert the EXACT flush series
//! `[1,2,3,4,5,6,7,8]` AND that the flush returns WITHOUT panic (caught).
//! If the cap drifted to 7 the run observing 7 would trip and the flush
//! would panic → RED. If the cap drifted to 9+ the series would still be
//! `[1..=8]` here (it converges naturally at 8), so the trip-side witness
//! W-B2 is the complementary upper-bound pin.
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

/// W-B1 — a self-retriggering effect re-arming right up to the cap STILL
/// converges in one flush, observing the exact ordered series `[1..=8]`.
#[test]
fn cap_boundary_converges_at_cap() {
    let (flush_series, final_value, panicked) = on_main(|| {
        let scope = SignalScope::new();
        // Cloned OUT so the series survives even if the flush were to
        // unwind (it must NOT — converge side).
        let runs: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
        let runs_out = Rc::clone(&runs);

        let (final_value, panicked) = scope.run(|| {
            let a = Signal::new(0_i32);
            let spy = Rc::clone(&runs);
            let _eff = guarded_effect({
                let a = a.clone();
                move || {
                    let v = a.get();
                    spy.borrow_mut().push(v);
                    // Re-arm right up to the cap: writes on reads 1..7, the
                    // read of 8 does NOT write → converge at iter=8.
                    if v < 8 {
                        a.update(|x| *x += 1);
                    }
                }
            });

            // Drop the registration-run marker (observed 0).
            runs.borrow_mut().clear();

            let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                SignalRuntime::flush();
            }));
            (a.peek(), caught.is_err())
        });

        let series = runs_out.borrow().clone();
        (series, final_value, panicked)
    });

    // LOAD-BEARING (converge side): the flush did NOT trip the cap.
    assert!(
        !panicked,
        "W-B1 (LOAD-BEARING): a self-retrigger that re-arms right up to \
         the cap (8 runs, iter_count == FLUSH_ITER_CAP) MUST converge — \
         it must NOT panic. A cap drift DOWN to 7 would trip here. \
         Observed series: {flush_series:?}."
    );
    // LOAD-BEARING: the exact ordered series across the flush.
    assert_eq!(
        flush_series,
        vec![1, 2, 3, 4, 5, 6, 7, 8],
        "W-B1 (LOAD-BEARING): the flush-driven re-run series MUST be \
         exactly [1,2,3,4,5,6,7,8] — 8 runs, the surviving cap maximum. \
         Observed {flush_series:?}."
    );
    assert_eq!(
        final_value, 8,
        "W-B1: the cell MUST settle at 8 (the run observing 8 did not \
         write). Observed {final_value}."
    );
}
