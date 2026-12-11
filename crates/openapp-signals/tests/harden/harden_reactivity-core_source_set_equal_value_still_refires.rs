//! HARDENING WITNESS — Reactivity core / G2: `Signal::set` of an EQUAL
//! value still re-fires directly-subscribed effects (no source-side
//! value memo), contrasted with the derived memo of G1.
//!
//! # Property
//!
//! The source write path has NO value-equality memo: `Signal::set`
//! (`src/signal.rs:257`) unconditionally re-boxes the value and calls
//! `Graph::enqueue_write` (`src/graph.rs:213-217`), which dirties every
//! subscriber regardless of whether the new value equals the old. So an
//! effect directly subscribed to `a` fires once per `set`, even for two
//! identical sets.
//!
//! By contrast, an effect subscribed to a *derived(a)* over the same two
//! identical sets fires only when the derived's value actually changes
//! — the memo lives on the derived path, not the source. This is the
//! asymmetry a model author must rely on (combines with G1).
//!
//! # Band-aid immunity (AP#15)
//!
//! Observables: an `Rc<Cell<u64>>` counter the *source-subscribed*
//! effect bumps (asserted == 2 after two equal sets) and a separate
//! `Rc<Cell<u64>>` the *derived-subscribed* effect bumps (asserted == 0
//! after two equal sets). Both are real effect-mutated cells, not return
//! values or flags. A control parity-changing write proves the
//! derived-side effect *can* fire.
//!
//! # Classification: GREEN-expected.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use openapp_signals::{derived, guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

#[test]
fn set_equal_value_refires_source_effect_but_not_derived_downstream() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let a = Signal::new(5_i32);

            // Effect A: subscribes the SOURCE directly.
            let src_fires = Rc::new(Cell::new(0_u64));
            let src_fires_eff = Rc::clone(&src_fires);
            let _eff_src = guarded_effect({
                let a = a.clone();
                move || {
                    let _ = a.get();
                    src_fires_eff.set(src_fires_eff.get() + 1);
                }
            });

            // A derived that maps `a` to a CONSTANT (so two equal `a`
            // sets, and even a *changing* `a`, never change the derived's
            // value as long as `a >= 0`). Effect B subscribes the derived.
            let clamped = derived({
                let a = a.clone();
                move || a.get().min(0)
            }); // always 0 for a>=0
            let der_fires = Rc::new(Cell::new(0_u64));
            let der_fires_eff = Rc::clone(&der_fires);
            let _eff_der = guarded_effect(move || {
                let _ = clamped.get();
                der_fires_eff.set(der_fires_eff.get() + 1);
            });

            // Drain registration runs, then reset both counters.
            SignalRuntime::flush();
            src_fires.set(0);
            der_fires.set(0);

            // ── Two IDENTICAL sets of the same value. ──
            a.set(5);
            SignalRuntime::flush();
            a.set(5);
            SignalRuntime::flush();

            // Source-subscribed effect: no source-side memo ⇒ fires once
            // PER set ⇒ exactly 2.
            assert_eq!(
                src_fires.get(),
                2,
                "G2: Signal::set has NO value-equality memo \
                 (signal.rs:257 + graph.rs:213 enqueue unconditionally); \
                 two identical a.set(5) writes must re-fire the \
                 source-subscribed effect twice, observed {}",
                src_fires.get()
            );

            // Derived-subscribed effect: derived value stayed 0 across
            // both equal sets ⇒ memo suppressed downstream ⇒ 0 fires.
            assert_eq!(
                der_fires.get(),
                0,
                "G2/G1 asymmetry: the derived's value never changed \
                 (min(5,0)=0 both times), so write_derived_memoized \
                 suppressed the downstream effect — it must NOT fire on \
                 equal source sets, observed {}",
                der_fires.get()
            );

            // ── CONTROL: a write that DOES change the derived's value
            //    must re-fire the derived-subscribed effect, proving the
            //    zero above isn't a dead effect. min(-3,0) = -3 ≠ 0. ──
            der_fires.set(0);
            a.set(-3);
            SignalRuntime::flush();
            assert_eq!(
                der_fires.get(),
                1,
                "control: a derived-value-changing write (a→-3, \
                 min(-3,0)=-3) must re-fire the derived-subscribed effect \
                 exactly once — proves the zero above is not a dead-effect \
                 artifact, observed {}",
                der_fires.get()
            );
        });
    });
}
