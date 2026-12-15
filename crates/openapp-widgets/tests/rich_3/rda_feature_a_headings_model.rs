//! F5a new-API semantics; one combined model/AX AP18 remains due.
use openapp_text::{
    Affinity, BytePos, DocAddress, DocCaret, DocTextEdit, HeadingLevel, ParagraphProps,
    RichDocModel, RichStyle, SharedRichDocModel, StyledParagraphCell,
};
use openapp_widgets::rich_doc_area_shared;

#[test]
fn semantic_body_heading_is_independent_of_size_and_one_native_history_step() {
    let mut doc = RichDocModel::new();
    doc.insert_text(DocCaret::start(), "title");
    doc.push_paragraph("large plain", RichStyle::plain());
    doc.set_paragraph_props(1, ParagraphProps::default().with_font_size(Some(72.0)));
    let id = doc.block(0).id();
    let model = SharedRichDocModel::new(doc);
    let handle = rich_doc_area_shared(model.clone()).handle();
    let before = handle.edit_state();
    assert!(
        handle.outline().entries.is_empty(),
        "font size alone is not a heading"
    );
    handle.set_heading_level(Some(HeadingLevel::H2));
    let outline = handle.outline();
    assert_eq!(outline.revision, model.revision());
    assert_eq!(outline.entries.len(), 1);
    let entry = &outline.entries[0];
    assert_eq!(entry.title, "title");
    assert_eq!(entry.level.level(), 2);
    assert_eq!(
        entry.address,
        DocAddress::Document {
            block: id,
            pos: BytePos(0),
            affinity: Affinity::Downstream
        }
    );
    assert_eq!(
        model.borrow_untracked().paragraph(0).props().font_size,
        None
    );
    assert_eq!(
        model.borrow_untracked().paragraph(1).props().font_size,
        Some(72.0)
    );
    assert_eq!(handle.edit_state(), before);
    assert!(handle.undo());
    assert!(handle.outline().entries.is_empty());
    assert_eq!(handle.edit_state(), before);
    assert!(!handle.undo());
    assert!(handle.redo());
    assert_eq!(handle.outline().entries, outline.entries);
}

#[test]
fn cell_headings_share_selection_history_and_newline_flat_outline_addresses() {
    let (_harness, model, handle, _) =
        super::rda_wave_a_story_session::mounted_cell_with_seed(None, "first\nsecond");
    handle.select_all();
    let before = handle.edit_state();
    handle.set_heading_level(Some(HeadingLevel::H3));
    let outline = handle.outline();
    assert_eq!(
        outline
            .entries
            .iter()
            .map(|e| (e.title.as_str(), e.level))
            .collect::<Vec<_>>(),
        [("first", HeadingLevel::H3), ("second", HeadingLevel::H3)]
    );
    let addresses = outline
        .entries
        .iter()
        .map(|e| e.address)
        .collect::<Vec<_>>();
    for (address, byte) in addresses.iter().zip([0, 6]) {
        assert!(matches!(address, DocAddress::Cell { pos, .. } if pos.0 == byte));
        assert!(model.borrow_untracked().resolve_address(*address).is_some());
    }
    assert_eq!(handle.edit_state(), before);
    assert!(handle.undo());
    assert!(handle.outline().entries.is_empty());
    assert_eq!(handle.edit_state(), before);
    assert!(handle.redo());
    assert_eq!(handle.outline().entries, outline.entries);
    assert_eq!(
        handle.active_cell(),
        Some((
            handle.block_id_for_test(1),
            openapp_model::CellAddr::new(0, 0)
        ))
    );
    assert_eq!(
        model.borrow_untracked().paragraph(0).text().as_str(),
        "unrelated body"
    );
}

#[test]
fn outline_cell_identity_survives_row_insertion_and_native_undo() {
    let (_harness, model, handle, _) =
        super::rda_wave_a_story_session::mounted_cell_with_seed(None, "cell");
    handle.set_heading_level(Some(HeadingLevel::H1));
    let original = handle.outline();
    assert_eq!(original.entries.len(), 1);
    assert!(handle.insert_table_row(handle.block_id_for_test(1), 0));
    let moved = handle.outline();
    assert_eq!(moved.entries, original.entries);
    assert!(moved.revision > original.revision);
    assert_eq!(
        handle.active_cell(),
        Some((
            handle.block_id_for_test(1),
            openapp_model::CellAddr::new(1, 0)
        ))
    );
    assert!(handle.undo());
    assert_eq!(handle.outline().entries, original.entries);
    assert!(model
        .borrow_untracked()
        .resolve_address(original.entries[0].address)
        .is_some());
}

