//! SPEC WITNESS — Reactivity core / Gap B (W3): an effect's DYNAMIC
//! dependency set GROWS — a signal that was NOT read on the first run is
//! pulled INTO the dep set on a later re-run, and from then on its writes
//! re-fire the effect. Mirror of the G4 *shrink* witness
//! (`harden_reactivity-core_effect_dynamic_dep_shrink_unsubscribes.rs`).
//!
//! # Property
//!
//! `effect(|| if cond.get() { let _ = a.get(); })`, with `cond` starting
//! FALSE. On registration the effect reads ONLY `cond` — `a` is never
//! touched, so no `a → effect` edge exists. While cond is false, an
//! `a.set` must NOT re-fire (proves `a` is not yet a dep). Flip cond true:
//! the effect re-runs (cond is a dep), this run DOES read `a`, so
//! `record_read` (`src/graph.rs:206-214`, the add-path at `:210-212`)
//! must register the new `a → effect` subscriber edge. From then on, an
//! `a.set` must re-fire the effect exactly once.
//!
//! # Band-aid immunity (AP#15)
//!
//! The observable is an `Rc<Cell<u64>>` fire counter the effect bumps. The
//! contrast is load-bearing: BEFORE the flip, `a.set` yields ZERO fires
//! (the dep does not exist yet); AFTER the flip, `a.set` yields EXACTLY
//! ONE fire (the edge was grown). The pre-flip control rules out the
//! degenerate "the edge was always there" reading; the post-flip count
//! proves the grow-path actually wired the edge — not a flag the code
//! flips.
//!
//! # Classification: GREEN-coverage (no src change). Grow uses the same
//! `record_read` add-path that shrink's re-record relies on.
//!
//! Harness: singleton `on_main` worker; run with `-- --test-threads=1`.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

#[test]
fn effect_grows_dep_into_set_on_branch_flip() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let cond = Signal::new(false);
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

            // ── CONTROL (cond still false): `a` is NOT a dep yet, so
            //    a.set must NOT re-fire the effect. ──
            a.set(1);
            SignalRuntime::flush();
            assert_eq!(
                fires.get(),
                0,
                "control: while cond==false the effect never read `a`, so \
                 no a→effect edge exists; a.set(1) must NOT re-fire, \
                 observed {}",
                fires.get()
            );

            // ── Flip cond true. The effect re-runs (cond is a dep), and
            //    THIS run reads `a`, growing the dep set via record_read
            //    (graph.rs:210-212). ──
            cond.set(true);
            SignalRuntime::flush();
            assert_eq!(
                fires.get(),
                1,
                "the cond flip itself re-fires the effect once (cond is a \
                 tracked dep), observed {}",
                fires.get()
            );

            fires.set(0);

            // ── `a` is now a live dep. Writing it must re-fire exactly
            //    once — proves the grow-path wired the edge. ──
            a.set(99);
            SignalRuntime::flush();
            assert_eq!(
                fires.get(),
                1,
                "W3: after cond flipped true the effect re-ran and READ `a`, \
                 so record_read must have GROWN the a→effect subscriber \
                 edge. A subsequent a.set(99) must re-fire the effect \
                 exactly once — observed {} fire(s). Zero would mean the \
                 grow-path failed to subscribe the newly-read signal.",
                fires.get()
            );
        });
    });
}
