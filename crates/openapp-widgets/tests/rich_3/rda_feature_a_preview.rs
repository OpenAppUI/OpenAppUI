//! Native visible preview: one content/session/history owner and stale refusal.
use openapp_text::{
    BytePos, DocCaret, DocEditState, DocPreviewError, DocTextEdit, DocTransactionError,
    RichDocModel, SharedRichDocModel, SnapshotSource,
};
use openapp_widgets::{rich_doc_area_shared, RichDocAreaHandle};
fn body() -> (SharedRichDocModel, RichDocAreaHandle) {
    let mut doc = RichDocModel::new();
    doc.insert_text(DocCaret::start(), "base");
    let model = SharedRichDocModel::new(doc);
    let handle = rich_doc_area_shared(model.clone()).handle();
    (model, handle)
}
fn replace(draft: &mut openapp_text::SharedRichDocEdit<'_>, state: &mut DocEditState, text: &str) {
    state.selection = draft
        .edit_text(state.selection, DocTextEdit::Insert(text))
        .unwrap();
    if matches!(
        state.selection.caret,
        openapp_text::DocAddress::Document { .. }
    ) {
        state.body_return = state.selection.caret;
    }
}
fn seed_redo(model: &SharedRichDocModel, h: &RichDocAreaHandle) {
    h.with_history(SnapshotSource::Structural, |draft| {
        draft.insert_text(DocCaret::start(), "prior ");
    })
    .unwrap();
    assert!(h.undo());
    assert_eq!(model.borrow_untracked().full_text(), "base");
}
#[test]
fn multiple_body_updates_accept_as_one_native_undo_and_redo() {
    let (model, h) = body();
    h.select_all();
    let before = h.edit_state();
    let mut p = h.preview(model.revision()).unwrap();
    p.update(|d, s| {
        replace(d, s, "preview");
        Ok::<_, ()>(())
    })
    .unwrap();
    p.update(|d, _| {
        d.insert_text(DocCaret::start(), "second ");
        Ok::<_, ()>(())
    })
    .unwrap();
    assert_eq!(model.borrow_untracked().full_text(), "second preview");
    assert!(p.accept().unwrap().changed);
    assert!(p.is_closed());
    assert!(h.undo());
    assert_eq!(model.borrow_untracked().full_text(), "base");
    assert_eq!(h.edit_state(), before);
    assert!(!h.undo());
    assert!(h.redo());
    assert_eq!(model.borrow_untracked().full_text(), "second preview");
}
#[test]
fn live_cell_accept_restores_original_cell_session_on_one_undo_and_frames() {
    let (mut harness, model, h, _) =
        super::rda_wave_a_story_session::mounted_cell_with_seed(None, "cell");
    h.select_all();
    let original = h.edit_state();
    harness.tick();
    openapp_widgets_testkit::dump(&mut harness, "f7b-cell-before").unwrap();
    let mut p = h.preview(model.revision()).unwrap();
    p.update(|d, s| {
        replace(d, s, "changed");
        Ok::<_, ()>(())
    })
    .unwrap();
    for _ in 0..3 {
        harness.tick();
    }
    openapp_widgets_testkit::dump(&mut harness, "f7b-cell-preview").unwrap();
    p.accept().unwrap();
    assert!(h.undo());
    for _ in 0..3 {
        harness.tick();
    }
    assert_eq!(super::rda_wave_a_story_session::cell_text(&model), "cell");
    assert_eq!(h.edit_state(), original);
    assert_eq!(
        model.borrow_untracked().paragraph(0).text().as_str(),
        "unrelated body"
    );
    openapp_widgets_testkit::dump(&mut harness, "f7b-cell-undo").unwrap();
    assert!(h.redo());
    assert_eq!(
        super::rda_wave_a_story_session::cell_text(&model),
        "changed"
    );
}
#[test]
fn reject_preserves_existing_redo_and_exact_selection() {
    let (model, h) = body();
    seed_redo(&model, &h);
    h.select_all();
    let original = h.edit_state();
    let mut p = h.preview(model.revision()).unwrap();
    p.update(|d, s| {
        replace(d, s, "temporary");
        Ok::<_, ()>(())
    })
    .unwrap();
    assert!(p.reject().unwrap().changed);
    assert_eq!(model.borrow_untracked().full_text(), "base");
    assert_eq!(h.edit_state(), original);
    assert!(h.redo());
    assert_eq!(model.borrow_untracked().full_text(), "prior base");
}
#[test]
fn drop_preserves_existing_redo_and_pending_format() {
    let (model, h) = body();
    seed_redo(&model, &h);
    h.toggle_format(openapp_text::RunFormat::Bold);
    let before = h.caret_format();
    let mut p = h.preview(model.revision()).unwrap();
    p.update(|d, s| {
        replace(d, s, "temp");
        Ok::<_, ()>(())
    })
    .unwrap();
    assert_eq!(model.borrow_untracked().full_text(), "tempbase");
    drop(p);
    assert_eq!(model.borrow_untracked().full_text(), "base");
    assert_eq!(h.caret_format().bold, before.bold);
    assert!(h.redo());
    assert_eq!(model.borrow_untracked().full_text(), "prior base");
}
#[test]
fn unchanged_accept_reject_and_drop_consume_no_history_or_revision() {
    let (model, h) = body();
    seed_redo(&model, &h);
    let revision = model.revision();
    let mut p = h.preview(revision).unwrap();
    assert!(!p.update(|_, _| Ok::<_, ()>(7)).unwrap().changed);
    assert!(!p.accept().unwrap().changed);
    let mut p = h.preview(revision).unwrap();
    assert!(!p.reject().unwrap().changed);
    drop(h.preview(revision).unwrap());
    assert_eq!(model.revision(), revision);
    assert!(h.redo());
}
#[test]
fn shared_connections_refuse_nested_preview_until_owner_finishes() {
    let (model, h) = body();
    let other = rich_doc_area_shared(model.clone()).handle();
    let mut p = h.preview(model.revision()).unwrap();
    assert!(matches!(
        other.preview(model.revision()),
        Err(DocPreviewError::AlreadyActive)
    ));
    assert!(matches!(
        model.preview(model.revision()),
        Err(DocPreviewError::AlreadyActive)
    ));
    p.reject().unwrap();
    drop(other.preview(model.revision()).unwrap());
}
#[test]
fn rejected_and_panicking_updates_preserve_prior_visible_preview() {
    let (model, h) = body();
    let mut p = h.preview(model.revision()).unwrap();
    p.update(|d, _| {
        d.insert_text(DocCaret::start(), "ok ");
        Ok::<_, ()>(())
    })
    .unwrap();
    let revision = model.revision();
    let r = p.update(|d, _| {
        d.insert_text(DocCaret::start(), "bad ");
        Err::<(), _>("no")
    });
    assert!(matches!(
        r,
        Err(DocPreviewError::Edit(DocTransactionError::Rejected("no")))
    ));
    let unwind = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        p.update::<(), ()>(|d, _| {
            d.insert_text(DocCaret::start(), "panic ");
            panic!("reject draft")
        })
    }));
    assert!(unwind.is_err());
    assert_eq!(model.revision(), revision);
    assert_eq!(model.borrow_untracked().full_text(), "ok base");
    p.reject().unwrap();
    assert_eq!(model.borrow_untracked().full_text(), "base");
    assert!(!h.undo());
}
#[test]
fn ordinary_edit_makes_accept_stale_and_keeps_preview_based_content_and_history() {
    let (model, h) = body();
    let mut p = h.preview(model.revision()).unwrap();
    p.update(|d, _| {
        d.insert_text(DocCaret::start(), "visible ");
        Ok::<_, ()>(())
    })
    .unwrap();
    h.with_history(SnapshotSource::Structural, |d| {
        d.insert_text(DocCaret::start(), "new ");
    })
    .unwrap();
    assert!(matches!(
        p.accept(),
        Err(DocPreviewError::Edit(
            DocTransactionError::StaleRevision { .. }
        ))
    ));
    drop(p);
    assert_eq!(model.borrow_untracked().full_text(), "new visible base");
    assert!(h.undo());
    assert_eq!(model.borrow_untracked().full_text(), "visible base");
}
#[test]
fn external_edit_makes_reject_stale_without_resurrecting_old_history() {
    let (model, h) = body();
    seed_redo(&model, &h);
    let mut p = h.preview(model.revision()).unwrap();
    p.update(|d, _| {
        d.insert_text(DocCaret::start(), "visible ");
        Ok::<_, ()>(())
    })
    .unwrap();
    model
        .borrow_mut()
        .insert_text(DocCaret::start(), "external ");
    assert!(matches!(
        p.reject(),
        Err(DocPreviewError::Edit(
            DocTransactionError::StaleRevision { .. }
        ))
    ));
    drop(p);
    assert_eq!(
        model.borrow_untracked().full_text(),
        "external visible base"
    );
    assert!(!h.redo());
    assert!(!h.undo());
}
#[test]
fn concurrent_write_during_update_survives_and_discards_the_draft() {
    let (model, h) = body();
    let mut p = h.preview(model.revision()).unwrap();
    let r = p.update(|d, _| {
        d.insert_text(DocCaret::start(), "discard ");
        model.borrow_mut().insert_text(DocCaret::start(), "keep ");
        Ok::<_, ()>(())
    });
    assert!(matches!(
        r,
        Err(DocPreviewError::Edit(
            DocTransactionError::StaleRevision { .. }
        ))
    ));
    drop(p);
    assert_eq!(model.borrow_untracked().full_text(), "keep base");
}
#[test]
fn explicit_review_reject_after_valid_selection_change_preserves_new_selection() {
    let (model, h) = body();
    let mut p = h.preview(model.revision()).unwrap();
    p.update(|d, _| {
        d.insert_text(DocCaret::start(), "visible ");
        Ok::<_, ()>(())
    })
    .unwrap();
    h.set_caret(DocCaret {
        block: 0,
        pos: BytePos(1),
    });
    let state = h.edit_state();
    p.reject().unwrap();
    drop(p);
    assert_eq!(h.edit_state(), state);
    assert_eq!(model.borrow_untracked().full_text(), "base");
    assert!(!h.undo());
}
#[test]
fn concurrent_pending_style_during_update_is_preserved_and_draft_refused() {
    let (model, h) = body();
    let mut p = h.preview(model.revision()).unwrap();
    let result = p.update(|d, _| {
        d.insert_text(DocCaret::start(), "discard ");
        h.toggle_format(openapp_text::RunFormat::Bold);
        Ok::<_, ()>(())
    });
    assert!(matches!(
        result,
        Err(DocPreviewError::Edit(DocTransactionError::InvalidEditState))
    ));
    drop(p);
    assert_eq!(model.borrow_untracked().full_text(), "base");
    assert_eq!(h.caret_format().bold, openapp_widgets::FormatState::On);
}
#[test]
fn immutable_borrow_makes_reject_retryable_and_drop_defers_with_original_view_origin() {
    let (model, h) = body();
    seed_redo(&model, &h);
    let mut p = h.preview(model.revision()).unwrap();
    p.update(|d, _| {
        d.insert_text(DocCaret::start(), "temporary ");
        Ok::<_, ()>(())
    })
    .unwrap();
    let reader = model.borrow_untracked();
    assert!(matches!(
        p.reject(),
        Err(DocPreviewError::Edit(DocTransactionError::Borrowed))
    ));
    assert!(!p.is_closed());
    drop(p);
    assert_eq!(reader.full_text(), "temporary base");
    drop(reader);
    assert_eq!(model.borrow_untracked().full_text(), "base");
    assert!(
        h.redo(),
        "external connection flushing cancellation must retain original view publication origin"
    );
}
#[test]
fn mutable_borrow_drop_preserves_a_later_write_instead_of_rolling_it_back() {
    let (model, h) = body();
    let mut p = h.preview(model.revision()).unwrap();
    p.update(|d, _| {
        d.insert_text(DocCaret::start(), "visible ");
        Ok::<_, ()>(())
    })
    .unwrap();
    let mut writer = model.borrow_mut();
    drop(p);
    writer.insert_text(DocCaret::start(), "newer ");
    drop(writer);
    assert_eq!(model.borrow_untracked().full_text(), "newer visible base");
    drop(h.preview(model.revision()).unwrap());
}
#[test]
fn unchanged_mutable_guard_release_drains_valid_cancellation() {
    let (model, h) = body();
    let mut p = h.preview(model.revision()).unwrap();
    p.update(|d, _| {
        d.insert_text(DocCaret::start(), "temp ");
        Ok::<_, ()>(())
    })
    .unwrap();
    assert_eq!(model.borrow_untracked().full_text(), "temp base");
    let writer = model.borrow_mut();
    drop(p);
    drop(writer);
    assert_eq!(model.borrow_untracked().full_text(), "base");
}
#[test]
fn borrowed_start_and_update_do_not_panic_or_close_a_retryable_token() {
    let (model, h) = body();
    let writer = model.borrow_mut();
    assert!(matches!(
        h.preview(0),
        Err(DocPreviewError::Edit(DocTransactionError::Borrowed))
    ));
    drop(writer);
    let mut p = h.preview(model.revision()).unwrap();
    let reader = model.borrow_untracked();
    assert!(matches!(
        p.update(|d, _| {
            d.insert_text(DocCaret::start(), "temp ");
            Ok::<_, ()>(())
        }),
        Err(DocPreviewError::Edit(DocTransactionError::Borrowed))
    ));
    assert!(!p.is_closed());
    drop(reader);
    p.update(|d, _| {
        d.insert_text(DocCaret::start(), "temp ");
        Ok::<_, ()>(())
    })
    .unwrap();
    assert_eq!(model.borrow_untracked().full_text(), "temp base");
    p.reject().unwrap();
}
#[test]
fn input_busy_start_preserves_live_cell_composition_and_commit_target() {
    let (mut harness, model, h, _) =
        super::rda_wave_a_story_session::mounted_cell_with_seed(None, "cell");
    let revision = model.revision();
    harness.dispatch_event(&openapp_widget::UiEvent::ImeComposition {
        preedit: "marked".into(),
        cursor: Some((0, 6)),
    });
    assert!(matches!(
        h.preview(revision),
        Err(DocPreviewError::InputBusy)
    ));
    harness.dispatch_event(&openapp_widget::UiEvent::ImeCommit { text: "Q".into() });
    harness.tick();
    assert_eq!(super::rda_wave_a_story_session::cell_text(&model), "cellQ");
    assert_eq!(
        model.borrow_untracked().paragraph(0).text().as_str(),
        "unrelated body"
    );
}
#[test]
fn raw_shared_preview_is_borrow_safe_and_has_no_user_history_owner() {
    let (model, _) = body();
    let mut p = model.preview(model.revision()).unwrap();
    p.update(|d| {
        d.insert_text(DocCaret::start(), "raw ");
        Ok::<_, ()>(())
    })
    .unwrap();
    assert_eq!(model.borrow_untracked().full_text(), "raw base");
    let reader = model.borrow_untracked();
    assert!(matches!(
        p.reject(),
        Err(DocPreviewError::Edit(DocTransactionError::Borrowed))
    ));
    drop(reader);
    p.reject().unwrap();
    assert_eq!(model.borrow_untracked().full_text(), "base");
}
#[test]
fn deleted_active_cell_cancel_restores_original_stable_cell_and_session() {
    let (_harness, model, h, _) =
        super::rda_wave_a_story_session::mounted_cell_with_seed(None, "cell");
    let original = h.edit_state();
    let body_return = original.body_return;
    let mut p = h.preview(model.revision()).unwrap();
    p.update(|d, s| {
        assert!(d.delete_row(1, 0));
        s.selection = openapp_text::DocSelection::new(body_return);
        Ok::<_, ()>(())
    })
    .unwrap();
    assert!(h.active_cell().is_none());
    p.reject().unwrap();
    assert_eq!(h.edit_state(), original);
    assert_eq!(super::rda_wave_a_story_session::cell_text(&model), "cell");
    assert!(h.active_cell().is_some());
}
#[test]
fn readonly_and_disabled_refuse_start_update_accept_but_allow_own_cancel() {
    for disabled in [false, true] {
        let mut doc = RichDocModel::new();
        doc.insert_text(DocCaret::start(), "base");
        let model = SharedRichDocModel::new(doc);
        let denied = openapp_signals::Signal::new(false);
        let area = if disabled {
            rich_doc_area_shared(model.clone()).disabled(denied.clone())
        } else {
            rich_doc_area_shared(model.clone()).read_only(denied.clone())
        };
        let h = area.handle();
        denied.set(true);
        assert!(matches!(
            h.preview(model.revision()),
            Err(DocPreviewError::Edit(DocTransactionError::EditDenied))
        ));
        denied.set(false);
        let mut p = h.preview(model.revision()).unwrap();
        p.update(|d, _| {
            d.insert_text(DocCaret::start(), "temp ");
            Ok::<_, ()>(())
        })
        .unwrap();
        assert_eq!(model.borrow_untracked().full_text(), "temp base");
        denied.set(true);
        assert!(matches!(
            p.update(|_, _| Ok::<_, ()>(())),
            Err(DocPreviewError::Edit(DocTransactionError::EditDenied))
        ));
        assert!(matches!(
            p.accept(),
            Err(DocPreviewError::Edit(DocTransactionError::EditDenied))
        ));
        assert!(!p.is_closed());
        p.reject().unwrap();
        assert_eq!(model.borrow_untracked().full_text(), "base");
        assert!(matches!(
            h.preview(model.revision()),
            Err(DocPreviewError::Edit(DocTransactionError::EditDenied))
        ));
    }
}
#[test]
fn composition_started_after_preview_is_not_cancelled_by_refusal_or_drop() {
    let (mut harness, model, h, _) =
        super::rda_wave_a_story_session::mounted_cell_with_seed(None, "cell");
    let mut p = h.preview(model.revision()).unwrap();
    p.update(|d, s| {
        replace(d, s, "!");
        Ok::<_, ()>(())
    })
    .unwrap();
    harness.tick();
    harness.dispatch_event(&openapp_widget::UiEvent::ImeComposition {
        preedit: "marked".into(),
        cursor: Some((0, 6)),
    });
    assert!(matches!(p.reject(), Err(DocPreviewError::InputBusy)));
    drop(p);
    harness.dispatch_event(&openapp_widget::UiEvent::ImeCommit { text: "Q".into() });
    harness.tick();
    assert_eq!(super::rda_wave_a_story_session::cell_text(&model), "cell!Q");
}
#[test]
fn pointer_gesture_start_refuses_preview_and_keeps_native_cell_editing() {
    use openapp_geo::Point;
    use openapp_platform::{Modifiers, MouseButton};
    let (mut harness, model, h, root) =
        super::rda_wave_a_story_session::mounted_cell_with_seed(None, "cell");
    let point = {
        let rt = harness
            .app()
            .runtime(openapp_platform::WindowId::MAIN)
            .unwrap();
        let arena = rt.arena();
        let area = (arena.get(root).unwrap() as &dyn std::any::Any)
            .downcast_ref::<openapp_widgets::RichDocArea>()
            .unwrap();
        let cell = area.table_cell_rect_for_test(1, 0, 0).unwrap();
        let bounds = harness.widget_bounds(root).unwrap();
        Point::new(
            bounds.origin.x + cell.origin.x + 5.0,
            bounds.origin.y + cell.origin.y + 5.0,
        )
    };
    harness.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: point,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .build(),
    );
    assert!(matches!(
        h.preview(model.revision()),
        Err(DocPreviewError::InputBusy)
    ));
    harness.dispatch_event(
        &openapp_platform::input_recipe::MouseUp {
            pos: point,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        }
        .build(),
    );
    drop(h.preview(model.revision()).unwrap());
    assert!(h.active_cell().is_some());
    assert_eq!(super::rda_wave_a_story_session::cell_text(&model), "cell");
}
#[test]
fn cancelled_preview_restamps_caches_and_preserves_native_anchor_highwater() {
    let (model, _) = body();
    let selection = model
        .borrow_untracked()
        .address_of(openapp_text::ResolvedDocAddress::Document {
            caret: DocCaret::start(),
            affinity: openapp_text::Affinity::Downstream,
        })
        .unwrap();
    let revision = model.revision();
    let block_version = model.borrow_untracked().block(0).version();
    let mut p = model.preview(revision).unwrap();
    let id = p
        .update(|d| {
            d.insert_text(DocCaret::start(), "temp ");
            Ok::<_, ()>(
                d.create_anchor(selection, openapp_text::AnchorGravity::After)
                    .unwrap(),
            )
        })
        .unwrap()
        .value;
    p.reject().unwrap();
    assert!(model.revision() > revision);
    assert!(model.borrow_untracked().block(0).version() > block_version);
    assert!(model.borrow_untracked().anchor(id).is_none());
    let next = model
        .borrow_mut()
        .create_anchor(selection, openapp_text::AnchorGravity::After)
        .unwrap();
    assert!(next.get() > id.get());
}
#[test]
fn normal_undo_while_preview_is_open_remains_usable_and_makes_preview_stale() {
    let (model, h) = body();
    h.with_history(SnapshotSource::Structural, |d| {
        d.insert_text(DocCaret::start(), "prior ");
    })
    .unwrap();
    let mut p = h.preview(model.revision()).unwrap();
    p.update(|d, _| {
        d.insert_text(DocCaret::start(), "visible ");
        Ok::<_, ()>(())
    })
    .unwrap();
    assert!(h.undo());
    assert_eq!(model.borrow_untracked().full_text(), "base");
    assert!(matches!(
        p.reject(),
        Err(DocPreviewError::Edit(
            DocTransactionError::StaleRevision { .. }
        ))
    ));
    drop(p);
    assert!(h.redo());
    assert_eq!(model.borrow_untracked().full_text(), "visible prior base");
}
#[test]
fn body_preview_reject_restores_native_frame_and_selection() {
    let (model, _) = body();
    let area = rich_doc_area_shared(model.clone());
    let h = area.handle();
    let mut harness = openapp_widgets_testkit::MountSpec::new(openapp_geo::Size {
        width: 640.0,
        height: 360.0,
    })
    .unpainted()
    .install(openapp_widget::WidgetApp::new_once(move || {
        openapp_widget::WidgetApp::root(area)
    }));
    h.select_all();
    for _ in 0..3 {
        harness.tick();
    }
    let original = h.edit_state();
    openapp_widgets_testkit::dump(&mut harness, "f7b-body-before").unwrap();
    let mut p = h.preview(model.revision()).unwrap();
    p.update(|d, s| {
        replace(d, s, "visible preview");
        Ok::<_, ()>(())
    })
    .unwrap();
    assert_eq!(model.borrow_untracked().full_text(), "visible preview");
    for _ in 0..3 {
        harness.tick();
    }
    openapp_widgets_testkit::dump(&mut harness, "f7b-body-preview").unwrap();
    p.reject().unwrap();
    for _ in 0..3 {
        harness.tick();
    }
    assert_eq!(h.edit_state(), original);
    openapp_widgets_testkit::dump(&mut harness, "f7b-body-rejected").unwrap();
    assert!(!h.undo());
}

