//! Existing native raw-import entry points must own the captured definition they store.
use openapp_paint::Color;
use openapp_text::{
    BytePos, DocCharacterStyle, DocLayoutIndex, DocParagraphStyle, ParagraphFormatting,
    ParagraphProps, RichDocModel, RichStyle, StyledParagraphCell, StyledTextModel as _, TextStyle,
};
fn base() -> TextStyle {
    TextStyle::plain(14.0, Color::rgb(0, 0, 0))
}
fn actual_height(model: &RichDocModel, in_cell: bool) -> f32 {
    let mut index = DocLayoutIndex::new();
    index.relayout(model, &base(), 500.0);
    if in_cell {
        let openapp_text::BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
            panic!("original native table")
        };
        rows[0].cells[0].paras[0].shaped.height()
    } else {
        index.entries()[0].shaped().unwrap().height()
    }
}
fn explicit_height(size: f32) -> f32 {
    let mut d = RichDocModel::new();
    d.push_paragraph(
        "native",
        RichStyle::plain()
            .with_font_size(Some(size))
            .with_bold(true),
    );
    actual_height(&d, false)
}
#[test]
fn native_body_import_from_retired_scope_adopts_captured_character_definition() {
    crate::common::on_main(|| {
        let binding = {
            let mut source = RichDocModel::new();
            let id = source
                .create_character_style(
                    DocCharacterStyle::new("Portable character".into()).with_character(
                        RichStyle::plain()
                            .with_font_size(Some(48.0))
                            .with_bold(true),
                    ),
                )
                .unwrap();
            source.character_style_binding(&id).unwrap()
        };
        let original_id = binding.id().clone();
        let mut receiver = RichDocModel::new();
        receiver.push_paragraph("native", RichStyle::plain().with_named_style(Some(binding)));
        let expected = explicit_height(48.0);
        assert!(expected > 40.0);
        assert_eq!(actual_height(&receiver,false),expected,"owned captured binding really reaches native original glyph geometry after source retirement");
        let stored = receiver
            .paragraph(0)
            .text()
            .style_at(BytePos(0))
            .named_style
            .as_ref()
            .unwrap();
        assert!(
            receiver.character_style(stored.id()).is_some(),
            "native imported run must belong to the receiving style bank"
        );
        assert_ne!(stored.id(), &original_id);
        assert_eq!(stored.definition().character.font_size, Some(48.0));
    });
}
#[test]
fn native_cell_import_adopts_paragraph_definition_without_changing_outer_cell_props() {
    crate::common::on_main(|| {
        let binding = {
            let mut source = RichDocModel::new();
            let id = source
                .create_paragraph_style(
                    DocParagraphStyle::new("Portable paragraph".into())
                        .with_tab_stops(Default::default())
                        .with_paragraph(ParagraphProps::default().with_font_size(Some(48.0)))
                        .with_character(RichStyle::plain().with_bold(true)),
                )
                .unwrap();
            source.paragraph_style_binding(&id).unwrap()
        };
        let original_id = binding.id().clone();
        let mut cell = StyledParagraphCell::with_text("native", RichStyle::plain());
        cell.paras[0].formatting = ParagraphFormatting::default().with_named_style(Some(binding));
        cell.props.fill = Some(Color::rgb(31, 141, 81));
        let original_props = cell.props;
        let mut receiver = RichDocModel::new();
        receiver.push_table(1, 1);
        assert!(receiver.set_table_cell(0, openapp_model::CellAddr::new(0, 0), cell));
        let expected = explicit_height(48.0);
        assert!(expected > 40.0);
        assert_eq!(
            actual_height(&receiver, true),
            expected,
            "retired source paragraph defaults reach the original native cell glyphs"
        );
        let stored = receiver.block(0).as_table().unwrap().cell_or_default(0, 0);
        assert_eq!(stored.props, original_props);
        let binding = stored.paras[0].formatting.named_style.as_ref().unwrap();
        assert!(
            receiver.paragraph_style(binding.id()).is_some(),
            "imported native paragraph carrier must be owned by the receiving bank"
        );
        assert_ne!(binding.id(), &original_id);
    });
}
#[test]
fn native_same_identity_old_snapshot_import_keeps_its_actual_definition_and_bank_consistent() {
    crate::common::on_main(|| {
        let mut receiver = RichDocModel::new();
        let id = receiver
            .create_character_style(
                DocCharacterStyle::new("Snapshot".into()).with_character(
                    RichStyle::plain()
                        .with_font_size(Some(28.0))
                        .with_bold(true),
                ),
            )
            .unwrap();
        let captured = receiver.character_style_binding(&id).unwrap();
        assert!(receiver
            .update_character_style(
                &id,
                DocCharacterStyle::new("Snapshot".into()).with_character(
                    RichStyle::plain()
                        .with_font_size(Some(36.0))
                        .with_bold(true)
                )
            )
            .unwrap());
        assert_eq!(
            receiver.character_style(&id).unwrap().character.font_size,
            Some(36.0)
        );
        receiver.push_paragraph(
            "native",
            RichStyle::plain().with_named_style(Some(captured)),
        );
        assert_eq!(actual_height(&receiver,false),explicit_height(28.0),"actual original imported glyphs still use the immutable captured28 definition, not bank36");
        let stored = receiver
            .paragraph(0)
            .text()
            .style_at(BytePos(0))
            .named_style
            .as_ref()
            .unwrap();
        assert_eq!(receiver.character_style(stored.id()).unwrap().character.font_size,stored.definition().character.font_size,"same scoped ID is insufficient: actual imported binding definition and receiving bank definition must agree");
        assert_ne!(stored.id(), &id);
    });
}
