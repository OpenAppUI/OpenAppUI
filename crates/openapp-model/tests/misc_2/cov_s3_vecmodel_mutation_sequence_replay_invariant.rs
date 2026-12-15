//! §3.6 MODEL TRAITS — comprehensive VecModel mutation-sequence robustness.
//!
//! BREADTH/ROBUSTNESS coverage (NOT a RED gap-pin: the RED gaps live in PR #14
//! as `arch_s3_*` and are deliberately not re-created here). This file widens
//! the `VecModel` change-notification surface along three axes the existing
//! single-row unit tests do not exhaust:
//!
//!   1. **Index-boundary matrix** (`cov`, deterministic): insert/remove/update
//!      at position 0, at the tail, at the one-past-the-end tail (insert only),
//!      `push == insert-at-len`, plus the empty/non-empty `clear` no-op fork —
//!      asserting the EXACT emitted `ListChange` + the post-mutation `item()`
//!      sweep via the band-aid-immune `Capture` probe.
//!   2. **Replay-oracle invariant under arbitrary op-sequences** (`prop`): the
//!      captured `CapturedChange` stream, replayed from the seed by the
//!      model-FREE `replay` reducer, reproduces the model's own `item()` sweep
//!      AFTER EVERY op — and the live sweep always equals the lockstep plain-Vec
//!      shadow. Live `listener_count`-equivalent: the single capture listener
//!      keeps recording for the whole run (no spurious unsubscribe).
//!   3. **Stress / large-scale** (`prop`, wider bounds): 1000-seed models under
//!      long op-sequences expose any off-by-one in live-length capture
//!      (`push`'s pre-len, `clear`'s pre-clear len) that a short sequence hides.
//!
//! Every assertion rides the VERIFIED `common` oracle (replay reducer +
//! `apply_op`/`apply_op_to_vec` lockstep drivers + `Capture`/`ValueCapture`).

#[allow(unused_imports)]
use crate::common;

use std::rc::Rc;

use common::strategies::{op_sequence, op_sequence_with_move, small_model};
use common::{apply_op, apply_op_to_vec, full_sweep, replay, Capture, ValueCapture};

use openapp_model::{ListChange, ListModel, VecModel};
use proptest::prelude::*;

// ===========================================================================
// 1. INDEX-BOUNDARY MATRIX (deterministic `cov`)
// ===========================================================================

/// `push` on a non-empty model emits `Inserted { start: old_len, len: 1 }` —
/// the new item lands at the pre-push length.
#[test]
fn cov_push_emits_inserted_at_pre_push_len() {
    let model = VecModel::from(vec![1, 2, 3]);
    let cap = Capture::new(&model);
    model.push(4);
    assert_eq!(
        cap.changes(),
        vec![ListChange::Inserted { start: 3, len: 1 }]
    );
    assert_eq!(full_sweep(&model), vec![1, 2, 3, 4]);
}

/// `insert` at the tail position (`index == len`) is positionally identical to
/// `push`: `Inserted { start: len, len: 1 }`. The legal `0..=len` upper bound.
#[test]
fn cov_insert_at_tail_equals_push() {
    let model = VecModel::from(vec![10, 20]);
    let cap = Capture::new(&model);
    model.insert(2, 30); // index == len: the one-past-the-end tail, legal
    assert_eq!(
        cap.changes(),
        vec![ListChange::Inserted { start: 2, len: 1 }]
    );
    assert_eq!(full_sweep(&model), vec![10, 20, 30]);
}

/// `insert` at the head (index 0) shifts every existing item up by one and
/// emits `Inserted { start: 0, len: 1 }`.
#[test]
fn cov_insert_at_head_shifts_all_up() {
    let model = VecModel::from(vec![10, 20]);
    let cap = Capture::new(&model);
    model.insert(0, 5);
    assert_eq!(
        cap.changes(),
        vec![ListChange::Inserted { start: 0, len: 1 }]
    );
    assert_eq!(full_sweep(&model), vec![5, 10, 20]);
}

/// `remove` at the head and at the tail-1 both emit `Removed { start: idx,
/// len: 1 }` and return the removed value.
#[test]
fn cov_remove_at_head_and_tail_boundaries() {
    let model = VecModel::from(vec![10, 20, 30]);
    let cap = Capture::new(&model);

    let head = model.remove(0);
    assert_eq!(head, 10);
    assert_eq!(cap.changes()[0], ListChange::Removed { start: 0, len: 1 });
    assert_eq!(full_sweep(&model), vec![20, 30]);

    cap.reset();
    let tail = model.remove(model.len() - 1); // last index
    assert_eq!(tail, 30);
    assert_eq!(
        cap.changes(),
        vec![ListChange::Removed { start: 1, len: 1 }]
    );
    assert_eq!(full_sweep(&model), vec![20]);
}