#[test]
fn a_stale_deleted_cell_session_refuses_start_before_acquiring_a_preview() {
    let (_harness, model, h, _) =
        super::rda_wave_a_story_session::mounted_cell_with_seed(None, "cell");
    assert!(model.borrow_mut().delete_row(1, 0));
    assert!(matches!(
        h.preview(model.revision()),
        Err(DocPreviewError::Edit(DocTransactionError::InvalidEditState))
    ));
    drop(model.preview(model.revision()).unwrap());
}
#[test]
fn external_active_cell_deletion_survives_stale_preview_drop_and_exits_to_body() {
    let (mut harness, model, h, _) =
        super::rda_wave_a_story_session::mounted_cell_with_seed(None, "cell");
    let mut p = h.preview(model.revision()).unwrap();
    p.update(|d, s| {
        replace(d, s, "!");
        Ok::<_, ()>(())
    })
    .unwrap();
    assert_eq!(super::rda_wave_a_story_session::cell_text(&model), "cell!");
    assert!(model.borrow_mut().delete_row(1, 0));
    drop(p);
    for _ in 0..3 {
        harness.tick();
    }
    assert_eq!(
        model.borrow_untracked().block(1).as_table().unwrap().rows(),
        0
    );
    assert!(h.active_cell().is_none());
    assert!(h.edit_state().is_valid_in(&model.borrow_untracked()));
    assert!(!h.undo());
}

