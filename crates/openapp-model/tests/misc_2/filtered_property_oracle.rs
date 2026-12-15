//! FILTERED property-oracle suites — proptest invariants for
//! `FilteredListModel` over the shared `common/mod.rs` infrastructure (the
//! replay oracle, the `ref_filtered` reference, the value-capture helper).
//!
//! Subsystem: `filtered` (model-testing Stage-B). These are the property-oracle
//! deliverable: for an arbitrary generated op-sequence applied to the inner
//! model, the FilteredListModel must satisfy —
//!
//!   1. **Replay invariant.** The proxy's captured `CapturedChange` stream,
//!      replayed from the empty initial view by the model-free `replay` oracle,
//!      reproduces the proxy's own `item()` sweep. (A mistranslated `{start,len}`
//!      / a swallowed / a phantom change diverges the replay from the render.)
//!   2. **Differential / oracle equivalence.** The proxy's live `item()` sweep
//!      equals the trivially-correct `ref_filtered` of the live inner multiset.
//!      (The reference is computed in the test, never read from the proxy.)
//!   3. **Totality / no-panic.** No generated op-sequence panics; `len()` and
//!      `item(0..len)` are total (every in-range position materializes), and
//!      out-of-range `item` is `None`.
//!   4. **Subscription invariants.** Every emitted change keeps the captured
//!      stream replay-consistent; after dropping the subscription, further inner
//!      mutations record nothing.
//!   5. **Equal-key / membership-flip stability.** Under updates that flip rows
//!      across the predicate boundary, the kept order stays exactly the inner
//!      order of the passers (the `ref_filtered` retain order) — pinned by the
//!      differential equivalence above plus a dedicated boundary-churn case.
//!
//! All invariants ride the VERIFIED `common` oracle layer; this file adds no
//! new oracle, only the FilteredListModel-specific harness.

use crate::common;
#[allow(unused_imports)]
use openapp_model::ModelChannels;

use std::cell::RefCell;
use std::rc::Rc;

use common::strategies::{op_sequence, small_model};
use common::{apply_op, apply_op_to_vec, full_sweep, ref_filtered, replay, ValueCapture};

use openapp_model::{FilteredListModel, ListChange, ListModel, Subscription, VecModel};
use proptest::prelude::*;

/// A thin shared handle over a `VecModel<i32>`: cloning yields another handle to
/// the SAME `VecModel` (same data, same listener registry), so a mutation
/// through the driver handle is seen by the listener the Filtered proxy
/// registered on its clone. The documented `model.clone()` shared-handle seam
/// (`MODEL_VIEW.md:303`; same shape `filtered_over_sorted_chain_view_sequence`
/// uses).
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

/// The predicate under test (a fn-ptr: `Copy`/`'static`). `x % 3 == 0` is
/// chosen so membership flips frequently under the `-50..50` update values, and
/// equal values (duplicates from the narrow generator range) collide often —
/// exercising the equal-key/membership-flip stability path.
type Pred = fn(&i32) -> bool;
const KEEP: Pred = |x: &i32| x.rem_euclid(3) == 0;

/// Build a Filtered-over-SharedVec proxy behind an `Rc` (so the value-capture
/// listener can read its live view inside the callback) plus the driver handle.
fn build() -> (Rc<FilteredListModel<SharedVec, Pred>>, SharedVec) {
    let inner = SharedVec::new();
    let driver = inner.clone();
    let f = Rc::new(FilteredListModel::new(inner, KEEP));
    (f, driver)
}

