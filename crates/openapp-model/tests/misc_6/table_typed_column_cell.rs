//! W-20.1 WITNESS — a typed `ColumnId` + `cell(row, col)` returns the actual
//! stored cell value through the typed column id.
//! Card: p5m-20 (docs/build/phase5.0-Model/p5m-20-tablemodel-trait-columnspec.md §4).
//! Registry: docs/build/phase5.0-Model/INDEX.md §5.
//!
//! Observable (band-aid-immune, AP#15): a hand-written `impl TableModel` over a
//! tiny fixture (`enum Col { A, B }`, `type ColumnId = Col`, `type Item =
//! String`) whose `cell(row, col)` returns the **actual stored field value** —
//! `cell(0, Col::A) == Some("alice")`, `cell(0, Col::B) == Some("a@x")`, and
//! `columns()[0].id == Col::A`. The observable is the *returned cell content
//! threaded through the typed column id*, not a bool or a return value: a stub
//! that ignored `col` could not distinguish A from B, and one that ignored `row`
//! could not distinguish row 0 from row 1.
//!
//! is_red = false — compile-then-behave (phase5.0-Async P5.0.2 precedent): the
//! gap is a COMPILE ERROR before this card lands `TableModel` / `ColumnSpec` /
//! `ColumnWidth`; no RED runtime state can exist before the trait does. Authored
//! at execution against the real trait surface this card lands.

use openapp_model::{ColumnSpec, ColumnWidth, Notifier, TableChange, TableModel};

#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
enum Col {
    A,
    B,
}

/// A tiny two-row, two-column table: each row is `(name, email)`, column `A` is
/// the name and column `B` is the email.
struct People {
    rows: Vec<(String, String)>,
    columns: Vec<ColumnSpec<Col>>,
    notifier: Notifier<TableChange>,
}

impl People {
    fn new() -> Self {
        People {
            rows: vec![
                ("alice".to_string(), "a@x".to_string()),
                ("bob".to_string(), "b@x".to_string()),
            ],
            columns: vec![
                ColumnSpec::new(Col::A, "Name".to_string(), ColumnWidth::Flex(1))
                    .with_sortable(true)
                    .with_resizable(true),
                ColumnSpec::new(Col::B, "Email".to_string(), ColumnWidth::Auto)
                    .with_resizable(true),
            ],
            notifier: Notifier::<TableChange>::new(),
        }
    }
}

impl TableModel for People {
    type Item = String;
    type ColumnId = Col;

    fn row_count_untracked(&self) -> usize {
        self.rows.len()
    }

    fn columns_untracked(&self) -> &[ColumnSpec<Col>] {
        &self.columns
    }

    fn cell_untracked(&self, row: usize, col: Col) -> Option<String> {
        let r = self.rows.get(row)?;
        // The cell value is selected BY the typed column id — this is the
        // band-aid-immune thread: A reads the name field, B reads the email.
        Some(match col {
            Col::A => r.0.clone(),
            Col::B => r.1.clone(),
        })
    }
}

impl openapp_model::ModelPublisher for People {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

#[test]
fn cell_returns_the_stored_value_threaded_through_the_typed_column() {
    let m = People::new();

    // The actual stored field value, selected by the typed column id.
    assert_eq!(m.cell(0, Col::A), Some("alice".to_string()));
    assert_eq!(m.cell(0, Col::B), Some("a@x".to_string()));

    // The typed column id is preserved in the spec — not collapsed to an
    // opaque integer.
    assert_eq!(m.columns()[0].id, Col::A);
    assert_eq!(m.columns()[1].id, Col::B);
}

#[test]
fn cell_distinguishes_rows_and_columns_and_bounds() {
    let m = People::new();

    // Row 1 differs from row 0 (the fixture cannot have ignored `row`).
    assert_eq!(m.cell(1, Col::A), Some("bob".to_string()));
    assert_eq!(m.cell(1, Col::B), Some("b@x".to_string()));

    // A row past the end is `None` (the load-not-ready / out-of-range signal).
    assert_eq!(m.cell(2, Col::A), None);
    assert_eq!(m.cell(usize::MAX, Col::B), None);

    // row_count reflects the live state.
    assert_eq!(m.row_count(), 2);
}
