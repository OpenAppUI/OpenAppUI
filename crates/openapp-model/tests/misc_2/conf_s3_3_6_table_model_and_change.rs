//! §3.6 CONFORMANCE — `TableModel<T>` trait + `TableChange` enum +
//! `ColumnSpec` / `ColumnWidth` / `ColumnIdAny` (MODEL_VIEW.md §4, lines
//! 138–213; checklist sections D & E).
//!
//! Every item is CONFORMANT per the STAGE-1 audit, so each test GREEN-asserts
//! the doc contract. The trait surface is exercised through the real
//! `RowsModel<R>` `TableModel` impl + a `#[derive(ModelRow)]` struct; the change
//! enum + erased id through the public `TableChange` / `ColumnIdAny` API.

use openapp_model::ModelChannels;
use openapp_model::{
    CellValue, ColumnIdAny, ColumnSpec, ColumnWidth, ModelRow, RowsModel, TableChange, TableModel,
};

#[derive(ModelRow)]
struct Person {
    name: String,
    age: u32,
}

// ── D. TableModel<T> trait ──────────────────────────────────────────────────

/// DOC: `fn row_count(&self) -> usize` (MODEL_VIEW.md §4:142). Conformant.
#[test]
fn conf_d_row_count_returns_row_count() {
    let m = RowsModel::from(vec![
        Person {
            name: "a".into(),
            age: 1,
        },
        Person {
            name: "b".into(),
            age: 2,
        },
    ]);
    let n: usize = m.row_count();
    assert_eq!(n, 2, "row_count() reports the live row count");
}

/// DOC: `fn columns(&self) -> &[ColumnSpec<Self::ColumnId>]` returns an
/// immutable slice (MODEL_VIEW.md §4:143). Conformant — one ColumnSpec per
/// field, in declaration order.
#[test]
fn conf_d_columns_returns_immutable_slice_one_per_field() {
    let m = RowsModel::<Person>::default();
    let cols: &[ColumnSpec<PersonColumn>] = m.columns();
    assert_eq!(cols.len(), 2, "one ColumnSpec per named field");
    assert_eq!(cols[0].label, "name", "column 0 is the first field");
    assert_eq!(cols[1].label, "age", "column 1 is the second field");
}

/// DOC: `fn cell(&self, row, col) -> Option<Self::Item>` returns an OWNED
/// `Option<Item>`, addressed by the TYPED column id (MODEL_VIEW.md §4:144).
/// Conformant — in-range yields `Some`, out-of-range yields `None`.
#[test]
fn conf_d_cell_returns_owned_option_by_typed_column_id() {
    let m = RowsModel::from(vec![Person {
        name: "alice".into(),
        age: 30,
    }]);
    let v: Option<CellValue> = m.cell(0, PersonColumn::Name);
    assert_eq!(v, Some(CellValue::Text("alice".into())));
    assert_eq!(m.cell(0, PersonColumn::Age), Some(CellValue::Int(30)));
    assert_eq!(
        m.cell(99, PersonColumn::Name),
        None,
        "out-of-range row yields None, never a panic"
    );
}

/// DOC: `fn header(&self, col) -> Option<String>` defaults to the column's
/// `ColumnSpec::label` (MODEL_VIEW.md §4:147–153). Conformant — default impl
/// returns the field-name label, `None` for an unknown column.
#[test]
fn conf_d_header_default_returns_columnspec_label() {
    let m = RowsModel::<Person>::default();
    assert_eq!(
        m.header(PersonColumn::Name),
        Some("name".to_string()),
        "header() defaults to ColumnSpec::label for the column"
    );
    assert_eq!(m.header(PersonColumn::Age), Some("age".to_string()));
}

/// DOC: `fn subscribe(&self, listener: impl FnMut(&TableChange)) -> Subscription`
/// (MODEL_VIEW.md §4:155). Conformant — returns a droppable Subscription
/// registered on the model (no panic; count behavior validated in the
/// subscription/synchrony conformance file).
#[test]
fn conf_d_subscribe_returns_droppable_subscription() {
    let m = RowsModel::<Person>::default();
    let sub = m.subscribe(|_c: &TableChange| {});
    drop(sub); // RAII handle drops cleanly
}

/// DOC: `ColumnId` is TYPED (non-negotiable) — a user-defined enum, not opaque
/// integers (MODEL_VIEW.md §4:181–187). Conformant — the derive emits a
/// per-field `PersonColumn` enum that IS the model's `ColumnId`, distinguishing
/// columns by variant.
#[test]
fn conf_d_column_id_is_a_typed_enum_not_opaque_integers() {
    let m = RowsModel::from(vec![Person {
        name: "x".into(),
        age: 7,
    }]);
    // The two columns are distinguished by typed variant, and resolve to
    // distinct typed cell values — not by an opaque integer index.
    assert_eq!(
        m.cell(0, PersonColumn::Name),
        Some(CellValue::Text("x".into()))
    );
    assert_eq!(m.cell(0, PersonColumn::Age), Some(CellValue::Int(7)));
    assert_ne!(
        PersonColumn::Name,
        PersonColumn::Age,
        "variants are distinct"
    );
}

/// DOC: `ColumnSpec<Id>` carries id, label, width, sortable, resizable
/// (MODEL_VIEW.md §4:156–162). Conformant — all five fields are present and
/// constructible.
#[test]
fn conf_d_columnspec_carries_all_five_fields() {
    let spec = ColumnSpec::new(
        PersonColumn::Name,
        "Name".to_string(),
        ColumnWidth::Fixed(120.0),
    )
    .with_sortable(true);
    assert_eq!(spec.id, PersonColumn::Name);
    assert_eq!(spec.label, "Name");
    assert_eq!(spec.width, ColumnWidth::Fixed(120.0));
    assert!(spec.sortable);
    assert!(!spec.resizable);
}

