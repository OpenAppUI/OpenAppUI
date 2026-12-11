//! HARDENING WITNESS — Reactivity core / G3: glitch-freedom. The effect
//! watching the bottom of a diamond NEVER observes a torn
//! `b_new + c_old` intermediate value.
//!
//! # Property
//!
//! Diamond: `A → {B, C} → D`, with `B = a+1`, `C = a*2`,
//! `D = B + C = 3a+1`. An effect reads `D` and pushes each observed `D`
//! value into an ordered `Rc<RefCell<Vec<i32>>>`. The flush algorithm
//! runs ALL dirty derived to a fixed point BEFORE any effect
//! (`src/graph.rs:364-412` derived-to-fixpoint loop, then `:414-442`
//! effects), so the effect must see only consistent `3a+1` snapshots —
//! never a torn value where `B` already updated to `a_new+1` but `C`
//! still reads `a_old*2`.
//!
//! For `a: 0 → 7`: init D = 3·0+1 = 1, post-write D = 3·7+1 = 22. The
//! observed sequence must be exactly `[1, 22]`. A torn read would have
//! injected e.g. `B(8) + C(0) = 8` (B updated, C stale) — value 8 ∉
//! {3a+1 | a ∈ ℤ}. We assert no observed value is ever a torn one.
//!
//! # Band-aid immunity (AP#15)
//!
//! Observable is the ordered `Vec<i32>` of REAL `D` values the effect
//! read — not a fire count, not a flag. A torn intermediate would
//! manifest as an extra/inconsistent entry. We assert (a) the exact
//! sequence `[1, 22]` and (b) every entry satisfies `(v - 1) % 3 == 0`
//! (i.e. is a genuine `3a+1`), which directly rules out a torn `b+c`.
//!
//! # Classification: GREEN-expected.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{derived, guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

#[test]
fn diamond_effect_never_observes_torn_intermediate() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let a = Signal::new(0_i32);
            let b = derived({
                let a = a.clone();
                move || a.get() + 1
            });
            let c = derived({
                let a = a.clone();
                move || a.get() * 2
            });
            let d = derived(move || b.get() + c.get());

            // Ordered record of every D value the effect observes.
            let seen: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
            let seen_eff = Rc::clone(&seen);
            let _eff = guarded_effect(move || {
                let v = d.get();
                seen_eff.borrow_mut().push(v);
            });

            // The registration run recorded the init value (D = 1). Flush
            // any residual, then DO NOT reset — we want to assert the full
            // observed sequence including the init snapshot.
            SignalRuntime::flush();

            // Single A-changing write: 0 → 7.
            a.set(7);
            SignalRuntime::flush();

            let observed = seen.borrow().clone();

            // (a) Exact sequence: init 3·0+1=1, then 3·7+1=22. A torn read
            //     would insert an extra inconsistent entry between them.
            assert_eq!(
                observed,
                vec![1, 22],
                "G3: effect on D must observe exactly [init=1, final=22] \
                 with NO torn intermediate. flush runs derived to a fixed \
                 point (graph.rs:364-412) before effects (graph.rs:414), \
                 so D is always a coherent 3a+1. Observed: {:?}",
                observed
            );

            // (b) Glitch-freedom invariant: EVERY observed D is a genuine
            //     3a+1 (so (v-1) % 3 == 0). A torn b_new+c_old such as
            //     B(8)+C(0)=8 fails this — 8-1=7, 7 % 3 != 0.
            for (i, &v) in observed.iter().enumerate() {
                assert_eq!(
                    (v - 1).rem_euclid(3),
                    0,
                    "G3: observed D value #{i} = {v} is TORN — not of the \
                     form 3a+1. A glitch (b_new + c_old) leaked into the \
                     effect, violating glitch-freedom. Full sequence: {:?}",
                    observed
                );
            }
        });
    });
}