#[test]
fn deferred_drop_requests_a_real_live_frame_and_restores_visible_cell_pixels() {
    let (mut harness, model, h, _) =
        super::rda_wave_a_story_session::mounted_cell_with_seed(None, "cell");
    harness.tick_until_idle();
    let original = harness.framebuffer_rgba();
    let mut p = h.preview(model.revision()).unwrap();
    p.update(|d, s| {
        replace(d, s, "!");
        Ok::<_, ()>(())
    })
    .unwrap();
    assert_eq!(super::rda_wave_a_story_session::cell_text(&model), "cell!");
    harness.tick_until_idle();
    assert_ne!(harness.framebuffer_rgba(), original);
    assert!(
        !harness.advance_live(std::time::Duration::ZERO).painted,
        "fixture must be quiet before deferred Drop"
    );
    let reader = model.borrow_untracked();
    drop(p);
    assert_eq!(
        reader
            .block(1)
            .as_table()
            .unwrap()
            .cell_or_default(0, 0)
            .flat_text(),
        "cell!"
    );
    drop(reader);
    assert!(
        harness.advance_live(std::time::Duration::ZERO).painted,
        "F7b deferred Drop must request a live frame"
    );
    assert_eq!(
        harness.framebuffer_rgba(),
        original,
        "the first live cancellation frame must restore the original cell pixels"
    );
    openapp_widgets_testkit::dump(&mut harness, "f7b-cell-deferred-drop").unwrap();
    assert_eq!(super::rda_wave_a_story_session::cell_text(&model), "cell");
}
#[test]
fn a_direct_native_geometry_query_can_drain_drop_without_reentering_its_layout_cache() {
    let (_harness, model, h, _) =
        super::rda_wave_a_story_session::mounted_cell_with_seed(None, "cell");
    let original = h.edit_state();
    let table = model.borrow_untracked().block(1).id();
    let mut p = h.preview(model.revision()).unwrap();
    p.update(|d, s| {
        replace(d, s, "!");
        Ok::<_, ()>(())
    })
    .unwrap();
    assert_eq!(super::rda_wave_a_story_session::cell_text(&model), "cell!");
    let reader = model.borrow_untracked();
    drop(p);
    drop(reader);
    assert!(!h.block_rects(table).is_empty());
    assert_eq!(h.edit_state(), original);
    assert_eq!(super::rda_wave_a_story_session::cell_text(&model), "cell");
}

