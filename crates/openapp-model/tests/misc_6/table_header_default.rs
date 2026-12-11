//! W-20.3 WITNESS — the `header()` default body resolves a column's label from
//! `ColumnSpec::label`, and falls through to `None` for an absent id.
//! Card: p5m-20 (docs/build/phase5.0-Model/p5m-20-tablemodel-trait-columnspec.md §4).
//! Registry: docs/build/phase5.0-Model/INDEX.md §5.
//!
//! Observable (band-aid-immune, AP#15): a fixture that does NOT override
//! `header` returns `Some("Name")` for the column whose `ColumnSpec.label ==
//! "Name"` (id `Col::A`), and `None` for an id not present in `columns()`. The
//! observable is the resolved label STRING out of the default body — a stub that
//! returned a constant could not yield the distinct "Name"/"Email" labels, and
//! one that ignored absence could not yield `None`.
//!
//! is_red = false — compile-then-behave: the default method exists only once
//! this card lands the trait. Authored at execution against the real `header`
//! default body this card lands.

use openapp_model::{ColumnSpec, ColumnWidth, Notifier, TableChange, TableModel};

#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
enum Col {
    A,
    B,
    // A third variant that is intentionally NOT registered as a column, so we
    // can probe the absent-id `None` path with a well-typed id.
    Absent,
}

/// A fixture that deliberately does NOT override `header` — it exercises the
/// §4 default body verbatim.
struct Headers {
    columns: Vec<ColumnSpec<Col>>,
    notifier: Notifier<TableChange>,
}

impl Headers {
    fn new() -> Self {
        Headers {
            columns: vec![
                ColumnSpec::new(Col::A, "Name".to_string(), ColumnWidth::Auto)
                    .with_sortable(true)
                    .with_resizable(true),
                ColumnSpec::new(Col::B, "Email".to_string(), ColumnWidth::Auto)
                    .with_resizable(true),
            ],
            notifier: Notifier::<TableChange>::new(),
        }
    }
}

impl TableModel for Headers {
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

    // NOTE: `header` is intentionally NOT overridden — the default body is
    // under test.
}

impl openapp_model::ModelPublisher for Headers {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

#[test]
fn header_default_resolves_label_from_columnspec() {
    let m = Headers::new();

    // The default body finds the column by id and clones its label.
    assert_eq!(m.header(Col::A), Some("Name".to_string()));
    assert_eq!(m.header(Col::B), Some("Email".to_string()));
}

#[test]
fn header_default_is_none_for_an_absent_id() {
    let m = Headers::new();

    // A well-typed id that is not a column of this model falls through
    // `find` → `None`.
    assert_eq!(m.header(Col::Absent), None);
}
