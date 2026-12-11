//! §3.6 MODEL TRAITS — composed proxy-stack replay correctness.
//!
//! BREADTH/ROBUSTNESS (NOT a RED gap-pin). The existing composition witnesses
//! pin specific scripted nestings (`filtered_over_sorted_chain_view_sequence`,
//! `composition_proxy_stack_change_matrix`). This file drives ARBITRARY inner
//! op-sequences through two deep stacks and asserts, after EVERY op:
//!
//!   * **Differential** — the outer view equals the independently-computed
//!     composition of the trivially-correct references (`ref_filtered` ∘
//!     `ref_sorted`, or `ref_mapped` ∘ `ref_chained`) over the LIVE inner
//!     multiset(s).
//!   * **Replay** — the captured OUTER change stream replayed from empty by the
//!     model-free reducer reproduces the final outer render: a `{start,len}`
//!     mistranslated by ANY layer, a swallowed change, or a phantom change
//!     diverges the replay from the render.
//!   * **Totality** — every in-range outer position materializes; out-of-range
//!     is `None`; no op-sequence panics.
//!
//! Stack 1: `FilteredListModel< SortedListModel< SharedVec > >` (the documented
//! sort-then-filter pipeline, `MODEL_VIEW.md:303-305`).
//! Stack 2: `MappedListModel< ChainedListModel< SharedVec, SharedVec > >` (two
//! stateless translators; the map rides the concatenation).

#[allow(unused_imports)]
use crate::common;

use std::cmp::Ordering;
use std::rc::Rc;

use common::strategies::op_sequence;
use common::{
    apply_op, apply_op_to_vec, full_sweep, ref_chained, ref_filtered, ref_mapped, ref_sorted,
    replay, ValueCapture,
};

use openapp_model::{
    ChainedListModel, FilteredListModel, ListModel, MappedListModel, SortedListModel, VecModel,
};
use proptest::prelude::*;

/// Shared `VecModel<i32>` handle (the documented `model.clone()` seam).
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

type Cmp = fn(&i32, &i32) -> Ordering;
type Pred = fn(&i32) -> bool;
type Map = fn(&i32) -> i32;

const ASC: Cmp = |a: &i32, b: &i32| a.cmp(b);
const EVEN: Pred = |x: &i32| x.rem_euclid(2) == 0;
/// The 1:1 projection under test (a value-distinguishing map so a positional
/// mistranslation in the chained layer surfaces in the projected value).
const TIMES10_PLUS1: Map = |x: &i32| x * 10 + 1;

