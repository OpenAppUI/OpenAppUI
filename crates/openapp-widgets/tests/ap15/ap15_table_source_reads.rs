//! The table view's source bound brings no read method into scope.
//!
//! `TableViewSource` is the bound generic code over a table view names for
//! its `Item` and `ColumnId`. The reads a table view makes of its source carry
//! the model's own names (`row_count`, `columns`, `cell`, …). Were they
//! methods of a supertrait of the bound, generic code bounded by
//! `TableViewSource + TableModel` could not call `model.row_count()` (two
//! candidates), and code bounded by `TableViewSource` alone could call the
//! table view's internal reads.
//!
//! - source presence: the reads trait (`Source`) is private to the crate
//!   (`pub(crate) trait`), so its methods are not candidates of a method call
//!   made outside it;
//! - a generic function bounded by both traits reads the model through the
//!   model's names and compiles.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use crate::ap15_h1_input_doors::{production_lines, read, report};
use openapp_model::TableModel;
use openapp_widgets::TableViewSource;

/// Generic application code over a table's model: with both bounds in scope
/// each call names exactly one method, the model's. Never run: that it type
/// checks is the witness.
#[allow(dead_code)]
fn shape_of<S: TableViewSource + TableModel>(source: &S) -> (usize, usize) {
    (
        source.row_count(),
        source.columns().len() + source.columns_untracked().len() + source.row_count_untracked(),
    )
}

#[test]
fn table_view_source_reads_are_private_to_the_crate() {
    let src = production_lines(&read("openapp-widgets/src/table_source.rs")).join("\n");
    let mut offenders = Vec::new();
    if !src.contains("pub(crate) trait Source<Item, ColumnId>") {
        offenders.push(
            "the table view's reads are not a crate-private trait \
             (`pub(crate) trait Source<Item, ColumnId>`): a `pub trait` in a private \
             module still puts its methods in scope through the bound"
                .into(),
        );
    }
    if src.contains("pub trait Source<") {
        offenders.push("`pub trait Source<` is declared in table_source.rs".into());
    }
    report(
        "table-source-reads: a bound on `TableViewSource` puts the table view's reads in scope",
        &offenders,
    );
}
