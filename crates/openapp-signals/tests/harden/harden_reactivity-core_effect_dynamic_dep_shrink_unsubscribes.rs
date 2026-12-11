//! HARDENING WITNESS — Reactivity core / G4: an effect's DYNAMIC
//! dependency set shrinks correctly — a dep dropped on a re-run stops
//! re-firing the effect.
//!
//! # Property
//!
//! `effect(|| if cond.get() { let _ = a.get(); })` reads `a` only while
//! `cond` is true. On every re-run, `run_computation` clears the prior
//! dep set and unsubscribes each prior signal
//! (`src/graph.rs:484-494` — `std::mem::take(&mut deps)` then
//! `cell.subscribers.retain(|c| *c != comp)`), THEN re-records the reads
//! the new run performs (`record_read`, `src/graph.rs:201-210`). So once
//! `cond` is flipped false and the effect re-runs without reading `a`,
//! the `a → effect` subscriber edge must be severed: a subsequent
//! `a.set(...)` must NOT re-fire the effect.
//!
//! # Band-aid immunity (AP#15)
//!
//! Observable is an `Rc<Cell<u64>>` counter the effect bumps. We assert
//! a *control* `a.set` BEFORE the flip re-fires it (counter advances),
//! and ZERO additional fires after the dep is dropped. The control is
//! essential: a "0 fires" assert on a dead effect would pass trivially —
//! the before/after contrast proves the test can see fires and that the
//! unsubscribe (not effect death) is what stopped them.
//!
//! # Classification: GREEN-expected. A RED here surfaces a real
//! unsubscribe bug in run_computation (graph.rs:489-494).

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

#[test]
fn effect_dropped_dep_stops_refiring_after_shrink() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let cond = Signal::new(true);
            let a = Signal::new(0_i32);

            let fires = Rc::new(Cell::new(0_u64));
            let fires_eff = Rc::clone(&fires);
            let _eff = guarded_effect({
                let a = a.clone();
                let cond = cond.clone();
                move || {
                    // Reads `cond` ALWAYS; reads `a` ONLY while cond is true.
                    if cond.get() {
                        let _ = a.get();
                    }
                    fires_eff.set(fires_eff.get() + 1);
                }
            });

            SignalRuntime::flush();
            fires.set(0);

            // ── CONTROL (cond still true): writing `a` MUST re-fire the
            //    effect, proving `a` is currently a tracked dep. ──
            a.set(1);
            SignalRuntime::flush();
            assert_eq!(
                fires.get(),
                1,
                "control: while cond==true, a.set must re-fire the effect \
                 once (a is a tracked dep), observed {}",
                fires.get()
            );

            // ── Flip cond false. The effect re-runs (cond is a dep), this
            //    run does NOT read `a`, so run_computation must unsubscribe
            //    the a→effect edge (graph.rs:489-494). ──
            cond.set(false);
            SignalRuntime::flush();
            // This flip itself re-fired the effect once (cond changed).
            assert_eq!(
                fires.get(),
                2,
                "the cond flip itself re-fires the effect once (cond is a \
                 tracked dep), observed {}",
                fires.get()
            );

            // Reset the counter to isolate the post-shrink behavior.
            fires.set(0);

            // ── `a` is no longer in the effect's dep set. Writing it must
            //    NOT re-fire the effect. ──
            a.set(99);
            SignalRuntime::flush();
            assert_eq!(
                fires.get(),
                0,
                "G4: after cond flipped false the effect re-ran without \
                 reading `a`, so run_computation must have severed the \
                 a→effect subscriber edge (graph.rs:489-494). A subsequent \
                 a.set(99) must NOT re-fire the effect — observed {} fire(s), \
                 indicating the dropped dependency was NOT unsubscribed.",
                fires.get()
            );

            // ── SANITY: cond is still tracked even after the shrink —
            //    flipping it back true must re-fire (and re-subscribe a). ──
            cond.set(true);
            SignalRuntime::flush();
            assert_eq!(
                fires.get(),
                1,
                "sanity: cond stayed a tracked dep through the shrink; \
                 flipping it true must re-fire the effect once, observed {}",
                fires.get()
            );
        });
    });
}
