//! SUBSTRATE GAP WITNESSES — the PROPERTY-ORACLE suites (proptest).
//!
//! Task: "author the proptest suites (replay invariant, differential/oracle
//! equivalence per model, totality/no-panic, subscription invariants, equal-key
//! stability) using the strategies + reference models in `common/mod.rs`."
//!
//! Every suite leans on the VERIFIED shared infrastructure in
//! `tests/common/mod.rs`:
//!   - the replay oracle (`replay(initial, &[CapturedChange]) == full_sweep`),
//!   - the reference models (`ref_sorted` / `ref_filtered` / `ref_mapped` /
//!     `ref_chained`),
//!   - the change-capture helpers (`ValueCapture` / `Capture`),
//!   - the op-sequence strategy + small-model generators (`strategies::*`),
//!   - `apply_op` / `apply_op_to_vec` (the in-lockstep model/shadow drivers).
//!
//! Each property is band-aid-immune: the observable is a full value-sweep
//! equality against an independently-computed oracle / reference, a replayed
//! captured-change stream, or an exact registry cardinality + per-listener
//! fire-count — never a bare bool the production could fake.

// The nested proxy types are spelled out so each nesting is pinned at the type
// level; the `type_complexity` lint is silenced here for that reason.
#![allow(clippy::type_complexity)]

#[allow(unused_imports)]
use crate::common;

use std::cell::Cell;
use std::cmp::Ordering;
use std::rc::Rc;

use common::strategies::{op_sequence, small_model};
use common::{
    apply_op, apply_op_to_vec, full_sweep, ref_chained, ref_filtered, ref_mapped, ref_sorted,
    replay, ValueCapture,
};
use openapp_model::{
    ChainedListModel, FilteredListModel, ListChange, ListModel, MappedListModel, SortedListModel,
    Subscription, VecModel,
};
use proptest::prelude::*;

// ---------------------------------------------------------------------------
// Shared source handle (same shape the matrix uses): an `Rc<VecModel<i32>>`
// behind a `ListModel`-delegating clone-able handle, so a proxy subscribes into
// the registry the witness drives.
// ---------------------------------------------------------------------------
#[derive(Clone)]
struct SharedVec(Rc<VecModel<i32>>);