proptest! {
    // -----------------------------------------------------------------------
    // INVARIANTS 1 + 2 + 3 + 5 — replay, differential equivalence, totality,
    // and membership-flip stability, all under one arbitrary op-sequence.
    // -----------------------------------------------------------------------
    #[test]
    fn filtered_replay_and_differential_equivalence_under_op_sequence(
        ops in op_sequence(0..40)
    ) {
        let (filtered, driver) = build();

        // The value-capturing probe on the OUTER proxy. Its snapshot closure
        // reads the proxy's live `item()` sweep (via a Weak upgrade, cycle-free)
        // at each change's fire time — exactly the `ValueCapture` contract.
        let weak = Rc::downgrade(&filtered);
        let cap: ValueCapture<i32> =
            ValueCapture::new(&*filtered, move || match weak.upgrade() {
                Some(f) => full_sweep(&*f),
                None => Vec::new(),
            });

        // A running shadow of the live INNER multiset (for the ref_filtered
        // ground truth), kept in lockstep with the driver via the shared
        // common helpers.
        let mut inner_shadow: Vec<i32> = Vec::new();

        for op in &ops {
            apply_op(&driver.0, op);
            apply_op_to_vec(&mut inner_shadow, op);

            // INVARIANT 3 (totality): every in-range position materializes; the
            // proxy never panics on a generated op. (full_sweep would panic on a
            // None hole; it does not, proving totality.)
            let rendered = full_sweep(&*filtered);
            prop_assert_eq!(rendered.len(), filtered.len());
            prop_assert_eq!(filtered.item(filtered.len()), None);

            // INVARIANT 2 + 5 (differential / membership-flip stability): the
            // live sweep equals ref_filtered of the live inner multiset, in
            // inner order — so any membership flip lands the survivors in the
            // exact retain order.
            let expected = ref_filtered(&inner_shadow, KEEP);
            prop_assert_eq!(rendered, expected);
        }

        // INVARIANT 1 (replay): the captured change stream, replayed from the
        // empty initial view by the model-free oracle, reproduces the final
        // `item()` sweep. A mistranslated/swallowed/phantom change diverges.
        let captured = cap.captured();
        let replayed = replay(Vec::<i32>::new(), &captured);
        let final_render = full_sweep(&*filtered);
        prop_assert_eq!(replayed, final_render);
    }

    // -----------------------------------------------------------------------
    // INVARIANT 4 — subscription invariant: after the subscription drops,
    // further inner mutations record NOTHING into the (dropped) listener.
    // -----------------------------------------------------------------------
    #[test]
    fn filtered_post_drop_subscription_records_nothing(
        pre in op_sequence(0..15),
        post in op_sequence(0..15),
    ) {
        let (filtered, driver) = build();

        // A plain capture buffer + its Subscription, held explicitly so we can
        // DROP it mid-test.
        let buf: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
        let buf_in = buf.clone();
        let sub: Subscription = filtered.subscribe(move |c: &ListChange| {
            buf_in.borrow_mut().push(c.clone());
        });

        // Drive the pre-drop ops; the buffer accumulates whatever the proxy
        // emits.
        for op in &pre {
            apply_op(&driver.0, op);
        }
        let count_at_drop = buf.borrow().len();

        // DROP the subscription. The listener's entry is tombstoned.
        drop(sub);

        // Drive the post-drop ops. NONE may record into the dropped listener.
        for op in &post {
            apply_op(&driver.0, op);
        }
        prop_assert_eq!(
            buf.borrow().len(),
            count_at_drop,
            "after the subscription is dropped, no further change is recorded into its listener"
        );

        // The proxy itself is still correct (its read surface tracks the inner).
        let mut inner_shadow: Vec<i32> = Vec::new();
        // Reconstruct the full inner shadow from pre + post to compare.
        // (apply_op_to_vec mirrors apply_op's index resolution exactly.)
        for op in pre.iter().chain(post.iter()) {
            apply_op_to_vec(&mut inner_shadow, op);
        }
        let expected = ref_filtered(&inner_shadow, KEEP);
        prop_assert_eq!(full_sweep(&*filtered), expected);
    }

    // -----------------------------------------------------------------------
    // INVARIANT 3 (focused) — totality over a from-seed model: building the
    // proxy over an arbitrary seed never panics and renders ref_filtered.
    // -----------------------------------------------------------------------
    #[test]
    fn filtered_construction_over_arbitrary_seed_is_total_and_correct(
        seed in small_model(24)
    ) {
        let inner = VecModel::from(seed.clone());
        let f = FilteredListModel::new(inner, KEEP);

        // Totality: every in-range position materializes (no None hole), and
        // out-of-range is None.
        let rendered = full_sweep(&f);
        prop_assert_eq!(rendered.len(), f.len());
        prop_assert_eq!(f.item(f.len()), None);

        // Oracle equivalence: the constructed view equals ref_filtered(seed).
        let expected = ref_filtered(&seed, KEEP);
        prop_assert_eq!(f.is_empty(), expected.is_empty());
        prop_assert_eq!(rendered, expected);
    }
}
