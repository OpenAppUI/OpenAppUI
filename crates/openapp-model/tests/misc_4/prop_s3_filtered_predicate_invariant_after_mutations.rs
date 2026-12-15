//! §3.6 MODEL TRAITS — `FilteredListModel` predicate-invariant robustness.
//!
//! BREADTH/ROBUSTNESS (NOT a RED gap-pin). `filtered_property_oracle.rs` already
//! drives ONE predicate (`x % 3 == 0`) through the replay + differential oracle.
//! This file widens the FILTERED surface along two axes that single predicate /
//! single-shape suite does not exhaust:
//!
//!   1. **Predicate diversity** (`prop`): the exact-predicate invariant — every
//!      kept row passes the predicate, and every inner passer is kept, in inner
//!      order — must hold for a RANGE of predicate shapes (always-true,
//!      always-false, parity, sign, bounded-range, modular). Always-false (empty
//!      view) and always-true (identity view) are the degenerate boundaries that
//!      a single non-trivial predicate never reaches.
//!   2. **Mid-sequence signal flips** (`prop`): interleave `signal.set(new) +
//!      flush` between arbitrary inner mutations. After each flip the
//!      view must equal `ref_filtered(live_inner, NEW_pred)` and the flip must
//!      emit EXACTLY ONE `Reset` — the rebuild must sweep the CURRENT inner, not
//!      a stale snapshot, and the running mutations before/after a flip must not
//!      corrupt the kept-index map.
//!
//! Every assertion rides the VERIFIED `common` oracle (`ref_filtered` +
//! `apply_op`/`apply_op_to_vec` lockstep + `Capture`).

use crate::common;
#[allow(unused_imports)]
use openapp_model::ModelChannels;

use std::cell::RefCell;
use std::rc::Rc;

use common::strategies::{op_sequence, small_model};
use common::{apply_op, apply_op_to_vec, full_sweep, ref_filtered, Capture};

use openapp_model::{FilteredListModel, ListChange, ListModel, Subscription, VecModel};
use openapp_signals::Signal;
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

/// The predicate family under test, each a `Copy` fn-ptr (`'static`).
type Pred = fn(&i32) -> bool;

const ALWAYS_TRUE: Pred = |_x: &i32| true;
const ALWAYS_FALSE: Pred = |_x: &i32| false;
const EVEN: Pred = |x: &i32| x.rem_euclid(2) == 0;
const POSITIVE: Pred = |x: &i32| *x > 0;
const IN_RANGE: Pred = |x: &i32| (-5..=5).contains(x);
const MOD3: Pred = |x: &i32| x.rem_euclid(3) == 0;

const PREDS: [Pred; 6] = [ALWAYS_TRUE, ALWAYS_FALSE, EVEN, POSITIVE, IN_RANGE, MOD3];

/// Drive an arbitrary op-sequence against a Filtered-over-SharedVec with the
/// given predicate, asserting the exact-predicate invariant after EVERY op:
/// the live sweep equals `ref_filtered(live_inner, pred)`, and (band-aid-immune)
/// every kept row independently passes the predicate.
fn run_pred(pred: Pred, ops: &[common::ListOp]) -> Result<(), TestCaseError> {
    let inner = SharedVec::new();
    let driver = inner.clone();
    let filtered = FilteredListModel::new(inner, pred);

    let mut inner_shadow: Vec<i32> = Vec::new();

    for op in ops {
        apply_op(&driver.0, op);
        apply_op_to_vec(&mut inner_shadow, op);

        let rendered = full_sweep(&filtered);

        // Totality.
        prop_assert_eq!(rendered.len(), filtered.len());
        prop_assert_eq!(filtered.item(filtered.len()), None);

        // Exact-predicate invariant: equals ref_filtered of the live inner.
        let expected = ref_filtered(&inner_shadow, pred);
        prop_assert_eq!(&rendered, &expected);

        // Band-aid-immune sub-check: every kept row independently passes the
        // predicate (a stale/skipped predicate check would surface a non-passer).
        for v in &rendered {
            prop_assert!(pred(v), "kept row {v} does not pass the predicate");
        }
    }
    Ok(())
}

