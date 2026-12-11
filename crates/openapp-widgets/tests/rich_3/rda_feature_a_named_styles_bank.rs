//! F5b native bank foundation. Bindings, shaping and transport remain later stages.
use openapp_text::{
    DocCaret, DocCharacterStyle, DocParagraphStyle, DocStyleError, DocTransactionError,
    RichDocModel, RichStyle, SharedRichDocModel,
};
use openapp_widgets::rich_doc_area_shared;
fn paragraph(name: &str) -> DocParagraphStyle {
    DocParagraphStyle::new(name.into())
        .with_character(RichStyle::plain())
        .with_tab_stops(Default::default())
}
fn character(name: &str) -> DocCharacterStyle {
    DocCharacterStyle::new(name.into()).with_character(RichStyle::plain())
}
#[test]
fn foreign_and_deleted_ids_never_resolve_by_numeric_coincidence() {
    let mut a = RichDocModel::new();
    let mut b = RichDocModel::new();
    let ap = a.create_paragraph_style(paragraph("same")).unwrap();
    let bp = b.create_paragraph_style(paragraph("same")).unwrap();
    let ac = a.create_character_style(character("same")).unwrap();
    let bc = b.create_character_style(character("same")).unwrap();
    assert_ne!(ap, bp);
    assert_ne!(ac, bc);
    assert!(a.paragraph_style(&bp).is_none());
    assert!(a.character_style(&bc).is_none());
    let revision = a.version();
    assert_eq!(
        a.update_paragraph_style(&bp, paragraph("foreign")),
        Err(DocStyleError::UnknownStyle)
    );
    assert_eq!(
        a.remove_paragraph_style(&bp),
        Err(DocStyleError::UnknownStyle)
    );
    assert_eq!(
        a.update_character_style(&bc, character("foreign")),
        Err(DocStyleError::UnknownStyle)
    );
    assert_eq!(
        a.remove_character_style(&bc),
        Err(DocStyleError::UnknownStyle)
    );
    assert_eq!(a.version(), revision);
    a.remove_paragraph_style(&ap).unwrap();
    a.remove_character_style(&ac).unwrap();
    let revision = a.version();
    assert_eq!(
        a.remove_paragraph_style(&ap),
        Err(DocStyleError::UnknownStyle)
    );
    assert_eq!(
        a.remove_character_style(&ac),
        Err(DocStyleError::UnknownStyle)
    );
    assert_eq!(a.version(), revision);
    assert!(b.paragraph_style(&bp).is_some());
}
#[test]
fn same_name_definitions_keep_distinct_stable_ids_and_deterministic_queries() {
    let mut doc = RichDocModel::new();
    let first = doc.create_paragraph_style(paragraph("  Body  ")).unwrap();
    let mut different = paragraph("Body");
    different.character.bold = true;
    let second = doc.create_paragraph_style(different.clone()).unwrap();
    assert_ne!(first, second);
    assert_eq!(
        doc.paragraph_styles()
            .map(|(id, value)| (id, value.name.as_str()))
            .collect::<Vec<_>>(),
        [(first.clone(), "Body"), (second.clone(), "Body")]
    );
    assert!(!doc.paragraph_style(&first).unwrap().character.bold);
    assert_eq!(doc.paragraph_style(&second), Some(&different));
    let first = doc.create_character_style(character("Emphasis")).unwrap();
    let second = doc.create_character_style(character("Emphasis")).unwrap();
    assert_ne!(first, second);
    assert_eq!(
        doc.character_styles().map(|(id, _)| id).collect::<Vec<_>>(),
        [first, second]
    );
}
#[test]
fn definition_updates_are_immutable_across_diverged_native_snapshots() {
    let mut doc = RichDocModel::new();
    let p = doc.create_paragraph_style(paragraph("Body")).unwrap();
    let c = doc.create_character_style(character("Emphasis")).unwrap();
    let snapshot = doc.clone();
    let mut next = paragraph("Body");
    next.character.font_size = Some(22.0);
    assert_eq!(doc.update_paragraph_style(&p, next.clone()), Ok(true));
    let mut emph = character("Emphasis");
    emph.character.italic = true;
    assert_eq!(doc.update_character_style(&c, emph.clone()), Ok(true));
    assert_eq!(snapshot.paragraph_style(&p), Some(&paragraph("Body")));
    assert_eq!(snapshot.character_style(&c), Some(&character("Emphasis")));
    assert_eq!(doc.paragraph_style(&p), Some(&next));
    assert_eq!(doc.character_style(&c), Some(&emph));
    doc.restore(&snapshot);
    assert_eq!(doc.paragraph_style(&p), snapshot.paragraph_style(&p));
    assert_eq!(doc.character_style(&c), snapshot.character_style(&c));
}
#[test]
fn invalid_definitions_and_same_value_updates_are_revision_silent() {
    let mut doc = RichDocModel::new();
    let p = doc.create_paragraph_style(paragraph("Body")).unwrap();
    let c = doc.create_character_style(character("Emphasis")).unwrap();
    let revision = doc.version();
    let block_version = doc.block(0).version();
    assert_eq!(
        doc.update_paragraph_style(&p, paragraph(" Body ")),
        Ok(false)
    );
    assert_eq!(
        doc.update_character_style(&c, character("Emphasis")),
        Ok(false)
    );
    assert_eq!(
        doc.create_paragraph_style(paragraph(" \n\t")),
        Err(DocStyleError::InvalidName)
    );
    assert_eq!(
        doc.create_character_style(character("")),
        Err(DocStyleError::InvalidName)
    );
    for invalid in [0.0, -1.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let mut value = paragraph("Body");
        value.paragraph.font_size = Some(invalid);
        assert_eq!(
            doc.update_paragraph_style(&p, value),
            Err(DocStyleError::InvalidDefinition)
        );
        let mut value = paragraph("Body");
        value.paragraph.line_spacing = invalid;
        assert_eq!(
            doc.create_paragraph_style(value),
            Err(DocStyleError::InvalidDefinition)
        );
        let mut value = character("Emphasis");
        value.character.font_size = Some(invalid);
        assert_eq!(
            doc.update_character_style(&c, value),
            Err(DocStyleError::InvalidDefinition)
        );
    }
    for invalid in [-1.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let mut value = paragraph("Body");
        value.paragraph.spacing.before = invalid;
        assert_eq!(
            doc.update_paragraph_style(&p, value),
            Err(DocStyleError::InvalidDefinition)
        );
        let mut value = paragraph("Body");
        value.paragraph.spacing.after = invalid;
        assert_eq!(
            doc.create_paragraph_style(value),
            Err(DocStyleError::InvalidDefinition)
        );
    }
    let mut invalid = paragraph("Body");
    invalid.paragraph.indents.left = f32::INFINITY;
    assert_eq!(
        doc.update_paragraph_style(&p, invalid),
        Err(DocStyleError::InvalidDefinition)
    );
    assert_eq!(doc.version(), revision);
    assert_eq!(doc.block(0).version(), block_version);
    assert_eq!(doc.paragraph_styles().count(), 1);
    assert_eq!(doc.character_styles().count(), 1);
}
#[test]
fn restore_never_reuses_created_or_deleted_style_identities() {
    let mut doc = RichDocModel::new();
    let p = doc.create_paragraph_style(paragraph("kept")).unwrap();
    let snapshot = doc.clone();
    let discarded = doc.create_paragraph_style(paragraph("discarded")).unwrap();
    let c = doc.create_character_style(character("discarded")).unwrap();
    doc.remove_paragraph_style(&p).unwrap();
    doc.restore(&snapshot);
    assert!(doc.paragraph_style(&p).is_some());
    assert!(doc.paragraph_style(&discarded).is_none());
    assert!(doc.character_style(&c).is_none());
    let next = doc.create_paragraph_style(paragraph("next")).unwrap();
    let next_c = doc.create_character_style(character("next")).unwrap();
    assert_ne!(next, p);
    assert_ne!(next, discarded);
    assert_ne!(next_c, c);
}
#[test]
fn full_foreign_restore_adopts_its_bank_and_rejects_retired_scope_ids() {
    let mut a = RichDocModel::new();
    let mut b = RichDocModel::new();
    let old = a.create_paragraph_style(paragraph("A")).unwrap();
    let saved = a.clone();
    let foreign = b.create_paragraph_style(paragraph("B")).unwrap();
    a.restore(&b);
    assert_eq!(a.paragraph_style(&foreign), Some(&paragraph("B")));
    assert!(a.paragraph_style(&old).is_none());
    a.restore(&saved);
    assert!(a.paragraph_style(&foreign).is_none());
    assert_eq!(a.paragraph_style(&old), Some(&paragraph("A")));
    assert_ne!(a.create_paragraph_style(paragraph("new A")).unwrap(), old);
}
#[test]
fn managed_bank_edits_publish_the_existing_revision_without_touching_unbound_blocks() {
    let model = SharedRichDocModel::new(RichDocModel::new());
    let block_version = model.borrow_untracked().block(0).version();
    let before = model.revision();
    let (p, c) = {
        let mut edit = model.borrow_mut();
        (
            edit.create_paragraph_style(paragraph("Body")).unwrap(),
            edit.create_character_style(character("Emphasis")).unwrap(),
        )
    };
    assert_eq!(model.revision(), before + 2);
    assert_eq!(model.borrow_untracked().block(0).version(), block_version);
    let before = model.revision();
    {
        let mut edit = model.borrow_mut();
        assert_eq!(
            edit.update_paragraph_style(&p, paragraph("Body")),
            Ok(false)
        );
        assert_eq!(
            edit.update_character_style(&c, character("Emphasis")),
            Ok(false)
        );
    }
    assert_eq!(model.revision(), before);
    model.borrow_mut().remove_paragraph_style(&p).unwrap();
    model.borrow_mut().remove_character_style(&c).unwrap();
    assert!(model.borrow_untracked().paragraph_styles().next().is_none());
    assert!(model.borrow_untracked().character_styles().next().is_none());
}
#[test]
fn paragraph_and_character_creation_are_one_existing_transaction_undo_redo_step() {
    let model = SharedRichDocModel::new(RichDocModel::new());
    let handle = rich_doc_area_shared(model.clone()).handle();
    let before = handle.edit_state();
    let result = handle
        .transaction(model.revision(), |draft, _| {
            Ok::<_, DocStyleError>((
                draft.create_paragraph_style(paragraph("Body"))?,
                draft.create_character_style(character("Emphasis"))?,
            ))
        })
        .unwrap();
    assert!(result.changed);
    let (p, c) = result.value;
    assert_eq!(handle.edit_state(), before);
    assert!(model.borrow_untracked().paragraph_style(&p).is_some());
    assert!(handle.undo());
    assert_eq!(handle.edit_state(), before);
    assert!(model.borrow_untracked().paragraph_style(&p).is_none());
    assert!(model.borrow_untracked().character_style(&c).is_none());
    assert!(!handle.undo());
    assert!(handle.redo());
    assert!(model.borrow_untracked().paragraph_style(&p).is_some());
    assert!(model.borrow_untracked().character_style(&c).is_some());
    assert!(!handle.redo());
}
#[test]
fn failed_bank_transaction_preserves_existing_redo_and_typed_refusal() {
    let mut doc = RichDocModel::new();
    doc.insert_text(DocCaret::start(), "base");
    let model = SharedRichDocModel::new(doc);
    let handle = rich_doc_area_shared(model.clone()).handle();
    handle
        .transaction(model.revision(), |draft, _| {
            draft.create_paragraph_style(paragraph("kept"))
        })
        .unwrap();
    assert!(handle.undo());
    let result = handle.transaction(model.revision(), |draft, _| {
        draft.create_character_style(character("discarded"))?;
        draft.create_paragraph_style(paragraph("   "))
    });
    assert!(matches!(
        result,
        Err(DocTransactionError::Rejected(DocStyleError::InvalidName))
    ));
    assert_eq!(model.borrow_untracked().character_styles().count(), 0);
    assert!(handle.redo());
    assert_eq!(model.borrow_untracked().paragraph_styles().count(), 1);
    assert_eq!(model.borrow_untracked().full_text(), "base");
}
#[test]
fn live_cell_bank_edit_preserves_the_native_session_and_noop_creates_no_history() {
    let (_harness, model, handle, _) = super::rda_wave_a_story_session::mounted_cell_with_seed(
        Some(("cell", RichStyle::plain())),
        "",
    );
    handle.select_all();
    let before = handle.edit_state();
    let p = handle
        .transaction(model.revision(), |draft, _| {
            draft.create_paragraph_style(paragraph("Body"))
        })
        .unwrap()
        .value;
    let revision = model.revision();
    let no_op = handle
        .transaction(revision, |draft, _| {
            draft.update_paragraph_style(&p, paragraph("Body"))
        })
        .unwrap();
    assert!(!no_op.changed);
    assert_eq!(model.revision(), revision);
    assert_eq!(handle.edit_state(), before);
    assert!(handle.undo());
    assert!(!handle.undo());
    assert_eq!(handle.edit_state(), before);
    assert!(model.borrow_untracked().paragraph_style(&p).is_none());
    assert!(handle.redo());
    assert_eq!(handle.edit_state(), before);
    assert!(model.borrow_untracked().paragraph_style(&p).is_some());
    assert_eq!(super::rda_wave_a_story_session::cell_text(&model), "cell");
    assert_eq!(
        model.borrow_untracked().paragraph(0).text().as_str(),
        "unrelated body"
    );
}