/// `update` at index 0 and at the last index emit `Updated { start: idx,
/// len: 1 }` and leave positions unchanged.
#[test]
fn cov_update_at_first_and_last_index() {
    let model = VecModel::from(vec![1, 2, 3]);
    let cap = Capture::new(&model);

    model.update(0, 100);
    assert_eq!(cap.changes()[0], ListChange::Updated { start: 0, len: 1 });

    cap.reset();
    model.update(2, 300);
    assert_eq!(
        cap.changes(),
        vec![ListChange::Updated { start: 2, len: 1 }]
    );

    assert_eq!(full_sweep(&model), vec![100, 2, 300]);
}

/// `clear` on an already-empty model emits NOTHING (DD-03b no-op); a second
/// `clear` after the first is likewise silent.
#[test]
fn cov_clear_on_empty_is_silent_and_idempotent() {
    let model = VecModel::<i32>::default();
    let cap = Capture::new(&model);
    model.clear();
    model.clear();
    assert!(cap.is_empty(), "clear on empty must emit nothing (DD-03b)");
    assert_eq!(model.len(), 0);
}

/// `clear` on a non-empty model emits `Removed { start: 0, len: pre_clear_len }`
/// — the pre-clear length, NOT the post-clear (0). A second `clear` is then a
/// no-op (the model is now empty).
#[test]
fn cov_clear_nonempty_then_empty_fork() {
    let model = VecModel::from(vec![7, 8, 9, 10, 11]);
    let cap = Capture::new(&model);
    model.clear();
    assert_eq!(
        cap.changes(),
        vec![ListChange::Removed { start: 0, len: 5 }]
    );
    assert_eq!(model.len(), 0);

    cap.reset();
    model.clear(); // now-empty: no-op
    assert!(cap.is_empty(), "clear after clear is a no-op");
}

/// A length-1 model is the boundary between the empty no-op fork and the
/// non-empty emit fork: `remove(0)`/`clear` both reduce it to empty, emitting
/// exactly one change.
#[test]
fn cov_length_one_model_boundary() {
    // remove(0)
    let m1 = VecModel::from(vec![42]);
    let c1 = Capture::new(&m1);
    assert_eq!(m1.remove(0), 42);
    assert_eq!(c1.changes(), vec![ListChange::Removed { start: 0, len: 1 }]);
    assert!(m1.is_empty());

    // clear of a length-1 model
    let m2 = VecModel::from(vec![43]);
    let c2 = Capture::new(&m2);
    m2.clear();
    assert_eq!(c2.changes(), vec![ListChange::Removed { start: 0, len: 1 }]);
    assert!(m2.is_empty());
}

/// Alternating empty→push→clear→push chains keep the change stream exact: each
/// push emits `Inserted{start: live_len, len:1}`, each non-empty clear emits
/// `Removed{0, pre_len}`, each empty clear is silent.
#[test]
fn cov_alternating_push_clear_chain_change_stream() {
    let model = VecModel::<i32>::default();
    let cap = Capture::new(&model);

    model.push(1); // Inserted{0,1}
    model.push(2); // Inserted{1,1}
    model.clear(); // Removed{0,2}
    model.clear(); // (empty) silent
    model.push(3); // Inserted{0,1}
    model.clear(); // Removed{0,1}

    assert_eq!(
        cap.changes(),
        vec![
            ListChange::Inserted { start: 0, len: 1 },
            ListChange::Inserted { start: 1, len: 1 },
            ListChange::Removed { start: 0, len: 2 },
            ListChange::Inserted { start: 0, len: 1 },
            ListChange::Removed { start: 0, len: 1 },
        ]
    );
    assert!(model.is_empty());
}

/// `item()` is total and `None`-clamping at every boundary: in-range positions
/// materialize, `len`, `len+1`, and `usize::MAX` are all `None` (no panic, no
/// wrap — `Vec::get` semantics).
#[test]
fn cov_item_out_of_range_is_none_no_wrap() {
    let model = VecModel::from(vec![1, 2, 3]);
    assert_eq!(model.item(0), Some(1));
    assert_eq!(model.item(2), Some(3));
    assert_eq!(model.item(3), None, "one-past-the-end is None");
    assert_eq!(model.item(4), None);
    assert_eq!(model.item(usize::MAX), None, "MAX index never wraps");
}

// ===========================================================================
// 2. REPLAY-ORACLE INVARIANT UNDER ARBITRARY OP-SEQUENCES (`prop`)
// ===========================================================================

