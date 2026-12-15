//! MTB/vec_model — OUT-OF-BOUNDS PANIC + NO-SPURIOUS-EMIT witnesses for the
//! three index-taking `VecModel` mutators (`insert` / `remove` / `update`),
//! plus the single-element `remove` boundary GREEN.
//!
//! Stage-A gap-map entries covered (subsystem `vec_model`):
//!   * `vec_model.rs:93-97  VecModel::insert — OOB panic (index > len)`
//!   * `vec_model.rs:105-113 VecModel::remove — OOB panic (index >= len)`
//!     + the remove-of-LAST-element / single-element GREEN return-value pin.
//!   * `vec_model.rs:120-124 VecModel::update — OOB panic (index >= len)`
//!
//! WHY band-aid-immune. Each panic arm is paired with a `catch_unwind` variant
//! that, AFTER swallowing the real panic, asserts on **stored state**:
//!   1. a `Capture`-style change buffer that must be EMPTY (no `Inserted` /
//!      `Removed` / `Updated` leaked before the panic), and
//!   2. the live model contents (`len()` + item-by-item) are UNCHANGED (no
//!      partial write / no shift observed).
//!
//! The observable is therefore a captured-change buffer + actual stored values
//! — never a bare bool or return value. A `#[should_panic]` twin pins the panic
//! itself. Together they kill the mutants named in the gap-map:
//!   - a `notify`-before-mutate REORDER (would leak a change into the buffer
//!     before panicking → buffer non-empty),
//!   - an OOB-to-no-op / clamp / `.get_mut()`-silently-skips mutant (would NOT
//!     panic → the `#[should_panic]` twin fails),
//!   - a `>=` vs `>` boundary slip at the `index == len` edge,
//!   - a mutant changing the returned `removed` binding (single-element GREEN).
//!
//! NOTE on the buffer subscriber inside a `catch_unwind`: the listener closure
//! is `UnwindSafe`-hostile (it holds an `Rc<RefCell<…>>`), so the model + buffer
//! handle are moved in via `AssertUnwindSafe`. That is sound here because we
//! re-establish all invariants by explicit assertion on the shared buffer and
//! the live model AFTER the unwind — we never observe a logically-torn value, we
//! observe the documented post-panic state (`Vec::insert`/`remove`/`[index]`
//! panic BEFORE the backing `Vec` is mutated, and the change is emitted only
//! AFTER the mutation, so a correct model leaves both buffer and contents
//! pristine).

use openapp_model::ModelChannels;
use std::cell::RefCell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;

use openapp_model::{ListChange, ListModel, VecModel};

/// Subscribe a change-recording listener BEFORE the mutation under test, so any
/// change leaked before a panic lands in the returned buffer. Returns the shared
/// buffer handle and the live `Subscription` (held by the caller to keep the
/// listener registered).
fn capture(model: &VecModel<i32>) -> (Rc<RefCell<Vec<ListChange>>>, openapp_model::Subscription) {
    let buf: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let buf_in = buf.clone();
    let sub = model.subscribe(move |c: &ListChange| {
        buf_in.borrow_mut().push(c.clone());
    });
    (buf, sub)
}

// ===========================================================================
// insert — OOB panic (index > len), no spurious emit
// ===========================================================================

/// `#[should_panic]` twin: `insert(index, _)` with `index > len()` panics
/// (Vec::insert bounds, DD-03f). Kills the OOB-to-no-op / clamp mutant: a model
/// that saturated the index or pushed-instead would NOT panic and would fail
/// this test.
#[test]
#[should_panic]
fn insert_past_len_panics() {
    // len 3; index 4 is strictly greater than len 3 → Vec::insert panics.
    let model: VecModel<i32> = VecModel::from(vec![1, 2, 3]);
    model.insert(4, 99);
}

/// Band-aid-immune pair: after the `insert` OOB panic is swallowed, the captured
/// change buffer is EMPTY (no `Inserted` leaked) AND the live contents are
/// unchanged. Kills the `notify`-before-`insert` reorder (would leave an
/// `Inserted { start: 4, len: 1 }` in the buffer before the panic).
#[test]
fn insert_past_len_emits_nothing_and_leaves_contents_intact() {
    let model: VecModel<i32> = VecModel::from(vec![1, 2, 3]);
    let (buf, _sub) = capture(&model);

    let result = catch_unwind(AssertUnwindSafe(|| {
        model.insert(4, 99); // index 4 > len 3 → panics
    }));
    assert!(
        result.is_err(),
        "insert(4, _) on a len-3 model must panic (index > len)"
    );

    // No change may have leaked into the buffer before the panic.
    assert!(
        buf.borrow().is_empty(),
        "insert OOB panic must emit NOTHING before panicking (a notify-before-insert \
         reorder would leak an Inserted here); buffer was {:?}",
        buf.borrow()
    );

    // Live contents are exactly the seed — no partial write, no shift.
    assert_eq!(model.len(), 3, "model length unchanged after the OOB panic");
    assert_eq!(model.item(0), Some(1));
    assert_eq!(model.item(1), Some(2));
    assert_eq!(model.item(2), Some(3));
    assert_eq!(
        model.item(3),
        None,
        "no item was appended by the failed insert"
    );
}

