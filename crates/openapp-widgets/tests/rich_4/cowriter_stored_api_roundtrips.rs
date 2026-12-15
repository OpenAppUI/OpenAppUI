//! Real stored-API consumers: captured raw graphs, atomic character batches and native field ink.
use openapp_text::*;
use openapp_widgets::rich_doc_area_shared;
fn paragraph(name: &str, size: Option<f32>) -> DocParagraphStyle {
    DocParagraphStyle::new(name.into())
        .with_paragraph(ParagraphProps::default().with_font_size(size))
        .with_tab_stops(Default::default())
        .with_character(RichStyle::plain())
}
fn character(name: &str, bold: bool) -> DocCharacterStyle {
    DocCharacterStyle::new(name.into()).with_character(RichStyle::plain().with_bold(bold))
}
#[test]
fn captured_raw_definitions_and_character_edges_survive_native_parent_updates_and_owner_drop() {
    let mut model = RichDocModel::new();
    let parent = model
        .create_paragraph_style(paragraph("paragraph parent", Some(26.0)))
        .unwrap();
    let child = model
        .create_paragraph_style(paragraph("paragraph child", None))
        .unwrap();
    model
        .set_paragraph_style_relations(
            &child,
            DocParagraphStyleRelations::default().with_parent(Some(parent.clone())),
        )
        .unwrap();
    let captured = model.paragraph_style_binding(&child).unwrap();
    assert_eq!(captured.definition().paragraph.font_size, Some(26.0));
    assert_eq!(
        captured.authored_definition().paragraph.font_size,
        None,
        "raw file intent is not flattened inheritance"
    );
    let base = model
        .create_character_style(character("character parent", true))
        .unwrap();
    let derived = model
        .create_character_style(character("character child", false))
        .unwrap();
    let edges = DocCharacterStyleRelations::default()
        .with_parent(Some(base.clone()))
        .with_linked(Some(child))
        .with_combination(DocStyleCombination::WordToggle);
    model
        .set_character_style_relations(&derived, edges.clone())
        .unwrap();
    assert_eq!(model.character_style_relations(&derived), Ok(edges.clone()));
    let raw = model.character_style_binding(&derived).unwrap();
    assert!(raw.definition().character.bold);
    assert!(!raw.authored_definition().character.bold);
    model
        .update_character_style(&base, character("character parent", false))
        .unwrap();
    model
        .update_paragraph_style(&parent, paragraph("paragraph parent", Some(32.0)))
        .unwrap();
    assert!(
        !model
            .character_style_binding(&derived)
            .unwrap()
            .definition()
            .character
            .bold
    );
    drop(model);
    assert_eq!(captured.definition().paragraph.font_size, Some(26.0));
    assert_eq!(captured.authored_definition().paragraph.font_size, None);
    assert!(raw.definition().character.bold);
    assert!(!raw.authored_definition().character.bold);
    assert_eq!(
        raw.relations(),
        edges,
        "captured edges retain original identities after the bank is gone"
    );
}
#[test]
fn character_definition_and_relation_batches_publish_atomically_and_keep_pending_input() {
    let mut raw = RichDocModel::new();
    raw.push_paragraph("x", RichStyle::plain());
    let parent = raw
        .create_character_style(character("parent", true))
        .unwrap();
    let model = SharedRichDocModel::new(raw);
    let handle = rich_doc_area_shared(model.clone()).handle();
    handle.set_format(RunFormat::Italic, true);
    let state = handle.edit_state();
    let initial = DocCharacterStyleRelations::default().with_parent(Some(parent.clone()));
    let id = handle
        .create_character_style_with_relations(
            model.revision(),
            character("child", false),
            initial.clone(),
        )
        .unwrap()
        .value;
    assert!(handle.caret_format().italic.is_on());
    assert_eq!(handle.edit_state(), state);
    assert_eq!(
        model.borrow_untracked().character_style_relations(&id),
        Ok(initial.clone())
    );
    let updated = DocCharacterStyleRelations::default()
        .with_parent(Some(parent))
        .with_combination(DocStyleCombination::WordToggle);
    handle
        .update_character_style_with_relations(
            model.revision(),
            &id,
            character("changed", false),
            updated.clone(),
        )
        .unwrap();
    assert!(handle.caret_format().italic.is_on());
    assert_eq!(handle.edit_state(), state);
    assert_eq!(
        model.borrow_untracked().character_style(&id).unwrap().name,
        "changed"
    );
    assert_eq!(
        model.borrow_untracked().character_style_relations(&id),
        Ok(updated)
    );
    let mut foreign = RichDocModel::new();
    let foreign = foreign
        .create_character_style(character("foreign", false))
        .unwrap();
    let revision = model.revision();
    assert!(matches!(
        handle.update_character_style_with_relations(
            revision,
            &id,
            character("must not publish", false),
            DocCharacterStyleRelations::default().with_parent(Some(foreign))
        ),
        Err(DocTransactionError::Rejected(DocStyleError::UnknownStyle))
    ));
    assert_eq!(model.revision(), revision);
    assert_eq!(
        model.borrow_untracked().character_style(&id).unwrap().name,
        "changed"
    );
    assert!(handle.caret_format().italic.is_on());
    assert!(handle.undo());
    assert_eq!(
        model.borrow_untracked().character_style(&id).unwrap().name,
        "child"
    );
    assert_eq!(
        model.borrow_untracked().character_style_relations(&id),
        Ok(initial)
    );
    assert!(handle.undo());
    assert!(model.borrow_untracked().character_style(&id).is_none());
    assert!(!handle.undo());
    assert!(handle.redo());
    assert!(handle.redo());
    assert_eq!(
        model.borrow_untracked().character_style(&id).unwrap().name,
        "changed"
    );
}
#[cfg(feature = "skia")]
#[test]
fn stored_page_and_total_payloads_keep_original_objects_and_resolve_to_native_ink() {
    openapp_widgets_testkit::on_main(|| {
        openapp_text::test_font::install_test_font();
        let mut model = RichDocModel::new();
        let mut sources = Vec::new();
        for (kind, format, new_page) in [
            (DocFieldKind::PageNumber, NumberStyle::UpperRoman, false),
            (DocFieldKind::TotalPages, NumberStyle::Decimal, true),
        ] {
            let payload = RichDocModel::stored_field_payload(kind, Some(format)).unwrap();
            let mut text = StyledString::with_text(" stored field", RichStyle::plain());
            let object = text.insert_object(BytePos(0), payload);
            let props = ParagraphProps::default()
                .with_pagination(ParagraphPagination::default().with_page_break_before(new_page));
            let block = model
                .push_stored_paragraph(text, props, Default::default())
                .unwrap();
            let at = DocAddress::Document {
                block,
                pos: BytePos(0),
                affinity: Affinity::Downstream,
            };
            assert_eq!(model.field_at_address(at), Some(kind));
            assert_eq!(model.field_number_format(at), Some(format));
            assert_eq!(model.object_at_address(at).unwrap().0, object);
            sources.push((at, object));
        }
        let target = model
            .create_anchor(sources[0].0, AnchorGravity::Before)
            .unwrap();
        assert!(matches!(RichDocModel::stored_field_payload(DocFieldKind::PageReference(target),None),Err(FieldInsertError::UnknownReference)),"reference factories must retain target provenance instead of forging a numeric live identity");
        model
            .set_page_numbering({
                let mut value = DocPageNumbering::default();
                value.initial = {
                    let mut sync_fixture = DocPageCounter::default();
                    sync_fixture.start = 4;
                    sync_fixture.style = NumberStyle::LowerRoman;
                    sync_fixture
                };
                value.restarts = vec![];
                value
            })
            .unwrap();
        let version = model.version();
        let mut index = DocLayoutIndex::new();
        let mut pages = DocPageLayout::new();
        assert!(index
            .prepare_pages(
                &model,
                &TextStyle::plain(14.0, openapp_paint::Color::rgb(0, 0, 0)),
                &mut pages,
                model.page_setup(),
                None,
                None
            )
            .unwrap());
        assert_eq!(pages.pages().len(), 2);
        let fields = pages.prepared_fields(0..2).unwrap();
        for ((at, object), label) in sources.into_iter().zip(["IV", "2"]) {
            let (actual, payload) = model.object_at_address(at).unwrap();
            assert_eq!(actual, object);
            let field = fields.first_original_field(at, object, &payload).unwrap();
            assert_eq!(field.label(), label);
            assert!(field.paragraph().is_some());
        }
        assert_eq!(fields.total_pages().unwrap().get(), 2);
        assert_eq!(model.version(), version);
    });
}