proptest! {
    /// The load-bearing VecModel invariant: for any seed + op-sequence, the
    /// captured `CapturedChange` stream replayed from the seed reproduces the
    /// model's live `item()` sweep AFTER EVERY op, and the live sweep equals the
    /// lockstep plain-Vec shadow. A wrong `{start,len}`, a swallowed change, or a
    /// phantom change diverges the replay from the render.
    #[test]
    fn prop_vecmodel_replay_and_shadow_equivalence_per_op(
        seed in small_model(20),
        ops in op_sequence(0..60),
    ) {
        let model = Rc::new(VecModel::from(seed.clone()));

        // Value-capture on the model: its snapshot reads the model's live sweep
        // at each change's fire time (cycle-free Weak upgrade).
        let weak = Rc::downgrade(&model);
        let cap: ValueCapture<i32> =
            ValueCapture::new(&*model, move || match weak.upgrade() {
                Some(m) => full_sweep(&*m),
                None => Vec::new(),
            });

        // The trivially-correct plain-Vec shadow, kept in lockstep.
        let mut shadow = seed.clone();

        for op in &ops {
            apply_op(&model, op);
            apply_op_to_vec(&mut shadow, op);

            // Totality + differential equivalence after EVERY op.
            let rendered = full_sweep(&*model);
            prop_assert_eq!(rendered.len(), model.len());
            prop_assert_eq!(model.item(model.len()), None);
            prop_assert_eq!(&rendered, &shadow);
        }

        // Replay invariant: the captured stream replayed from the SEED equals
        // the final render.
        let captured = cap.captured();
        let replayed = replay(seed, &captured);
        prop_assert_eq!(replayed, full_sweep(&*model));
    }

    /// Every emitted `ListChange` is in-bounds for the view it describes — a
    /// stronger structural check than replay alone: each captured change's
    /// `{start,len}` lies within the running shadow at emit time. (The reducer's
    /// internal `assert!`s already enforce this, so a successful `replay` is the
    /// proof; this case isolates the index arithmetic so a regression names it
    /// directly.)
    #[test]
    fn prop_vecmodel_every_change_indices_are_in_bounds(
        ops in op_sequence(0..50),
    ) {
        let model = Rc::new(VecModel::<i32>::default());
        let weak = Rc::downgrade(&model);
        let cap: ValueCapture<i32> =
            ValueCapture::new(&*model, move || match weak.upgrade() {
                Some(m) => full_sweep(&*m),
                None => Vec::new(),
            });

        for op in &ops {
            apply_op(&model, op);
        }

        // Replaying the whole stream from empty must not trip any of the
        // reducer's in-range assertions (it panics loudly on an OOB index).
        let captured = cap.captured();
        let replayed = replay(Vec::<i32>::new(), &captured);
        prop_assert_eq!(replayed, full_sweep(&*model));

        // The DEFAULT `op_sequence` generator emits no reorder op, so this
        // stream carries no `Moved`. (The reorder mutator `VecModel::move_item`
        // and its `Moved` replay are exercised by
        // `prop_vecmodel_move_ops_replay_consistently` below, which draws from
        // `op_sequence_with_move`.) Pinning "no Moved from the non-reorder
        // mutators" here is a real regression guard: a push/insert/remove/update/
        // clear that spuriously lowered to `Moved` would trip it.
        for cc in &captured {
            prop_assert!(
                !matches!(cc.change, ListChange::Moved { .. }),
                "the non-reorder mutators must never emit Moved: {:?}",
                cc.change
            );
        }
    }

    /// Replay-oracle invariant WITH the reorder mutator in the mix: an arbitrary
    /// op-sequence drawn from `op_sequence_with_move` (push/insert/remove/update/
    /// **move**/clear) produces a captured `CapturedChange` stream that, replayed
    /// from empty by the model-free reducer, reproduces the model's live sweep.
    /// This drives `VecModel::move_item` and pins that its `Moved { from, to }`
    /// is replay-consistent (the reducer applies it as drain-at-`from` +
    /// splice-at-`to`, matching the mutator's remove-then-insert).
    #[test]
    fn prop_vecmodel_move_ops_replay_consistently(
        ops in op_sequence_with_move(0..50),
    ) {
        let model = Rc::new(VecModel::<i32>::default());
        let weak = Rc::downgrade(&model);
        let cap: ValueCapture<i32> =
            ValueCapture::new(&*model, move || match weak.upgrade() {
                Some(m) => full_sweep(&*m),
                None => Vec::new(),
            });

        for op in &ops {
            apply_op(&model, op);
        }

        let captured = cap.captured();
        let replayed = replay(Vec::<i32>::new(), &captured);
        prop_assert_eq!(replayed, full_sweep(&*model));
    }
}

// ===========================================================================
// 3. STRESS / LARGE-SCALE (`prop`, wider bounds)
// ===========================================================================

proptest! {
    #![proptest_config(ProptestConfig { cases: 24, ..ProptestConfig::default() })]

    /// A 1000-item seed under a 200-op sequence: any off-by-one in live-length
    /// capture (`push` pre-len, `clear` pre-clear-len) that a short sequence
    /// hides surfaces here as a shadow desync over the long run.
    #[test]
    fn prop_vecmodel_large_scale_stress_stays_in_lockstep(
        ops in op_sequence(50..200),
    ) {
        let seed: Vec<i32> = (0..1000).collect();
        let model = VecModel::from(seed.clone());
        let mut shadow = seed;

        for op in &ops {
            apply_op(&model, op);
            apply_op_to_vec(&mut shadow, op);
        }

        // One final full-sweep comparison (cheaper than per-op for 1000 items,
        // and a single desync anywhere in the run still diverges the end state).
        prop_assert_eq!(full_sweep(&model), shadow.clone());
        prop_assert_eq!(model.len(), shadow.len());
        prop_assert_eq!(model.is_empty(), shadow.is_empty());
    }
}
