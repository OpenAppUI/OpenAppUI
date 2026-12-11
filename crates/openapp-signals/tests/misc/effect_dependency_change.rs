//! Effect-dependency-change proptest (PLAN §8.2 #5).
//!
//! Property: an effect that reads `[A, B]` re-runs when A or B is
//! written, but **does not re-run** when an unrelated signal `C` is
//! written — even 1000 times. The test generates a write log over the
//! three signals and asserts the effect's call count is exactly the
//! number of (A-or-B)-changing writes.
//!
//! This is the inverse of the diamond test — diamond verifies "exactly
//! once on a tracked change", this verifies "exactly zero on an untracked
//! change".

use std::cell::Cell;
use std::rc::Rc;

use openapp_signals::*;
use proptest::prelude::*;

/// One write in the test log: target + value.
#[derive(Clone, Debug)]
enum Write {
    A(i32),
    B(i32),
    C(i32),
}

fn arb_write() -> impl Strategy<Value = Write> {
    prop_oneof![
        (0_i32..100).prop_map(Write::A),
        (0_i32..100).prop_map(Write::B),
        (0_i32..100).prop_map(Write::C),
    ]
}

fn run_trial(writes: &[Write]) -> (u64, u64) {
    let scope = SignalScope::new();
    scope.run(|| {
        let a = Signal::new(0_i32);
        let b = Signal::new(0_i32);
        let c = Signal::new(0_i32);

        let calls = Rc::new(Cell::new(0_u64));
        let calls_eff = Rc::clone(&calls);
        let _eff = guarded_effect({
            let a = a.clone();
            let b = b.clone();
            move || {
                // Effect reads only A and B; C is untracked.
                let _ = a.get();
                let _ = b.get();
                calls_eff.set(calls_eff.get() + 1);
            }
        });

        // Effect's registration run already counted once; subtract.
        calls.set(0);

        // Property: the effect runs exactly once per write to a tracked
        // signal (A or B) and zero times for writes to the untracked
        // signal C. `Signal::set` does NOT memoize on equality —
        // user-issued writes always re-fire dependent effects (only
        // `derived` memoizes per ARCH §4.5:780). So the expected count
        // is "number of writes to tracked signals" regardless of
        // whether the value actually changed.
        let mut tracked_writes: u64 = 0;
        for w in writes {
            match w {
                Write::A(v) => {
                    a.set(*v);
                    SignalRuntime::flush();
                    tracked_writes += 1;
                }
                Write::B(v) => {
                    b.set(*v);
                    SignalRuntime::flush();
                    tracked_writes += 1;
                }
                Write::C(v) => {
                    c.set(*v);
                    SignalRuntime::flush();
                    // C is untracked — must not bump the effect.
                }
            }
        }
        (calls.get(), tracked_writes)
    })
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 64,
        ..ProptestConfig::default()
    })]

    #[test]
    fn effect_runs_only_on_tracked_change_proptest(
        writes in proptest::collection::vec(arb_write(), 1..40),
    ) {
        let (observed, expected) = run_trial(&writes);
        prop_assert_eq!(
            observed,
            expected,
            "effect ran {} times for {} tracked-signal-changing writes \
             (writes: {:?})",
            observed,
            expected,
            writes
        );
    }
}
