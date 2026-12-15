//! §3.6 MODEL TRAITS — `SortedListModel` indirection-stability properties.
//!
//! BREADTH/ROBUSTNESS (NOT a RED gap-pin). The existing sorted suites pin the
//! single-mutation translated-emit kinds (`sorted_updated_emits_moved`, the
//! multi-row batch, the reset/moved downgrade) and `po_proxy_edge_oracle`
//! covers the multi-row-`Updated` replay. This file widens the SORTED surface
//! along the invariants that must hold AFTER EVERY op for ANY comparator.
//!
//! # The stability semantics this file is careful about (DD-40b)
//!
//! `SortedListModel` stability is **insertion-EVENT order**, not the inner's
//! *current positional* order: the incremental binary-search-insert lands each
//! new equal-key row at the END of its equal run (verified by
//! `sorted_stability_equal_keys.rs`). So `ref_sorted` (a from-scratch stable
//! `sort_by` of the inner's *positional* order) is a VALID oracle ONLY when the
//! comparator's "equal" implies value-equal — i.e. ASC/DESC over the whole `i32`
//! (equal key ⇔ equal value ⇒ positional vs event order are indistinguishable).
//! For a KEYED comparator (`% 5`, `abs`) equal keys can be distinct values whose
//! event order differs from their positional order, so this file does NOT use
//! `ref_sorted` there — it instead asserts the ORACLE-INDEPENDENT invariants
//! (sorted-always, permutation, replay) plus a dedicated insertion-event-order
//! stability check using tagged items (mirroring the W-40.2 witness).
//!
//! Invariants asserted per comparator:
//!   1. **sorted-always** — the `item()` sweep is non-decreasing under `cmp`
//!      after EVERY op (the incremental path never mis-sorts).
//!   2. **permutation** — the view is a permutation of the inner multiset
//!      (`len == inner.len` + multiset equality; the indirection is a
//!      permutation, not a filter — DD-40f).
//!   3. **differential** (ASC/DESC only) — equals `ref_sorted(inner, cmp)`.
//!   4. **replay** — the captured outer change stream replayed from empty
//!      reproduces the final render (`Moved` translation included).
//!   5. **event-order stability** (keyed, tagged) — within an equal-key run the
//!      rows render in insertion-event order (DD-40b).

#[allow(unused_imports)]
use crate::common;

use std::cmp::Ordering;
use std::rc::Rc;

use common::strategies::op_sequence;
use common::{apply_op, apply_op_to_vec, full_sweep, ref_sorted, replay, ValueCapture};

use openapp_model::{ListModel, SortedListModel, VecModel};
use proptest::prelude::*;

/// Shared `VecModel<i32>` handle: a clone is another handle to the SAME model,
/// so a mutation through the driver fires the inner change into the listener the
/// proxy registered on its clone (the documented `model.clone()` seam,
/// `MODEL_VIEW.md:303`).
#[derive(Clone)]
struct SharedVec(Rc<VecModel<i32>>);

impl SharedVec {
    fn new() -> Self {
        SharedVec(Rc::new(VecModel::default()))
    }
}

impl ListModel for SharedVec {
    type Item = i32;
    fn len_untracked(&self) -> usize {
        self.0.len_untracked()
    }
    fn item_untracked(&self, index: usize) -> Option<i32> {
        self.0.item_untracked(index)
    }
}

impl openapp_model::ModelPublisher for SharedVec {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.0.notifier()
    }
}

/// The comparators under test, each a `Copy` fn-ptr so it is `'static` for both
/// the proxy and the `ref_sorted` reference.
type Cmp = fn(&i32, &i32) -> Ordering;

