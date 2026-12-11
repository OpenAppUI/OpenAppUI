//! Behavioural coverage for `RowsModel`'s notifying mutators (card
//! B3-rowsmodel-mutators).
//!
//! The source-presence witness `f2_rowsmodel_must_have_a_notifying_mutator`
//! (in `redx_advmodel_derive_label_and_rowsmodel_gaps.rs`) only proves the
//! *string* `self.notifier.notify(` appears in `rows_model.rs`. It is silent on
//! everything that actually matters — WHICH `TableChange` variant each mutator
//! emits, its `{start, len}` payload, the exact-once cardinality, the DD-03b
//! no-op cases, the refuse-before-mutation bounds atomicity (w7-19: an index
//! past the end is a typed `RowIndexError`, was a `Vec` bounds panic), and the
//! release-the-borrow-before-`notify` discipline (without which a listener that
//! reads the model mid-notification would hit a `RefCell` `BorrowError`). These
//! tests are that real coverage, mirroring `vec_model.rs`'s in-source tests for
//! the list-side equivalent.

use openapp_model::ModelChannels;
use std::cell::RefCell;
use std::rc::{Rc, Weak};

use openapp_model::{CellValue, ModelRow, RowIndexError, RowsModel, TableChange, TableModel};

/// A two-column row: an int id and a text name. `#[derive(ModelRow)]` maps `u32` to
/// `CellValue::Int` and `String` to `CellValue::Text`.
#[derive(ModelRow, Clone, Debug, PartialEq)]
struct TestRow {
    id: u32,
    name: String,
}

fn r(id: u32, name: &str) -> TestRow {
    TestRow {
        id,
        name: name.into(),
    }
}

/// A `PartialEq` capture of the (non-`Clone`, `#[non_exhaustive]`) `TableChange`
/// — just enough to assert the exact variant + payload a mutator emits.
#[derive(Debug, PartialEq)]
enum Rec {
    Inserted(usize, usize),
    Removed(usize, usize),
    Updated(usize, usize),
    Other,
}

fn rec(c: &TableChange) -> Rec {
    match c {
        TableChange::RowsInserted { start, len } => Rec::Inserted(*start, *len),
        TableChange::RowsRemoved { start, len } => Rec::Removed(*start, *len),
        TableChange::RowsUpdated { start, len } => Rec::Updated(*start, *len),
        _ => Rec::Other,
    }
}

/// Subscribe a recording listener; returns the shared log + the live
/// `Subscription` (kept alive by the caller).
fn recorder(model: &RowsModel<TestRow>) -> (Rc<RefCell<Vec<Rec>>>, openapp_model::Subscription) {
    let log: Rc<RefCell<Vec<Rec>>> = Rc::new(RefCell::new(Vec::new()));
    let log_in = log.clone();
    let sub = model.subscribe(move |c: &TableChange| {
        log_in.borrow_mut().push(rec(c));
    });
    (log, sub)
}

// ───────────────────────────── push ──────────────────────────────

#[test]
fn push_emits_rows_inserted_at_the_tail() {
    let model = RowsModel::from(vec![r(1, "a"), r(2, "b")]);
    let (log, _sub) = recorder(&model);

    model.push(r(3, "c"));

    assert_eq!(*log.borrow(), vec![Rec::Inserted(2, 1)]);
    assert_eq!(model.row_count(), 3);
    assert_eq!(model.cell(2, TestRowColumn::Id), Some(CellValue::Int(3)));
}

#[test]
fn push_on_empty_emits_inserted_at_zero() {
    let model = RowsModel::<TestRow>::default();
    let (log, _sub) = recorder(&model);

    model.push(r(9, "z"));

    assert_eq!(*log.borrow(), vec![Rec::Inserted(0, 1)]);
    assert_eq!(model.row_count(), 1);
}

// ──────────────────────────── insert ─────────────────────────────

#[test]
fn insert_emits_rows_inserted_at_index_and_shifts() {
    let model = RowsModel::from(vec![r(1, "a"), r(2, "b"), r(3, "c")]);
    let (log, _sub) = recorder(&model);

    model.insert(1, r(9, "mid")).unwrap();

    assert_eq!(*log.borrow(), vec![Rec::Inserted(1, 1)]);
    assert_eq!(model.row_count(), 4);
    // The new row is at index 1; the old row-1 shifted to index 2.
    assert_eq!(model.cell(1, TestRowColumn::Id), Some(CellValue::Int(9)));
    assert_eq!(model.cell(2, TestRowColumn::Id), Some(CellValue::Int(2)));
}

