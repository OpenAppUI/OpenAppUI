//! HARDENING WITNESS — Reactivity core / G8: chained-derived memoization
//! halts a cascade early — when an intermediate derived recomputes an
//! EQUAL value, derived BELOW it and effects below those do NOT re-fire.
//!
//! # Property
//!
//! Chain: `n → b = derived(|| n.get().min(1)) → c = derived(|| b.get()*10)`,
//! with an effect on `c` pushing each observed `c` into an ordered
//! `Rc<RefCell<Vec<i32>>>`.
//!
//! Start `n = 1` ⇒ `b = min(1,1) = 1`, `c = 10`. Write `n.set(5)`:
//! `b` recomputes `min(5,1) = 1` — EQUAL to its prior value. The
//! memoizing write-back (`src/signal.rs:455-483`, `:470` equal branch,
//! from `src/derived.rs:79`) does NOT enqueue `b`'s output signal, so
//! `c` is never marked dirty, the derived-to-fixpoint loop
//! (`src/graph.rs:364-412`) sees no further dirty derived, and the
//! effect on `c` does NOT re-fire. The cascade stops at `b`.
//!
//! # Band-aid immunity (AP#15)
//!
//! Observable is the ordered `Vec<i32>` of REAL `c` values the effect
//! read. We assert it stays `[10]` (single registration-era entry) after
//! the cascade-halting write, NOT a fire count or a flag. A control write
//! that DOES change `b` (`n.set(-4)` ⇒ b = min(-4,1) = -4 ⇒ c = -40)
//! proves the chain can re-fire end-to-end.
//!
//! # Classification: GREEN-expected.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{derived, guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

#[test]
fn intermediate_derived_equal_recompute_halts_chain() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let n = Signal::new(1_i32);
            let b = derived({
                let n = n.clone();
                move || n.get().min(1)
            });
            let c = derived(move || b.get() * 10);

            let seen: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
            let seen_eff = Rc::clone(&seen);
            let _eff = guarded_effect(move || {
                let v = c.get();
                seen_eff.borrow_mut().push(v);
            });

            SignalRuntime::flush();
            // Registration-era: c = 10.
            assert_eq!(
                *seen.borrow(),
                vec![10],
                "registration: c = b*10 = min(1,1)*10 = 10"
            );

            // ── CASCADE-HALTING write: n 1 → 5. b recomputes
            //    min(5,1)=1 == prior ⇒ memo suppresses ⇒ c untouched ⇒
            //    effect on c must NOT re-fire. ──
            n.set(5);
            SignalRuntime::flush();
            assert_eq!(
                *seen.borrow(),
                vec![10],
                "G8: intermediate derived b recomputed an EQUAL value \
                 (min(5,1)=1), so write_derived_memoized halted the \
                 cascade — c was never re-marked dirty and the effect on c \
                 must NOT re-fire. The effect-pushed Vec must stay [10], \
                 observed: {:?}",
                *seen.borrow()
            );

            // ── CONTROL: a write that DOES change b must re-fire the whole
            //    chain end-to-end. n → -4 ⇒ b = min(-4,1) = -4 ⇒ c = -40. ──
            n.set(-4);
            SignalRuntime::flush();
            assert_eq!(
                *seen.borrow(),
                vec![10, -40],
                "control: a b-changing write (n→-4, b=min(-4,1)=-4, \
                 c=-40) must re-fire the chain end-to-end, appending -40 — \
                 proves the halt above is a real memo suppression, not a \
                 dead chain. Observed: {:?}",
                *seen.borrow()
            );
        });
    });
}
