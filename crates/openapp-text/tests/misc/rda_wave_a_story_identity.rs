//! S1a: persistent story addresses use identities, never current row/column indices.
use openapp_text::{
    Affinity, BytePos, CellCaret, CellParagraph, DocAddress, DocCaret, DocHistory,
    ResolvedDocAddress, RichDocModel, RichStyle, SnapshotSource, StyledParagraphCell, StyledString,
};

fn table_model() -> RichDocModel {
    let mut model = RichDocModel::new();
    model.insert_table_block(DocCaret::start(), 2, 2);
    model
}
fn table(model: &RichDocModel) -> &openapp_text::DocTable {
    model.block(1).as_table().unwrap()
}

#[test]
fn axis_identity_survives_insert_before_and_deleted_ids_do_not_retarget() {
    let mut model = table_model();
    let row = table(&model).row_id(1).unwrap();
    let col = table(&model).col_id(1).unwrap();
    assert_ne!(
        row.get(),
        col.get(),
        "axes share the model's nonreusing identity allocator"
    );
    assert!(model.insert_row(1, 0));
    assert!(model.insert_col(1, 0));
    assert_eq!(table(&model).row_id(2), Some(row));
    assert_eq!(table(&model).col_id(2), Some(col));
    assert_eq!(table(&model).row_index(row), Some(2));
    assert_eq!(table(&model).col_index(col), Some(2));
    assert!(model.delete_row(1, 2));
    assert!(model.delete_col(1, 2));
    assert_eq!(table(&model).row_index(row), None);
    assert_eq!(table(&model).col_index(col), None);
    assert!(model.insert_row(1, 2));
    assert!(model.insert_col(1, 2));
    assert_ne!(table(&model).row_id(2), Some(row));
    assert_ne!(table(&model).col_id(2), Some(col));
}

#[test]
fn native_undo_restores_axes_but_never_reuses_undone_or_restored_future_ids() {
    let mut model = table_model();
    let snapshot = model.clone();
    let row = table(&model).row_id(1);
    let col = table(&model).col_id(1);
    let mut history = DocHistory::new();
    history.snapshot(&model, DocCaret::start(), SnapshotSource::Structural);
    assert!(model.insert_row(1, 2));
    assert!(model.insert_col(1, 2));
    let retired_row = table(&model).row_id(2);
    let retired_col = table(&model).col_id(2);
    assert!(history.undo(&mut model, DocCaret::start()).is_some());
    assert_eq!(table(&model).row_id(1), row);
    assert_eq!(table(&model).col_id(1), col);
    assert!(history.redo(&mut model, DocCaret::start()).is_some());
    assert_eq!(table(&model).row_id(2), retired_row);
    assert_eq!(table(&model).col_id(2), retired_col);
    model.restore(&snapshot);
    assert!(model.insert_row(1, 2));
    assert!(model.insert_col(1, 2));
    assert_ne!(table(&model).row_id(2), retired_row);
    assert_ne!(table(&model).col_id(2), retired_col);
    assert_eq!(
        table(&snapshot).rows(),
        2,
        "snapshot storage remains independent"
    );
}

#[test]
fn cell_address_resolves_same_story_after_block_and_axis_shifts_and_clamps_utf8() {
    let mut model = table_model();
    let cell = StyledParagraphCell::default()
        .with_props(Default::default())
        .with_paras(vec![
            CellParagraph::default()
                .with_text(StyledString::with_text("é", RichStyle::plain()))
                .unwrap(),
            CellParagraph::default(),
            CellParagraph::default()
                .with_text(StyledString::with_text("🙂x", RichStyle::plain()))
                .unwrap(),
        ]);
    assert!(model.set_table_cell(1, openapp_model::CellAddr::new(1, 1), cell));
    let address = model
        .address_of(ResolvedDocAddress::Cell {
            caret: CellCaret::new(1, 1, 1, BytePos(5)),
            affinity: Affinity::Upstream,
        })
        .unwrap();
    let DocAddress::Cell {
        table: table_id,
        row,
        col,
        pos,
        ..
    } = address
    else {
        panic!("cell story")
    };
    assert_eq!(
        pos,
        BytePos(4),
        "two newline joins remain part of the cell story"
    );
    assert!(model.insert_row(1, 0));
    assert!(model.insert_col(1, 0));
    model.insert_paragraph_after_block(0);
    assert_eq!(
        model.resolve_address(address),
        Some(ResolvedDocAddress::Cell {
            caret: CellCaret::new(2, 2, 2, BytePos(4)),
            affinity: Affinity::Upstream
        })
    );
    assert!(model.delete_row(2, 2));
    assert_eq!(
        model.resolve_address(DocAddress::Cell {
            table: table_id,
            row,
            col,
            pos,
            affinity: Affinity::Upstream
        }),
        None,
        "deleted row identity cannot target its replacement"
    );
}

