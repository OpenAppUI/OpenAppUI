//! W-21.1 (behavioral) — `#[derive(ModelRow)]` compiles, `RowsModel<Person>` exposes
//! the struct's fields as columns, and `cell(row, col)` returns the **actual
//! stored field value** threaded through the derive-emitted typed column id.
//!
//! Card: p5m-21 (docs/build/phase5.0-Model/p5m-21-model-derive-subcrate-row-rowsmodel.md §4).
//! Registry: docs/build/phase5.0-Model/INDEX.md.
//!
//! Band-aid-immune observable (AP#15): the **captured cell content** read back
//! through the generated `PersonColumn` id plus the **generated column labels**
//! — never a "did it derive" bool or a return value. A stub that ignored `col`
//! could not distinguish `Name` from `Age`; one that ignored `row` could not
//! distinguish row 0 (alice/30) from row 1 (bob/25); and because the cell type
//! is the TYPED `CellValue` (the reconciled §4 cell type), a stringly/`Any`
//! fallback would surface `Text("30")` where this test demands `Int(30)`.
//!
//! Reconciliation note: the card's §2 drafted `type Cell = String`, but it also
//! bound itself to "MODEL_VIEW.md §4 wins, RowsModel adapted". §4 has since been
//! finalized to `RowsModel<R>::Item = CellValue` (the derive emits a per-field
//! `Into<CellValue>`); p5m-22 landed `CellValue`. So the unified cell type is
//! `CellValue`, and this witness captures the typed value — a STRICTLY stronger
//! observable than the String draft (it pins the variant family, not just text).
//!
//! is_red = false — compile-then-behave (phase5.0-Async P5.0.2 doctrine): before
//! this card, `Person` cannot `#[derive(ModelRow)]` (the macro does not exist) — a
//! COMPILE error, not RED runtime state. Authored at execution against the real
//! landed derive + `RowsModel`.

use openapp_model::{CellValue, ModelRow, RowsModel, TableModel};

/// The Test-Strategy #6 canonical fixture (docs/CRATES.md:2838): two named
/// fields of two different supported types. `#[derive(ModelRow)]` emits the
/// `PersonColumn { Name, Age }` enum + `impl ModelRow for Person` from these fields.
#[derive(ModelRow)]
struct Person {
    name: String,
    age: u32,
}

#[test]
fn rows_model_exposes_fields_as_columns_and_cells_carry_the_typed_value() {
    let m = RowsModel::from(vec![
        Person {
            name: "alice".into(),
            age: 30,
        },
        Person {
            name: "bob".into(),
            age: 25,
        },
    ]);

    // Row count reflects the seeded Vec.
    assert_eq!(m.row_count(), 2);

    // The derive turned each named field into one column, in declaration order,
    // labelled by the field name (DD-C: label = field name string).
    let cols = m.columns();
    assert_eq!(cols.len(), 2, "one column per named field");
    assert_eq!(cols[0].label, "name");
    assert_eq!(cols[1].label, "age");

    // The id of each column is the derive-emitted typed enum variant — NOT an
    // opaque integer. Naming `PersonColumn::Name`/`Age` here only compiles
    // because the macro emitted that enum (DD-A).
    assert_eq!(cols[0].id, PersonColumn::Name);
    assert_eq!(cols[1].id, PersonColumn::Age);

    // THE load-bearing capture: the actual stored field value, selected by the
    // typed column id, surfaced as the TYPED `CellValue`.
    assert_eq!(
        m.cell(0, PersonColumn::Name),
        Some(CellValue::Text("alice".into())),
        "row-0 Name cell = the stored `name` field as Text"
    );
    assert_eq!(
        m.cell(1, PersonColumn::Age),
        Some(CellValue::Int(25)),
        "row-1 Age cell = the stored `age` field widened to Int(i64) — typed, \
         not the string \"25\""
    );
}

#[test]
fn cell_distinguishes_rows_columns_and_bounds() {
    let m = RowsModel::from(vec![
        Person {
            name: "alice".into(),
            age: 30,
        },
        Person {
            name: "bob".into(),
            age: 25,
        },
    ]);

    // Row 0 differs from row 1 in BOTH columns — the model cannot have ignored
    // `row` or `col` and still produce these four distinct values.
    assert_eq!(
        m.cell(0, PersonColumn::Name),
        Some(CellValue::Text("alice".into()))
    );
    assert_eq!(m.cell(0, PersonColumn::Age), Some(CellValue::Int(30)));
    assert_eq!(
        m.cell(1, PersonColumn::Name),
        Some(CellValue::Text("bob".into()))
    );
    assert_eq!(m.cell(1, PersonColumn::Age), Some(CellValue::Int(25)));

    // A row past the end is `None` (the out-of-range / load-not-ready signal),
    // for both the one-past-the-end and the `usize::MAX` boundary.
    assert_eq!(m.cell(2, PersonColumn::Name), None);
    assert_eq!(m.cell(usize::MAX, PersonColumn::Age), None);
}

#[test]
fn defaults_per_dd_c_and_empty_model() {
    // The derive's `ColumnSpec` defaults — those of `ColumnSpec::new`: width
    // Auto, neither sortable nor resizable. Read off a default (empty) model: `columns()` is snapshotted
    // from `R::columns()` regardless of row count.
    let empty = RowsModel::<Person>::default();
    assert_eq!(empty.row_count(), 0);
    let cols = empty.columns();
    assert_eq!(cols.len(), 2);
    for c in cols {
        assert_eq!(
            c.width,
            openapp_model::ColumnWidth::Auto,
            "DD-C: width = Auto"
        );
        assert!(!c.sortable, "DD-C: sortable = false");
        assert!(!c.resizable, "DD-C: resizable = false");
    }
    // An empty model has no cells.
    assert_eq!(empty.cell(0, PersonColumn::Name), None);
}

#[test]
fn header_defaults_to_the_field_name_label() {
    // The `TableModel::header` default looks the column up by id in `columns()`
    // and returns its label — so a derived model's header is the field name.
    let m = RowsModel::from(vec![Person {
        name: "alice".into(),
        age: 30,
    }]);
    assert_eq!(m.header(PersonColumn::Name), Some("name".to_string()));
    assert_eq!(m.header(PersonColumn::Age), Some("age".to_string()));
}
