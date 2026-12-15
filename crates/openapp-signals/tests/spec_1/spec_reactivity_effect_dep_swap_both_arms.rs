//! SPEC WITNESS — Reactivity core / Gap C (W4): a conditional effect
//! `if cond {a} else {b}` swaps its dependency edge set BOTH directions in
//! a single re-run — flipping `cond` unsubscribes the old arm AND
//! subscribes the new arm at once.
//!
//! # Property
//!
//! `effect(|| if cond.get() { a.get() } else { b.get() })`. On each
//! re-run, `run_computation` first clears the prior dep set (unsubscribing
//! every prior signal — `src/graph.rs:494-499`), then re-records the reads
//! the new run performs (`record_read`, `src/graph.rs:206-214`). So one
//! `cond` flip both severs the old-arm edge and grows the new-arm edge in
//! the SAME re-execution.
//!
//! With `cond` starting TRUE, the effect reads `a` only. Flip `cond`
//! false → after the re-run the effect reads `b` only: `a.set` must go
//! silent AND `b.set` must now fire. The reverse flip restores the `a`
//! edge and silences `b`.
//!
//! # Band-aid immunity (AP#15)
//!
//! Two independent `Rc<Cell<u64>>` fire counters distinguish which arm is
//! live: we bump the SAME single counter from the effect (so we count
//! re-fires) but key each phase's expectation on which source write was
//! performed. Concretely we record fires-per-source by writing only one
//! source at a time and reading the shared counter delta. Pre-flip: only
//! `a` writes fire; `b` writes are silent. Post-flip: only `b` writes
//! fire; `a` writes are silent. The both-ways assertion (old arm goes
//! silent in the same step the new arm wakes) is what a one-directional
//! grow/shrink test cannot catch.
//!
//! # Classification: GREEN-coverage (no src change).
//!
//! Harness: singleton `on_main` worker; run with `-- --test-threads=1`.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

#[test]
fn conditional_effect_swaps_dep_arms_both_ways() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let cond = Signal::new(true);
            let a = Signal::new(0_i32);
            let b = Signal::new(0_i32);

            let fires = Rc::new(Cell::new(0_u64));
            let fires_eff = Rc::clone(&fires);
            let _eff = guarded_effect({
                let a = a.clone();
                let b = b.clone();
                let cond = cond.clone();
                move || {
                    if cond.get() {
                        let _ = a.get();
                    } else {
                        let _ = b.get();
                    }
                    fires_eff.set(fires_eff.get() + 1);
                }
            });

            SignalRuntime::flush();
            fires.set(0);

            // ── PHASE 1 (cond==true): `a` is live, `b` is not. ──
            a.set(1);
            SignalRuntime::flush();
            assert_eq!(
                fires.get(),
                1,
                "phase1: cond==true ⇒ a is the live arm; a.set must re-fire \
                 once, observed {}",
                fires.get()
            );
            fires.set(0);

            b.set(1);
            SignalRuntime::flush();
            assert_eq!(
                fires.get(),
                0,
                "phase1: cond==true ⇒ b arm is NOT read; b.set must be \
                 silent, observed {}",
                fires.get()
            );
            fires.set(0);

            // ── Flip cond false. ONE re-run severs the a-edge AND grows
            //    the b-edge (graph.rs:494-499 clear, then :210-212 record). ──
            cond.set(false);
            SignalRuntime::flush();
            assert_eq!(
                fires.get(),
                1,
                "the cond flip re-fires the effect once (cond is a dep), \
                 observed {}",
                fires.get()
            );
            fires.set(0);

            // ── PHASE 2 (cond==false): the swap must have made `b` live
            //    and `a` silent IN THE SAME re-run. ──
            a.set(2);
            SignalRuntime::flush();
            assert_eq!(
                fires.get(),
                0,
                "W4 (sever): after the flip the OLD arm `a` must be \
                 unsubscribed; a.set must be silent, observed {}",
                fires.get()
            );
            fires.set(0);

            b.set(2);
            SignalRuntime::flush();
            assert_eq!(
                fires.get(),
                1,
                "W4 (grow): after the flip the NEW arm `b` must be \
                 subscribed; b.set must re-fire once, observed {}",
                fires.get()
            );
            fires.set(0);

            // ── Reverse flip restores `a`, silences `b` — both ways. ──
            cond.set(true);
            SignalRuntime::flush();
            fires.set(0);

            b.set(3);
            SignalRuntime::flush();
            assert_eq!(
                fires.get(),
                0,
                "W4 (reverse sever): flipping back to cond==true must \
                 unsubscribe `b`; b.set must be silent, observed {}",
                fires.get()
            );
            fires.set(0);

            a.set(3);
            SignalRuntime::flush();
            assert_eq!(
                fires.get(),
                1,
                "W4 (reverse grow): flipping back to cond==true must \
                 re-subscribe `a`; a.set must re-fire once, observed {}",
                fires.get()
            );
        });
    });
}