// Owner-approved Oct 18 review extension. These use existing public native
// doors and must first fail against the preceding implementation.
fn review_body() -> (
    SharedRichDocModel,
    RichDocAreaHandle,
    openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
) {
    let mut doc = RichDocModel::new();
    doc.insert_text(DocCaret::start(), "Original text");
    doc.push_paragraph("Navigation target", openapp_text::RichStyle::plain());
    let model = SharedRichDocModel::new(doc);
    let area = rich_doc_area_shared(model.clone());
    let h = area.handle();
    let mut harness = openapp_widgets_testkit::MountSpec::new(openapp_geo::Size {
        width: 640.0,
        height: 360.0,
    })
    .unpainted()
    .install(openapp_widget::WidgetApp::new_once(move || {
        openapp_widget::WidgetApp::root(area)
    }));
    for _ in 0..3 {
        harness.tick();
    }
    let root = harness
        .app()
        .runtime(openapp_platform::WindowId::MAIN)
        .unwrap()
        .root()
        .unwrap();
    harness
        .app_mut()
        .runtime_mut(openapp_platform::WindowId::MAIN)
        .unwrap()
        .set_focus(Some(root));
    h.select(
        DocCaret {
            block: 0,
            pos: BytePos(0),
        }..DocCaret {
            block: 0,
            pos: BytePos(13),
        },
    );
    h.set_format(openapp_text::RunFormat::Bold, true);
    harness.tick();
    assert_eq!(
        model.borrow_untracked().paragraph(1).text().as_str(),
        "Navigation target"
    );
    assert!(review_bold(&model));
    (model, h, harness)
}
fn review_bold(model: &SharedRichDocModel) -> bool {
    use openapp_text::StyledTextModel as _;
    model
        .borrow_untracked()
        .paragraph(0)
        .text()
        .style_at(BytePos(1))
        .bold
}
fn review_preview(
    model: &SharedRichDocModel,
    h: &RichDocAreaHandle,
) -> openapp_widgets::RichDocPreview {
    let mut p = h.preview(model.revision()).unwrap();
    p.update(|d, s| {
        replace(d, s, "AI preview");
        Ok::<_, ()>(())
    })
    .unwrap();
    assert_eq!(
        model.borrow_untracked().paragraph(0).text().as_str(),
        "AI preview"
    );
    p
}
fn review_text(model: &SharedRichDocModel) -> String {
    model
        .borrow_untracked()
        .paragraph(0)
        .text()
        .as_str()
        .to_owned()
}
#[test]
fn review_accept_after_navigation_keeps_navigation_and_prior_user_undo() {
    let (model, h, mut harness) = review_body();
    let mut p = review_preview(&model, &h);
    let revision = model.revision();
    h.set_caret(DocCaret {
        block: 1,
        pos: BytePos(4),
    });
    harness.tick();
    let navigation = h.edit_state();
    assert_eq!(model.revision(), revision);
    assert!(p.accept().unwrap().changed);
    assert_eq!(h.edit_state(), navigation);
    assert!(h.undo());
    assert_eq!(review_text(&model), "Original text");
    assert!(review_bold(&model));
    assert!(h.undo());
    assert!(!review_bold(&model));
    assert!(!h.undo());
}
#[test]
fn review_reject_after_navigation_keeps_navigation_and_prior_user_undo() {
    let (model, h, mut harness) = review_body();
    let mut p = review_preview(&model, &h);
    let revision = model.revision();
    h.set_caret(DocCaret {
        block: 1,
        pos: BytePos(4),
    });
    harness.tick();
    let navigation = h.edit_state();
    assert_eq!(model.revision(), revision);
    assert!(p.reject().unwrap().changed);
    assert_eq!(h.edit_state(), navigation);
    assert_eq!(review_text(&model), "Original text");
    assert!(review_bold(&model));
    assert!(h.undo());
    assert!(!review_bold(&model));
    assert!(!h.undo());
    assert!(h.redo());
    assert!(review_bold(&model));
    assert!(!h.redo(), "rejected preview must not enter Redo");
}
#[test]
fn review_native_typing_keeps_preview_and_prior_format_as_three_independent_steps() {
    let (model, h, mut harness) = review_body();
    let mut p = review_preview(&model, &h);
    harness.tick();
    openapp_widgets_testkit::dump(&mut harness, "f7b-review-body-preview").unwrap();
    harness.dispatch_event(&openapp_platform::input_recipe::TextInput { text: "!".into() }.build());
    harness.tick();
    assert_eq!(review_text(&model), "AI preview!");
    let typed = h.edit_state();
    openapp_widgets_testkit::dump(&mut harness, "f7b-review-body-typed").unwrap();
    assert!(matches!(
        p.accept(),
        Err(DocPreviewError::Edit(
            DocTransactionError::StaleRevision { .. }
        ))
    ));
    drop(p);
    assert!(h.undo());
    assert_eq!(review_text(&model), "AI preview");
    assert!(h.undo());
    assert_eq!(review_text(&model), "Original text");
    harness.tick();
    openapp_widgets_testkit::dump(&mut harness, "f7b-review-body-original-after-second-undo")
        .unwrap();
    assert!(review_bold(&model));
    assert!(h.undo());
    assert!(!review_bold(&model));
    assert!(!h.undo());
    assert!(h.redo());
    assert!(review_bold(&model));
    assert!(h.redo());
    assert_eq!(review_text(&model), "AI preview");
    assert!(h.redo());
    assert_eq!(review_text(&model), "AI preview!");
    assert_eq!(h.edit_state(), typed);
    assert!(!h.redo());
}
#[test]
fn review_native_cell_typing_preserves_preview_original_cell_session_and_prior_format() {
    use openapp_text::StyledTextModel as _;
    let (mut harness, model, h, _) = super::rda_wave_a_story_session::mounted_cell_with_seed(
        Some(("cell", openapp_text::RichStyle::plain())),
        "",
    );
    h.select_all();
    h.set_format(openapp_text::RunFormat::Bold, true);
    let original = h.edit_state();
    let mut p = h.preview(model.revision()).unwrap();
    p.update(|d, s| {
        replace(d, s, "AI cell");
        Ok::<_, ()>(())
    })
    .unwrap();
    harness.tick();
    openapp_widgets_testkit::dump(&mut harness, "f7b-review-cell-preview").unwrap();
    harness.dispatch_event(&openapp_platform::input_recipe::TextInput { text: "!".into() }.build());
    harness.tick();
    assert_eq!(
        super::rda_wave_a_story_session::cell_text(&model),
        "AI cell!"
    );
    openapp_widgets_testkit::dump(&mut harness, "f7b-review-cell-typed").unwrap();
    assert!(matches!(
        p.reject(),
        Err(DocPreviewError::Edit(
            DocTransactionError::StaleRevision { .. }
        ))
    ));
    drop(p);
    assert!(h.undo());
    assert_eq!(
        super::rda_wave_a_story_session::cell_text(&model),
        "AI cell"
    );
    assert!(h.undo());
    assert_eq!(super::rda_wave_a_story_session::cell_text(&model), "cell");
    assert_eq!(h.edit_state(), original);
    harness.tick();
    openapp_widgets_testkit::dump(&mut harness, "f7b-review-cell-original-after-second-undo")
        .unwrap();
    assert!(
        model
            .borrow_untracked()
            .block(1)
            .as_table()
            .unwrap()
            .cell_or_default(0, 0)
            .paras[0]
            .text
            .style_at(BytePos(0))
            .bold
    );
    assert!(h.undo());
    assert!(
        !model
            .borrow_untracked()
            .block(1)
            .as_table()
            .unwrap()
            .cell_or_default(0, 0)
            .paras[0]
            .text
            .style_at(BytePos(0))
            .bold
    );
    assert_eq!(
        model.borrow_untracked().paragraph(0).text().as_str(),
        "unrelated body"
    );
    assert!(!h.undo());
}
#[test]
fn review_changed_native_transaction_promotes_preview_before_its_own_capture() {
    let (model, h, _harness) = review_body();
    let mut p = review_preview(&model, &h);
    h.transaction(model.revision(), |d, s| {
        replace(d, s, "!");
        Ok::<_, ()>(())
    })
    .unwrap();
    assert!(matches!(
        p.accept(),
        Err(DocPreviewError::Edit(
            DocTransactionError::StaleRevision { .. }
        ))
    ));
    drop(p);
    assert_eq!(review_text(&model), "AI preview!");
    assert!(h.undo());
    assert_eq!(review_text(&model), "AI preview");
    assert!(h.undo());
    assert_eq!(review_text(&model), "Original text");
    assert!(review_bold(&model));
    assert!(h.undo());
    assert!(!review_bold(&model));
    assert!(!h.undo());
}
#[test]
fn review_noop_and_rejected_transactions_leave_preview_cancel_and_redo_intact() {
    let (model, h) = body();
    seed_redo(&model, &h);
    let mut p = h.preview(model.revision()).unwrap();
    p.update(|d, s| {
        replace(d, s, "AI ");
        Ok::<_, ()>(())
    })
    .unwrap();
    assert!(
        !h.transaction(model.revision(), |_, _| Ok::<_, ()>(()))
            .unwrap()
            .changed
    );
    let revision = model.revision();
    assert!(matches!(
        h.transaction(revision, |d, s| {
            replace(d, s, "discard");
            Err::<(), _>("reject")
        }),
        Err(DocTransactionError::Rejected("reject"))
    ));
    assert_eq!(model.revision(), revision);
    p.reject().unwrap();
    assert_eq!(model.borrow_untracked().full_text(), "base");
    assert!(h.redo());
    assert_eq!(model.borrow_untracked().full_text(), "prior base");
    assert!(!h.redo());
}
#[test]
fn review_reject_does_not_guess_navigation_into_preview_only_text_and_can_retry() {
    let (model, h) = body();
    h.select_all();
    let mut p = h.preview(model.revision()).unwrap();
    p.update(|d, s| {
        replace(d, s, "long preview content");
        Ok::<_, ()>(())
    })
    .unwrap();
    h.set_caret(DocCaret {
        block: 0,
        pos: BytePos(10),
    });
    let navigation = h.edit_state();
    let revision = model.revision();
    assert!(matches!(
        p.reject(),
        Err(DocPreviewError::Edit(DocTransactionError::InvalidEditState))
    ));
    assert!(!p.is_closed());
    assert_eq!(model.revision(), revision);
    assert_eq!(h.edit_state(), navigation);
    h.set_caret(DocCaret {
        block: 0,
        pos: BytePos(2),
    });
    let navigation = h.edit_state();
    p.reject().unwrap();
    assert_eq!(model.borrow_untracked().full_text(), "base");
    assert_eq!(h.edit_state(), navigation);
    assert!(!h.undo());
}

#[test]
fn review_a_second_native_preview_keeps_the_first_visible_preview_as_its_own_step() {
    let (model, h, _harness) = review_body();
    let p = review_preview(&model, &h);
    h.set_caret(DocCaret {
        block: 1,
        pos: BytePos(4),
    });
    drop(p);
    assert_eq!(
        review_text(&model),
        "AI preview",
        "implicit Drop still protects navigation and keeps visible content"
    );
    h.select(
        DocCaret {
            block: 0,
            pos: BytePos(0),
        }..DocCaret {
            block: 0,
            pos: BytePos(10),
        },
    );
    let mut p = h.preview(model.revision()).unwrap();
    p.update(|d, s| {
        replace(d, s, "second preview");
        Ok::<_, ()>(())
    })
    .unwrap();
    p.accept().unwrap();
    assert!(h.undo());
    assert_eq!(review_text(&model), "AI preview");
    assert!(h.undo());
    assert_eq!(review_text(&model), "Original text");
    assert!(review_bold(&model));
    assert!(h.undo());
    assert!(!review_bold(&model));
    assert!(!h.undo());
}
