//! Self-tests for the shared property-test infrastructure (`tests/common/`).
//!
//! These prove the **oracle layer itself** is correct before any later stage
//! leans on it. The load-bearing piece is the replay oracle: a model's change
//! stream, replayed against a shadow, must reproduce the model's own `item()`
//! sweep. If THIS file is green, a differential failure in a later stage is a
//! real model bug, not an oracle artifact.

#[allow(unused_imports)]
use crate::common;

use std::cmp::Ordering;

use common::strategies::{op_sequence, small_model, small_model_pair};
use common::{
    apply_change, apply_op, apply_op_to_vec, full_sweep, ref_chained, ref_filtered, ref_mapped,
    ref_sorted, replay, Capture, CapturedChange, CountingCmp, CountingPred, ListOp, ValueCapture,
};
use openapp_model::{
    ChainedListModel, FilteredListModel, ListChange, ListModel, MappedListModel, SortedListModel,
    VecModel,
};
use proptest::prelude::*;
use std::rc::Rc;

// ---------------------------------------------------------------------------
// ORACLE SELF-TEST #1 — replay of a HAND-BUILT change stream yields the
// expected Vec. The most basic correctness proof: no model involved on the
// structural side, the expected output is written out by hand.
// ---------------------------------------------------------------------------

/// A hand-built [`CapturedChange`] stream replayed against an initial `Vec`
/// reproduces a by-hand-computed final `Vec`. This pins the index-shift
/// arithmetic of every `ListChange` variant (`Inserted`/`Removed`/`Updated`/
/// `Moved`/`Reset`) in one deterministic, fully-spelled-out trace — with NO
/// model involved, so the reducer's structure handling is proven in isolation.
#[test]
fn replay_oracle_hand_built_stream_matches_expected_vec() {
    // Hand-author the captured stream: each change paired with the values it
    // introduced (exactly what `ValueCapture` records at emit time).
    let initial = vec![10, 20, 30];
    let stream = vec![
        // push(40) -> Inserted { 3, 1 } carrying [40]
        CapturedChange {
            change: ListChange::Inserted { start: 3, len: 1 },
            values: vec![40],
        },
        // insert(1, 15) -> Inserted { 1, 1 } carrying [15]
        CapturedChange {
            change: ListChange::Inserted { start: 1, len: 1 },
            values: vec![15],
        },
        // update(2, 99) -> Updated { 2, 1 } carrying [99]
        CapturedChange {
            change: ListChange::Updated { start: 2, len: 1 },
            values: vec![99],
        },
        // remove(0) -> Removed { 0, 1 } carrying nothing
        CapturedChange {
            change: ListChange::Removed { start: 0, len: 1 },
            values: vec![],
        },
        // a Moved { from: 0, to: 1, len: 1 } carrying the moved value at its NEW
        // position. Pre-move shadow here is [15, 99, 30, 40]; drain index 0 (15)
        // -> [99, 30, 40], reinsert 15 at index 1 -> [99, 15, 30, 40].
        CapturedChange {
            change: ListChange::Moved {
                from: 0,
                to: 1,
                len: 1,
            },
            values: vec![15],
        },
        // Reset carrying the full post-reset snapshot.
        CapturedChange {
            change: ListChange::Reset,
            values: vec![7, 8, 9],
        },
    ];

    // Step through it asserting each intermediate state by hand.
    let mut shadow = initial.clone();
    apply_change(&mut shadow, &stream[0]);
    assert_eq!(shadow, vec![10, 20, 30, 40]);
    apply_change(&mut shadow, &stream[1]);
    assert_eq!(shadow, vec![10, 15, 20, 30, 40]);
    apply_change(&mut shadow, &stream[2]);
    assert_eq!(shadow, vec![10, 15, 99, 30, 40]);
    apply_change(&mut shadow, &stream[3]);
    assert_eq!(shadow, vec![15, 99, 30, 40]);
    apply_change(&mut shadow, &stream[4]);
    assert_eq!(shadow, vec![99, 15, 30, 40]);
    apply_change(&mut shadow, &stream[5]);
    assert_eq!(shadow, vec![7, 8, 9]);

    // And the whole-stream `replay` matches the by-hand end state.
    assert_eq!(replay(initial, &stream), vec![7, 8, 9]);
}