#[test]
fn insert_at_len_is_a_valid_tail_append() {
    let model = RowsModel::from(vec![r(1, "a"), r(2, "b")]);
    let (log, _sub) = recorder(&model);

    model.insert(2, r(3, "c")).unwrap(); // index == len is legal (Vec::insert)

    assert_eq!(*log.borrow(), vec![Rec::Inserted(2, 1)]);
    assert_eq!(model.row_count(), 3);
}

#[test]
fn insert_past_len_is_refused() {
    let model = RowsModel::from(vec![r(1, "a")]);
    assert_eq!(
        model.insert(3, r(2, "b")),
        Err(RowIndexError::PastEnd { index: 3, len: 1 })
    );
}

#[test]
fn insert_out_of_bounds_leaves_no_torn_state_and_emits_nothing() {
    let model = Rc::new(RowsModel::from(vec![r(1, "a"), r(2, "b")]));
    let (log, _sub) = recorder(&model);

    assert_eq!(
        model.insert(9, r(3, "c")),
        Err(RowIndexError::PastEnd { index: 9, len: 2 }),
        "an out-of-range insert must be refused"
    );
    // Refuse-before-mutation: the model is untouched and NO change was emitted.
    assert_eq!(model.row_count(), 2, "rows unchanged after the refusal");
    assert_eq!(model.cell(0, TestRowColumn::Id), Some(CellValue::Int(1)));
    assert_eq!(model.cell(1, TestRowColumn::Id), Some(CellValue::Int(2)));
    assert!(
        log.borrow().is_empty(),
        "a refused mutator emits no TableChange"
    );
}

// ──────────────────────────── remove ─────────────────────────────

#[test]
fn remove_returns_the_row_and_emits_removed() {
    let model = RowsModel::from(vec![r(1, "a"), r(2, "b"), r(3, "c")]);
    let (log, _sub) = recorder(&model);

    let got = model.remove(1).expect("index 1 is in range");

    assert_eq!(got, r(2, "b"), "remove returns the removed row");
    assert_eq!(*log.borrow(), vec![Rec::Removed(1, 1)]);
    assert_eq!(model.row_count(), 2);
    // The tail row shifted down into index 1.
    assert_eq!(model.cell(1, TestRowColumn::Id), Some(CellValue::Int(3)));
}

#[test]
fn remove_out_of_bounds_is_refused_and_emits_nothing() {
    let model = RowsModel::from(vec![r(1, "a")]);
    let (log, _sub) = recorder(&model);
    assert_eq!(
        model.remove(5),
        Err(RowIndexError::PastEnd { index: 5, len: 1 })
    );
    assert_eq!(
        model.remove(1),
        Err(RowIndexError::PastEnd { index: 1, len: 1 }),
        "index == len is out of range"
    );
    assert_eq!(model.row_count(), 1, "rows unchanged after the refusal");
    assert!(
        log.borrow().is_empty(),
        "a refused remove emits no TableChange"
    );
}

// ──────────────────────────── update ─────────────────────────────

#[test]
fn update_emits_rows_updated_and_replaces_in_place() {
    let model = RowsModel::from(vec![r(1, "a"), r(2, "b")]);
    let (log, _sub) = recorder(&model);

    model.update(1, r(99, "B!")).unwrap();

    assert_eq!(*log.borrow(), vec![Rec::Updated(1, 1)]);
    assert_eq!(model.row_count(), 2, "update never changes the count");
    assert_eq!(model.cell(1, TestRowColumn::Id), Some(CellValue::Int(99)));
    assert_eq!(
        model.cell(1, TestRowColumn::Name),
        Some(CellValue::Text("B!".into()))
    );
    // The untouched row is unchanged.
    assert_eq!(model.cell(0, TestRowColumn::Id), Some(CellValue::Int(1)));
}

