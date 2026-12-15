//! G159: app sidecars key off native checkpoints, never an app Undo mirror.
use openapp_text::*;
use openapp_widgets::{rich_doc_area_shared, RichDocAreaHandle};
fn fixture() -> (SharedRichDocModel, RichDocAreaHandle) {
    let mut raw = RichDocModel::new();
    raw.push_paragraph("text", RichStyle::plain());
    let model = SharedRichDocModel::new(raw);
    let handle = rich_doc_area_shared(model.clone()).handle();
    handle.select(
        DocCaret::start()..DocCaret {
            block: 0,
            pos: BytePos(4),
        },
    );
    (model, handle)
}
#[test]
fn native_history_checkpoint_follows_real_edits_undo_redo_and_noops() {
    openapp_widgets_testkit::on_main(|| {
        let (model, handle) = fixture();
        let initial: DocHistoryCheckpoint = handle.history_checkpoint();
        handle.set_format(RunFormat::Bold, true);
        let after = handle.history_checkpoint();
        assert_ne!(initial, after);
        let sidecars = std::collections::HashMap::from([
            (initial.clone(), "before"),
            (after.clone(), "after"),
        ]);
        assert!(handle.undo());
        assert_eq!(sidecars.get(&handle.history_checkpoint()), Some(&"before"));
        assert!(handle.redo());
        assert_eq!(sidecars.get(&handle.history_checkpoint()), Some(&"after"));
        let revision = model.revision();
        handle.set_format(RunFormat::Bold, true);
        assert_eq!(model.revision(), revision);
        assert_eq!(handle.history_checkpoint(), after);
    });
}
#[test]
fn native_preview_accept_keeps_visible_checkpoint_and_original_history_identity() {
    openapp_widgets_testkit::on_main(|| {
        let (model, handle) = fixture();
        handle.set_format(RunFormat::Bold, true);
        let original = handle.history_checkpoint();
        let mut preview = handle.preview(model.revision()).unwrap();
        preview
            .update(|draft, state| {
                draft
                    .edit_runs(
                        state.selection,
                        RunEdit::absolute_flag(RunFormat::Italic, true),
                    )
                    .ok_or(())
            })
            .unwrap();
        let visible = handle.history_checkpoint();
        assert_ne!(original, visible);
        preview.accept().unwrap();
        assert_eq!(handle.history_checkpoint(), visible);
        assert!(handle.undo());
        assert_eq!(handle.history_checkpoint(), original);
        assert!(handle.caret_format().bold.is_on());
        assert!(handle.redo());
        assert_eq!(handle.history_checkpoint(), visible);
        assert!(handle.caret_format().italic.is_on());
    });
}
#[test]
fn native_preview_reject_and_drop_restore_the_same_checkpoint() {
    openapp_widgets_testkit::on_main(|| {
        let (model, handle) = fixture();
        let original = handle.history_checkpoint();
        for reject in [true, false] {
            let mut preview = handle.preview(model.revision()).unwrap();
            preview
                .update(|draft, state| {
                    draft
                        .edit_runs(
                            state.selection,
                            RunEdit::absolute_flag(RunFormat::Italic, true),
                        )
                        .ok_or(())
                })
                .unwrap();
            assert_ne!(handle.history_checkpoint(), original);
            if reject {
                preview.reject().unwrap();
            }
            drop(preview);
            assert_eq!(handle.history_checkpoint(), original);
            assert!(!handle.undo());
        }
    });
}
#[test]
fn native_checkpoint_reachability_uses_the_existing_history_cap() {
    let mut model = RichDocModel::new();
    model.push_paragraph("", RichStyle::plain());
    let mut history = DocHistory::with_capacity(2);
    let oldest = history.checkpoint();
    let mut caret = DocCaret::start();
    for _ in 0..5 {
        history.snapshot(&model, caret, SnapshotSource::Structural);
        caret = model.insert_text(caret, "x");
    }
    assert_eq!(history.undo_len(), 2);
    let reachable = history.checkpoints();
    assert!(reachable.len() <= 3);
    assert!(!reachable.contains(&oldest));
    assert!(reachable.contains(&history.checkpoint()));
    let current = history.checkpoint();
    caret = history.undo(&mut model, caret).unwrap();
    assert_ne!(history.checkpoint(), current);
    let _ = history.redo(&mut model, caret).unwrap();
    assert_eq!(history.checkpoint(), current);
}

