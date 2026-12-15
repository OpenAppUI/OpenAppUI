//! mtb/derive (compile-PASS fixture) — a GENERIC `#[derive(ModelRow)]` struct
//! compiles when its where-clause supplies the bound the emitted cell body
//! actually needs: `CellValue: From<T>`.
//!
//! Driven by `t.pass(...)` in `tests/ui_derive_gaps.rs`. The derive threads the
//! struct's `#impl_generics` / `#ty_generics` / `#where_clause` through the
//! emitted `impl ModelRow for Pair<T>` (`lib.rs:151`), and the cell body is
//! `CellValue::from(self.a.clone())` (`lib.rs:136`) — `CellValue::from(..)`, NOT
//! `Into::into`. So a generic row needs `where CellValue: From<T>` (plus
//! `T: Clone` for the `.clone()` and `T: 'static` for `ModelRow: 'static`). With that
//! exact bound, `Pair<i32>` derives and its cells carry the real `Int` values.
//!
//! This pins BOTH that the generics are threaded (a mutant dropping
//! `#impl_generics`/`#ty_generics`/`#where_clause` makes this fail to compile)
//! AND that the conversion is `CellValue::from` (its companion compile-FAIL
//! fixture `derive_row_generic_wrong_bound.rs` proves the symmetric `T: Into<
//! CellValue>` bound does NOT suffice).

use openapp_model::{CellValue, ModelRow, RowsModel, TableModel};

#[derive(ModelRow)]
struct Pair<T>
where
    T: Clone + 'static,
    CellValue: From<T>,
{
    a: T,
    b: T,
}

/// Card `w5-58`: this was a trybuild compile-PASS fixture (a nested cargo
/// build per loop). It compiles with this family target and runs in-process,
/// so "it compiles and runs" is true by construction.
#[test]
fn derive_row_generic_compiles_and_runs() {
    // Concrete `Pair<i32>` — both fields are `i32`, which has `From<i32> for
    // CellValue` (=> `Int`). The generic threading compiled this monomorphization.
    let m = RowsModel::from(vec![Pair::<i32> { a: 1, b: 2 }]);

    assert_eq!(m.columns().len(), 2);
    // The PascalCased single-letter variants resolve, and the cells carry the
    // typed `Int` values read back through them.
    assert_eq!(m.cell(0, PairColumn::A), Some(CellValue::Int(1)));
    assert_eq!(m.cell(0, PairColumn::B), Some(CellValue::Int(2)));
}