const ASC: Cmp = |a: &i32, b: &i32| a.cmp(b);
const DESC: Cmp = |a: &i32, b: &i32| b.cmp(a);
/// Key by `x % 5` — many distinct VALUES share a key, so the equal-key run is
/// large and the event-order stability path is exercised hard.
const BY_MOD5: Cmp = |a: &i32, b: &i32| a.rem_euclid(5).cmp(&b.rem_euclid(5));
/// Key by absolute value — `+n` and `-n` are equal-key but distinct values.
const BY_ABS: Cmp = |a: &i32, b: &i32| a.abs().cmp(&b.abs());

/// Assert `sweep` is non-decreasing under `cmp` (i.e. genuinely sorted).
fn assert_sorted(sweep: &[i32], cmp: Cmp) -> Result<(), TestCaseError> {
    for w in sweep.windows(2) {
        prop_assert_ne!(
            cmp(&w[0], &w[1]),
            Ordering::Greater,
            "view not sorted: {:?} then {:?}",
            w[0],
            w[1]
        );
    }
    Ok(())
}

/// Build a `SortedListModel` over a shared inner with the given comparator,
/// behind an `Rc` (so the value-capture listener can read its live view).
fn build(cmp: Cmp) -> (Rc<SortedListModel<SharedVec>>, SharedVec) {
    let inner = SharedVec::new();
    let driver = inner.clone();
    let sorted = Rc::new(SortedListModel::new(inner, cmp));
    (sorted, driver)
}

/// The oracle-INDEPENDENT core (sorted-always + permutation + replay), plus the
/// `ref_sorted` differential only when `use_ref` (ASC/DESC, where equal key ⇔
/// equal value). Runs under one arbitrary op-sequence.
fn run_for_cmp(cmp: Cmp, use_ref: bool, ops: &[common::ListOp]) -> Result<(), TestCaseError> {
    let (sorted, driver) = build(cmp);

    let weak = Rc::downgrade(&sorted);
    let cap: ValueCapture<i32> = ValueCapture::new(&*sorted, move || match weak.upgrade() {
        Some(s) => full_sweep(&*s),
        None => Vec::new(),
    });

    let mut inner_shadow: Vec<i32> = Vec::new();

    for op in ops {
        apply_op(&driver.0, op);
        apply_op_to_vec(&mut inner_shadow, op);

        let rendered = full_sweep(&*sorted);

        // Totality: every in-range position materializes; out-of-range is None.
        prop_assert_eq!(rendered.len(), sorted.len());
        prop_assert_eq!(sorted.item(sorted.len()), None);

        // (1) sorted-always.
        assert_sorted(&rendered, cmp)?;

        // (2) permutation: the view is a permutation of the inner multiset.
        prop_assert_eq!(sorted.len(), inner_shadow.len());
        let mut a = rendered.clone();
        let mut b = inner_shadow.clone();
        a.sort_unstable();
        b.sort_unstable();
        prop_assert_eq!(&a, &b, "sorted view is not a permutation of the inner");

        // (3) differential (ASC/DESC only — equal key ⇔ equal value there).
        if use_ref {
            let expected = ref_sorted(&inner_shadow, cmp);
            prop_assert_eq!(&rendered, &expected);
        }
    }

    // (4) replay: the captured outer change stream replayed from empty equals
    // the final sorted render (the `Moved` translation must replay correctly).
    let captured = cap.captured();
    let replayed = replay(Vec::<i32>::new(), &captured);
    prop_assert_eq!(replayed, full_sweep(&*sorted));
    Ok(())
}

