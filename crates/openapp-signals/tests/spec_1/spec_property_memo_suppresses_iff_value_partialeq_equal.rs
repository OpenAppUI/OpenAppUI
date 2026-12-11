//! W-e (R5) — Memo suppression IFF the recomputed value is PartialEq-equal
//! to the prior, over a RANDOM collision-prone many-to-one function.
//!
//! Property (CRATES.md L821; ARCH §4.2:1578; gate `write_derived_memoized`,
//! signal.rs:469-497, compare at :484): a derived's downstream subscribers
//! do NOT re-fire when the recomputed value compares `==` to the prior
//! value. The `T: PartialEq` bound is load-bearing. The existing harden
//! memo tests pin this for a hand-picked equal/unequal pair; this widens
//! it to a proptest-chosen many-to-one function (`source % m` or
//! `min(source, cap)`) so DISTINCT source writes frequently net the SAME
//! derived value — heavily exercising the suppression path.
//!
//! Expected downstream fire count = the number of *distinct-consecutive*
//! derived values across the write sequence (run-length dedup of the pure
//! derived sequence). A source write whose derived value matches the prior
//! frame's derived value must be suppressed; a write that changes it fires
//! exactly once.
//!
//! Band-aid immunity (AP#15): the observable is an ordered
//! `Rc<RefCell<Vec<i64>>>` of the derived values the DOWNSTREAM effect saw.
//! We assert it equals the run-length-dedup of the pure derived sequence
//! (consecutive equals collapsed) — real notification record vs an
//! independently computed reference, never a bool/return/has_pending.
//!
//! Harness: singleton `on_main` worker; run with `-- --test-threads=1`.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{derived, guarded_effect, Signal, SignalRuntime, SignalScope};
use proptest::prelude::*;

use openapp_test_worker::on_main;

/// A collision-prone many-to-one derived function. Both forms map many
/// distinct sources to the same derived value, so equal-value recomputes
/// recur often.
#[derive(Clone, Debug)]
enum Fold {
    /// `source.rem_euclid(m)` — m in 1..=4.
    Mod(i64),
    /// `min(source, cap)` — saturates above `cap`.
    MinCap(i64),
}

impl Fold {
    fn apply(&self, source: i64) -> i64 {
        match self {
            Fold::Mod(m) => source.rem_euclid(*m),
            Fold::MinCap(cap) => source.min(*cap),
        }
    }
}

fn arb_fold() -> impl Strategy<Value = Fold> {
    prop_oneof![
        (1i64..=4).prop_map(Fold::Mod),
        (-3i64..=3).prop_map(Fold::MinCap),
    ]
}

/// Pure reference: the run-length-dedup of the derived value sequence
/// (consecutive equals collapsed). This is exactly the set of values the
/// memo gate must let through to the downstream effect.
fn reference_downstream(fold: &Fold, sources: &[i64]) -> Vec<i64> {
    let mut out: Vec<i64> = Vec::new();
    let mut prev: Option<i64> = None;
    for &s in sources {
        let v = fold.apply(s);
        if prev != Some(v) {
            out.push(v);
            prev = Some(v);
        }
    }
    out
}

/// Build `derived = fold(source)`, subscribe a downstream effect on the
/// derived, drive the source write sequence (flush per write), and return
/// the ordered log of derived values the downstream effect actually saw.
fn run_memo_trial(fold: &Fold, sources: &[i64]) -> Vec<i64> {
    let scope = SignalScope::new();
    scope.run(|| {
        // The source starts at a sentinel that the first written source
        // value will (almost surely) fold to a possibly-equal value — the
        // reference accounts for the *initial derived value* below via the
        // registration-run clear, so the log starts empty and we compare
        // against the dedup of ONLY the written sequence.
        let source = Signal::new(sources[0]);
        let fold_cl = fold.clone();
        let folded = derived({
            let source = source.clone();
            move || fold_cl.apply(source.get())
        });

        let log: Rc<RefCell<Vec<i64>>> = Rc::new(RefCell::new(Vec::new()));
        let log_eff = Rc::clone(&log);
        let _down = guarded_effect(move || {
            let v = folded.get();
            log_eff.borrow_mut().push(v);
        });

        // Clear the registration-run push: the derived's value after
        // registration is `fold(sources[0])`. We then write the FULL
        // sequence (including re-writing sources[0]); the first write's
        // suppression-vs-fire is governed purely by whether
        // fold(sources[0]) == fold(sources[0]) — i.e. always suppressed —
        // so the reference dedup naturally drops a leading repeat. To make
        // the model exact we seed the dedup `prev` with the initial value.
        log.borrow_mut().clear();

        for &s in sources {
            source.set(s);
            SignalRuntime::flush();
        }

        log.borrow().clone()
    })
}

/// Reference matching `run_memo_trial`: the derived starts at
/// `fold(sources[0])` (registration), so the downstream log is the
/// run-length-dedup of the written sequence with `prev` PRE-seeded to that
/// initial value (a leading write equal to the initial value is suppressed).
fn reference_downstream_seeded(fold: &Fold, sources: &[i64]) -> Vec<i64> {
    let mut out: Vec<i64> = Vec::new();
    // The registration run computed fold(sources[0]); the downstream effect
    // observed it during registration, which we cleared. So `prev` starts
    // at that initial value.
    let mut prev: Option<i64> = Some(fold.apply(sources[0]));
    for &s in sources {
        let v = fold.apply(s);
        if prev != Some(v) {
            out.push(v);
            prev = Some(v);
        }
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 64,
        ..ProptestConfig::default()
    })]

    #[test]
    fn memo_suppresses_downstream_iff_derived_value_unchanged(
        fold in arb_fold(),
        sources in proptest::collection::vec(-10_i64..=10, 1..30),
    ) {
        let expected = reference_downstream_seeded(&fold, &sources);
        let f = fold.clone();
        let src = sources.clone();
        let observed = on_main(move || run_memo_trial(&f, &src));

        prop_assert_eq!(
            observed.clone(),
            expected.clone(),
            "downstream effect must observe exactly the run-length-dedup of \
             the derived sequence (memo suppresses PartialEq-equal \
             recomputes, signal.rs:484); observed {:?} expected {:?} \
             (fold: {:?}, sources: {:?})",
            observed,
            expected,
            fold,
            sources
        );
    }
}

/// Sanity anchor for the reference itself: the standalone (unseeded) dedup
/// helper must collapse consecutive equals. Pins the model's correctness
/// independent of the runtime so a buggy reference can't make the proptest
/// vacuously pass.
#[test]
fn reference_dedup_collapses_consecutive_equals() {
    let fold = Fold::Mod(3);
    // 0,3,6 → all 0 (collapse); 1 → 1; 4 → 1 (collapse); 2 → 2.
    let seq = [0_i64, 3, 6, 1, 4, 2];
    let got = reference_downstream(&fold, &seq);
    assert_eq!(
        got,
        vec![0_i64, 1, 2],
        "run-length dedup of mod-3 over {seq:?} must be [0,1,2]"
    );
}