/// A tiny test-local `ListModel` wrapper around an `Rc<VecModel<u32>>`, so a
/// test can keep a **mutating** handle to the inner model after handing the
/// wrapper to `SortedListModel::new` (which takes its inner by value). It
/// delegates every `ListModel` method straight to the shared inner — including
/// `subscribe`, so the proxy's inner-change listener registers on the SAME
/// `VecModel` the test mutates.
struct SharedInner(Rc<VecModel<u32>>);

impl ListModel for SharedInner {
    type Item = u32;
    fn len_untracked(&self) -> usize {
        self.0.len_untracked()
    }
    fn item_untracked(&self, index: usize) -> Option<u32> {
        self.0.item_untracked(index)
    }
}

impl openapp_model::ModelPublisher for SharedInner {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.0.notifier()
    }
}

/// The `Moved` replay path driven by a GENUINE production emit from a real
/// `SortedListModel`. We keep an `Rc`-shared inner so we can mutate it and feed
/// the proxy's actual emitted `Moved` (value-captured) to the oracle — proving
/// the oracle's drain-then-reinsert reproduces the resorted view from a real
/// change.
#[test]
fn replay_oracle_moved_arm_matches_real_sorted_emit() {
    let inner = Rc::new(VecModel::from(vec![10u32, 20, 30])); // ascending => identity
    let asc: fn(&u32, &u32) -> Ordering = |a, b| a.cmp(b);
    let sorted = Rc::new(SortedListModel::new(SharedInner(Rc::clone(&inner)), asc));

    let initial = full_sweep(&*sorted);
    assert_eq!(initial, vec![10, 20, 30], "seed == initial sorted sweep");

    // Value-capture the proxy's OUTER emit (snapshot reads the proxy's full
    // sweep at emit time), then drive an inner update that moves a row: 10 -> 99
    // makes inner row 0 jump from outer 0 to outer 2.
    let sorted_for_snap = Rc::clone(&sorted);
    let vcap = ValueCapture::new(&*sorted, move || full_sweep(&*sorted_for_snap));
    let plain = Capture::new(&*sorted);
    inner.update(0, 99);

    // The proxy announces the content change (Updated at the pre-move outer 0)
    // THEN the reposition Moved { from: 0, to: 2, len: 1 } (owner-revised DD-40c
    // contract — a bare Moved is purely positional and would leave content stale).
    assert_eq!(
        plain.changes(),
        vec![
            ListChange::Updated { start: 0, len: 1 },
            ListChange::Moved {
                from: 0,
                to: 2,
                len: 1
            }
        ],
        "a repositioning update announces Updated (pre-move position) then Moved \
         (production contract)"
    );

    // The value-captured stream carries the new value (99) at each change's
    // relevant position: at the pre-move outer 0 for the Updated, and at the new
    // outer 2 for the Moved.
    let captured = vcap.captured();
    assert_eq!(
        captured,
        vec![
            CapturedChange {
                change: ListChange::Updated { start: 0, len: 1 },
                values: vec![99],
            },
            CapturedChange {
                change: ListChange::Moved {
                    from: 0,
                    to: 2,
                    len: 1
                },
                values: vec![99],
            }
        ]
    );

    // Replay reproduces the proxy's own post-move sweep, from the initial
    // snapshot alone (model-free).
    let replayed = replay(initial, &captured);
    assert_eq!(replayed, vec![20, 30, 99]);
    assert_eq!(replayed, full_sweep(&*sorted));
}

// ---------------------------------------------------------------------------
// ORACLE SELF-TEST #2 — a CAPTURED stream from a real VecModel, replayed,
// reproduces the model's own full sweep across an interleaved batch.
// ---------------------------------------------------------------------------