/// DOC: `ColumnWidth` is `Fixed(f32) | Flex(u16) | Auto` (MODEL_VIEW.md §4:158).
/// Conformant — three variants, each constructible and read back through the
/// type's own answers. `ColumnWidth` is `#[non_exhaustive]` (P1), so the
/// exhaustive-match totality witness lives in the crate's own unit tests
/// (`table::column_width_totality`).
#[test]
fn conf_d_columnwidth_has_three_variants() {
    let unused = |_| f32::NAN;
    assert_eq!(ColumnWidth::Fixed(48.0).resolve(0.0, unused), 48.0);
    assert_eq!(ColumnWidth::Fixed(48.0).flex_weight(), None);
    assert_eq!(ColumnWidth::Flex(2).flex_weight(), Some(2));
    assert_eq!(
        ColumnWidth::Flex(2).resolve(0.0, |weight| f32::from(weight) * 10.0),
        20.0
    );
    assert_eq!(ColumnWidth::Auto.resolve(7.0, unused), 7.0);
    assert_eq!(ColumnWidth::Auto.flex_weight(), None);
}

/// DOC: `ColumnIdAny` is a type-erased column id with an equality witness; used
/// only in change notifications; cross-type ids compare UNEQUAL, never panic
/// (MODEL_VIEW.md §4:189; DD4). Conformant.
#[test]
fn conf_d_columnidany_equality_witness_cross_type_unequal_no_panic() {
    #[derive(Copy, Clone, Eq, PartialEq, Hash)]
    enum A {
        X,
        Y,
    }
    #[derive(Copy, Clone, Eq, PartialEq, Hash)]
    enum B {
        Z,
    }
    assert_eq!(
        ColumnIdAny::new(A::X),
        ColumnIdAny::new(A::X),
        "same type+value equal"
    );
    assert_ne!(
        ColumnIdAny::new(A::X),
        ColumnIdAny::new(A::Y),
        "same type diff value unequal"
    );
    // The load-bearing DD4 guarantee: a cross-type compare is UNEQUAL, not a
    // panic.
    assert_ne!(
        ColumnIdAny::new(A::X),
        ColumnIdAny::new(B::Z),
        "cross-type erased ids compare unequal and never panic"
    );
}

/// DOC: `ColumnIdAny::downcast_ref` recovers the concrete id when the type
/// matches, else `None` (MODEL_VIEW.md §4:189). Conformant.
#[test]
fn conf_d_columnidany_downcast_ref_roundtrips() {
    #[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
    enum Col {
        B,
    }
    let erased = ColumnIdAny::new(Col::B);
    assert_eq!(erased.downcast_ref::<Col>(), Some(&Col::B));
    assert_eq!(
        erased.downcast_ref::<u32>(),
        None,
        "wrong target type is None"
    );
}

// ── E. TableChange enum ─────────────────────────────────────────────────────

/// DOC: `TableChange` is `#[non_exhaustive]` with 6 variants — RowsInserted,
/// RowsRemoved, RowsUpdated, CellUpdated, ColumnsChanged, Reset (MODEL_VIEW.md
/// §4:165–174). Conformant — all six constructible; CellUpdated carries the
/// erased ColumnIdAny.
#[test]
fn conf_e_tablechange_six_variants_exist_with_doc_payloads() {
    #[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
    enum Col {
        A,
    }
    let variants = [
        TableChange::RowsInserted { start: 0, len: 1 },
        TableChange::RowsRemoved { start: 1, len: 2 },
        TableChange::RowsUpdated { start: 2, len: 3 },
        TableChange::CellUpdated {
            row: 4,
            col: ColumnIdAny::new(Col::A),
        },
        TableChange::ColumnsChanged,
        TableChange::Reset,
    ];
    let mut seen = Vec::new();
    for v in variants {
        // #[non_exhaustive] forces a wildcard arm — the documented forward-compat
        // posture.
        let tag = match v {
            TableChange::RowsInserted { start, len } => {
                assert_eq!((start, len), (0, 1));
                "rows_ins"
            }
            TableChange::RowsRemoved { .. } => "rows_rem",
            TableChange::RowsUpdated { .. } => "rows_upd",
            TableChange::CellUpdated { row, col } => {
                assert_eq!(row, 4);
                assert_eq!(col.downcast_ref::<Col>(), Some(&Col::A));
                "cell_upd"
            }
            TableChange::ColumnsChanged => "cols",
            TableChange::Reset => "reset",
        };
        seen.push(tag);
    }
    assert_eq!(
        seen,
        vec!["rows_ins", "rows_rem", "rows_upd", "cell_upd", "cols", "reset"]
    );
}

/// DOC: `CellUpdated { row, col }` carries a type-erased `ColumnIdAny` the view
/// downcasts back to its concrete `ColumnId` (MODEL_VIEW.md §4:170 + :189).
/// Conformant.
#[test]
fn conf_e_cell_updated_carries_erased_column_view_downcasts() {
    #[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
    enum Col {
        Email,
    }
    let change = TableChange::CellUpdated {
        row: 7,
        col: ColumnIdAny::new(Col::Email),
    };
    match change {
        TableChange::CellUpdated { row, col } => {
            assert_eq!(row, 7);
            assert_eq!(
                col.downcast_ref::<Col>(),
                Some(&Col::Email),
                "the view recovers its concrete ColumnId from the erased payload"
            );
        }
        _ => panic!("expected CellUpdated"),
    }
}
