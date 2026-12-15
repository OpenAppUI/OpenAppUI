//! HARDENING WITNESS — Reactivity core / G1: derived memoization
//! suppresses downstream when a recompute produces a PartialEq-EQUAL
//! value.
//!
//! # Property
//!
//! `n: Signal<i32>` starts at `2`. `even = derived(|| n.get() % 2 == 0)`
//! computes `true`. An effect reads `even` and pushes each observed
//! value into an ordered `Rc<RefCell<Vec<bool>>>`. After resetting the
//! recording vec, write `n.set(4); flush()`. The derived recomputes
//! `true → true` (still even). Because the value compared EQUAL, the
//! memoizing write-back path
//! (`src/signal.rs:455-483` — `write_derived_memoized`, the
//! `if *old == new_value { false }` branch at `:470`, reached from
//! `src/derived.rs:79`) must NOT enqueue the derived's output signal,
//! so the downstream effect must NOT re-fire.
//!
//! # Band-aid immunity (AP#15)
//!
//! The observable is an ordered `Vec<bool>` the effect actually mutates
//! — a REAL downstream-propagation witness. We assert the vec contains
//! exactly ZERO post-reset entries (the effect did not run again), NOT
//! a return value or a `has_pending` proxy. A control write that DOES
//! flip the parity (`n.set(5)`) is included to prove the effect *can*
//! re-fire — without it, a test that asserts "0 fires" could pass on a
//! broken effect that never fires at all.
//!
//! # Classification: GREEN-expected.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{derived, guarded_effect, Signal, SignalRuntime, SignalScope};

// ─── Singleton main-thread worker (process-global affinity OnceLock,
//     runtime.rs:44) — mirrors runtime.rs:869-916. ───

use openapp_test_worker::on_main;

#[test]
fn derived_equal_recompute_suppresses_downstream_effect() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let n = Signal::new(2_i32);
            let even = derived({
                let n = n.clone();
                move || n.get() % 2 == 0
            });

            // Ordered record of every value the effect observes for `even`.
            let observed: Rc<RefCell<Vec<bool>>> = Rc::new(RefCell::new(Vec::new()));
            let observed_eff = Rc::clone(&observed);
            let _eff = guarded_effect(move || {
                let v = even.get();
                observed_eff.borrow_mut().push(v);
            });

            // Effect's registration run pushed once (`true`). Flush any
            // residual work, then reset so we count only flush-driven
            // re-runs from here on.
            SignalRuntime::flush();
            observed.borrow_mut().clear();

            // ── EQUAL-VALUE write: 2 → 4. Both even ⇒ derived recomputes
            //    `true → true`. The memoizing write-back must suppress
            //    propagation, so the effect must NOT re-fire. ──
            n.set(4);
            SignalRuntime::flush();

            assert_eq!(
                *observed.borrow(),
                Vec::<bool>::new(),
                "G1: derived recomputed an EQUAL value (true→true after \
                 n:2→4); write_derived_memoized (signal.rs:470) must \
                 suppress the output-signal enqueue so the downstream \
                 effect does NOT re-fire. The effect-pushed Vec must stay \
                 empty post-reset, but it observed: {:?}",
                *observed.borrow()
            );

            // ── CONTROL: a parity-CHANGING write must re-fire the effect.
            //    This proves the witness can SEE a fire — a 0-fire assert
            //    is only meaningful if the effect is otherwise live. ──
            n.set(5); // 4 → 5: even flips true → false
            SignalRuntime::flush();
            assert_eq!(
                *observed.borrow(),
                vec![false],
                "control: a parity-changing write (n:4→5, even true→false) \
                 MUST re-fire the effect exactly once — proves the prior \
                 zero-fire assertion is not a dead-effect artifact"
            );
        });
    });
}
