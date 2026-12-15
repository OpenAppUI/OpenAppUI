//! MTB/table SUITE — `TableModel::header` default-body duplicate-id `find`
//! semantics, the `header` OVERRIDE dispatch path, and `RowsModel` row/column
//! boundaries on single-column and empty-model shapes.
//!
//! Gap-map entries covered (Stage-A audit, subsystem "table"):
//!   * table.rs:214-219 `TableModel::header` default — duplicate-id `find`
//!     returns the FIRST match (a `find -> rfind`/`last` mutant survives because
//!     every existing fixture has unique ids).
//!   * table.rs:214-219 `TableModel::header` — the OVERRIDE path is never
//!     exercised; a virtual-dispatch regression that called the default even when
//!     overridden is invisible.
//!   * rows_model.rs:101-115 `RowsModel` — row/column boundaries on a
//!     single-column row type and an empty model (`cell`'s `self.rows.get(row)?`
//!     at the empty / `usize::MAX` boundary, and the columns snapshot for the
//!     single-column shape).
//!
//! Band-aid-immune observables: the resolved label STRING out of the default vs
//! override body (a stub returning a constant could not yield the distinct
//! labels), and actual `cell()` values / `columns()` lengths read back at the
//! boundaries.

use openapp_model::{
    CellValue, ColumnSpec, ColumnWidth, ModelRow, Notifier, RowsModel, TableChange, TableModel,
};

#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
enum Col {
    A,
    B,
}

// ===========================================================================
// 1. `header` default — duplicate-id `find` returns the FIRST match
// ===========================================================================
//
// The default body is `.iter().find(|c| c.id == col).map(|c| c.label.clone())`.
// With TWO columns sharing the same id, `find` returns the FIRST; `rfind`/`last`
// would return the SECOND. No existing fixture has duplicate ids, so a
// `find -> rfind` mutant is currently invisible. This fixture pins FIRST.

/// A fixture with a DUPLICATE column id (`Col::A` twice, labelled "First" /
/// "Second") and the default `header`.
struct DupIds {
    columns: Vec<ColumnSpec<Col>>,
    notifier: Notifier<TableChange>,
}

impl DupIds {
    fn new() -> Self {
        DupIds {
            columns: vec![
                ColumnSpec::new(Col::A, "First".to_string(), ColumnWidth::Auto)
                    .with_resizable(true),
                ColumnSpec::new(
                    Col::A,
                    // INTENTIONAL duplicate id
                    "Second".to_string(),
                    ColumnWidth::Auto,
                )
                .with_resizable(true),
            ],
            notifier: Notifier::<TableChange>::new(),
        }
    }
}

impl TableModel for DupIds {
    type Item = String;
    type ColumnId = Col;
    fn row_count_untracked(&self) -> usize {
        0
    }
    fn columns_untracked(&self) -> &[ColumnSpec<Col>] {
        &self.columns
    }
    fn cell_untracked(&self, _row: usize, _col: Col) -> Option<String> {
        None
    }
    // header NOT overridden — the default body is under test.
}