proptest! {
    #[test]
    fn prop_sorted_ascending_stays_sorted(ops in op_sequence(0..50)) {
        run_for_cmp(ASC, true, &ops)?;
    }

    #[test]
    fn prop_sorted_descending_stays_sorted(ops in op_sequence(0..50)) {
        run_for_cmp(DESC, true, &ops)?;
    }

    #[test]
    fn prop_sorted_by_mod5_key_sorted_and_permutation(ops in op_sequence(0..50)) {
        run_for_cmp(BY_MOD5, false, &ops)?;
    }

    #[test]
    fn prop_sorted_by_abs_key_sorted_and_permutation(ops in op_sequence(0..50)) {
        run_for_cmp(BY_ABS, false, &ops)?;
    }

    /// Construction over an arbitrary seed (the single allowed full sort) is
    /// itself sorted + permutation-correct for every comparator, and
    /// differential-correct for the value-keyed comparators.
    #[test]
    fn prop_sorted_construction_over_seed_is_sorted(
        seed in common::strategies::small_model(30),
    ) {
        for (cmp, use_ref) in [(ASC, true), (DESC, true), (BY_MOD5, false), (BY_ABS, false)] {
            let s = SortedListModel::new(VecModel::from(seed.clone()), cmp);
            let rendered = full_sweep(&s);
            prop_assert_eq!(rendered.len(), s.len());
            assert_sorted(&rendered, cmp)?;

            // permutation of the seed multiset.
            let mut a = rendered.clone();
            let mut b = seed.clone();
            a.sort_unstable();
            b.sort_unstable();
            prop_assert_eq!(&a, &b);

            if use_ref {
                prop_assert_eq!(&rendered, &ref_sorted(&seed, cmp));
            }
        }
    }
}

// ===========================================================================
// EVENT-ORDER STABILITY (DD-40b) — tagged items so equal-key rows are
// distinguishable; assert that within an equal-key run rows render in the
// order their INSERT EVENT fired (not the inner's positional order). Mirrors
// the W-40.2 witness's shape, generalized to a proptest over push orders.
// ===========================================================================

/// A sort key plus a monotonic insertion `seq` tag. The comparator looks at
/// `key` only; `seq` records the global insertion-event order so the test can
/// assert event-order stability within an equal-key run.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Tagged {
    key: i32,
    seq: u32,
}

#[derive(Clone)]
struct SharedTagged(Rc<VecModel<Tagged>>);

impl ListModel for SharedTagged {
    type Item = Tagged;
    fn len_untracked(&self) -> usize {
        self.0.len_untracked()
    }
    fn item_untracked(&self, index: usize) -> Option<Tagged> {
        self.0.item_untracked(index)
    }
}

impl openapp_model::ModelPublisher for SharedTagged {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.0.notifier()
    }
}

proptest! {
    /// For any sequence of pushed keys (append-only, so positional order ==
    /// event order on the inner and the comparison is unambiguous), each
    /// equal-key run in the sorted view renders in strictly-increasing `seq`
    /// (insertion-event) order, and the keys are globally non-decreasing.
    #[test]
    fn prop_sorted_equal_key_run_is_insertion_event_ordered(
        keys in prop::collection::vec(0i32..4, 0..40),
    ) {
        let inner = SharedTagged(Rc::new(VecModel::default()));
        let driver = inner.clone();
        let by_key: fn(&Tagged, &Tagged) -> Ordering = |a, b| a.key.cmp(&b.key);
        let sorted = SortedListModel::new(inner, by_key);

        // Push in a known global order; `seq` is the event index.
        for (seq, key) in keys.iter().enumerate() {
            driver.0.push(Tagged { key: *key, seq: seq as u32 });
        }

        let rendered: Vec<Tagged> = full_sweep(&sorted);

        // Globally non-decreasing by key.
        for w in rendered.windows(2) {
            prop_assert!(w[0].key <= w[1].key, "keys not sorted: {:?} {:?}", w[0], w[1]);
        }

        // Within each equal-key run, `seq` is strictly increasing (insertion
        // order). Group consecutive equal-key rows and check the seqs.
        let mut i = 0;
        while i < rendered.len() {
            let k = rendered[i].key;
            let mut run_seqs = Vec::new();
            while i < rendered.len() && rendered[i].key == k {
                run_seqs.push(rendered[i].seq);
                i += 1;
            }
            for w in run_seqs.windows(2) {
                prop_assert!(
                    w[0] < w[1],
                    "equal-key run for key {k} not in insertion order: seq {} then {}",
                    w[0],
                    w[1]
                );
            }
        }
    }
}
