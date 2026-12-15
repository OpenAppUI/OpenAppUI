//! PROPERTY-ORACLE — `RowsModel` / `#[derive(ModelRow)]` cell round-trip + derive
//! label-mapping oracle.
//!
//! Subsystem: `property-oracle` (model-testing Stage-B). Covers property-oracle
//! gap entries:
//!
//!   * **#17 — ROWSMODEL/derive oracle:** `cell(row, col)` round-trips the
//!     stored field value for EVERY row and column; `row_count == Vec len`;
//!     out-of-range row (and `usize::MAX`) => `None`; `columns()` matches the
//!     field declaration order; `header(col)` returns the label.
//!   * **#23 — DERIVE pascal_variant / label round-trip (behavioral half):**
//!     the derive maps each `snake_case` field to a distinct PascalCase column
//!     variant and a label equal to the field name, for a representative set of
//!     field-name shapes (single segment, multi-segment, raw ident). Distinct
//!     field names produce DISTINCT column ids (the macro-shape reject arms +
//!     the duplicate-variant compile edge stay as trybuild witnesses, deferred
//!     to the derive subsystem; this asserts the behavioral round-trip the
//!     property-oracle owns).
//!
//! Band-aid-immune: the observable is the CAPTURED cell content read back
//! through each typed column id (a stub ignoring `col` could not distinguish
//! columns; one ignoring `row` could not distinguish rows; the TYPED
//! `CellValue` pins the variant family, so a stringly fallback surfaces
//! `Text("30")` where the oracle demands `Int(30)`), plus the exact label
//! strings in declaration order.

#[allow(unused_imports)]
use crate::common;

use openapp_model::{CellValue, ModelRow, RowsModel, TableModel};
use proptest::prelude::*;

// ---------------------------------------------------------------------------
// A FIXED multi-type derive fixture (#17). Field-name shapes also exercise the
// pascal_variant round-trip (#23): `name` (single), `last_seen` (multi-segment),
// `r#type` (raw ident -> `Type`).
// ---------------------------------------------------------------------------
#[derive(ModelRow)]
struct Person {
    name: String,
    age: u32,
    score: f64,
    active: bool,
    last_seen: i64,
    r#type: i32,
}

