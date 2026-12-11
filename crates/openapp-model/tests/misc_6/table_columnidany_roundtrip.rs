//! W-20.2 WITNESS — `CellUpdated`'s type-erased `ColumnIdAny` round-trips back
//! to the concrete `ColumnId` AND compares equal, delivered through a REAL
//! `subscribe` listener into a listener-owned capture buffer.
//! Card: p5m-20 (docs/build/phase5.0-Model/p5m-20-tablemodel-trait-columnspec.md §4).
//! Registry: docs/build/phase5.0-Model/INDEX.md §5.
//!
//! Observable (band-aid-immune, AP#15): the fixture's `subscribe` registers a
//! table listener (DD-C `FnMut`) that captures each `&TableChange` into a
//! listener-owned `Rc<RefCell<Vec<RecoveredCol>>>` buffer — it `downcast_ref::
//! <Col>` on `CellUpdated.col` and pushes the recovered `Option<Col>`. A real
//! `TableChange::CellUpdated { row: 3, col: ColumnIdAny::new(Col::B) }` is
//! delivered through that real `subscribe` -> notify path; the buffer then holds
//! `Some(Col::B)`. The observable is the *recovered typed id pulled out of the
//! erased wrapper through the live listener buffer*, plus the standalone
//! equality witness — never a flag.
//!
//! Wrong-fixes this catches (is_red = true conceptually):
//!   (a) erasing into a bare `Box<dyn Any>` WITHOUT the `AnyEq` witness →
//!       `ColumnIdAny == ColumnIdAny` cannot be expressed → the `A != B` /
//!       `B == B` assertions fail to even compile or are always-false.
//!   (b) storing the `usize` discriminant instead of the typed id →
//!       `downcast_ref::<Col>()` returns `None` → the buffer never receives
//!       `Some(Col::B)`.
//! Both wrong-fixes fail the round-trip assertions through the real buffer.
//!
//! is_red = true — GREEN against correct wiring (downcast recovers the id
//! through the listener; equality holds); RED under the named wrong-fixes above.
//! Authored at execution against the real `subscribe`/`ColumnIdAny` this card
//! (over p5m-01's `AnyEq`) lands.

use openapp_model::ModelChannels;
use std::cell::RefCell;
use std::rc::Rc;

use openapp_model::{ColumnIdAny, ColumnSpec, ColumnWidth, Notifier, TableChange, TableModel};

#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
enum Col {
    A,
    B,
}

/// A different concrete column-id type, to prove cross-type recovery yields
/// `None` (not a panic) and cross-type equality is `false`.
#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
enum OtherEnum {
    X,
}

/// What the listener recovers out of a `CellUpdated` change: the row and the
/// downcast result of the erased column id.
type RecoveredCol = (usize, Option<Col>);

struct Sheet {
    columns: Vec<ColumnSpec<Col>>,
    notifier: Notifier<TableChange>,
}

impl Sheet {
    fn new() -> Self {
        Sheet {
            columns: vec![
                ColumnSpec::new(Col::A, "A".to_string(), ColumnWidth::Fixed(80.0)),
                ColumnSpec::new(Col::B, "B".to_string(), ColumnWidth::Fixed(80.0)),
            ],
            notifier: Notifier::<TableChange>::new(),
        }
    }

    /// Stand in for a real cell mutator: synchronously emit a `CellUpdated`
    /// carrying the typed column id, erased into a `ColumnIdAny`.
    fn touch_cell(&self, row: usize, col: Col) {
        self.notifier.notify(&TableChange::CellUpdated {
            row,
            col: ColumnIdAny::new(col),
        });
    }
}

impl TableModel for Sheet {
    type Item = String;
    type ColumnId = Col;

    fn row_count_untracked(&self) -> usize {
        1
    }

    fn columns_untracked(&self) -> &[ColumnSpec<Col>] {
        &self.columns
    }

    fn cell_untracked(&self, _row: usize, _col: Col) -> Option<String> {
        None
    }
}

impl openapp_model::ModelPublisher for Sheet {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

#[test]
fn cellupdated_columnidany_roundtrips_through_a_live_listener_buffer() {
    let model = Sheet::new();

    // The listener-owned capture buffer — the band-aid-immune observable.
    let buf: Rc<RefCell<Vec<RecoveredCol>>> = Rc::new(RefCell::new(Vec::new()));

    let buf_in = buf.clone();
    let _sub = model.subscribe(move |change: &TableChange| {
        if let TableChange::CellUpdated { row, col } = change {
            // Pull the concrete typed id back out of the erased wrapper.
            buf_in
                .borrow_mut()
                .push((*row, col.downcast_ref::<Col>().copied()));
        }
    });

    // Nothing captured before any mutation.
    assert!(buf.borrow().is_empty(), "no change before the mutation");

    // Deliver a real `CellUpdated { row: 3, col: erased Col::B }` through the
    // live `subscribe` -> notify path.
    model.touch_cell(3, Col::B);

    // The buffer ALREADY holds the recovered typed id, synchronously.
    let snapshot = buf.borrow();
    assert_eq!(snapshot.len(), 1, "exactly one CellUpdated delivered");
    assert_eq!(
        snapshot[0],
        (3, Some(Col::B)),
        "the listener recovered the typed Col::B from the erased ColumnIdAny"
    );
}

#[test]
fn downcast_recovers_the_concrete_id_and_wrong_type_is_none() {
    // The erased id recovers to its concrete type and ONLY to that type — a
    // wrong target type is `None` (no panic), proving the typed id is stored,
    // not a discriminant under a different witness.
    let erased = ColumnIdAny::new(Col::B);
    assert_eq!(erased.downcast_ref::<Col>(), Some(&Col::B));
    assert_eq!(erased.downcast_ref::<OtherEnum>(), None);
}

#[test]
fn columnidany_equality_witness_holds() {
    // The AnyEq witness (DD4) makes erased ids comparable. Same type + value →
    // equal; same type, different value → unequal; different concrete type →
    // unequal (never a panic).
    assert_eq!(ColumnIdAny::new(Col::B), ColumnIdAny::new(Col::B));
    assert_ne!(ColumnIdAny::new(Col::A), ColumnIdAny::new(Col::B));
    assert_ne!(ColumnIdAny::new(Col::A), ColumnIdAny::new(OtherEnum::X));
}
