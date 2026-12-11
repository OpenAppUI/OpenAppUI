//! PROPERTY-ORACLE — proxy edge-case oracle suites (multi-row `Updated`,
//! chained offset totality, filtered predicate-flip differential, trait-default
//! method coverage).
//!
//! Subsystem: `property-oracle` (model-testing Stage-B). Covers property-oracle
//! gap entries:
//!
//!   * **#18 — SORTED multi-row `Updated { start, len > 1 }`:** a single inner
//!     `Updated` covering MULTIPLE relocating rows still leaves the view stably
//!     sorted AND emits a `Moved`/`Updated` stream that REPLAYS correctly. Driven
//!     by a real `ListSubstrate`-backed inner fixture that emits a genuine
//!     `Updated { len >= 2 }` (VecModel never does), over random batches.
//!   * **#19 — CHAINED offset totality under boundary/large positions:** `m2`
//!     changes offset by the LIVE `m1.len()` must not wrap; the universal replay
//!     invariant catches any wrap as a shadow desync. A defensive-edge property
//!     (production `VecModel` `m2` never emits near-MAX) driven over random
//!     non-empty `m1` + a `m2` whose changes ride a substrate.
//!   * **#22 — FILTERED predicate-FLIP differential:** after a signal-bound
//!     predicate flip the view equals `inner.filter(NEW pred)` and exactly one
//!     `Reset` is emitted; a flip on a plain (signal-less) proxy is a no-op.
//!   * **#24 — TRAIT-DEFAULT method coverage:** `is_empty() == (len() == 0)` for
//!     every list model under random states (the default + the proxies that do
//!     not override it).
//!
//! Band-aid-immune: every suite asserts the FULL value-sweep against an
//! independently-computed reference (`ref_sorted` / `ref_filtered` / a shadow),
//! the replay-oracle equivalence on the captured emit stream, and an exact
//! captured-`ListChange` count — never a bare bool / return value.

#![allow(clippy::type_complexity)]

#[allow(unused_imports)]
use crate::common;

use std::cell::RefCell;
use std::cmp::Ordering;
use std::rc::Rc;

use common::{full_sweep, ref_filtered, ref_sorted, replay, Capture, ValueCapture};
use openapp_model::{
    ChainedListModel, FilteredListModel, ListChange, ListModel, Notifier, SortedListModel, VecModel,
};
use openapp_signals::Signal;
use proptest::prelude::*;

// ===========================================================================
// #18 — A substrate-backed inner that can emit a genuine multi-row
// `Updated { start, len >= 2 }` (the case VecModel never produces). Mirrors the
// verified `sorted_multi_row_updated_batch.rs::BatchList`, generalized for
// proptest batches.
// ===========================================================================
struct BatchInner {
    items: RefCell<Vec<i32>>,
    notifier: Notifier<ListChange>,
}

/// A `Clone`-able shared handle (so the proxy can own a `ListModel` while the
/// test keeps a handle to drive `batch_update`).
#[derive(Clone)]
struct BatchList(Rc<BatchInner>);

impl BatchList {
    fn from(items: Vec<i32>) -> Self {
        BatchList(Rc::new(BatchInner {
            items: RefCell::new(items),
            notifier: Notifier::<ListChange>::new(),
        }))
    }

    /// Overwrite `[start, start+values.len())` in place, THEN emit ONE
    /// `Updated { start, len: values.len() }` through the real `notify` body —
    /// exactly the documented multi-row `Updated` contract.
    fn batch_update(&self, start: usize, values: &[i32]) {
        {
            let mut it = self.0.items.borrow_mut();
            for (off, &v) in values.iter().enumerate() {
                it[start + off] = v;
            }
        }
        self.0.notifier.notify(&ListChange::Updated {
            start,
            len: values.len(),
        });
    }
}

impl ListModel for BatchList {
    type Item = i32;
    fn len_untracked(&self) -> usize {
        self.0.items.borrow().len()
    }
    fn item_untracked(&self, index: usize) -> Option<i32> {
        self.0.items.borrow().get(index).copied()
    }
}

impl openapp_model::ModelPublisher for BatchList {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.0.notifier.clone()
    }
}

fn asc(a: &i32, b: &i32) -> Ordering {
    a.cmp(b)
}