#[test]
fn outline_visits_body_then_original_table_cells_then_following_body() {
    let mut doc = RichDocModel::new();
    doc.insert_text(DocCaret::start(), "body");
    doc.insert_table_block(
        DocCaret {
            block: 0,
            pos: BytePos(4),
        },
        1,
        1,
    );
    doc.insert_text(
        DocCaret {
            block: 2,
            pos: BytePos(0),
        },
        "tail",
    );
    doc.set_paragraph_props(
        0,
        ParagraphProps::default().with_heading(Some(HeadingLevel::H1)),
    );
    doc.set_paragraph_props(
        2,
        ParagraphProps::default().with_heading(Some(HeadingLevel::H6)),
    );
    let mut cell = StyledParagraphCell::with_text("inside", RichStyle::plain());
    cell.paras[0].props.heading = Some(HeadingLevel::H2);
    assert!(doc.set_table_cell(1, openapp_model::CellAddr::new(0, 0), cell));
    let outline = doc.outline();
    assert_eq!(
        outline
            .entries
            .iter()
            .map(|e| e.title.as_str())
            .collect::<Vec<_>>(),
        ["body", "inside", "tail"]
    );
    assert!(
        matches!(outline.entries[0].address, DocAddress::Document { block, .. } if block == doc.block(0).id())
    );
    assert!(
        matches!(outline.entries[1].address, DocAddress::Cell { table, .. } if table == doc.block(1).id())
    );
    assert!(
        matches!(outline.entries[2].address, DocAddress::Document { block, .. } if block == doc.block(2).id())
    );
    assert_eq!(outline.entries[2].level.level(), 6);
}

#[test]
fn heading_props_and_original_block_identity_survive_split_merge_and_undo() {
    let mut doc = RichDocModel::new();
    doc.insert_text(DocCaret::start(), "firstlast");
    let original_id = doc.block(0).id();
    let model = SharedRichDocModel::new(doc);
    let handle = rich_doc_area_shared(model.clone()).handle();
    handle.set_heading_level(Some(HeadingLevel::H2));
    handle.set_caret(DocCaret {
        block: 0,
        pos: BytePos(5),
    });
    handle
        .transaction(model.revision(), |draft, state| {
            state.selection = draft
                .edit_text(state.selection, DocTextEdit::Split)
                .unwrap();
            state.body_return = state.selection.caret;
            Ok::<_, ()>(())
        })
        .unwrap();
    let split = handle.outline();
    assert_eq!(
        split
            .entries
            .iter()
            .map(|e| e.title.as_str())
            .collect::<Vec<_>>(),
        ["first", "last"]
    );
    assert!(split.entries.iter().all(|e| e.level == HeadingLevel::H2));
    assert!(handle.undo());
    assert_eq!(handle.outline().entries[0].title, "firstlast");
    assert!(handle.redo());
    assert_eq!(handle.outline().entries, split.entries);
    handle
        .transaction(model.revision(), |draft, state| {
            state.selection = draft
                .edit_text(state.selection, DocTextEdit::DeleteBackward)
                .unwrap();
            state.body_return = state.selection.caret;
            Ok::<_, ()>(())
        })
        .unwrap();
    let merged = handle.outline();
    assert_eq!(merged.entries.len(), 1);
    assert_eq!(merged.entries[0].title, "firstlast");
    assert!(
        matches!(merged.entries[0].address, DocAddress::Document { block, .. } if block == original_id)
    );
}

#[test]
fn heading_noop_ignores_unrelated_nan_and_clear_is_one_native_step() {
    let props = ParagraphProps::default()
        .with_font_size(Some(f32::NAN))
        .with_heading(Some(HeadingLevel::H2));
    let (_harness, model, handle, _) =
        super::rda_wave_a_story_session::mounted_cell_with_properties(
            Some(("cell", RichStyle::plain())),
            "",
            props,
        );
    let revision = model.revision();
    handle.set_heading_level(Some(HeadingLevel::H2));
    assert_eq!(model.revision(), revision);
    assert!(!handle.undo());
    handle.set_heading_level(None);
    assert!(handle.outline().entries.is_empty());
    assert!(handle.undo());
    assert_eq!(handle.outline().entries[0].level, HeadingLevel::H2);
    assert!(model
        .borrow_untracked()
        .block(1)
        .as_table()
        .unwrap()
        .cell_or_default(0, 0)
        .paras[0]
        .props
        .font_size
        .unwrap()
        .is_nan());
}