impl openapp_model::ModelPublisher for DupIds {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

#[test]
fn header_default_find_returns_the_first_duplicate_id_match() {
    let m = DupIds::new();
    assert_eq!(
        m.header(Col::A),
        Some("First".to_string()),
        "the default `find` returns the FIRST column with the id (rfind/last would yield \"Second\")"
    );
    // An id absent from the (duplicate-laden) column list still resolves None.
    assert_eq!(m.header(Col::B), None, "an absent id falls through to None");
}

// ===========================================================================
// 2. `header` OVERRIDE — the trait dispatch reaches an overriding impl
// ===========================================================================
//
// Every existing fixture uses the DEFAULT header. This fixture OVERRIDES
// `header` to return a dynamically-computed label DISTINCT from the
// `ColumnSpec::label`, proving the override is dispatched (not the default). A
// virtual-dispatch regression that called the default even when overridden is
// caught because the override's value (`col-A`) differs from the spec label
// (`spec-A`).

struct DynHeaders {
    columns: Vec<ColumnSpec<Col>>,
    notifier: Notifier<TableChange>,
}

impl DynHeaders {
    fn new() -> Self {
        DynHeaders {
            columns: vec![
                ColumnSpec::new(Col::A, "spec-A".to_string(), ColumnWidth::Auto)
                    .with_resizable(true),
                ColumnSpec::new(Col::B, "spec-B".to_string(), ColumnWidth::Auto)
                    .with_resizable(true),
            ],
            notifier: Notifier::<TableChange>::new(),
        }
    }
}

impl TableModel for DynHeaders {
    type Item = String;
    type ColumnId = Col;
    fn row_count_untracked(&self) -> usize {
        0
    }
    fn columns_untracked(&self) -> &[ColumnSpec<Col>] {
        &self.columns
    }
    fn cell_untracked(&self, _row: usize, _col: Col) -> Option<String> {
        None
    }
    // OVERRIDE: a dynamically-computed label, DISTINCT from ColumnSpec::label.
    fn header_untracked(&self, col: Col) -> Option<String> {
        Some(format!("col-{col:?}"))
    }
}

impl openapp_model::ModelPublisher for DynHeaders {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

#[test]
fn header_override_is_dispatched_not_the_default() {
    let dynamic = DynHeaders::new();
    // The OVERRIDE body computes "col-A"/"col-B" — distinct from the spec labels
    // "spec-A"/"spec-B". A virtual-dispatch regression calling the default would
    // surface "spec-A" here.
    assert_eq!(
        dynamic.header(Col::A),
        Some("col-A".to_string()),
        "the override body is dispatched (default would yield \"spec-A\")"
    );
    assert_eq!(dynamic.header(Col::B), Some("col-B".to_string()));

    // ...and a DEFAULT-using fixture in the SAME test still reaches the default
    // body — proving the default remains live, not shadowed.
    let defaulted = DupIds::new();
    assert_eq!(
        defaulted.header(Col::A),
        Some("First".to_string()),
        "a non-overriding fixture still resolves its label via the default body"
    );
}

// ===========================================================================
// 3. `RowsModel` — single-column row type boundaries
// ===========================================================================
//
// Existing RowsModel tests use the 2-field `Person` only. A single-field
// `#[derive(ModelRow)]` struct pins the columns snapshot for the 1-column shape and
// the `cell` `self.rows.get(row)?` None-on-OOB at the `usize::MAX` boundary.

/// A single-column derived row type.
#[derive(ModelRow)]
struct One {
    x: u32,
}

#[test]
fn single_column_rows_model_shape_and_bounds() {
    let m = RowsModel::from(vec![One { x: 7 }]);

    // The columns snapshot is field-count-correct for the single-column shape.
    assert_eq!(m.columns().len(), 1, "one column for a single-field row");
    assert_eq!(
        m.columns()[0].label,
        "x",
        "the column label is the field name"
    );
    assert_eq!(m.row_count(), 1);

    // The stored value, threaded through the derive-emitted typed column id.
    assert_eq!(
        m.cell(0, OneColumn::X),
        Some(CellValue::Int(7)),
        "the single cell carries the stored field value, typed"
    );

    // `Vec::get` returns None for any out-of-range row — the one-past-the-end and
    // the `usize::MAX` boundary both.
    assert_eq!(
        m.cell(1, OneColumn::X),
        None,
        "one-past-the-end row is None"
    );
    assert_eq!(
        m.cell(usize::MAX, OneColumn::X),
        None,
        "usize::MAX row is None (no off-by-one / unchecked-index)"
    );
}

// ===========================================================================
// 4. `RowsModel` — empty-model boundaries
// ===========================================================================
//
// `RowsModel::<R>::default()` has zero rows but the full columns snapshot.
// `cell(_, _)` on an empty model is None for EVERY row index, including
// `usize::MAX` — pinning `self.rows.get(row)?` returns None on an empty backing
// Vec at the extreme boundary (previously asserted only for a specific column on
// a 2-field model, never for `usize::MAX` on an empty model).

/// The canonical two-field row type (so the empty-model columns snapshot has the
/// expected width).
#[derive(ModelRow)]
struct Person {
    name: String,
    age: u32,
}

#[test]
fn empty_rows_model_has_columns_but_no_cells_at_any_index() {
    let empty = RowsModel::<Person>::default();

    // Zero rows, but the columns snapshot is still taken from `R::columns()`.
    assert_eq!(empty.row_count(), 0, "default model has no rows");
    assert_eq!(
        empty.columns().len(),
        2,
        "columns are snapshotted regardless of row count"
    );

    // Every cell access on the empty model is None — row 0, and the `usize::MAX`
    // boundary, for each column.
    assert_eq!(
        empty.cell(0, PersonColumn::Name),
        None,
        "row 0 on empty -> None"
    );
    assert_eq!(empty.cell(0, PersonColumn::Age), None);
    assert_eq!(
        empty.cell(usize::MAX, PersonColumn::Age),
        None,
        "usize::MAX on an EMPTY model -> None (get on an empty Vec at the extreme)"
    );
    assert_eq!(empty.cell(usize::MAX, PersonColumn::Name), None);
}