#[test]
fn body_and_atomic_addresses_keep_distinct_target_kinds() {
    let mut model = table_model();
    model.insert_text(DocCaret::start(), "éx");
    let body = model
        .address_of(ResolvedDocAddress::Document {
            caret: DocCaret {
                block: 0,
                pos: BytePos(1),
            },
            affinity: Affinity::Upstream,
        })
        .unwrap();
    assert_eq!(
        model.resolve_address(body),
        Some(ResolvedDocAddress::Document {
            caret: DocCaret::start(),
            affinity: Affinity::Upstream
        })
    );
    let atomic = model
        .address_of(ResolvedDocAddress::Atomic {
            block: 1,
            affinity: Affinity::Downstream,
        })
        .unwrap();
    assert!(
        model
            .address_of(ResolvedDocAddress::Document {
                caret: DocCaret {
                    block: 1,
                    pos: BytePos(0)
                },
                affinity: Affinity::Downstream
            })
            .is_none(),
        "an atomic unit is not a paragraph caret"
    );
    model.insert_paragraph_after_block(0);
    assert_eq!(
        model.resolve_address(atomic),
        Some(ResolvedDocAddress::Atomic {
            block: 2,
            affinity: Affinity::Downstream
        })
    );
    assert_eq!(
        model.block(2).as_table().unwrap().rows(),
        2,
        "identity resolution never flattens the table"
    );
}

#[test]
fn clipboard_tables_remint_all_axes_while_retaining_content_and_source_ids() {
    let mut model = table_model();
    assert!(model.set_table_cell(
        1,
        openapp_model::CellAddr::new(0, 0),
        StyledParagraphCell::with_text("copy", RichStyle::plain())
    ));
    let source = table(&model).clone();
    let clip = model.slice_in_range(
        DocCaret::start(),
        DocCaret {
            block: 2,
            pos: BytePos(0),
        },
    );
    model.insert_slice(
        DocCaret {
            block: 2,
            pos: BytePos(0),
        },
        &clip,
    );
    let tables = model
        .blocks()
        .filter_map(|block| block.as_table())
        .collect::<Vec<_>>();
    assert_eq!(
        tables.len(),
        2,
        "the native clipboard carried one whole table"
    );
    assert_eq!(tables[0].id(), source.id());
    assert_ne!(tables[1].id(), source.id());
    for index in 0..2 {
        assert_eq!(tables[0].row_id(index), source.row_id(index));
        assert_eq!(tables[0].col_id(index), source.col_id(index));
        for original in 0..2 {
            assert_ne!(tables[1].row_id(index), source.row_id(original));
            assert_ne!(tables[1].col_id(index), source.col_id(original));
        }
    }
    assert_eq!(tables[1].cell_or_default(0, 0).flat_text(), "copy");
}

#[test]
fn rejected_structure_edits_do_not_consume_identity_or_revision() {
    let mut model = table_model();
    let mut control = model.clone();
    let version = model.version();
    assert!(!model.insert_row(usize::MAX, 0));
    assert!(!model.insert_col(0, 0));
    assert!(!model.delete_row(1, 99));
    assert!(!model.delete_col(0, 0));
    assert_eq!(model.version(), version);
    assert!(model.insert_row(1, 2));
    assert!(control.insert_row(1, 2));
    assert_eq!(
        table(&model).row_id(2),
        table(&control).row_id(2),
        "rejected writes did not advance the allocator"
    );
}

#[test]
fn empty_axes_and_virtual_empty_cell_have_no_positional_identity_shortcut() {
    let mut model = RichDocModel::new();
    model.insert_table_block(DocCaret::start(), 0, 0);
    assert_eq!(table(&model).row_id(0), None);
    assert_eq!(table(&model).col_id(0), None);
    assert!(model.insert_row(1, 0));
    assert!(model.insert_col(1, 0));
    let address = model
        .address_of(ResolvedDocAddress::Cell {
            caret: CellCaret::new(1, 0, 0, BytePos(usize::MAX)),
            affinity: Affinity::Downstream,
        })
        .unwrap();
    assert_eq!(
        model.resolve_address(address),
        Some(ResolvedDocAddress::Cell {
            caret: CellCaret::new(1, 0, 0, BytePos(0)),
            affinity: Affinity::Downstream
        })
    );
}