/// Drive a known batch of mutations on a `VecModel`, value-capture every emitted
/// change, then `replay(initial, &captured)` (model-free) and assert it equals
/// the model's final `item()` sweep. This is the exact shape the later
/// differential stages use; here the batch is fixed so the result is
/// deterministic.
#[test]
fn replay_oracle_captured_stream_reproduces_full_sweep() {
    let model = Rc::new(VecModel::from(vec![1, 2, 3]));
    let initial = full_sweep(&*model);

    let model_for_snap = Rc::clone(&model);
    let vcap = ValueCapture::new(&*model, move || full_sweep(&*model_for_snap));
    let plain = Capture::new(&*model);

    model.push(4); // Inserted { 3, 1 }
    model.insert(0, 0); // Inserted { 0, 1 }
    model.update(2, 22); // Updated  { 2, 1 }
    model.remove(4); // Removed  { 4, 1 }
    model.push(5); // Inserted { 4, 1 }

    // Sanity: the bare changes are exactly the five expected, in order.
    assert_eq!(
        plain.changes(),
        vec![
            ListChange::Inserted { start: 3, len: 1 },
            ListChange::Inserted { start: 0, len: 1 },
            ListChange::Updated { start: 2, len: 1 },
            ListChange::Removed { start: 4, len: 1 },
            ListChange::Inserted { start: 4, len: 1 },
        ]
    );

    let replayed = replay(initial, &vcap.captured());
    assert_eq!(
        replayed,
        full_sweep(&*model),
        "replaying the captured stream reproduces the model's own sweep"
    );
    // And the by-hand expected final contents.
    assert_eq!(replayed, vec![0, 1, 22, 3, 5]);
}

// ---------------------------------------------------------------------------
// ORACLE SELF-TEST #3 — the reference models match their by-hand definitions.
// ---------------------------------------------------------------------------

/// The four naive reference models compute exactly their documented results on
/// hand-picked inputs (including the stability- and boundary-sensitive cases).
#[test]
fn reference_models_match_by_hand() {
    // ref_sorted: stable — equal keys keep input order. Key on the high digit
    // so 21/22/20 all share key 2 and must stay in input order.
    let sorted = ref_sorted(&[30, 21, 22, 10, 20], |a: &i32, b: &i32| {
        (a / 10).cmp(&(b / 10))
    });
    assert_eq!(
        sorted,
        vec![10, 21, 22, 20, 30],
        "stable sort by tens digit"
    );

    // ref_filtered: passers in input order.
    let filtered = ref_filtered(&[1, 6, 2, 7, 3, 8], |x: &i32| *x > 5);
    assert_eq!(filtered, vec![6, 7, 8]);

    // ref_mapped: 1:1 projection.
    let mapped = ref_mapped(&[1, 2, 3], |x: &i32| x.to_string());
    assert_eq!(mapped, vec!["1", "2", "3"]);

    // ref_chained: concatenation a ++ b.
    let chained = ref_chained(&[1, 2], &[3, 4, 5]);
    assert_eq!(chained, vec![1, 2, 3, 4, 5]);
}

// ---------------------------------------------------------------------------
// STRATEGY / DIFFERENTIAL SELF-TESTS — prove the op-sequence generator always
// produces in-bounds ops AND that the replay oracle agrees with a plain-Vec
// shadow across an arbitrary generated batch (the real payoff of the infra).
// ---------------------------------------------------------------------------

proptest! {
    /// For ANY generated op-sequence, applying it to a `VecModel` never panics
    /// (every fractional index resolves in-bounds) and the model's final sweep
    /// equals the plain-`Vec` shadow driven by the SAME ops. This proves the
    /// strategy's index discipline AND that `VecModel` matches its trivial
    /// reference.
    #[test]
    fn vecmodel_matches_vec_shadow_over_random_ops(ops in op_sequence(0..40)) {
        let model = VecModel::<i32>::default();
        let mut shadow: Vec<i32> = Vec::new();
        for op in &ops {
            apply_op(&model, op);
            apply_op_to_vec(&mut shadow, op);
            prop_assert_eq!(full_sweep(&model), shadow.clone());
        }
    }

    /// The replay oracle agrees with the plain-`Vec` shadow over a random batch:
    /// value-capture every change the random ops emit, replay them (model-free)
    /// from the initial snapshot, and assert the replayed shadow equals BOTH the
    /// model sweep and the independently-driven plain-`Vec` shadow. Three-way
    /// agreement pins the oracle against an external reference, not just against
    /// the model.
    #[test]
    fn replay_oracle_agrees_with_vec_shadow_over_random_ops(
        seed in small_model(8),
        ops in op_sequence(0..30),
    ) {
        let model = Rc::new(VecModel::from(seed.clone()));
        let initial = full_sweep(&*model);
        let mut vec_shadow = seed;

        let model_for_snap = Rc::clone(&model);
        let vcap = ValueCapture::new(&*model, move || full_sweep(&*model_for_snap));
        for op in &ops {
            apply_op(&model, op);
            apply_op_to_vec(&mut vec_shadow, op);
        }

        let replayed = replay(initial, &vcap.captured());
        prop_assert_eq!(&replayed, &full_sweep(&*model));
        prop_assert_eq!(&replayed, &vec_shadow);
    }
}