proptest! {
    // =======================================================================
    // #17 — cell(row, col) round-trips the stored field value for every row +
    // column; row_count, columns() order/labels, header(), and OOB-row None.
    // =======================================================================
    #[test]
    fn rows_model_cell_roundtrips_every_field(
        rows in proptest::collection::vec(
            (".{0,20}", any::<u32>(), -1e9f64..1e9, any::<bool>(), any::<i64>(), any::<i32>()),
            0..12,
        ),
    ) {
        // Build the row Vec from the generated tuples (and keep a shadow for the
        // oracle).
        let people: Vec<Person> = rows.iter().cloned().map(|(name, age, score, active, last_seen, r#type)| {
            Person { name, age, score, active, last_seen, r#type }
        }).collect();
        let shadow = rows.clone();

        let m = RowsModel::from(people);

        // row_count == Vec len.
        prop_assert_eq!(m.row_count(), shadow.len());

        // columns() matches the field DECLARATION ORDER + labels (= field names).
        let cols = m.columns();
        prop_assert_eq!(cols.len(), 6, "one column per named field");
        prop_assert_eq!(&cols[0].label, "name");
        prop_assert_eq!(&cols[1].label, "age");
        prop_assert_eq!(&cols[2].label, "score");
        prop_assert_eq!(&cols[3].label, "active");
        prop_assert_eq!(&cols[4].label, "last_seen");
        // raw-ident field `r#type`: the LABEL is the field NAME — both the label
        // and the PascalCase variant flow from one `unraw()`, so the label is
        // "type" (the field's name), not its escaped spelling "r#type", and the
        // variant is the plain `Type`.
        prop_assert_eq!(&cols[5].label, "type");

        // The derive-emitted typed column ids, in declaration order.
        prop_assert_eq!(cols[0].id, PersonColumn::Name);
        prop_assert_eq!(cols[1].id, PersonColumn::Age);
        prop_assert_eq!(cols[2].id, PersonColumn::Score);
        prop_assert_eq!(cols[3].id, PersonColumn::Active);
        prop_assert_eq!(cols[4].id, PersonColumn::LastSeen);
        prop_assert_eq!(cols[5].id, PersonColumn::Type);

        // cell(row, col) round-trips the stored field value AS A TYPED CellValue
        // for EVERY row and column.
        for (r, (name, age, score, active, last_seen, r#type)) in shadow.iter().enumerate() {
            prop_assert_eq!(m.cell(r, PersonColumn::Name), Some(CellValue::Text(name.clone())));
            prop_assert_eq!(m.cell(r, PersonColumn::Age), Some(CellValue::Int(i64::from(*age))));
            prop_assert_eq!(m.cell(r, PersonColumn::Score), Some(CellValue::Float(*score)));
            prop_assert_eq!(m.cell(r, PersonColumn::Active), Some(CellValue::Bool(*active)));
            prop_assert_eq!(m.cell(r, PersonColumn::LastSeen), Some(CellValue::Int(*last_seen)));
            prop_assert_eq!(m.cell(r, PersonColumn::Type), Some(CellValue::Int(i64::from(*r#type))));
        }

        // Out-of-range row (and usize::MAX) => None for every column.
        for col in [PersonColumn::Name, PersonColumn::Age, PersonColumn::Score,
                    PersonColumn::Active, PersonColumn::LastSeen, PersonColumn::Type] {
            prop_assert_eq!(m.cell(shadow.len(), col), None, "row == len is OOB");
            prop_assert_eq!(m.cell(usize::MAX, col), None, "usize::MAX is OOB");
        }

        // header(col) returns the label for each column (trait default reads the
        // column spec's label).
        prop_assert_eq!(m.header(PersonColumn::Name), Some("name".to_string()));
        prop_assert_eq!(m.header(PersonColumn::LastSeen), Some("last_seen".to_string()));
        prop_assert_eq!(m.header(PersonColumn::Type), Some("type".to_string()));
    }
}

// ---------------------------------------------------------------------------
// #23 — pascal_variant / distinctness round-trip over a SECOND fixture whose
// field names exercise the segment-splitting more thoroughly: single-char,
// multi-segment, trailing/internal digits, and a name that differs from
// another only by underscore placement (the collision-adjacent case — these
// MUST map to DISTINCT columns).
// ---------------------------------------------------------------------------
#[derive(ModelRow)]
struct Shapes {
    a: i32,
    a_b: i32,
    ab: i32,
    x1: i32,
    first_name_initial: i32,
}

#[test]
fn derive_pascal_variant_distinct_labels_and_ids() {
    let m = RowsModel::from(vec![Shapes {
        a: 1,
        a_b: 2,
        ab: 3,
        x1: 4,
        first_name_initial: 5,
    }]);

    let cols = m.columns();
    // Labels are the EXACT field names, in declaration order.
    let labels: Vec<&str> = cols.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(labels, vec!["a", "a_b", "ab", "x1", "first_name_initial"]);

    // The pascal-cased variant ids are DISTINCT — in particular `a_b` -> `AB`
    // and `ab` -> `Ab` must NOT collide (distinct field names => distinct ids).
    assert_eq!(cols[0].id, ShapesColumn::A);
    assert_eq!(cols[1].id, ShapesColumn::AB);
    assert_eq!(cols[2].id, ShapesColumn::Ab);
    assert_eq!(cols[3].id, ShapesColumn::X1);
    assert_eq!(cols[4].id, ShapesColumn::FirstNameInitial);

    // Distinctness, asserted directly on the ids (no two columns share an id).
    let ids = [
        ShapesColumn::A,
        ShapesColumn::AB,
        ShapesColumn::Ab,
        ShapesColumn::X1,
        ShapesColumn::FirstNameInitial,
    ];
    for i in 0..ids.len() {
        for j in (i + 1)..ids.len() {
            assert_ne!(
                ids[i], ids[j],
                "distinct fields must map to distinct column ids"
            );
        }
    }

    // The cell round-trip threads each distinct id to its own field value.
    assert_eq!(m.cell(0, ShapesColumn::A), Some(CellValue::Int(1)));
    assert_eq!(m.cell(0, ShapesColumn::AB), Some(CellValue::Int(2)));
    assert_eq!(m.cell(0, ShapesColumn::Ab), Some(CellValue::Int(3)));
    assert_eq!(m.cell(0, ShapesColumn::X1), Some(CellValue::Int(4)));
    assert_eq!(
        m.cell(0, ShapesColumn::FirstNameInitial),
        Some(CellValue::Int(5))
    );
}
