//! F4a1 A-owned shared adapter consumers; included in B's one card AP18.
use openapp_text::{
    BytePos, DocCaret, ParagraphIndents, ParagraphProps, RichDocModel, RichStyle,
    SharedRichDocModel,
};
use openapp_widgets::rich_doc_area_shared;

#[test]
fn indent_handle_batch_preserves_body_selection_and_one_native_history_step() {
    let mut doc = RichDocModel::new();
    doc.insert_text(DocCaret::start(), "body");
    doc.push_paragraph("untouched", RichStyle::plain());
    let model = SharedRichDocModel::new(doc);
    let handle = rich_doc_area_shared(model.clone()).handle();
    handle.select(
        DocCaret::start()..DocCaret {
            block: 0,
            pos: BytePos(4),
        },
    );
    let state = handle.edit_state();
    let before = model.borrow_untracked().paragraph(1).version();
    let indents = ParagraphIndents::default()
        .with_left(12.0)
        .with_right(-2.0)
        .with_first_line(-4.0);
    handle.set_paragraph_indents(indents);
    assert_eq!(
        model.borrow_untracked().paragraph(0).props().indents,
        indents
    );
    assert_eq!(
        model.borrow_untracked().paragraph(1).props().indents,
        ParagraphIndents::default()
    );
    assert_eq!(model.borrow_untracked().paragraph(1).version(), before);
    assert_eq!(handle.edit_state(), state);
    assert!(handle.undo());
    assert_eq!(
        model.borrow_untracked().paragraph(0).props().indents,
        ParagraphIndents::default()
    );
    assert_eq!(handle.edit_state(), state);
    assert!(!handle.undo());
    assert!(handle.redo());
    assert_eq!(
        model.borrow_untracked().paragraph(0).props().indents,
        indents
    );
}

#[test]
fn cell_indent_normalization_and_noop_ignore_unrelated_stored_nan_and_keep_redo() {
    let props = ParagraphProps::default().with_font_size(Some(f32::NAN));
    let (_harness, model, handle, _) =
        super::rda_wave_a_story_session::mounted_cell_with_properties(
            Some(("cell", RichStyle::plain())),
            "",
            props,
        );
    handle.select_all();
    let state = handle.edit_state();
    let requested = ParagraphIndents::default()
        .with_left(f32::NAN)
        .with_right(f32::INFINITY)
        .with_first_line(-4.0);
    let expected = ParagraphIndents::default()
        .with_left(0.0)
        .with_right(0.0)
        .with_first_line(-4.0);
    handle.set_paragraph_indents(requested);
    let cell_props = || {
        model
            .borrow_untracked()
            .block(1)
            .as_table()
            .unwrap()
            .cell_or_default(0, 0)
            .paras[0]
            .props
    };
    assert_eq!(cell_props().indents, expected);
    assert!(cell_props().font_size.unwrap().is_nan());
    assert_eq!(handle.edit_state(), state);
    let revision = model.revision();
    handle.set_paragraph_indents(requested);
    assert_eq!(
        model.revision(),
        revision,
        "owned-field normalization no-op must be silent"
    );
    assert!(handle.undo());
    assert_eq!(cell_props().indents, ParagraphIndents::default());
    assert_eq!(handle.edit_state(), state);
    assert!(!handle.undo());
    handle.set_paragraph_indents(ParagraphIndents::default());
    assert!(
        handle.redo(),
        "an unchanged indent command must preserve existing Redo"
    );
    assert_eq!(cell_props().indents, expected);
    assert!(cell_props().font_size.unwrap().is_nan());
    assert_eq!(
        model.borrow_untracked().paragraph(0).text().as_str(),
        "unrelated body"
    );
}