#[test]
fn update_out_of_bounds_is_refused_and_emits_nothing() {
    let model = RowsModel::from(vec![r(1, "a")]);
    let (log, _sub) = recorder(&model);
    assert_eq!(
        model.update(2, r(2, "b")),
        Err(RowIndexError::PastEnd { index: 2, len: 1 })
    );
    assert_eq!(
        model.cell(0, TestRowColumn::Name),
        Some(CellValue::Text("a".into())),
        "the row is unchanged"
    );
    assert!(
        log.borrow().is_empty(),
        "a refused update emits no TableChange"
    );
}

// ──────────────────────────── clear ──────────────────────────────

#[test]
fn clear_on_nonempty_emits_removed_with_pre_clear_len() {
    let model = RowsModel::from(vec![r(1, "a"), r(2, "b"), r(3, "c")]);
    let (log, _sub) = recorder(&model);

    model.clear();

    assert_eq!(
        *log.borrow(),
        vec![Rec::Removed(0, 3)],
        "clear emits RowsRemoved {{ start: 0, len: pre-clear len }}"
    );
    assert_eq!(model.row_count(), 0);
}

#[test]
fn clear_on_already_empty_is_a_noop() {
    let model = RowsModel::<TestRow>::default();
    let (log, _sub) = recorder(&model);

    model.clear();

    assert!(
        log.borrow().is_empty(),
        "clear() on an empty model must emit nothing (DD-03b no-op)"
    );
    assert_eq!(model.row_count(), 0);
}

// ───────────────── borrow discipline (load-bearing) ──────────────

/// A listener that READS the model (`row_count` / `cell`) from inside its
/// callback must succeed — proving every mutator releases its `RefCell` borrow
/// **before** calling `notify`. If a mutator held `borrow_mut()` across
/// `notify`, this read would hit a `RefCell` `BorrowError` and panic. The
/// listener holds only a `Weak` to avoid an Rc cycle (model → notifier →
/// listener → model).
#[test]
fn a_listener_can_read_the_model_from_inside_notify() {
    let model: Rc<RowsModel<TestRow>> = Rc::new(RowsModel::from(vec![r(1, "a")]));

    type Observed = Rc<RefCell<Vec<(usize, Option<CellValue>)>>>;
    let observed: Observed = Rc::new(RefCell::new(Vec::new()));
    let observed_in = observed.clone();
    let weak: Weak<RowsModel<TestRow>> = Rc::downgrade(&model);

    let _sub = model.subscribe(move |_c: &TableChange| {
        // These reads take an immutable borrow of `rows`; they succeed ONLY if
        // the mutator already released its `borrow_mut()` before notifying.
        let m = weak.upgrade().expect("model alive for the test");
        let count = m.row_count();
        let cell = m.cell(count - 1, TestRowColumn::Id);
        observed_in.borrow_mut().push((count, cell));
    });

    model.push(r(2, "b"));
    model.update(0, r(7, "a2")).unwrap();

    assert_eq!(
        *observed.borrow(),
        vec![
            // push already landed before notify → count 2, last id 2.
            (2, Some(CellValue::Int(2))),
            // update landed before notify → count 2, last id (index 1) still 2.
            (2, Some(CellValue::Int(2))),
        ],
        "a listener reading the model mid-notify sees the post-mutation state \
         and never hits a RefCell BorrowError"
    );
}

/// Each mutator fires exactly one change per call — a sequence of mutations
/// produces one `Rec` each, in order. Guards against a future double-notify or
/// a missed notify.
#[test]
fn a_sequence_of_mutations_emits_one_change_each_in_order() {
    let model = RowsModel::<TestRow>::default();
    let (log, _sub) = recorder(&model);

    model.push(r(1, "a")); // Inserted(0,1)
    model.push(r(2, "b")); // Inserted(1,1)
    model.insert(1, r(3, "c")).unwrap(); // Inserted(1,1)
    model.update(0, r(9, "a2")).unwrap(); // Updated(0,1)
    model.remove(2).unwrap(); // Removed(2,1)
    model.clear(); // Removed(0, 2)

    assert_eq!(
        *log.borrow(),
        vec![
            Rec::Inserted(0, 1),
            Rec::Inserted(1, 1),
            Rec::Inserted(1, 1),
            Rec::Updated(0, 1),
            Rec::Removed(2, 1),
            Rec::Removed(0, 2),
        ]
    );
}