#[test]
fn visible_preview_and_ordinary_edit_keep_separate_native_checkpoints() {
    openapp_widgets_testkit::on_main(|| {
        let (model, handle) = fixture();
        let original = handle.history_checkpoint();
        let mut preview = handle.preview(model.revision()).unwrap();
        preview
            .update(|draft, state| {
                draft
                    .edit_runs(
                        state.selection,
                        RunEdit::absolute_flag(RunFormat::Italic, true),
                    )
                    .ok_or(())
            })
            .unwrap();
        let visible = handle.history_checkpoint();
        handle
            .transaction(model.revision(), |draft, _| {
                draft.insert_text(
                    DocCaret {
                        block: 0,
                        pos: BytePos(4),
                    },
                    "!",
                );
                Ok::<_, ()>(())
            })
            .unwrap();
        let typed = handle.history_checkpoint();
        assert_ne!(typed, visible);
        assert!(matches!(
            preview.accept(),
            Err(DocPreviewError::Edit(
                DocTransactionError::StaleRevision { .. }
            ))
        ));
        drop(preview);
        assert!(handle.undo());
        assert_eq!(model.borrow_untracked().full_text(), "text");
        assert_eq!(handle.history_checkpoint(), visible);
        assert!(handle.caret_format().italic.is_on());
        assert!(handle.undo());
        assert_eq!(handle.history_checkpoint(), original);
        assert!(!handle.caret_format().italic.is_on());
        assert!(handle.redo());
        assert_eq!(handle.history_checkpoint(), visible);
        assert!(handle.redo());
        assert_eq!(handle.history_checkpoint(), typed);
        assert_eq!(model.borrow_untracked().full_text(), "text!");
    });
}
#[test]
fn external_source_observer_invalidates_checkpoint_without_an_app_history_mirror() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_widget::WidgetApp;
        let mut raw = RichDocModel::new();
        raw.push_paragraph("text", RichStyle::plain());
        let model = SharedRichDocModel::new(raw);
        let area = rich_doc_area_shared(model.clone());
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(openapp_geo::Size {
            width: 500.0,
            height: 260.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        for _ in 0..3 {
            h.tick();
        }
        let initial = handle.history_checkpoint();
        model
            .borrow_mut()
            .insert_text(DocCaret::start(), "external ");
        h.tick();
        let external = handle.history_checkpoint();
        assert_ne!(initial, external);
        // The app's write is one step of the document history: Undo and Redo step through it.
        assert!(handle.undo());
        h.tick();
        assert_eq!(handle.history_checkpoint(), initial);
        assert_eq!(model.borrow_untracked().full_text(), "text");
        assert!(handle.redo());
        h.tick();
        assert_eq!(handle.history_checkpoint(), external);
        assert_eq!(model.borrow_untracked().full_text(), "external text");
        handle.select(
            DocCaret::start()..DocCaret {
                block: 0,
                pos: BytePos(4),
            },
        );
        handle.set_format(RunFormat::Bold, true);
        assert_ne!(handle.history_checkpoint(), external);
        assert!(handle.undo());
        h.tick();
        assert_eq!(handle.history_checkpoint(), external);
        assert_eq!(model.borrow_untracked().full_text(), "external text");
    });
}

#[test]
fn public_editor_reachable_checkpoints_bound_real_sidecar_retention() {
    openapp_widgets_testkit::on_main(|| {
        let (_model, handle) = fixture();
        let oldest = handle.history_checkpoint();
        let mut sidecars = std::collections::HashMap::from([(oldest.clone(), 0)]);
        for turn in 0..130 {
            handle.set_format(RunFormat::Bold, turn % 2 == 0);
            sidecars.insert(handle.history_checkpoint(), turn + 1);
        }
        let reachable = handle.history_checkpoints();
        assert!(reachable.len() <= 101);
        assert!(!reachable.contains(&oldest));
        sidecars.retain(|id, _| reachable.contains(id));
        assert_eq!(sidecars.len(), reachable.len());
        let current = handle.history_checkpoint();
        assert!(handle.undo());
        assert!(sidecars.contains_key(&handle.history_checkpoint()));
        assert!(handle.history_checkpoints().contains(&current));
        assert!(handle.redo());
        assert_eq!(handle.history_checkpoint(), current);
    });
}
#[test]
fn owned_preview_compatibility_bridge_restores_original_and_visible_keys() {
    let mut model = RichDocModel::new();
    model.push_paragraph("x", RichStyle::plain());
    let mut history = DocHistory::default();
    let original = history.checkpoint();
    let caret = model
        .address_of(ResolvedDocAddress::Document {
            caret: DocCaret::start(),
            affinity: Affinity::Downstream,
        })
        .unwrap();
    let before = DocHistory::capture(&model, DocEditState::new(DocSelection::new(caret), caret));
    model.insert_text(DocCaret::start(), "visible ");
    history.stage_preview(before, model.version());
    let visible = history.checkpoint();
    assert_ne!(original, visible);
    history.promote_preview(model.version());
    let caret = history.undo(&mut model, DocCaret::start()).unwrap();
    assert_eq!(model.full_text(), "x");
    assert_eq!(history.checkpoint(), original);
    history.redo(&mut model, caret).unwrap();
    assert_eq!(model.full_text(), "visible x");
    assert_eq!(history.checkpoint(), visible);
}
