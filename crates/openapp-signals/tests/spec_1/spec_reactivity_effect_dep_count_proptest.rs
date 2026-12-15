//! SPEC WITNESS — Reactivity core / Gap J + W11 (proptest): across
//! ARBITRARY on/off branch sequences over the `{a, b}` dep arms, the
//! effect's LIVE dependency set always equals the set of signals its most
//! recent run actually read. The dynamic dep-tracking
//! (`run_computation` clear+re-record, `src/graph.rs:489-499` + `:206-214`)
//! must converge to exactly the current reads after every flip — no stale
//! edges (false re-fires), no missing edges (dropped updates).
//!
//! # Property
//!
//! An effect reads two value signals conditionally, gated by two boolean
//! control signals it ALSO reads (so a flip re-runs the effect):
//!
//! ```text
//!   effect(|| {
//!       if use_a.get() { let _ = a.get(); }
//!       if use_b.get() { let _ = b.get(); }
//!   })
//! ```
//!
//! After any flip of `use_a` / `use_b` and a flush, the model predicts the
//! live arm set from the last `(use_a, use_b)` state. We then probe each
//! value arm: writing `a` re-fires the effect IFF `use_a` is currently
//! true; writing `b` re-fires IFF `use_b` is currently true.
//!
//! # Band-aid immunity (AP#15)
//!
//! The observable is an `Rc<Cell<u64>>` fire counter the effect bumps. For
//! each probe we reset the counter, write ONE value arm, flush, and assert
//! the fire delta is exactly `1` when the model says that arm is live and
//! exactly `0` when it is not. The model `(use_a, use_b)` is computed in
//! the TEST from the scripted flips — independent of any runtime state —
//! so a stale/missing edge surfaces as a fire-delta that disagrees with
//! the model. This is a real fire count keyed on the modeled dep set, not
//! a runtime bool or return value.
//!
//! # Classification: GREEN-coverage (proptest = 1.6.0 dev-dep).
//!
//! Single `#[test]` proptest — runs on the test-runner thread directly
//! (mirrors `tests/diamond.rs`), so no `on_main` routing is needed.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};
use proptest::prelude::*;

/// Run one trial. `flips` is a sequence of `(use_a, use_b)` boolean states
/// to drive the two control signals through. For EACH state we set the
/// controls, flush, then probe `a` and `b` independently and check the
/// fire delta against the model. Returns the list of
/// `(modeled_live, observed_fire_delta)` probe results so the caller can
/// `prop_assert` outside the `FnOnce` scope.
///
/// Each entry is `(arm_should_fire: bool, observed_delta: u64)`.
fn dep_count_trial(flips: &[(bool, bool)]) -> Vec<(bool, u64)> {
    let scope = SignalScope::new();
    scope.run(|| {
        let use_a = Signal::new(false);
        let use_b = Signal::new(false);
        let a = Signal::new(0_i32);
        let b = Signal::new(0_i32);

        let fires = Rc::new(Cell::new(0_u64));
        let fires_eff = Rc::clone(&fires);
        let _eff = guarded_effect({
            let a = a.clone();
            let b = b.clone();
            let use_a = use_a.clone();
            let use_b = use_b.clone();
            move || {
                if use_a.get() {
                    let _ = a.get();
                }
                if use_b.get() {
                    let _ = b.get();
                }
                fires_eff.set(fires_eff.get() + 1);
            }
        });

        SignalRuntime::flush();

        let mut results: Vec<(bool, u64)> = Vec::new();
        let mut counter = 0_i32; // monotone values so each write is a real change

        for &(ua, ub) in flips {
            // Drive the controls to this state and flush (re-runs the
            // effect, re-recording its dep set from the new arm choice).
            use_a.set(ua);
            use_b.set(ub);
            SignalRuntime::flush();

            // ── Probe arm `a`: write a fresh value, expect a fire iff
            //    `use_a` is currently true. ──
            fires.set(0);
            counter += 1;
            a.set(counter);
            SignalRuntime::flush();
            results.push((ua, fires.get()));

            // ── Probe arm `b`: write a fresh value, expect a fire iff
            //    `use_b` is currently true. ──
            fires.set(0);
            counter += 1;
            b.set(counter);
            SignalRuntime::flush();
            results.push((ub, fires.get()));
        }

        results
    })
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 64,
        ..ProptestConfig::default()
    })]

    #[test]
    fn live_dep_set_matches_last_run_reads(
        flips in proptest::collection::vec((any::<bool>(), any::<bool>()), 1..24),
    ) {
        let results = dep_count_trial(&flips);
        for (i, (should_fire, observed)) in results.into_iter().enumerate() {
            let expected: u64 = if should_fire { 1 } else { 0 };
            prop_assert_eq!(
                observed,
                expected,
                "W11 probe #{}: the effect's live dep set must equal its \
                 last run's actual reads. The modeled arm liveness was {} \
                 (expected {} fire(s)), but writing that arm produced {} \
                 fire(s) — a {} edge.",
                i,
                should_fire,
                expected,
                observed,
                if should_fire { "missing" } else { "stale" }
            );
        }
    }
}
