//! F7a atomic transactions; original failed-batch gap measured on fdb6f75cf8.
use openapp_text::{
    Affinity, BytePos, DocAddress, DocCaret, DocEditState, DocParagraphEdit, DocTextEdit,
    DocTransactionError, RichDocModel, SharedRichDocModel, SnapshotSource, StyledTextModel as _,
    TextAlign,
};
use openapp_widgets::RichDocAreaHandle;

fn body_model() -> SharedRichDocModel {
    let mut doc = RichDocModel::new();
    doc.insert_text(DocCaret::start(), "alpha beta");
    SharedRichDocModel::new(doc)
}
fn body() -> (SharedRichDocModel, RichDocAreaHandle) {
    let model = body_model();
    let handle = rich_doc_area_shared(model.clone()).handle();
    (model, handle)
}
fn at(byte: usize) -> DocCaret {
    DocCaret {
        block: 0,
        pos: BytePos(byte),
    }
}
fn replace(draft: &mut openapp_text::SharedRichDocEdit<'_>, state: &mut DocEditState, text: &str) {
    state.selection = draft
        .edit_text(state.selection, DocTextEdit::Insert(text))
        .expect("valid story");
    if matches!(state.selection.caret, DocAddress::Document { .. }) {
        state.body_return = state.selection.caret;
    }
}
use openapp_widgets::rich_doc_area_shared;

#[test]
fn rejected_batch_preserves_content_and_existing_redo() {
    let mut doc = RichDocModel::new();
    doc.insert_text(DocCaret::start(), "base");
    let model = SharedRichDocModel::new(doc);
    let area = rich_doc_area_shared(model.clone());
    let handle = area.handle();
    handle
        .with_history(SnapshotSource::Structural, |draft| {
            draft.insert_text(DocCaret::start(), "prior ");
        })
        .expect("seed one native step");
    assert!(handle.undo());
    assert_eq!(model.borrow_untracked().full_text(), "base");
    let result = handle.transaction(model.revision(), |draft, _state| {
        draft.insert_text(DocCaret::start(), "rejected ");
        Err::<(), &str>("second operation rejected")
    });
    assert!(matches!(
        result,
        Err(openapp_text::DocTransactionError::Rejected(
            "second operation rejected"
        ))
    ));
    assert_eq!(
        model.borrow_untracked().full_text(),
        "base",
        "F7a: a failed batch must apply nothing, including its earlier successful edit"
    );
    assert!(
        handle.redo(),
        "F7a: rejected batches preserve existing Redo"
    );
    assert_eq!(model.borrow_untracked().full_text(), "prior base");
}

#[test]
fn body_replacement_and_formatting_are_one_native_undo_with_selection() {
    let model = body_model();
    let area = rich_doc_area_shared(model.clone());
    let handle = area.handle();
    let mut harness = openapp_widgets_testkit::MountSpec::new(openapp_geo::Size {
        width: 640.0,
        height: 360.0,
    })
    .unpainted()
    .install(openapp_widget::WidgetApp::new_once(move || {
        openapp_widget::WidgetApp::root(area)
    }));
    handle.select(at(0)..at(5));
    for _ in 0..3 {
        harness.tick();
    }
    let original = handle.edit_state();
    openapp_widgets_testkit::dump(&mut harness, "f7a-body-before").unwrap();
    let outcome = handle
        .transaction(model.revision(), |draft, state| {
            replace(draft, state, "Z");
            draft.toggle_run_format(at(0), at(1), openapp_text::RunFormat::Bold);
            assert!(draft.edit_paragraphs(
                state.selection,
                DocParagraphEdit::Alignment(TextAlign::Center)
            ));
            Ok::<_, ()>(42)
        })
        .unwrap();
    assert!(outcome.changed);
    assert_eq!(outcome.value, 42);
    assert_eq!(outcome.revision, model.revision());
    assert_eq!(model.borrow_untracked().full_text(), "Z beta");
    assert_eq!(
        model.borrow_untracked().paragraph(0).props().align,
        TextAlign::Center
    );
    assert!(
        model
            .borrow_untracked()
            .paragraph(0)
            .text()
            .runs_in(BytePos(0)..BytePos(1))
            .next()
            .unwrap()
            .1
            .bold
    );
    let after = handle.edit_state();
    for _ in 0..3 {
        harness.tick();
    }
    openapp_widgets_testkit::dump(&mut harness, "f7a-body-accepted").unwrap();
    assert!(handle.undo());
    assert_eq!(model.borrow_untracked().full_text(), "alpha beta");
    assert_eq!(handle.edit_state(), original);
    for _ in 0..3 {
        harness.tick();
    }
    openapp_widgets_testkit::dump(&mut harness, "f7a-body-undo").unwrap();
    assert!(
        !handle.undo(),
        "all three operations consumed one native history step"
    );
    assert!(handle.redo());
    assert_eq!(model.borrow_untracked().full_text(), "Z beta");
    assert_eq!(handle.edit_state(), after);
}