// ---------------------------------------------------------------------------
// DIFFERENTIAL SELF-TESTS — each reference model vs. its real proxy over random
// inputs. These double as a smoke test that the infra plugs into the proxies.
// ---------------------------------------------------------------------------

proptest! {
    /// `SortedListModel` full-sweep == `ref_sorted` over a random small model,
    /// keyed on the value itself (ascending). Equal values exercise the
    /// stability tie-break.
    #[test]
    fn sorted_proxy_matches_ref_sorted(seed in small_model(10)) {
        let inner = VecModel::from(seed.clone());
        let asc: fn(&i32, &i32) -> Ordering = |a, b| a.cmp(b);
        let sorted = SortedListModel::new(inner, asc);
        prop_assert_eq!(full_sweep(&sorted), ref_sorted(&seed, |a, b| a.cmp(b)));
    }

    /// `FilteredListModel` full-sweep == `ref_filtered` over a random model.
    #[test]
    fn filtered_proxy_matches_ref_filtered(seed in small_model(10)) {
        let inner = VecModel::from(seed.clone());
        let gt0: fn(&i32) -> bool = |x| *x > 0;
        let filtered = FilteredListModel::new(inner, gt0);
        prop_assert_eq!(full_sweep(&filtered), ref_filtered(&seed, |x| *x > 0));
    }

    /// `MappedListModel` full-sweep == `ref_mapped` over a random model.
    #[test]
    fn mapped_proxy_matches_ref_mapped(seed in small_model(10)) {
        let inner = VecModel::from(seed.clone());
        let mapped = MappedListModel::new(inner, |x: &i32| x.wrapping_mul(2));
        prop_assert_eq!(full_sweep(&mapped), ref_mapped(&seed, |x| x.wrapping_mul(2)));
    }

    /// `ChainedListModel` full-sweep == `ref_chained` over a random model pair.
    #[test]
    fn chained_proxy_matches_ref_chained((a, b) in small_model_pair(8)) {
        let m1 = Rc::new(VecModel::from(a.clone()));
        let m2 = Rc::new(VecModel::from(b.clone()));
        let chained = ChainedListModel::new(Rc::clone(&m1), Rc::clone(&m2));
        prop_assert_eq!(full_sweep(&chained), ref_chained(&a, &b));
    }
}

// ---------------------------------------------------------------------------
// CAPTURE + COUNTING-WRAPPER SELF-TESTS — prove helpers #4 and #5 work.
// ---------------------------------------------------------------------------

/// `Capture` records changes in delivery order, `reset` scopes a window, and a
/// dropped `Capture` stops delivery (post-drop silence).
#[test]
fn capture_records_resets_and_stops_on_drop() {
    let model = VecModel::from(vec![1, 2]);

    let capture = Capture::new(&model);
    model.push(3);
    model.push(4);
    assert_eq!(
        capture.changes(),
        vec![
            ListChange::Inserted { start: 2, len: 1 },
            ListChange::Inserted { start: 3, len: 1 },
        ]
    );
    assert_eq!(capture.count(), 2);

    // reset scopes the next window.
    capture.reset();
    assert!(capture.is_empty());
    model.remove(0);
    assert_eq!(
        capture.changes(),
        vec![ListChange::Removed { start: 0, len: 1 }]
    );

    // Dropping the capture unsubscribes: a later mutation is not observed by a
    // freshly-grabbed handle to the old log.
    let log = capture.log_handle();
    drop(capture);
    let before = log.borrow().len();
    model.push(99);
    assert_eq!(
        log.borrow().len(),
        before,
        "post-drop mutation delivers nothing"
    );
}