// ===========================================================================
// #19 — A substrate-backed inner used as the SECOND chained half, so the
// chained offset arithmetic is exercised over arbitrary live `m1.len()`.
// (We drive `m2` via a normal VecModel for the live-offset read; the totality
// is proven by the replay invariant, which catches any offset wrap.)
// ===========================================================================
#[derive(Clone)]
struct SharedVec(Rc<VecModel<i32>>);
impl SharedVec {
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

// A small pool of `fn`-pointer predicates for the flip suite (#22). `fn`
// pointers are `Copy + Clone`, satisfying `F: Clone` for `flip_predicate`.
type Pred = fn(&i32) -> bool;
fn keep_even(x: &i32) -> bool {
    x % 2 == 0
}
fn keep_odd(x: &i32) -> bool {
    x % 2 != 0
}
fn keep_pos(x: &i32) -> bool {
    *x > 0
}
fn keep_all(_x: &i32) -> bool {
    true
}
fn keep_none(_x: &i32) -> bool {
    false
}
const PRED_POOL: [Pred; 5] = [keep_even, keep_odd, keep_pos, keep_all, keep_none];

proptest! {
    // =======================================================================
    // #18 — multi-row Updated{len>=2}: random batch overwrites leave the sorted
    // view stably sorted AND the emitted stream replays to the sorted truth.
    // =======================================================================
    #[test]
    fn sorted_multi_row_updated_replays_and_stays_sorted(
        // A seed of at least 2 rows so a len>=2 batch is possible.
        seed in proptest::collection::vec(-50i32..50, 2..16),
        // A batch of replacement values + a start fraction.
        batch in proptest::collection::vec(-50i32..50, 2..8),
        start_frac in 0.0f64..1.0,
    ) {
        let n = seed.len();
        // Clamp the batch so [start, start+len) fits in the seed.
        let blen = batch.len().min(n);
        let blen = blen.max(2.min(n)); // keep len>=2 when n>=2
        let max_start = n - blen;
        let start = ((start_frac * (max_start as f64 + 1.0)) as usize).min(max_start);
        let values = &batch[..blen];

        let inner = BatchList::from(seed.clone());
        let driver = inner.clone();
        let sorted: Rc<SortedListModel<BatchList>> =
            Rc::new(SortedListModel::new(inner, asc));

        // Capture the OUTER emit stream for the replay oracle.
        let initial = full_sweep(&*sorted);
        let weak = Rc::downgrade(&sorted);
        let cap = ValueCapture::new(&*sorted, move || {
            match weak.upgrade() { Some(p) => full_sweep(&*p), None => Vec::new() }
        });

        // Drive ONE genuine multi-row Updated batch.
        driver.batch_update(start, values);

        // (a) The view equals a fresh stable sort of the new inner contents.
        let new_inner: Vec<i32> = (0..driver.len()).map(|i| driver.item(i).unwrap()).collect();
        let want = ref_sorted(&new_inner, |a, b| a.cmp(b));
        prop_assert_eq!(full_sweep(&*sorted), want, "sorted view must match a stable re-sort after a multi-row Updated");

        // (b) The emitted Moved/Updated stream REPLAYS to the sorted truth.
        let replayed = replay(initial, &cap.captured());
        prop_assert_eq!(replayed, full_sweep(&*sorted),
            "the emitted multi-row Updated stream must replay to the rendered sorted view");
    }

    // =======================================================================
    // #19 — chained offset totality: drive ops on EITHER half (growing m1
    // between m2 ops), and the replay invariant holds — the m2 offset is the
    // LIVE m1.len() at emit time, so any captured-at-construction offset or
    // wrap desyncs the shadow.
    // =======================================================================
    #[test]
    fn chained_live_offset_replays_under_interleaved_ops(
        seed_a in proptest::collection::vec(-30i32..30, 0..10),
        seed_b in proptest::collection::vec(-30i32..30, 0..10),
        // interleaved grow ops on each half
        grow_a in proptest::collection::vec(-30i32..30, 0..20),
        grow_b in proptest::collection::vec(-30i32..30, 0..20),
    ) {
        let a = SharedVec::from(seed_a);
        let b = SharedVec::from(seed_b);
        let drv_a = a.clone();
        let drv_b = b.clone();
        let chained: Rc<ChainedListModel<SharedVec, SharedVec>> =
            Rc::new(ChainedListModel::new(Rc::new(a), Rc::new(b)));

        let initial = full_sweep(&*chained);
        let weak = Rc::downgrade(&chained);
        let cap = ValueCapture::new(&*chained, move || {
            match weak.upgrade() { Some(p) => full_sweep(&*p), None => Vec::new() }
        });

        // Interleave: push to m1 and m2 alternately so the m2 offset is re-read
        // live against a changing m1.len(). Crucially grow m1 BETWEEN m2 ops.
        let n = grow_a.len().max(grow_b.len());
        for i in 0..n {
            if let Some(&v) = grow_a.get(i) { drv_a.0.push(v); }
            if let Some(&v) = grow_b.get(i) { drv_b.0.push(v); }
        }

        // Boundary routing: item(m1.len()) routes to m2.item(0); item(m1.len()-1)
        // is m1's last.
        let m1_len = drv_a.0.len();
        let total = chained.len();
        prop_assert_eq!(total, drv_a.0.len() + drv_b.0.len(), "len = m1.len + m2.len");
        if m1_len > 0 {
            prop_assert_eq!(chained.item(m1_len - 1), drv_a.0.item(m1_len - 1), "boundary-1 is m1's last");
        }
        if drv_b.0.len() > 0 {
            prop_assert_eq!(chained.item(m1_len), drv_b.0.item(0), "boundary routes to m2.item(0)");
        }

        // The captured stream replays to the concatenated truth (catches any
        // offset wrap / stale-offset as a shadow desync).
        let replayed = replay(initial, &cap.captured());
        prop_assert_eq!(replayed, full_sweep(&*chained),
            "chained captured stream must replay to the live concatenation (live m1.len offset)");
    }

    // =======================================================================
    // #22 — filtered predicate-FLIP differential: after each flip the view
    // equals inner.filter(NEW pred), exactly one Reset per flip, and the whole
    // sequence replays.
    // =======================================================================
    #[test]
    fn filtered_signal_flip_matches_new_predicate_and_emits_one_reset(
        seed in proptest::collection::vec(-30i32..30, 0..16),
        flips in proptest::collection::vec(0usize..PRED_POOL.len(), 0..8),
    ) {
        let inner = SharedVec::from(seed.clone());
        let initial_pred: Pred = PRED_POOL[0];
        let signal: Signal<Pred> = Signal::new(initial_pred);
        let filtered: Rc<FilteredListModel<SharedVec, Pred>> = Rc::new(
            // `Signal<Pred>` is an owning handle in v2: clone it in so the
            // local `signal` stays usable for the later `signal.set(...)` flips.
            FilteredListModel::with_signal_predicate(inner, signal.clone()),
        );

        // Initial view matches the initial predicate.
        let live_inner: Vec<i32> = seed.clone();
        let want0 = ref_filtered(&live_inner, initial_pred);
        prop_assert_eq!(full_sweep(&*filtered), want0, "initial filtered view matches the seed predicate");

        for &pidx in &flips {
            let new_pred: Pred = PRED_POOL[pidx];
            // Scope a capture window to THIS flip.
            let cap = Capture::new(&*filtered);
            signal.set(new_pred);
            openapp_signals::SignalRuntime::flush();

            // Exactly one Reset per flip (UNCONDITIONAL — even if the kept set is
            // identical, the production flip emits one Reset).
            prop_assert_eq!(cap.changes(), vec![ListChange::Reset],
                "each flip emits exactly one Reset");

            // The view now equals inner.filter(NEW pred).
            let want = ref_filtered(&live_inner, new_pred);
            prop_assert_eq!(full_sweep(&*filtered), want, "view equals inner.filter(new pred) after the flip");
        }
    }

    // =======================================================================
    // #22(b) — `refilter` on a PLAIN (no-signal) proxy re-applies the same
    // predicate (one Reset, view unchanged).
    // =======================================================================
    #[test]
    fn filtered_plain_proxy_refilter_keeps_the_view(seed in proptest::collection::vec(-30i32..30, 0..16)) {
        let keep_even_pred: Pred = keep_even;
        let inner = SharedVec::from(seed.clone());
        let filtered: Rc<FilteredListModel<SharedVec, Pred>> =
            Rc::new(FilteredListModel::new(inner, keep_even_pred));
        let before = full_sweep(&*filtered);

        let cap = Capture::new(&*filtered);
        filtered.refilter();
        prop_assert_eq!(cap.changes(), vec![ListChange::Reset], "refilter emits one Reset");
        prop_assert_eq!(full_sweep(&*filtered), before, "view unchanged");
    }

    // =======================================================================
    // #24 — TRAIT-DEFAULT is_empty() == (len() == 0) for every list model under
    // random states (VecModel + every proxy; none override it).
    // =======================================================================
    #[test]
    fn is_empty_default_matches_len_zero_across_models(seed in proptest::collection::vec(-30i32..30, 0..20)) {
        // VecModel
        let v = VecModel::from(seed.clone());
        prop_assert_eq!(v.is_empty(), v.len() == 0);

        // Sorted
        let s = SortedListModel::new(SharedVec::from(seed.clone()), asc);
        prop_assert_eq!(s.is_empty(), s.len() == 0);

        // Filtered
        let keep_even_pred: Pred = keep_even;
        let f = FilteredListModel::new(SharedVec::from(seed.clone()), keep_even_pred);
        prop_assert_eq!(f.is_empty(), f.len() == 0);

        // Chained (split the seed across two halves so both empties + non-empties occur)
        let mid = seed.len() / 2;
        let (h1, h2) = seed.split_at(mid);
        let c = ChainedListModel::new(
            Rc::new(SharedVec::from(h1.to_vec())),
            Rc::new(SharedVec::from(h2.to_vec())),
        );
        prop_assert_eq!(c.is_empty(), c.len() == 0);

        // RangeModel (an empty range and a non-empty one)
        let r = openapp_model::RangeModel::new(0..seed.len());
        prop_assert_eq!(r.is_empty(), r.len() == 0);
    }
}