#[test]
fn live_cell_batch_restores_the_same_cell_selection_and_native_frames() {
    let (mut harness, model, handle, _) =
        super::rda_wave_a_story_session::mounted_cell_with_seed(None, "cell");
    handle.select_all();
    harness.tick();
    let before = handle.edit_state();
    openapp_widgets_testkit::dump(&mut harness, "f7a-cell-before").unwrap();
    handle
        .transaction(model.revision(), |draft, state| {
            replace(draft, state, "accepted");
            assert!(draft.edit_paragraphs(
                state.selection,
                DocParagraphEdit::Alignment(TextAlign::Center)
            ));
            Ok::<_, ()>(())
        })
        .unwrap();
    for _ in 0..3 {
        harness.tick();
    }
    assert_eq!(
        super::rda_wave_a_story_session::cell_text(&model),
        "accepted"
    );
    assert_eq!(
        model.borrow_untracked().paragraph(0).text().as_str(),
        "unrelated body"
    );
    assert_eq!(
        model
            .borrow_untracked()
            .block(1)
            .as_table()
            .unwrap()
            .cell_or_default(0, 0)
            .paras[0]
            .props
            .align,
        TextAlign::Center
    );
    assert_eq!(
        handle.active_cell(),
        Some((
            handle.block_id_for_test(1),
            openapp_model::CellAddr::new(0, 0)
        ))
    );
    openapp_widgets_testkit::dump(&mut harness, "f7a-cell-accepted").unwrap();
    assert!(handle.undo());
    for _ in 0..3 {
        harness.tick();
    }
    assert_eq!(super::rda_wave_a_story_session::cell_text(&model), "cell");
    assert_eq!(handle.edit_state(), before);
    openapp_widgets_testkit::dump(&mut harness, "f7a-cell-undo").unwrap();
    assert!(handle.redo());
    harness.tick();
    assert_eq!(
        super::rda_wave_a_story_session::cell_text(&model),
        "accepted"
    );
    assert_eq!(
        handle.active_cell(),
        Some((
            handle.block_id_for_test(1),
            openapp_model::CellAddr::new(0, 0)
        ))
    );
}

#[test]
fn separate_body_and_cell_operations_share_one_transaction_and_history() {
    let (_harness, model, handle, _) =
        super::rda_wave_a_story_session::mounted_cell_with_seed(None, "cell");
    handle.select_all();
    let original = handle.edit_state();
    handle
        .transaction(model.revision(), |draft, state| {
            draft.insert_text(DocCaret::start(), "body prefix ");
            replace(draft, state, "cell replacement");
            Ok::<_, ()>(())
        })
        .unwrap();
    assert_eq!(
        model.borrow_untracked().paragraph(0).text().as_str(),
        "body prefix unrelated body"
    );
    assert_eq!(
        super::rda_wave_a_story_session::cell_text(&model),
        "cell replacement"
    );
    assert!(handle.undo());
    assert_eq!(
        model.borrow_untracked().paragraph(0).text().as_str(),
        "unrelated body"
    );
    assert_eq!(super::rda_wave_a_story_session::cell_text(&model), "cell");
    assert_eq!(handle.edit_state(), original);
}

#[test]
fn stale_entry_never_calls_the_callback() {
    let (model, handle) = body();
    let called = std::cell::Cell::new(false);
    let revision = model.revision();
    let result = handle.transaction(revision - 1, |_, _| {
        called.set(true);
        Ok::<_, ()>(())
    });
    assert!(
        matches!(result, Err(DocTransactionError::StaleRevision { expected, actual }) if expected == revision - 1 && actual == revision)
    );
    assert!(!called.get());
    assert_eq!(model.borrow_untracked().full_text(), "alpha beta");
    assert!(!handle.undo());
}

#[test]
fn external_edit_during_callback_is_preserved_and_refuses_the_stale_draft() {
    let (model, handle) = body();
    let original = handle.edit_state();
    let revision = model.revision();
    let external = model.external_handle();
    let result = handle.transaction(revision, |draft, _| {
        draft.insert_text(DocCaret::start(), "discard ");
        external
            .borrow_mut()
            .insert_text(DocCaret::start(), "foreign ");
        Ok::<_, ()>(())
    });
    assert!(
        matches!(result, Err(DocTransactionError::StaleRevision { expected, actual }) if expected == revision && actual > revision)
    );
    assert_eq!(model.borrow_untracked().full_text(), "foreign alpha beta");
    assert_eq!(handle.edit_state(), original);
    // The external write is the history's one step; the discarded draft recorded none.
    assert!(handle.undo());
    assert_eq!(model.borrow_untracked().full_text(), "alpha beta");
    assert!(!handle.undo());
}