#[test]
fn independently_created_styles_in_diverged_native_drafts_have_distinct_identities() {
    let base = RichDocModel::new();
    let mut left = base.clone();
    let mut right = base.clone();
    let left_id = left
        .create_paragraph_style(paragraph("left draft"))
        .unwrap();
    let right_id = right
        .create_paragraph_style(paragraph("right draft"))
        .unwrap();
    assert_ne!(
        left_id, right_id,
        "F5b: cloned drafts cannot mint equal identities for different new definitions"
    );
    assert!(left.paragraph_style(&right_id).is_none());
    assert!(right.paragraph_style(&left_id).is_none());
}

#[test]
fn discarded_transaction_id_cannot_resolve_an_unrelated_later_definition() {
    let model = SharedRichDocModel::new(RichDocModel::new());
    let handle = rich_doc_area_shared(model.clone()).handle();
    let leaked = std::cell::RefCell::new(None);
    let result = handle.transaction(model.revision(), |draft, _| {
        *leaked.borrow_mut() = Some(draft.create_character_style(character("discarded"))?);
        Err::<(), DocStyleError>(DocStyleError::InvalidDefinition)
    });
    assert!(matches!(
        result,
        Err(DocTransactionError::Rejected(
            DocStyleError::InvalidDefinition
        ))
    ));
    assert!(!handle.undo());
    let current = handle
        .transaction(model.revision(), |draft, _| {
            draft.create_character_style(character("later"))
        })
        .unwrap()
        .value;
    let discarded = leaked.into_inner().unwrap();
    assert!(
        model
            .borrow_untracked()
            .character_style(&discarded)
            .is_none(),
        "F5b: an ID returned from a rejected draft must not hijack a later accepted definition"
    );
    assert_ne!(discarded, current);
    assert_eq!(
        model.borrow_untracked().character_style(&current),
        Some(&character("later"))
    );
}