proptest! {
    // -----------------------------------------------------------------------
    // STACK 1 — Filtered<Sorted<SharedVec>> over an arbitrary op-sequence.
    // -----------------------------------------------------------------------
    #[test]
    fn prop_filtered_over_sorted_replay_and_differential(
        ops in op_sequence(0..45),
    ) {
        let inner = SharedVec::new();
        let driver = inner.clone();
        let sorted = SortedListModel::new(inner, ASC);
        let outer = Rc::new(FilteredListModel::new(sorted, EVEN));

        let weak = Rc::downgrade(&outer);
        let cap: ValueCapture<i32> = ValueCapture::new(&*outer, move || match weak.upgrade() {
            Some(o) => full_sweep(&*o),
            None => Vec::new(),
        });

        let mut inner_shadow: Vec<i32> = Vec::new();

        for op in &ops {
            apply_op(&driver.0, op);
            apply_op_to_vec(&mut inner_shadow, op);

            let rendered = full_sweep(&*outer);

            // Totality.
            prop_assert_eq!(rendered.len(), outer.len());
            prop_assert_eq!(outer.item(outer.len()), None);

            // Differential: sort-then-filter the live inner. Sorting by value
            // (equal key ⇔ equal value) makes ref_sorted a valid stable oracle.
            let expected = ref_filtered(&ref_sorted(&inner_shadow, ASC), EVEN);
            prop_assert_eq!(&rendered, &expected);

            // Every survivor is even and the survivors are globally sorted.
            for w in rendered.windows(2) {
                prop_assert!(w[0] <= w[1], "outer view not sorted");
            }
            for v in &rendered {
                prop_assert!(EVEN(v), "outer survivor {v} is not even");
            }
        }

        // Replay across BOTH layers.
        let captured = cap.captured();
        let replayed = replay(Vec::<i32>::new(), &captured);
        prop_assert_eq!(replayed, full_sweep(&*outer));
    }

    // -----------------------------------------------------------------------
    // STACK 2 — Mapped<Chained<SharedVec, SharedVec>> over arbitrary op-seqs
    // applied to BOTH halves (independently fractioned).
    // -----------------------------------------------------------------------
    #[test]
    fn prop_mapped_over_chained_replay_and_differential(
        ops_a in op_sequence(0..25),
        ops_b in op_sequence(0..25),
    ) {
        let a = Rc::new(VecModel::<i32>::default());
        let b = Rc::new(VecModel::<i32>::default());
        let chained = ChainedListModel::new(Rc::clone(&a), Rc::clone(&b));
        let outer = Rc::new(MappedListModel::new(chained, TIMES10_PLUS1));

        let weak = Rc::downgrade(&outer);
        let cap: ValueCapture<i32> = ValueCapture::new(&*outer, move || match weak.upgrade() {
            Some(o) => full_sweep(&*o),
            None => Vec::new(),
        });

        let mut shadow_a: Vec<i32> = Vec::new();
        let mut shadow_b: Vec<i32> = Vec::new();

        // Interleave the two halves' ops round-robin so the chained offset
        // (live m1.len()) is exercised while m1 is itself changing.
        let max = ops_a.len().max(ops_b.len());
        for i in 0..max {
            if let Some(op) = ops_a.get(i) {
                apply_op(&a, op);
                apply_op_to_vec(&mut shadow_a, op);
            }
            if let Some(op) = ops_b.get(i) {
                apply_op(&b, op);
                apply_op_to_vec(&mut shadow_b, op);
            }

            let rendered = full_sweep(&*outer);

            // Totality.
            prop_assert_eq!(rendered.len(), outer.len());
            prop_assert_eq!(outer.item(outer.len()), None);

            // Differential: map(chain(a, b)) of the live halves.
            let chained_ref = ref_chained(&shadow_a, &shadow_b);
            let expected = ref_mapped(&chained_ref, TIMES10_PLUS1);
            prop_assert_eq!(&rendered, &expected);
        }

        // Replay across BOTH layers (chained offset + verbatim map).
        let captured = cap.captured();
        let replayed = replay(Vec::<i32>::new(), &captured);
        prop_assert_eq!(replayed, full_sweep(&*outer));
    }
}

// ===========================================================================
// DETERMINISTIC EDGE — a 3-deep stack Mapped<Filtered<Sorted<SharedVec>>>
// exercised by a scripted sequence: proves three layers compose and the
// triple-translation lands the right projected values in sorted-filtered order.
// ===========================================================================

#[test]
fn cov_three_deep_mapped_filtered_sorted_stack() {
    let inner = SharedVec::new();
    let driver = inner.clone();
    let sorted = SortedListModel::new(inner, ASC);
    let filtered = FilteredListModel::new(sorted, EVEN);
    let mapped = MappedListModel::new(filtered, TIMES10_PLUS1);

    for v in [5, 2, 8, 3, 6, 1, 4] {
        driver.0.push(v);
    }

    // Inner multiset {5,2,8,3,6,1,4} -> sorted [1,2,3,4,5,6,8] -> evens
    // [2,4,6,8] -> mapped *10+1 -> [21,41,61,81].
    assert_eq!(full_sweep(&mapped), vec![21, 41, 61, 81]);
    assert_eq!(mapped.len(), 4);
    assert_eq!(mapped.item(4), None);

    // Mutate through and re-check: remove the inner 2 (an even survivor).
    // Inner now {5,8,3,6,1,4} -> sorted [1,3,4,5,6,8] -> evens [4,6,8] ->
    // mapped [41,61,81].
    // remove the value 2: it is at inner index 1 (driver order: 5,2,8,...).
    driver.0.remove(1);
    assert_eq!(full_sweep(&mapped), vec![41, 61, 81]);
}
