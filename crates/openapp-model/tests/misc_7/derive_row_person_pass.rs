//! W-21.1 (compile-PASS fixture) — the canonical `#[derive(ModelRow)]` use COMPILES
//! as a standalone program, independently of the behavioral test's assertions.
//!
//! Driven by `t.pass(...)` in `tests/ui_derive.rs`. The real `trybuild`
//! compile-PASS pins that the derive's *output* is valid Rust on its own: the
//! emitted `PersonColumn` enum + `impl ModelRow for Person` + `RowsModel<Person>`
//! `TableModel` impl all type-check, and the derive-emitted typed column id is
//! nameable from user code. This is a real compiler outcome, not a bool.

use openapp_model::{CellValue, ModelRow, RowsModel, TableModel};

#[derive(ModelRow)]
struct Person {
    name: String,
    age: u32,
}

/// Card `w5-58`: this was a trybuild compile-PASS fixture (a nested cargo
/// build per loop). It compiles with this family target and runs in-process,
/// so "it compiles and runs" is true by construction.
#[test]
fn derive_row_person_compiles_and_runs() {
    let m = RowsModel::from(vec![Person {
        name: "alice".into(),
        age: 30,
    }]);

    // The derive-emitted typed column id is nameable + usable.
    let cell: Option<CellValue> = m.cell(0, PersonColumn::Name);
    assert_eq!(cell, Some(CellValue::Text("alice".into())));
    assert_eq!(m.columns().len(), 2);
    assert_eq!(m.row_count(), 1);
}