proptest! {
    #[test]
    fn prop_filtered_invariant_holds_for_every_predicate(ops in op_sequence(0..45)) {
        for pred in PREDS {
            run_pred(pred, &ops)?;
        }
    }

    /// Degenerate boundaries focused: always-false yields an empty view for any
    /// inner state; always-true yields the inner verbatim (identity view).
    #[test]
    fn prop_filtered_always_false_is_empty_always_true_is_identity(
        seed in small_model(24),
    ) {
        let none = FilteredListModel::new(VecModel::from(seed.clone()), ALWAYS_FALSE);
        prop_assert_eq!(none.len(), 0);
        prop_assert!(none.is_empty());
        prop_assert_eq!(full_sweep(&none), Vec::<i32>::new());

        let all = FilteredListModel::new(VecModel::from(seed.clone()), ALWAYS_TRUE);
        prop_assert_eq!(full_sweep(&all), seed.clone());
        prop_assert_eq!(all.is_empty(), seed.is_empty());
    }
}

// ===========================================================================
// MID-SEQUENCE SIGNAL FLIPS — interleave `signal.set + flip_predicate` between
// inner mutations; the rebuild must sweep the CURRENT inner and emit exactly
// one Reset per flip.
// ===========================================================================

/// A flip schedule: which predicate to switch to, applied at the boundary
/// between two op chunks.
fn flip_target() -> impl Strategy<Value = usize> {
    0usize..PREDS.len()
}

proptest! {
    /// Run: build a signal-bound Filtered with an initial predicate; apply a
    /// chunk of ops; flip to a new predicate; apply another chunk; flip again.
    /// After EACH flip the view equals `ref_filtered(live_inner, NEW)` and the
    /// flip emitted exactly one `Reset`; between flips the running mutations keep
    /// the view equal to `ref_filtered(live_inner, CURRENT)`.
    #[test]
    fn prop_filtered_signal_flips_interleaved_with_mutations(
        chunk_a in op_sequence(0..15),
        flip1 in flip_target(),
        chunk_b in op_sequence(0..15),
        flip2 in flip_target(),
        chunk_c in op_sequence(0..15),
    ) {
        let inner = SharedVec::new();
        let driver = inner.clone();

        let mut current: Pred = EVEN;
        let signal: Signal<Pred> = Signal::new(current);
        let filtered = FilteredListModel::with_signal_predicate(inner, signal.clone());

        let mut inner_shadow: Vec<i32> = Vec::new();

        // Helper closure body is inlined per-chunk because closures can't easily
        // borrow `filtered`/`driver`/`inner_shadow` mutably together here.
        macro_rules! run_chunk {
            ($chunk:expr) => {{
                for op in $chunk.iter() {
                    apply_op(&driver.0, op);
                    apply_op_to_vec(&mut inner_shadow, op);
                    let rendered = full_sweep(&filtered);
                    let expected = ref_filtered(&inner_shadow, current);
                    prop_assert_eq!(&rendered, &expected);
                    for v in &rendered { prop_assert!(current(v)); }
                }
            }};
        }

        macro_rules! do_flip {
            ($new:expr) => {{
                current = $new;
                signal.set(current);
                // Capture the flip's emitted stream in isolation.
                let cap = Capture::new(&filtered);
                openapp_signals::SignalRuntime::flush();
                prop_assert_eq!(
                    cap.changes(),
                    vec![ListChange::Reset],
                    "a signal flip emits exactly one Reset"
                );
                // Post-flip view equals ref_filtered of the CURRENT inner.
                let rendered = full_sweep(&filtered);
                let expected = ref_filtered(&inner_shadow, current);
                prop_assert_eq!(&rendered, &expected);
                for v in &rendered { prop_assert!(current(v)); }
            }};
        }

        run_chunk!(chunk_a);
        do_flip!(PREDS[flip1]);
        run_chunk!(chunk_b);
        do_flip!(PREDS[flip2]);
        run_chunk!(chunk_c);
    }

    /// `refilter` on a PLAIN (signal-less) proxy re-applies the same predicate:
    /// it emits exactly one Reset and leaves the view unchanged.
    #[test]
    fn prop_filtered_refilter_on_plain_proxy_keeps_the_view(seed in small_model(20)) {
        let filtered = FilteredListModel::new(VecModel::from(seed.clone()), EVEN);
        let before = full_sweep(&filtered);

        let buf: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
        let buf_in = buf.clone();
        let _sub: Subscription = filtered.subscribe(move |c: &ListChange| {
            buf_in.borrow_mut().push(c.clone());
        });

        filtered.refilter();

        prop_assert_eq!(buf.borrow().clone(), vec![ListChange::Reset], "refilter emits one Reset");
        prop_assert_eq!(full_sweep(&filtered), before);
    }
}
