//! SPEC WITNESS — Reactivity core / Gap A (W1): a depth-N (N=5) derived
//! chain `a → d1 → … → d5` propagates a single `a.set` to a correct tail
//! value, and a control write moves the tail again.
//!
//! # Property
//!
//! Build `a` then five stacked deriveds, each a pure affine function of
//! the layer below:
//!
//! ```text
//!   d1 = a  + 1
//!   d2 = d1 * 2
//!   d3 = d2 + 3
//!   d4 = d3 * 2
//!   d5 = d4 + 5
//! ```
//!
//! Closed form for the tail: `f(a) = (((( a+1 )*2 )+3 )*2 )+5
//!                                  = 4*a + 4 + 6 + 5 = 4*a + 15`.
//!
//! An effect on `d5` records every observed tail value into an ordered
//! `Rc<RefCell<Vec<i32>>>`. One `a.set(v1)` must propagate end-to-end
//! through all five layers (the derived-to-fixpoint loop,
//! `src/graph.rs:371-417`) and the effect must observe exactly the
//! closed-form tail `f(v1)`. A control `a.set(v2)` must move it again to
//! `f(v2)`.
//!
//! # Band-aid immunity (AP#15)
//!
//! The observable is the ordered `Vec<i32>` of REAL tail values the
//! effect read — and each entry is checked against the independently
//! computed closed form `4*a + 15`, not against any value the production
//! code returns or a fire-count proxy. A code path that propagated a
//! stale/torn intermediate would surface as a tail value that does not
//! satisfy `f(a)`.
//!
//! # Classification: GREEN-coverage (no src change). The
//! derived-to-fixpoint flush already drives an N-deep chain to a
//! converged tail.
//!
//! Harness: singleton `on_main` worker; run with `-- --test-threads=1`.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{derived, guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// Closed form for the 5-layer affine chain tail.
fn tail_closed_form(a: i32) -> i32 {
    4 * a + 15
}

#[test]
fn depth_five_derived_chain_propagates_to_correct_tail() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let a = Signal::new(0_i32);
            let d1 = derived({
                let a = a.clone();
                move || a.get() + 1
            });
            let d2 = derived(move || d1.get() * 2);
            let d3 = derived(move || d2.get() + 3);
            let d4 = derived(move || d3.get() * 2);
            let d5 = derived(move || d4.get() + 5);

            let seen: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
            let seen_eff = Rc::clone(&seen);
            let _eff = guarded_effect({
                let d5 = d5.clone();
                move || {
                    seen_eff.borrow_mut().push(d5.get());
                }
            });

            SignalRuntime::flush();
            // Registration-era tail: f(0) = 15.
            assert_eq!(
                *seen.borrow(),
                vec![tail_closed_form(0)],
                "registration: tail d5 must be the closed-form f(0)=15"
            );

            // ── One write propagates through all five layers. ──
            a.set(7);
            SignalRuntime::flush();
            assert_eq!(
                *seen.borrow(),
                vec![tail_closed_form(0), tail_closed_form(7)],
                "W1: a single a.set(7) must propagate end-to-end through the \
                 5-deep derived chain and the effect must observe the \
                 closed-form tail f(7)={}; observed {:?}",
                tail_closed_form(7),
                *seen.borrow()
            );

            // ── Control write moves the tail again. ──
            a.set(-3);
            SignalRuntime::flush();
            assert_eq!(
                *seen.borrow(),
                vec![
                    tail_closed_form(0),
                    tail_closed_form(7),
                    tail_closed_form(-3)
                ],
                "control: a.set(-3) must move the tail to f(-3)={}; each \
                 observed value must satisfy the affine closed form (no \
                 torn intermediate); observed {:?}",
                tail_closed_form(-3),
                *seen.borrow()
            );

            // Final peek confirms convergence independent of the effect log.
            assert_eq!(
                d5.peek(),
                tail_closed_form(-3),
                "final d5.peek() must equal f(-3)={}",
                tail_closed_form(-3)
            );
        });
    });
}
