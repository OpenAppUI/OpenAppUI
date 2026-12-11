//! W-b (R2) — Effect fires IFF an OBSERVED dep was *written* (per-write
//! epoch semantics), over a RANDOM observed subset.
//!
//! Property (PLAN §8.2 #5; ARCH §4.3:1599; CRATES.md L888 — refined): an
//! effect that reads a random subset `S ⊆ {A,B,C,D}` re-runs exactly once
//! per write that targets a signal in `S`, and ZERO times for writes to
//! signals outside `S`. The existing `effect_dependency_change.rs` pins
//! this for the FIXED observed pair `[A,B]`; this widens it to a
//! proptest-chosen subset of four signals.
//!
//! LOAD-BEARING precision (confirmed empirically): the source-write path
//! has NO value-equality memo (signal.rs:271, graph.rs:218) — a
//! `Signal::set` of an EQUAL value still enqueues and still re-fires a
//! directly-subscribed effect. So the invariant is "fires once per *write*
//! to an observed dep", NOT "once per value *change*". This witness writes
//! values from a deliberately tiny range (so equal writes recur) and
//! still expects one fire per observed-signal write — a runtime that
//! (wrongly) added a source-side equality memo would flip this RED.
//!
//! Band-aid immunity (AP#15): the observable is an `Rc<Cell<u64>>` the
//! effect body bumps on each real re-run; the expected count is computed
//! purely from the write log and the chosen subset, never read back from
//! the runtime. A control assertion proves out-of-`S` writes fire 0.
//!
//! Harness: singleton `on_main` worker; run with `-- --test-threads=1`.

use std::cell::Cell;
use std::rc::Rc;

use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};
use proptest::prelude::*;

use openapp_test_worker::on_main;

/// One write: which of the four signals (0..=3) + the value written.
#[derive(Clone, Debug)]
struct Write {
    target: usize,
    value: i32,
}

fn arb_write() -> impl Strategy<Value = Write> {
    // Value range is deliberately tiny so equal-value writes recur often —
    // this is what exercises the "per-write, not per-change" precision.
    (0usize..4, 0i32..=2).prop_map(|(target, value)| Write { target, value })
}

/// `observed` is a 4-bit mask over signals {0,1,2,3}. Run the effect that
/// reads exactly the observed signals, apply the write log (flush per
/// write), and return `(observed_fire_count, expected_fire_count)`.
fn run_subset_trial(observed: [bool; 4], writes: &[Write]) -> (u64, u64) {
    let scope = SignalScope::new();
    scope.run(|| {
        let sigs: [Signal<i32>; 4] = [
            Signal::new(0_i32),
            Signal::new(0_i32),
            Signal::new(0_i32),
            Signal::new(0_i32),
        ];

        let fires = Rc::new(Cell::new(0_u64));
        let fires_eff = Rc::clone(&fires);
        // The effect reads exactly the observed subset. `.get()` subscribes;
        // unobserved signals are never read, so never tracked.
        let _eff = guarded_effect({
            let sigs = sigs.clone();
            move || {
                for (i, s) in sigs.iter().enumerate() {
                    if observed[i] {
                        let _ = s.get();
                    }
                }
                fires_eff.set(fires_eff.get() + 1);
            }
        });

        // Registration run already counted once; reset to count only
        // flush-driven re-runs.
        fires.set(0);

        let mut expected: u64 = 0;
        for w in writes {
            sigs[w.target].set(w.value);
            SignalRuntime::flush();
            if observed[w.target] {
                expected += 1;
            }
        }

        (fires.get(), expected)
    })
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 64,
        ..ProptestConfig::default()
    })]

    #[test]
    fn effect_fires_once_per_write_to_observed_subset(
        observed in proptest::array::uniform4(any::<bool>()),
        writes in proptest::collection::vec(arb_write(), 1..40),
    ) {
        let obs = observed;
        let log = writes.clone();
        let (fired, expected) = on_main(move || run_subset_trial(obs, &log));
        prop_assert_eq!(
            fired,
            expected,
            "effect on subset {:?} fired {} times; expected one fire per \
             write to an observed signal = {} (writes: {:?})",
            observed,
            fired,
            expected,
            writes
        );
    }
}

/// Control witness: an effect that observes NO signal never fires on any
/// write — pins the lower edge of the subset (empty `S` ⇒ 0 fires) so the
/// proptest can't be satisfied by an always-fire bug masquerading as
/// "correct" on the dense-subset cases.
#[test]
fn empty_subset_never_fires_on_any_write() {
    let writes: Vec<Write> = (0..20)
        .map(|i| Write {
            target: i % 4,
            value: (i % 3) as i32,
        })
        .collect();
    let (fired, expected) = on_main(move || run_subset_trial([false; 4], &writes));
    assert_eq!(expected, 0, "empty observed subset must expect 0 fires");
    assert_eq!(
        fired, 0,
        "an effect observing no signal must never re-fire on writes; \
         fired {fired} times"
    );
}

/// Control witness for the "per-write not per-change" edge: two writes of
/// the SAME value to an observed signal fire the effect TWICE. If a
/// source-side equality memo were ever added, this collapses to 1 and
/// flips RED — proving the witness pins the documented refire semantics,
/// not a coincidental value-change count.
#[test]
fn equal_value_rewrite_to_observed_signal_refires_per_write() {
    let writes = vec![
        Write {
            target: 0,
            value: 7,
        },
        Write {
            target: 0,
            value: 7,
        },
        Write {
            target: 0,
            value: 7,
        },
    ];
    let mut obs = [false; 4];
    obs[0] = true;
    let (fired, expected) = on_main(move || run_subset_trial(obs, &writes));
    assert_eq!(
        expected, 3,
        "three observed-signal writes must expect 3 fires (per-write)"
    );
    assert_eq!(
        fired, 3,
        "three equal-value writes to an observed source must refire the \
         effect 3× (no source-side equality memo, signal.rs:271); fired \
         {fired}"
    );
}
