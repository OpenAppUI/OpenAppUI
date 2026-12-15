//! Proper F8 selected-atomic history originals through existing native APIs.
use openapp_text::{
    Affinity, BytePos, DocAddress, DocCaret, DocSelection, RichDocModel, RichStyle,
    SharedRichDocModel,
};
use openapp_widgets::{rich_doc_area_shared, RichDocAreaHandle};
use std::rc::Rc;
fn fixture() -> (
    openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    SharedRichDocModel,
    RichDocAreaHandle,
    openapp_text::BlockId,
) {
    let mut d = RichDocModel::new();
    d.insert_text(DocCaret::start(), "First line\nSecond line\nThird line");
    let id = d.push_embed(Rc::new(17_u32));
    d.push_paragraph("Third paragraph.", RichStyle::plain());
    let m = SharedRichDocModel::new(d);
    let area = rich_doc_area_shared(m.clone());
    let handle = area.handle();
    let h = openapp_widgets_testkit::MountSpec::new(openapp_geo::Size {
        width: 640.0,
        height: 360.0,
    })
    .install(openapp_widget::WidgetApp::new_once(move || {
        openapp_widget::WidgetApp::root(area)
    }));
    (h, m, handle, id)
}
#[test]
fn selected_atomic_and_parked_text_return_with_one_split_move_undo_and_redo() {
    openapp_widgets_testkit::on_main(|| {
        let (mut h, m, handle, id) = fixture();
        assert!(handle.select_block(handle.block_id_for_test(1)));
        h.tick_until_idle();
        let before = handle.edit_state();
        let text = m.borrow_untracked().full_text();
        let mut failures = Vec::new();
        openapp_widgets_testkit::dump(&mut h, "f8-history-before").unwrap();
        let result = handle
            .transaction(m.revision(), |d, state| {
                let right = d.split_paragraph(DocCaret {
                    block: 0,
                    pos: BytePos(11),
                });
                let suffix = d.block(right.block).id();
                let from = d.blocks().position(|b| b.id() == id).unwrap();
                assert!(d.move_block(from, 1));
                let address = DocAddress::Document {
                    block: suffix,
                    pos: BytePos(0),
                    affinity: Affinity::Downstream,
                };
                state.selection = DocSelection::new(address);
                state.body_return = address;
                Ok::<_, ()>(())
            })
            .unwrap();
        assert!(result.changed);
        assert_eq!(m.borrow_untracked().block_count(), 4);
        assert_eq!(
            m.borrow_untracked().paragraph(0).text().as_str(),
            "First line\n"
        );
        assert_eq!(
            m.borrow_untracked().paragraph(2).text().as_str(),
            "Second line\nThird line"
        );
        assert_eq!(
            m.borrow_untracked().paragraph(3).text().as_str(),
            "Third paragraph."
        );
        assert_eq!(m.borrow_untracked().block(1).id(), id);
        assert!(handle.select_block(handle.block_id_for_test(1)));
        let after = handle.edit_state();
        h.tick_until_idle();
        openapp_widgets_testkit::dump(&mut h, "f8-history-moved").unwrap();
        assert!(handle.undo());
        h.tick_until_idle();
        assert_eq!(m.borrow_untracked().full_text(), text);
        assert_eq!(handle.caret().block, 2);
        assert_eq!(handle.edit_state().selection, before.selection);
        assert_eq!(handle.edit_state().body_return, before.body_return);
        if handle.selected_block() != Some(1) {
            failures.push(format!(
                "Undo lost selected original atomic {id:?}: {:?}",
                handle.selected_block()
            ));
        }
        openapp_widgets_testkit::dump(&mut h, "f8-history-undo").unwrap();
        assert!(!handle.undo(), "one native step only");
        assert!(handle.redo());
        h.tick_until_idle();
        assert_eq!(m.borrow_untracked().block_count(), 4);
        assert_eq!(m.borrow_untracked().block(1).id(), id);
        assert_eq!(handle.edit_state().selection, after.selection);
        assert_eq!(handle.edit_state().body_return, after.body_return);
        if handle.selected_block() != Some(1) {
            failures.push(format!(
                "Redo lost selected moved atomic {id:?}: {:?}",
                handle.selected_block()
            ));
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    });
}
#[test]
fn accepted_preview_undo_restores_the_same_atomic_selection_without_a_second_history_owner() {
    openapp_widgets_testkit::on_main(|| {
        let (mut h, m, handle, id) = fixture();
        assert!(handle.select_block(handle.block_id_for_test(1)));
        let before = handle.edit_state();
        let original = m.borrow_untracked().full_text();
        let mut p = handle.preview(m.revision()).unwrap();
        p.update(|d, _| {
            d.insert_text(DocCaret::start(), "preview ");
            Ok::<_, ()>(())
        })
        .unwrap();
        assert!(p.accept().unwrap().changed);
        assert!(handle.select_block(handle.block_id_for_test(1)));
        assert!(handle.undo());
        h.tick_until_idle();
        assert_eq!(m.borrow_untracked().full_text(), original);
        assert_eq!(handle.edit_state().selection, before.selection);
        assert_eq!(handle.edit_state().body_return, before.body_return);
        assert_eq!(m.borrow_untracked().block(1).id(), id);
        let undo_selected = handle.selected_block();
        assert!(!handle.undo());
        assert!(handle.redo());
        h.tick_until_idle();
        let redo_selected = handle.selected_block();
        assert_eq!(
            m.borrow_untracked().paragraph(0).text().as_str(),
            "preview First line\nSecond line\nThird line"
        );
        assert_eq!((undo_selected,redo_selected),(Some(1),Some(1)),"accepted preview/history must restore structural selection with the same addressed text state");
    });
}

#[test]
fn raw_native_history_carries_selected_identity_with_the_same_addressed_state() {
    openapp_widgets_testkit::on_main(|| {
        let (_h, m, handle, id) = fixture();
        assert!(handle.select_block(handle.block_id_for_test(1)));
        let state = handle.edit_state();
        assert_eq!(state.selected_atomic, Some(id));
        let mut raw = m.borrow_untracked().clone();
        let mut history = openapp_text::DocHistory::new();
        history.snapshot_state(&raw, state, openapp_text::SnapshotSource::Structural);
        raw.insert_text(DocCaret::start(), "edited ");
        let restored = history.undo_state(&mut raw, state).unwrap();
        assert_eq!(restored, state);
        assert_eq!(restored.selected_atomic, Some(id));
        assert_eq!(
            raw.paragraph(0).text().as_str(),
            "First line\nSecond line\nThird line"
        );
        assert_eq!(raw.block(1).id(), id);
        assert!(restored.is_valid_in(&raw));
    });
}
#[test]
fn invalid_selected_identity_refuses_the_draft_and_explicit_deletion_restores_one_native_selection()
{
    openapp_widgets_testkit::on_main(|| {
        use openapp_text::DocTransactionError;
        let (mut h, m, handle, id) = fixture();
        assert!(handle.select_block(handle.block_id_for_test(1)));
        let original = handle.edit_state();
        let revision = m.revision();
        let text = m.borrow_untracked().full_text();
        let result = handle.transaction(revision, |d, state| {
            state.selected_atomic = Some(d.block(0).id());
            d.insert_text(DocCaret::start(), "refused ");
            Ok::<_, ()>(())
        });
        assert!(matches!(result, Err(DocTransactionError::InvalidEditState)));
        assert_eq!(m.revision(), revision);
        assert_eq!(m.borrow_untracked().full_text(), text);
        assert_eq!(handle.edit_state(), original);
        assert_eq!(handle.selected_block(), Some(1));
        assert!(!handle.undo());
        let result = handle.transaction(revision, |d, _| {
            let _ = d.remove_atomic(1);
            Ok::<_, ()>(())
        });
        assert!(matches!(result, Err(DocTransactionError::InvalidEditState)));
        assert_eq!(m.revision(), revision);
        assert_eq!(handle.edit_state(), original);
        assert!(
            handle
                .transaction(revision, |d, state| {
                    let _ = d.remove_atomic(1);
                    state.selected_atomic = None;
                    Ok::<_, ()>(())
                })
                .unwrap()
                .changed
        );
        assert_eq!(m.borrow_untracked().block_count(), 2);
        assert_eq!(handle.selected_block(), None);
        assert!(handle.undo());
        h.tick_until_idle();
        assert_eq!(handle.edit_state(), original);
        assert_eq!(handle.selected_block(), Some(1));
        assert_eq!(m.borrow_untracked().block(1).id(), id);
        assert!(!handle.undo());
        assert!(handle.redo());
        assert_eq!(m.borrow_untracked().block_count(), 2);
        assert_eq!(handle.selected_block(), None);
    });
}
