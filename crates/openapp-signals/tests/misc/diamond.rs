//! Diamond-convergence proptest (PLAN §8.2 #1).
//!
//! DAG: `A` writes; `B` and `C` are derived from `A`; `D` is derived from
//! both `B` and `C`. Across arbitrary write sequences on `A`, the effect
//! that watches `D` must fire **exactly once per A-changing write** —
//! never zero (missed update), never two (redundant fire). This is the
//! canonical correctness test for the topological flush + memoization
//! path.

use std::cell::Cell;
use std::rc::Rc;

use openapp_signals::*;
use proptest::prelude::*;

/// Run one diamond-convergence trial. Returns `(observed, expected,
/// final_d, final_a)` so the caller can `prop_assert_eq` outside the
/// signal scope (avoiding error-propagation across the `scope.run`
/// boundary, which is `FnOnce`).
fn diamond_trial(writes: &[i32]) -> (u64, u64, i32, i32) {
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

        let d_fires = Rc::new(Cell::new(0_u64));
        let d_fires_eff = Rc::clone(&d_fires);
        let _eff = guarded_effect({
            let d = d.clone();
            move || {
                let _ = d.get();
                d_fires_eff.set(d_fires_eff.get() + 1);
            }
        });

        // Effect's registration run already bumped the counter once;
        // reset so we count only flush-driven re-runs caused by writes.
        d_fires.set(0);

        let mut last = a.peek();
        let mut a_changes: u64 = 0;
        for v in writes {
            a.set(*v);
            SignalRuntime::flush();
            if *v != last {
                a_changes += 1;
            }
            last = *v;
        }

        let final_a = a.peek();
        (d_fires.get(), a_changes, d.peek(), final_a)
    })
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 64,
        ..ProptestConfig::default()
    })]

    #[test]
    fn diamond_convergence_proptest(
        writes in proptest::collection::vec(0_i32..100, 1..32),
    ) {
        let (observed, expected, final_d, final_a) =
            diamond_trial(&writes);

        // D fires exactly once per A-changing write — never zero, never
        // two (PLAN §8.2 #1's "exactly once" claim).
        prop_assert_eq!(
            observed,
            expected,
            "effect on D fired {} times for {} A-changing writes",
            observed,
            expected
        );

        // D's final value: D = b + c = (a+1) + (a*2) = 3a + 1.
        prop_assert_eq!(final_d, final_a * 3 + 1);
    }
}