// ===========================================================================
// remove — OOB panic (index >= len), no spurious emit; + single-element GREEN
// ===========================================================================

/// `#[should_panic]` twin: `remove(index)` with `index == len()` panics. Kills
/// the OOB-to-no-op mutant.
#[test]
#[should_panic]
fn remove_at_len_panics() {
    // len 1; index 1 == len 1 → Vec::remove panics.
    let model: VecModel<i32> = VecModel::from(vec![10]);
    model.remove(1);
}

/// `#[should_panic]` twin: `remove(0)` on an EMPTY model panics (index 0 >= len
/// 0). Pins the remove-on-empty panic arm.
#[test]
#[should_panic]
fn remove_on_empty_panics() {
    let model: VecModel<i32> = VecModel::default(); // len 0
    model.remove(0);
}

/// Band-aid-immune pair: after the `remove` OOB panic, the buffer is EMPTY and
/// the single live item is unchanged. Kills the `notify`-before-`remove` reorder
/// (`remove` releases the borrow before notify, so the buffer ordering is the
/// only thing pinning the leak — a reorder would leak `Removed { start: 1, len:
/// 1 }`).
#[test]
fn remove_oob_emits_nothing_and_leaves_contents_intact() {
    let model: VecModel<i32> = VecModel::from(vec![10]); // len 1
    let (buf, _sub) = capture(&model);

    let result = catch_unwind(AssertUnwindSafe(|| {
        model.remove(1); // index 1 == len 1 → panics
    }));
    assert!(
        result.is_err(),
        "remove(1) on a len-1 model must panic (index >= len)"
    );

    assert!(
        buf.borrow().is_empty(),
        "remove OOB panic must emit NOTHING (a notify-before-remove reorder would \
         leak a Removed here); buffer was {:?}",
        buf.borrow()
    );
    assert_eq!(model.len(), 1, "model length unchanged after the OOB panic");
    assert_eq!(model.item(0), Some(10), "the single item is untouched");
}

/// GREEN single-element boundary: `remove(0)` on a one-element model returns the
/// ACTUAL stored value, empties the model, and emits exactly `Removed { start:
/// 0, len: 1 }`. Kills:
///   - a `start: 0 -> start: 1` / `len: 1 -> len: 0` literal mutation that the
///     interior 3-element test (which removes index 1) cannot distinguish at the
///     `len == 1` boundary, and
///   - a mutant changing the returned `removed` binding (e.g. `T::default()` /
///     a clone of a different slot): the returned value is asserted to be the
///     exact stored `42`.
#[test]
fn remove_last_element_returns_value_and_emits_start0_len1() {
    let model: VecModel<i32> = VecModel::from(vec![42]);
    let (buf, _sub) = capture(&model);

    let got = model.remove(0);
    assert_eq!(
        got, 42,
        "remove(0) must return the ACTUAL stored value (42)"
    );
    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Removed { start: 0, len: 1 }],
        "single-element remove emits exactly Removed {{ start: 0, len: 1 }} \
         (kills a start/len literal slip)"
    );
    assert_eq!(model.len(), 0);
    assert!(model.is_empty());
    assert_eq!(model.item(0), None);
}

// ===========================================================================
// update — OOB panic (index >= len), no spurious emit
// ===========================================================================

/// `#[should_panic]` twin: `update(index, _)` with `index == len()`
/// (one-past-end) panics on the `[index]` write. Kills a `.get_mut()`-silently-
/// no-ops mutant (which would NOT panic) and the `>=` vs `>` slip at the
/// `index == len` edge.
#[test]
#[should_panic]
fn update_at_len_panics() {
    let model: VecModel<i32> = VecModel::from(vec![1, 2, 3]); // len 3
    model.update(3, 99); // index 3 == len 3 → indexing panic
}

/// `#[should_panic]` twin: `update(usize::MAX, _)` panics (extreme OOB).
#[test]
#[should_panic]
fn update_usize_max_panics() {
    let model: VecModel<i32> = VecModel::from(vec![1, 2, 3]);
    model.update(usize::MAX, 99);
}

/// Band-aid-immune pair: after the `update` OOB panic, the buffer is EMPTY and
/// the live contents are byte-for-byte the seed (no partial write observed).
/// Kills the `notify`-before-index-write reorder (would leak an `Updated`).
#[test]
fn update_oob_emits_nothing_and_leaves_contents_intact() {
    let model: VecModel<i32> = VecModel::from(vec![1, 2, 3]); // len 3
    let (buf, _sub) = capture(&model);

    let result = catch_unwind(AssertUnwindSafe(|| {
        model.update(3, 99); // index 3 == len 3 → panics
    }));
    assert!(
        result.is_err(),
        "update(3, _) on a len-3 model must panic (index == len)"
    );

    assert!(
        buf.borrow().is_empty(),
        "update OOB panic must emit NOTHING (a notify-before-write reorder would \
         leak an Updated here); buffer was {:?}",
        buf.borrow()
    );
    assert_eq!(model.len(), 3, "length unchanged after the OOB panic");
    assert_eq!(model.item(0), Some(1));
    assert_eq!(model.item(1), Some(2));
    assert_eq!(model.item(2), Some(3), "no slot was partially written");
}