#[test]
fn unchanged_batch_preserves_revision_redo_and_editing_state() {
    let (model, handle) = body();
    handle.with_history(SnapshotSource::Structural, |draft| {
        draft.insert_text(DocCaret::start(), "prior ");
    });
    assert!(handle.undo());
    let original = handle.edit_state();
    let revision = model.revision();
    let outcome = handle
        .transaction(revision, |_, state| {
            state.selection.anchor = Some(state.selection.caret);
            Ok::<_, ()>("unchanged")
        })
        .unwrap();
    assert!(!outcome.changed);
    assert_eq!(model.revision(), revision);
    assert_eq!(handle.edit_state(), original);
    assert!(handle.redo());
    assert_eq!(model.borrow_untracked().full_text(), "prior alpha beta");
}

#[test]
fn invalid_final_byte_discards_all_draft_changes() {
    let (model, handle) = body();
    let original = handle.edit_state();
    let revision = model.revision();
    let result = handle.transaction(revision, |draft, state| {
        draft.insert_text(DocCaret::start(), "discard ");
        let DocAddress::Document { block, .. } = state.selection.caret else {
            panic!("body");
        };
        state.selection.caret = DocAddress::Document {
            block,
            pos: BytePos(99999),
            affinity: Affinity::Downstream,
        };
        Ok::<_, ()>(())
    });
    assert!(matches!(result, Err(DocTransactionError::InvalidEditState)));
    assert_eq!(model.revision(), revision);
    assert_eq!(model.borrow_untracked().full_text(), "alpha beta");
    assert_eq!(handle.edit_state(), original);
    assert!(!handle.undo());
}

#[test]
fn cross_story_result_does_not_publish_or_change_live_cell_selection() {
    let (_harness, model, handle, _) =
        super::rda_wave_a_story_session::mounted_cell_with_seed(None, "cell");
    let original = handle.edit_state();
    let revision = model.revision();
    let result = handle.transaction(revision, |draft, state| {
        draft.insert_text(DocCaret::start(), "discard ");
        state.selection.anchor = Some(state.body_return);
        Ok::<_, ()>(())
    });
    assert!(matches!(result, Err(DocTransactionError::InvalidEditState)));
    assert_eq!(model.revision(), revision);
    assert_eq!(handle.edit_state(), original);
    assert_eq!(
        model.borrow_untracked().paragraph(0).text().as_str(),
        "unrelated body"
    );
}

#[test]
fn live_selection_changed_during_callback_is_preserved() {
    let (model, handle) = body();
    let result = handle.transaction(model.revision(), |draft, _| {
        draft.insert_text(DocCaret::start(), "discard ");
        handle.set_caret(at(3));
        Ok::<_, ()>(())
    });
    assert!(matches!(result, Err(DocTransactionError::InvalidEditState)));
    assert_eq!(handle.caret(), at(3));
    assert_eq!(model.borrow_untracked().full_text(), "alpha beta");
    assert!(!handle.undo());
}

#[test]
fn borrowed_authoritative_model_refuses_without_callback_or_panic() {
    let (model, handle) = body();
    let revision = model.revision();
    let called = std::cell::Cell::new(false);
    let borrowed = model.borrow_mut();
    let result = handle.transaction(revision, |_, _| {
        called.set(true);
        Ok::<_, ()>(())
    });
    assert!(matches!(result, Err(DocTransactionError::Borrowed)));
    assert!(!called.get());
    drop(borrowed);
    assert_eq!(model.revision(), revision);
    assert!(!handle.undo());
}

#[test]
fn shared_read_borrow_at_commit_discards_the_draft() {
    let (model, handle) = body();
    let revision = model.revision();
    let borrowed = model.borrow_untracked();
    let result = handle.transaction(revision, |draft, _| {
        draft.insert_text(DocCaret::start(), "discard ");
        Ok::<_, ()>(())
    });
    assert!(matches!(result, Err(DocTransactionError::Borrowed)));
    drop(borrowed);
    assert_eq!(model.revision(), revision);
    assert_eq!(model.borrow_untracked().full_text(), "alpha beta");
    assert!(!handle.undo());
}

#[test]
fn panicking_callback_never_publishes_its_partial_draft() {
    let (model, handle) = body();
    let revision = model.revision();
    let original = handle.edit_state();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = handle.transaction::<(), ()>(revision, |draft, _| {
            draft.insert_text(DocCaret::start(), "discard ");
            panic!("application batch failed")
        });
    }));
    assert!(result.is_err());
    assert_eq!(model.revision(), revision);
    assert_eq!(model.borrow_untracked().full_text(), "alpha beta");
    assert_eq!(handle.edit_state(), original);
    assert!(!handle.undo());
}