/// `CountingCmp` bumps its counter once per comparator call, and the counter is
/// readable through a handle cloned before the wrapper is moved into the proxy.
/// A single incremental insert into a sorted proxy of `n = 64` rows makes only
/// `O(log n)` comparisons — far fewer than `n` — proving the wrapper observes
/// real per-call work on the production binary-search-insert path.
#[test]
fn counting_cmp_counts_calls_and_observes_incremental_insert() {
    // Shared inner so we can drive an insert AND read the comparator count.
    let inner = Rc::new(VecModel::from((0..64u32).collect::<Vec<_>>()));
    let cmp = CountingCmp::new(|a: &u32, b: &u32| a.cmp(b));
    let counter = cmp.handle();
    let sorted = SortedListModel::new(SharedInner(Rc::clone(&inner)), cmp.into_fn());

    assert!(counter.get() > 0, "the initial build performed comparisons");

    // Measure ONLY the single incremental insert.
    let before = counter.get();
    inner.push(64); // one new largest row -> binary-search-insert at the tail
    let insert_cost = counter.get() - before;

    // The incremental path is O(log2 n); for n = 64 that is ~6 comparisons. It
    // must be strictly less than n (which a full re-sort would exceed), and the
    // counter must have advanced (the wrapper actually counted).
    assert!(
        insert_cost > 0,
        "the insert performed at least one comparison"
    );
    assert!(
        insert_cost < 64,
        "incremental insert ({insert_cost}) is sub-linear, not a full re-sort"
    );
    assert!(
        insert_cost <= 12,
        "incremental insert ({insert_cost}) is within a generous 2*log2(64) bound"
    );

    // And the view absorbed the new row at the tail.
    assert_eq!(sorted.len(), 65);
    assert_eq!(sorted.item(64), Some(64));
}

/// `CountingPred` bumps its counter once per predicate call. The initial
/// `FilteredListModel` build sweeps every inner row exactly once, so the counter
/// equals the inner length after construction.
#[test]
fn counting_pred_counts_calls_on_initial_sweep() {
    let inner = VecModel::from((0..20i32).collect::<Vec<_>>());
    let pred = CountingPred::new(|x: &i32| *x % 2 == 0);
    let counter = pred.handle();
    let filtered = FilteredListModel::new(inner, pred.into_fn());

    // The build sweeps all 20 inner rows once each.
    assert_eq!(
        counter.get(),
        20,
        "initial kept-sweep evaluates the predicate once per inner row"
    );
    // And the view holds exactly the 10 even values, 0..20.
    assert_eq!(
        full_sweep(&filtered),
        (0..20).filter(|x| x % 2 == 0).collect::<Vec<_>>()
    );
}

/// `ListOp` apply/resolve never produces an out-of-bounds index, even for the
/// boundary `frac` values (0.0 and just-under-1.0) on tiny models.
#[test]
fn list_op_resolution_is_always_in_bounds() {
    let model = VecModel::<i32>::default();
    // Empty model: Remove/Update are no-ops, Insert clamps to 0, Push appends.
    assert_eq!(apply_op(&model, &ListOp::Remove { frac: 0.999 }), None);
    assert_eq!(
        apply_op(
            &model,
            &ListOp::Update {
                frac: 0.0,
                value: 7
            }
        ),
        None
    );
    assert_eq!(
        apply_op(
            &model,
            &ListOp::Insert {
                frac: 0.999,
                value: 1
            }
        ),
        Some(0)
    );
    assert_eq!(apply_op(&model, &ListOp::Push(2)), Some(1));
    // Now len == 2: a frac just under 1.0 resolves to the last index (1) for
    // remove/update, and to the tail (2) for insert.
    assert_eq!(
        apply_op(
            &model,
            &ListOp::Update {
                frac: 0.999,
                value: 9
            }
        ),
        Some(1)
    );
    assert_eq!(
        apply_op(
            &model,
            &ListOp::Insert {
                frac: 0.999,
                value: 3
            }
        ),
        Some(2)
    );
    assert_eq!(full_sweep(&model), vec![1, 9, 3]);
    assert_eq!(apply_op(&model, &ListOp::Remove { frac: 0.999 }), Some(2));
    assert_eq!(full_sweep(&model), vec![1, 9]);
}
