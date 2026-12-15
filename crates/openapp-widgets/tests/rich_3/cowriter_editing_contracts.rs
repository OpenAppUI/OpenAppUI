//! Owner-approved CoWriter editing contracts: real public model/editor witnesses.
use openapp_text::ShapedRunStyle as _;
use openapp_text::{
    Affinity, BytePos, DocAddress, DocCaret, DocCharacterStyle, DocPaste, DocSelection,
    DocStyleError, DocTransactionError, ParagraphProps, RichDocModel, RichStyle, RunFormat,
    SharedRichDocModel, StyledTextModel as _,
};
use openapp_widgets::{rich_doc_area_shared, RichDocAreaHandle};
fn at(byte: usize) -> DocCaret {
    DocCaret {
        block: 0,
        pos: BytePos(byte),
    }
}
fn selection(m: &RichDocModel, a: usize, b: usize) -> DocSelection {
    let id = m.block(0).id();
    let address = |byte| DocAddress::Document {
        block: id,
        pos: BytePos(byte),
        affinity: Affinity::Downstream,
    };
    DocSelection::new(address(b)).with_anchor(Some(address(a)))
}
fn definition() -> DocCharacterStyle {
    DocCharacterStyle::new("stored".into()).with_character(RichStyle::plain())
}
#[test]
fn plain_prefix_replacement_retains_selected_destination_bold_and_italic() {
    let mut m = RichDocModel::new();
    m.push_paragraph("Original suffix", RichStyle::plain());
    m.set_run_format(at(0), at(15), RunFormat::Bold, true);
    m.set_run_format(at(0), at(15), RunFormat::Italic, true);
    let selected = selection(&m, 0, 8);
    m.paste_special(selected, DocPaste::Plain("Fresh")).unwrap();
    assert_eq!(m.full_text(), "Fresh suffix");
    let style = m.paragraph(0).text().style_at(BytePos(0));
    assert!(
        style.resolve().bold && style.resolve().italic,
        "G143: replacement must retain the selected destination run"
    );
}
#[test]
fn multiline_plain_prefix_replacement_uses_destination_size_on_every_new_line() {
    let mut m = RichDocModel::new();
    m.push_paragraph("Original suffix", RichStyle::plain());
    m.set_run_font_size(at(0), at(15), Some(18.0));
    let selected = selection(&m, 0, 8);
    m.paste_special(selected, DocPaste::Plain("First\nSecond"))
        .unwrap();
    assert_eq!(m.full_text(), "First\nSecond suffix");
    for i in 0..2 {
        assert_eq!(
            m.paragraph(i).text().style_at(BytePos(0)).resolve().size,
            Some(18.0),
            "G143: destination size on every pasted paragraph"
        );
    }
}
#[test]
fn collapsed_plain_paste_retains_existing_typing_boundary_policy() {
    let mut m = RichDocModel::new();
    m.push_paragraph("plain", RichStyle::plain());
    let mut selected = selection(&m, 0, 0);
    selected.anchor = None;
    m.paste_special(selected, DocPaste::Plain("x")).unwrap();
    assert_eq!(m.full_text(), "xplain");
    assert!(!m.paragraph(0).text().style_at(BytePos(0)).resolve().bold);
}
// Original committed adapter used the sanctioned generic path. The preserved
// consumer RED is recorded separately; this adapter now tests the guarded door.
fn rename(
    h: &RichDocAreaHandle,
    m: &SharedRichDocModel,
    id: &openapp_text::CharacterStyleId,
) -> Result<openapp_text::DocTransactionOutcome<()>, DocTransactionError<DocStyleError>> {
    let mut value = definition();
    value.name = "renamed".into();
    h.update_character_style(m.revision(), id, value)
        .map(|outcome| {
            openapp_text::DocTransactionOutcome::new((), outcome.changed, outcome.revision)
        })
}
#[test]
fn style_definition_change_preserves_pending_typing_and_undo() {
    openapp_widgets_testkit::on_main(|| {
        let mut d = RichDocModel::new();
        d.push_paragraph("body", RichStyle::plain());
        let id = d.create_character_style(definition()).unwrap();
        let m = SharedRichDocModel::new(d);
        let area = rich_doc_area_shared(m.clone());
        let h = area.handle();
        h.set_format(RunFormat::Bold, true);
        assert!(h.caret_format().bold.is_on());
        assert!(rename(&h, &m, &id).unwrap().changed);
        assert!(
            h.caret_format().bold.is_on(),
            "G149: definition changes preserve genuine pending Bold"
        );
        assert!(h.undo());
        assert_eq!(
            m.borrow_untracked().character_style(&id).unwrap().name,
            "stored"
        );
        assert!(h.redo());
        assert_eq!(
            m.borrow_untracked().character_style(&id).unwrap().name,
            "renamed"
        );
    });
}
#[test]
fn style_definition_change_refuses_composition_without_consuming_it() {
    openapp_widgets_testkit::on_main(|| {
        let (mut h, m, handle, _) = super::rda_wave_a_story_session::mounted_cell_with_seed(
            Some(("cell", RichStyle::plain())),
            "",
        );
        let id = handle
            .transaction(m.revision(), |draft, _| {
                draft.create_character_style(definition())
            })
            .unwrap()
            .value;
        h.tick_until_idle();
        h.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
            preedit: "ni".into(),
            cursor: Some((0, 2)),
        });
        h.tick_until_idle();
        let revision = m.revision();
        assert!(
            matches!(
                rename(&handle, &m, &id),
                Err(DocTransactionError::Rejected(DocStyleError::InputBusy))
            ),
            "G149: refuse before cancelling live input"
        );
        assert_eq!(m.revision(), revision);
        h.dispatch_event(&openapp_platform::UiEvent::ImeCommit { text: "你".into() });
        h.tick_until_idle();
        assert!(super::rda_wave_a_story_session::cell_text(&m).contains('你'));
    });
}
#[test]
fn stored_body_import_retains_raw_inherited_list_depth() {
    use openapp_text::{DocParagraphEdit, DocParagraphStyle, ListStyle};
    let mut m = RichDocModel::new();
    m.push_paragraph("item", RichStyle::plain());
    let id = m
        .create_paragraph_style(
            DocParagraphStyle::new("list".into())
                .with_paragraph(ParagraphProps::default().with_list(ListStyle::Numbered))
                .with_tab_stops(Default::default())
                .with_character(RichStyle::plain()),
        )
        .unwrap();
    let s = selection(&m, 0, 4);
    m.bind_paragraph_style(s, Some(&id)).unwrap();
    assert!(m.edit_paragraphs(s, DocParagraphEdit::IndentList));
    assert!(m.edit_paragraphs(s, DocParagraphEdit::IndentList));
    let raw = m.paragraph(0).props();
    assert_eq!(raw.list, ListStyle::None);
    assert_eq!(raw.list_level, 2);
    let formatting = m.paragraph(0).formatting().clone();
    m.push_stored_paragraph(
        openapp_text::StyledString::with_text("restored", RichStyle::plain()),
        raw,
        formatting.clone(),
    )
    .unwrap();
    assert_eq!(m.paragraph(1).formatting(), &formatting);
    assert_eq!(
        m.paragraph(1).props().list_level,
        2,
        "G148: stored raw depth must survive import before binding"
    );
}
#[test]
fn table_property_batch_preserves_live_grid_through_apply_and_native_history() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_platform::{Key, Modifiers};
        let (mut harness, m, h, root) = super::rda_wave_a_story_session::mounted_cell_with_seed(
            Some(("cell", RichStyle::plain())),
            "",
        );
        harness.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Escape,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build(),
        );
        harness.tick();
        let grid = {
            let rt = harness
                .app()
                .runtime(openapp_platform::WindowId::MAIN)
                .unwrap();
            let arena = rt.arena();
            let area = (arena.get(root).unwrap() as &dyn std::any::Any)
                .downcast_ref::<openapp_widgets::RichDocArea>()
                .unwrap();
            area.cell_selection_signal()
        };
        let before = grid.peek();
        assert!(!before.rects().is_empty());
        let table = m.borrow_untracked().block(1).id();
        assert!(
            h.set_table_cell_properties(
                m.revision(),
                table,
                &[(
                    openapp_model::CellAddr::new(0, 0),
                    openapp_text::DocCellProps::default()
                        .with_vertical_align(openapp_text::DocCellVerticalAlign::Bottom)
                )]
            )
            .unwrap()
            .changed
        );
        harness.tick();
        assert_eq!(
            grid.peek(),
            before,
            "G158: preserve orthogonal native grid selection"
        );
        assert!(h.undo());
        harness.tick();
        assert_eq!(
            grid.peek(),
            before,
            "G158: restore native grid with history"
        );
        assert!(h.redo());
        harness.tick();
        assert_eq!(grid.peek(), before);
    });
}