impl SharedVec {
    fn empty() -> Self {
        SharedVec(Rc::new(VecModel::from(Vec::<i32>::new())))
    }
    fn from(items: Vec<i32>) -> Self {
        SharedVec(Rc::new(VecModel::from(items)))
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

/// Apply one generated [`common::ListOp`] to the shared `VecModel` (delegates to
/// the verified `apply_op`, which resolves fractional indices in-bounds).
fn apply_op_shared(s: &SharedVec, op: &common::ListOp) -> Option<usize> {
    apply_op(&s.0, op)
}

/// The full live backing vector (for computing references).
fn backing(s: &SharedVec) -> Vec<i32> {
    (0..s.len()).map(|i| s.item(i).unwrap()).collect()
}

fn ascending() -> impl FnMut(&i32, &i32) -> Ordering + 'static {
    |a: &i32, b: &i32| a.cmp(b)
}

proptest! {
    // =======================================================================
    // SUITE 1 — REPLAY INVARIANT (per model).
    // For a random op-sequence, the model's captured change stream (via
    // `ValueCapture`), replayed from the initial snapshot, equals a fresh
    // `full_sweep` of the model. Pinned for `VecModel` and every proxy.
    // =======================================================================

    /// VecModel: the replay oracle holds across a random op-sequence.
    #[test]
    fn replay_invariant_vecmodel(ops in op_sequence(0..40)) {
        let model = SharedVec::empty();
        let initial = backing(&model); // empty
        let weak = Rc::downgrade(&model.0);
        let cap = ValueCapture::new(&model, move || {
            match weak.upgrade() {
                Some(m) => (0..m.len()).map(|i| m.item(i).unwrap()).collect(),
                None => Vec::new(),
            }
        });
        for op in &ops {
            apply_op_shared(&model, op);
        }
        let replayed = replay(initial, &cap.captured());
        let rendered = backing(&model);
        prop_assert_eq!(replayed, rendered);
    }

    /// SortedListModel: the OUTER captured stream replays to the sorted sweep.
    #[test]
    fn replay_invariant_sorted(ops in op_sequence(0..40)) {
        let inner = SharedVec::empty();
        let driver = inner.clone();
        let sorted: Rc<SortedListModel<SharedVec>> =
            Rc::new(SortedListModel::new(inner, ascending()));
        let initial = full_sweep(&*sorted); // empty
        let weak = Rc::downgrade(&sorted);
        let cap = ValueCapture::new(&*sorted, move || {
            match weak.upgrade() { Some(p) => full_sweep(&*p), None => Vec::new() }
        });
        for op in &ops {
            apply_op_shared(&driver, op);
        }
        let replayed = replay(initial, &cap.captured());
        let rendered = full_sweep(&*sorted);
        prop_assert_eq!(replayed, rendered);
    }

    /// FilteredListModel: the OUTER captured stream replays to the filtered sweep.
    #[test]
    fn replay_invariant_filtered(ops in op_sequence(0..40)) {
        let inner = SharedVec::empty();
        let driver = inner.clone();
        let keeps_evens: fn(&i32) -> bool = |x| x % 2 == 0;
        let filtered: Rc<FilteredListModel<SharedVec, fn(&i32) -> bool>> =
            Rc::new(FilteredListModel::new(inner, keeps_evens));
        let initial = full_sweep(&*filtered);
        let weak = Rc::downgrade(&filtered);
        let cap = ValueCapture::new(&*filtered, move || {
            match weak.upgrade() { Some(p) => full_sweep(&*p), None => Vec::new() }
        });
        for op in &ops {
            apply_op_shared(&driver, op);
        }
        let replayed = replay(initial, &cap.captured());
        let rendered = full_sweep(&*filtered);
        prop_assert_eq!(replayed, rendered);
    }

    /// MappedListModel: the OUTER captured stream replays to the mapped sweep.
    #[test]
    fn replay_invariant_mapped(ops in op_sequence(0..40)) {
        let inner = SharedVec::empty();
        let driver = inner.clone();
        let times10: fn(&i32) -> i32 = |x| x * 10;
        let mapped: Rc<MappedListModel<SharedVec, i32, fn(&i32) -> i32>> =
            Rc::new(MappedListModel::new(inner, times10));
        let initial = full_sweep(&*mapped);
        let weak = Rc::downgrade(&mapped);
        let cap = ValueCapture::new(&*mapped, move || {
            match weak.upgrade() { Some(p) => full_sweep(&*p), None => Vec::new() }
        });
        for op in &ops {
            apply_op_shared(&driver, op);
        }
        let replayed = replay(initial, &cap.captured());
        let rendered = full_sweep(&*mapped);
        prop_assert_eq!(replayed, rendered);
    }

    /// ChainedListModel: driving EITHER half, the OUTER captured stream replays
    /// to the concatenated sweep. (We drive both halves in one case so the
    /// verbatim-m1 and offset-m2 translation are both covered.)
    #[test]
    fn replay_invariant_chained(ops_a in op_sequence(0..25), ops_b in op_sequence(0..25)) {
        let a = SharedVec::empty();
        let b = SharedVec::empty();
        let driver_a = a.clone();
        let driver_b = b.clone();
        let chained: Rc<ChainedListModel<SharedVec, SharedVec>> =
            Rc::new(ChainedListModel::new(Rc::new(a), Rc::new(b)));
        let initial = full_sweep(&*chained);
        let weak = Rc::downgrade(&chained);
        let cap = ValueCapture::new(&*chained, move || {
            match weak.upgrade() { Some(p) => full_sweep(&*p), None => Vec::new() }
        });
        // Interleave a-half and b-half ops so the offset is re-read live.
        let n = ops_a.len().max(ops_b.len());
        for i in 0..n {
            if let Some(op) = ops_a.get(i) { apply_op_shared(&driver_a, op); }
            if let Some(op) = ops_b.get(i) { apply_op_shared(&driver_b, op); }
        }
        let replayed = replay(initial, &cap.captured());
        let rendered = full_sweep(&*chained);
        prop_assert_eq!(replayed, rendered);
    }

    // =======================================================================
    // SUITE 2 — DIFFERENTIAL / ORACLE EQUIVALENCE (per model).
    // The model's live sweep equals the naive trivially-correct reference
    // recomputed from scratch on the live backing, after every op.
    // =======================================================================

    /// VecModel ≡ the in-lockstep shadow `Vec` after every op.
    #[test]
    fn differential_vecmodel_equals_shadow(ops in op_sequence(0..50)) {
        let model = SharedVec::empty();
        let mut shadow: Vec<i32> = Vec::new();
        for op in &ops {
            apply_op_shared(&model, op);
            apply_op_to_vec(&mut shadow, op);
            prop_assert_eq!(backing(&model), shadow.clone());
        }
    }

    /// SortedListModel ≡ `ref_sorted(live_inner)` after every op.
    #[test]
    fn differential_sorted_equals_ref(ops in op_sequence(0..50)) {
        let inner = SharedVec::empty();
        let driver = inner.clone();
        let sorted = SortedListModel::new(inner, ascending());
        for op in &ops {
            apply_op_shared(&driver, op);
            let expected = ref_sorted(&backing(&driver), |a, b| a.cmp(b));
            prop_assert_eq!(full_sweep(&sorted), expected);
        }
    }

    /// FilteredListModel ≡ `ref_filtered(live_inner)` after every op.
    #[test]
    fn differential_filtered_equals_ref(ops in op_sequence(0..50)) {
        let inner = SharedVec::empty();
        let driver = inner.clone();
        let keeps_evens: fn(&i32) -> bool = |x| x % 2 == 0;
        let filtered = FilteredListModel::new(inner, keeps_evens);
        for op in &ops {
            apply_op_shared(&driver, op);
            let expected = ref_filtered(&backing(&driver), |x| x % 2 == 0);
            prop_assert_eq!(full_sweep(&filtered), expected);
        }
    }

    /// MappedListModel ≡ `ref_mapped(live_inner)` after every op.
    #[test]
    fn differential_mapped_equals_ref(ops in op_sequence(0..50)) {
        let inner = SharedVec::empty();
        let driver = inner.clone();
        let times10: fn(&i32) -> i32 = |x| x * 10;
        let mapped = MappedListModel::new(inner, times10);
        for op in &ops {
            apply_op_shared(&driver, op);
            let expected = ref_mapped(&backing(&driver), |x| x * 10);
            prop_assert_eq!(full_sweep(&mapped), expected);
        }
    }

    /// ChainedListModel ≡ `ref_chained(a, b)` after every op on either half.
    #[test]
    fn differential_chained_equals_ref(
        seed_a in small_model(8),
        seed_b in small_model(8),
        ops_a in op_sequence(0..25),
        ops_b in op_sequence(0..25),
    ) {
        let a = SharedVec::from(seed_a);
        let b = SharedVec::from(seed_b);
        let driver_a = a.clone();
        let driver_b = b.clone();
        let chained = ChainedListModel::new(Rc::new(a), Rc::new(b));
        let n = ops_a.len().max(ops_b.len());
        for i in 0..n {
            if let Some(op) = ops_a.get(i) { apply_op_shared(&driver_a, op); }
            if let Some(op) = ops_b.get(i) { apply_op_shared(&driver_b, op); }
            let expected = ref_chained(&backing(&driver_a), &backing(&driver_b));
            prop_assert_eq!(full_sweep(&chained), expected);
        }
    }

    // =======================================================================
    // SUITE 3 — TOTALITY / NO-PANIC.
    // Across a random op-sequence, every `item(i)` for `i < len()` is `Some`
    // and every `item(i)` for `i >= len()` is `None` — for VecModel AND every
    // proxy. The model is fully materialized and never panics on any index.
    // =======================================================================

    #[test]
    fn totality_no_panic_all_models(ops in op_sequence(0..50)) {
        let inner = SharedVec::empty();
        let driver = inner.clone();

        // Build all four proxies over independent clones of independent sources,
        // each driven by the SAME op-sequence so the property is checked across
        // a shared random trace.
        let s_src = SharedVec::empty();
        let s_drv = s_src.clone();
        let sorted = SortedListModel::new(s_src, ascending());

        let f_src = SharedVec::empty();
        let f_drv = f_src.clone();
        let keeps_evens: fn(&i32) -> bool = |x| x % 2 == 0;
        let filtered = FilteredListModel::new(f_src, keeps_evens);

        let m_src = SharedVec::empty();
        let m_drv = m_src.clone();
        let times10: fn(&i32) -> i32 = |x| x * 10;
        let mapped = MappedListModel::new(m_src, times10);

        let ca = SharedVec::empty();
        let cb = SharedVec::empty();
        let ca_drv = ca.clone();
        let chained = ChainedListModel::new(Rc::new(ca), Rc::new(cb));

        // Helper: assert totality on a `ListModel` at one step.
        fn check_total<M: ListModel>(m: &M) -> bool {
            let len = m.len();
            // every in-range index materializes
            for i in 0..len {
                if m.item(i).is_none() { return false; }
            }
            // a few out-of-range indices are None (and do not panic)
            m.item(len).is_none() && m.item(len + 5).is_none()
        }

        for op in &ops {
            apply_op_shared(&driver, op);
            apply_op_shared(&s_drv, op);
            apply_op_shared(&f_drv, op);
            apply_op_shared(&m_drv, op);
            apply_op_shared(&ca_drv, op); // drive only the first chained half

            prop_assert!(check_total(&inner), "VecModel totality");
            prop_assert!(check_total(&sorted), "Sorted totality");
            prop_assert!(check_total(&filtered), "Filtered totality");
            prop_assert!(check_total(&mapped), "Mapped totality");
            prop_assert!(check_total(&chained), "Chained totality");

            // is_empty agrees with len across every model (the default + overrides)
            prop_assert_eq!(inner.is_empty(), inner.len() == 0);
            prop_assert_eq!(sorted.is_empty(), sorted.len() == 0);
            prop_assert_eq!(filtered.is_empty(), filtered.len() == 0);
            prop_assert_eq!(mapped.is_empty(), mapped.len() == 0);
            prop_assert_eq!(chained.is_empty(), chained.len() == 0);
        }
    }

    // =======================================================================
    // SUITE 4 — SUBSCRIPTION INVARIANTS.
    // For a random subset of N subscriptions dropped: the registry cardinality
    // is exactly (N - dropped); every surviving listener fires on a subsequent
    // notify; every dropped listener fires ZERO further times.
    // =======================================================================

    #[test]
    fn subscription_invariants_drop_subset(
        n in 1usize..8,
        drop_mask in proptest::collection::vec(any::<bool>(), 1..8),
    ) {
        use openapp_model::Notifier;
        let model = Notifier::<ListChange>::new();

        // Subscribe N listeners, each with its own fire-count spy. Keep the
        // Subscriptions in a Vec so we can selectively drop them.
        let mut spies: Vec<Rc<Cell<usize>>> = Vec::with_capacity(n);
        let mut subs: Vec<Option<Subscription>> = Vec::with_capacity(n);
        for _ in 0..n {
            let spy = Rc::new(Cell::new(0usize));
            let spy_in = spy.clone();
            let sub = model.subscribe(move |_c: &ListChange| {
                spy_in.set(spy_in.get() + 1);
            });
            spies.push(spy);
            subs.push(Some(sub));
        }
        prop_assert_eq!(model.listener_count(), n);

        // Drop the subset selected by drop_mask (cycled to length n).
        let mut dropped = vec![false; n];
        for i in 0..n {
            if drop_mask[i % drop_mask.len()] {
                subs[i] = None; // drop the Subscription -> unregister
                dropped[i] = true;
            }
        }
        let alive = (0..n).filter(|&i| !dropped[i]).count();
        prop_assert_eq!(model.listener_count(), alive);

        // One notify: every surviving spy bumps by exactly 1, every dropped spy
        // stays at 0.
        model.notify(&ListChange::Inserted { start: 0, len: 1 });
        for i in 0..n {
            if dropped[i] {
                prop_assert_eq!(spies[i].get(), 0, "dropped listener must not fire");
            } else {
                prop_assert_eq!(spies[i].get(), 1, "surviving listener must fire exactly once");
            }
        }

        // Drop the rest; the registry empties.
        subs.clear();
        prop_assert_eq!(model.listener_count(), 0);
        // A post-empty notify must not panic and delivers nothing.
        model.notify(&ListChange::Inserted { start: 0, len: 1 });
    }

    // =======================================================================
    // SUITE 5 — EQUAL-KEY STABILITY.
    // `SortedListModel` is a STABLE sort: equal keys retain insertion order.
    // We sort by a key that COLLAPSES distinct values to equal keys (so the
    // stability is observable), and compare against `ref_sorted` (Vec::sort_by,
    // also stable) over the SAME key. Carrying a payload that distinguishes
    // equal-key rows makes a non-stable reorder observable.
    // =======================================================================

    /// Sort `(key, seq)` pairs by `key` only. Equal keys must keep their
    /// insertion (`seq`) order — pinned against the stable `ref_sorted`.
    #[test]
    fn equal_key_stability_sorted(values in small_model(20)) {
        // Tag each value with its insertion index so equal keys are
        // distinguishable. We encode (key, seq) into a single i64-free i32 pair
        // by sorting i32 values on `value % 3` (the collision key), and tracking
        // the seq via a parallel reference. To keep the model `i32`, we instead
        // pin stability directly: the model sorts on `value % 3`; the reference
        // does the SAME stable sort; equality of the full sweeps proves the
        // model's tie-break matches the stable reference (insertion order).
        let inner = SharedVec::from(values.clone());
        let by_mod3 = |a: &i32, b: &i32| ((*a).rem_euclid(3)).cmp(&(*b).rem_euclid(3));
        let sorted = SortedListModel::new(inner, by_mod3);

        let expected = ref_sorted(&values, |a, b| ((*a).rem_euclid(3)).cmp(&(*b).rem_euclid(3)));
        // Because BOTH are stable sorts on the SAME key, the full sweeps must be
        // identical INCLUDING the relative order of equal-key (same value%3)
        // rows. A non-stable model tie-break would reorder equal-key rows and
        // diverge from the stable reference.
        prop_assert_eq!(full_sweep(&sorted), expected);
    }

    /// Equal-key stability under INCREMENTAL inserts: insert values one at a
    /// time (so the proxy maintains order incrementally), and after each insert
    /// the sweep equals the stable reference recomputed from scratch. This pins
    /// that incremental insertion preserves the stable tie-break, not just a
    /// one-shot build.
    #[test]
    fn equal_key_stability_incremental(values in small_model(20)) {
        let inner = SharedVec::empty();
        let driver = inner.clone();
        let by_mod3 = |a: &i32, b: &i32| ((*a).rem_euclid(3)).cmp(&(*b).rem_euclid(3));
        let sorted = SortedListModel::new(inner, by_mod3);

        let mut live: Vec<i32> = Vec::new();
        for &v in &values {
            driver.0.push(v);
            live.push(v);
            let expected = ref_sorted(&live, |a, b| ((*a).rem_euclid(3)).cmp(&(*b).rem_euclid(3)));
            prop_assert_eq!(full_sweep(&sorted), expected);
        }
    }
}

// A non-proptest companion that pins equal-key stability with a HAND-PICKED
// trace where the tie-break is unambiguous: three rows that collapse to the
// same key under `value % 3` but carry distinct values, inserted in a known
// order. A stable sort keeps them in insertion order; an unstable one may not.
#[test]
fn equal_key_stability_handpicked_trace() {
    // 3, 6, 9 all have value % 3 == 0 (equal keys). Insert 9, 3, 6 (a scrambled
    // order). A STABLE sort on the key keeps insertion order among the ties:
    // [9, 3, 6]. Interleave a non-colliding value (1, key 1) to show the ties
    // cluster correctly.
    let inner = SharedVec::from(vec![]);
    let driver = inner.clone();
    let by_mod3 = |a: &i32, b: &i32| ((*a).rem_euclid(3)).cmp(&(*b).rem_euclid(3));
    let sorted = SortedListModel::new(inner, by_mod3);

    for v in [9, 1, 3, 6] {
        driver.0.push(v);
    }
    // keys: 9->0, 1->1, 3->0, 6->0. Stable sort by key: the key-0 ties keep
    // insertion order [9, 3, 6], then key-1 [1]. => [9, 3, 6, 1].
    let expected = ref_sorted(&[9i32, 1, 3, 6], |a, b| {
        ((*a).rem_euclid(3)).cmp(&(*b).rem_euclid(3))
    });
    assert_eq!(
        expected,
        vec![9, 3, 6, 1],
        "sanity: the stable reference keeps equal-key rows in insertion order"
    );
    assert_eq!(
        full_sweep(&sorted),
        vec![9, 3, 6, 1],
        "SortedListModel's stable tie-break keeps equal-key rows (9,3,6) in insertion order \
         (an unstable reorder would scramble the ties)"
    );
}