#[test]
fn read_only_and_disabled_refuse_before_callback() {
    for disabled in [false, true] {
        let model = SharedRichDocModel::new(RichDocModel::new());
        let area = rich_doc_area_shared(model.clone())
            .read_only(!disabled)
            .disabled(disabled);
        let handle = area.handle();
        let called = std::cell::Cell::new(false);
        let result = handle.transaction(model.revision(), |_, _| {
            called.set(true);
            Ok::<_, ()>(())
        });
        assert!(matches!(result, Err(DocTransactionError::EditDenied)));
        assert!(!called.get());
    }
}

#[test]
fn model_only_transactions_use_the_same_atomic_boundary() {
    let (model, _) = body();
    let revision = model.revision();
    let rejected = model.transaction(revision, |draft| {
        draft.insert_text(DocCaret::start(), "discard ");
        Err::<(), _>("failed")
    });
    assert!(matches!(
        rejected,
        Err(DocTransactionError::Rejected("failed"))
    ));
    assert_eq!(model.revision(), revision);
    assert_eq!(model.borrow_untracked().full_text(), "alpha beta");
    let accepted = model
        .transaction(revision, |draft| {
            draft.insert_text(DocCaret::start(), "kept ");
            Ok::<_, ()>(7)
        })
        .unwrap();
    assert!(accepted.changed);
    assert_eq!(accepted.value, 7);
    assert_eq!(model.borrow_untracked().full_text(), "kept alpha beta");
}

#[test]
fn structural_batch_preserves_stable_cell_identity_across_undo() {
    let (_harness, model, handle, _) =
        super::rda_wave_a_story_session::mounted_cell_with_seed(None, "cell");
    handle.select_all();
    let original = handle.edit_state();
    handle
        .transaction(model.revision(), |draft, state| {
            assert!(draft.insert_row(1, 0));
            replace(draft, state, "same cell");
            Ok::<_, ()>(())
        })
        .unwrap();
    assert_eq!(
        handle.active_cell(),
        Some((
            handle.block_id_for_test(1),
            openapp_model::CellAddr::new(1, 0)
        ))
    );
    assert_eq!(
        model
            .borrow_untracked()
            .block(1)
            .as_table()
            .unwrap()
            .cell_or_default(1, 0)
            .flat_text(),
        "same cell"
    );
    assert_eq!(
        model
            .borrow_untracked()
            .block(1)
            .as_table()
            .unwrap()
            .cell_or_default(0, 0)
            .flat_text(),
        ""
    );
    assert!(handle.undo());
    assert_eq!(handle.edit_state(), original);
    assert_eq!(
        handle.active_cell(),
        Some((
            handle.block_id_for_test(1),
            openapp_model::CellAddr::new(0, 0)
        ))
    );
    assert_eq!(super::rda_wave_a_story_session::cell_text(&model), "cell");
    assert!(handle.redo());
    assert_eq!(
        handle.active_cell(),
        Some((
            handle.block_id_for_test(1),
            openapp_model::CellAddr::new(1, 0)
        ))
    );
}

// Existing F7a API: genuine RED for the full native session concurrency guard.
#[test]
fn concurrent_atomic_selection_is_preserved_even_with_the_same_parked_text_state() {
    let mut doc = RichDocModel::new();
    doc.insert_text(DocCaret::start(), "base");
    doc.push_rule();
    doc.push_paragraph("after", openapp_text::RichStyle::plain());
    let model = SharedRichDocModel::new(doc);
    let handle = rich_doc_area_shared(model.clone()).handle();
    handle.set_caret(DocCaret {
        block: 2,
        pos: BytePos(0),
    });
    let initial = handle.edit_state();
    let result = handle.transaction(model.revision(), |draft, _| {
        draft.insert_text(DocCaret::start(), "discard ");
        assert!(handle.select_block(handle.block_id_for_test(1)));
        let current = handle.edit_state();
        assert_eq!(
            current.selection, initial.selection,
            "the block choice retains the parked text selection"
        );
        assert_eq!(
            current.body_return, initial.body_return,
            "the block choice retains the parked body return"
        );
        assert_eq!(initial.selected_atomic, None);
        assert_eq!(
            current.selected_atomic,
            Some(draft.block(1).id()),
            "the same editing-state value now carries the independent block choice"
        );
        Ok::<_, ()>(())
    });
    assert!(matches!(result, Err(DocTransactionError::InvalidEditState)),
        "F7a must detect a changed native block/grid session even if its parked text addresses are equal");
    assert_eq!(
        handle.selected_block(),
        Some(1),
        "the unrelated newer block choice survives"
    );
    assert_eq!(
        model.borrow_untracked().paragraph(0).text().as_str(),
        "base"
    );
    assert!(!handle.undo());
}
