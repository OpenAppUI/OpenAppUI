//! Model-owned publication, independently of any editor binding.
use openapp_signals::{derived, SignalRuntime};
use openapp_text::{BytePos, CaretPos, EditHistory, SharedTextModel, TextChangeKind, TextModel};
use openapp_widgets_testkit::on_main;
use std::{cell::RefCell, rc::Rc};

#[test]
fn tracked_reads_follow_shared_storage() {
    on_main(|| {
        let owner = SharedTextModel::new(openapp_text::GapBuffer::from("old"));
        let reader = owner.clone();
        let text = derived(move || reader.borrow().full_text().into_owned());
        assert_eq!(text.get(), "old");
        owner.replace(BytePos(0)..BytePos(3), "new").unwrap();
        SignalRuntime::settle_derived();
        assert_eq!(text.get(), "new");
    });
}
#[test]
fn model_replacement_preserves_observers_even_with_repeated_native_version() {
    on_main(|| {
        let owner = SharedTextModel::new(EditHistory::new(openapp_text::GapBuffer::from("one")));
        let text = owner.text_signal();
        let version = owner.revision_signal();
        owner.replace_model(EditHistory::new(openapp_text::GapBuffer::from("two")));
        assert_eq!(text.peek(), "two");
        assert_eq!(version.peek(), 1);
    });
}
#[test]
fn failed_edit_is_quiet() {
    on_main(|| {
        let owner = SharedTextModel::new(openapp_text::GapBuffer::from("é"));
        let version = owner.revision_signal();
        assert!(owner.replace(BytePos(1)..BytePos(2), "x").is_err());
        assert_eq!(version.peek(), 0);
        assert_eq!(owner.borrow().full_text(), "é");
    });
}
#[test]
fn observations_publish_after_mutable_borrow_ends() {
    on_main(|| {
        let owner = SharedTextModel::new(openapp_text::GapBuffer::from("a"));
        let text = owner.text_signal();
        // The view keeps its publication stamp; an explicit snapshot keeps the
        // old text without borrowing the exclusively held buffer.
        let before = text.peek();
        let snapshot = before.snapshot();
        {
            let mut edit = owner.borrow_mut();
            edit.replace(BytePos(0)..BytePos(1), "b").unwrap();
            assert_eq!(
                text.peek(),
                before,
                "no publication while the mutable guard is held"
            );
            assert_eq!(snapshot.as_ref(), "a");
        }
        assert_ne!(text.peek(), before, "publication follows guard release");
        assert_eq!(text.peek(), "b");
    });
}
#[test]
fn multiple_guard_edits_publish_once_and_reset_delta() {
    on_main(|| {
        let owner = SharedTextModel::new(openapp_text::GapBuffer::from("ab"));
        let log = Rc::new(RefCell::new(vec![]));
        let seen = log.clone();
        let _subscription = owner
            .changes()
            .subscribe(move |c| seen.borrow_mut().push(c.clone()));
        owner.edit(|edit| {
            edit.replace(BytePos(0)..BytePos(1), "x").unwrap();
            edit.replace(BytePos(1)..BytePos(2), "y").unwrap();
        });
        assert!(log.borrow().is_empty());
        SignalRuntime::flush();
        assert_eq!(log.borrow().len(), 1);
        assert_eq!(log.borrow()[0].kind, TextChangeKind::Reset);
        assert_eq!(owner.revision(), 1);
    });
}
#[test]
fn single_splice_keeps_utf8_byte_shape() {
    on_main(|| {
        let owner = SharedTextModel::new(openapp_text::GapBuffer::from("aéz"));
        let log = Rc::new(RefCell::new(vec![]));
        let seen = log.clone();
        let _subscription = owner
            .changes()
            .subscribe(move |c| seen.borrow_mut().push(c.clone()));
        owner.replace(BytePos(1)..BytePos(3), "🙂").unwrap();
        SignalRuntime::flush();
        assert_eq!(
            log.borrow()[0].kind,
            TextChangeKind::Splice {
                range: 1..3,
                inserted_len: 4
            }
        );
    });
}
#[test]
fn distinct_view_origins_share_one_owner() {
    on_main(|| {
        let owner = SharedTextModel::new(openapp_text::GapBuffer::new());
        let a = owner.bind_view();
        let b = owner.bind_view();
        assert!(a.ptr_eq(&b));
        assert_ne!(a.origin(), b.origin());
        assert_eq!(a.clone().origin(), a.origin());
        assert_eq!(a.external_handle().origin(), 0);
    });
}
#[test]
fn late_committed_observer_does_not_see_preedit() {
    on_main(|| {
        let owner = SharedTextModel::new(openapp_text::GapBuffer::from("seed"));
        owner.borrow_mut().set_composition(0..4, "仮");
        let text = owner.text_signal();
        assert_eq!(text.peek(), "seed");
        owner.borrow_mut().commit_composition();
        assert_eq!(text.peek(), "仮");
    });
}
#[test]
fn abort_restores_committed_observation() {
    on_main(|| {
        let owner = SharedTextModel::new(EditHistory::new(openapp_text::GapBuffer::from("seed")));
        let text = owner.text_signal();
        owner.borrow_mut().set_composition(0..4, "temp");
        assert_eq!(text.peek(), "seed");
        owner.borrow_mut().abort_composition();
        assert_eq!(text.peek(), "seed");
        assert_eq!(owner.borrow().full_text(), "seed");
    });
}
#[test]
fn empty_history_and_typing_controls_do_not_publish() {
    on_main(|| {
        let owner = SharedTextModel::new(EditHistory::new(openapp_text::GapBuffer::new()));
        assert!(owner.borrow_mut().try_undo().is_none());
        assert!(owner.borrow_mut().try_redo().is_none());
        owner.borrow_mut().set_typing_edit(true);
        owner.borrow_mut().break_typing_run();
        assert_eq!(owner.revision(), 0);
    });
}
#[test]
fn undo_redo_publish_model_owned_text() {
    on_main(|| {
        let owner = SharedTextModel::new(EditHistory::new(openapp_text::GapBuffer::from("a")));
        let text = owner.text_signal();
        owner
            .borrow_mut()
            .replace_recording_caret(BytePos(0)..BytePos(1), "b", CaretPos(0))
            .unwrap();
        assert_eq!(text.peek(), "b");
        assert!(owner.borrow_mut().try_undo().is_some());
        assert_eq!(text.peek(), "a");
        assert!(owner.borrow_mut().try_redo().is_some());
        assert_eq!(text.peek(), "b");
    });
}
#[test]
fn opaque_inherent_string_edit_cannot_bypass_publication() {
    on_main(|| {
        let owner = SharedTextModel::new(openapp_text::GapBuffer::from("a"));
        let text = owner.text_signal();
        owner.edit_storage(|s| {
            let end = openapp_text::TextModel::len(s);
            openapp_text::TextModel::replace(s, end..end, "b").unwrap();
        });
        assert_eq!(text.peek(), "ab");
    });
}

#[test]
fn pure_unobserved_owner_needs_no_signal_scope() {
    let owner = SharedTextModel::new(openapp_text::GapBuffer::from("a"));
    owner.replace(BytePos(0)..BytePos(1), "b").unwrap();
    assert_eq!(owner.borrow_untracked().full_text(), "b");
    assert_eq!(owner.revision(), 1);
}

#[test]
fn bare_string_cancel_keeps_native_best_effort_semantics() {
    on_main(|| {
        let owner = SharedTextModel::new(openapp_text::GapBuffer::from("seed"));
        let text = owner.text_signal();
        owner.borrow_mut().set_composition(0..4, "temp");
        owner.borrow_mut().abort_composition();
        assert_eq!(text.peek(), owner.borrow().full_text().as_ref());
        assert_eq!(text.peek(), "");
    });
}

#[test]
fn retained_splice_is_available_before_event_delivery() {
    let model = SharedTextModel::new(openapp_text::GapBuffer::from("abc"));
    model.replace(BytePos(1)..BytePos(2), "é").unwrap();
    assert_eq!(
        model.change_since(0),
        Some(TextChangeKind::Splice {
            range: 1..2,
            inserted_len: 2
        })
    );
    assert_eq!(model.change_since(1), None);
}
#[test]
fn lagging_cache_gets_reset_instead_of_wrong_splice_coordinates() {
    let model = SharedTextModel::new(openapp_text::GapBuffer::from("abc"));
    model.replace(BytePos(0)..BytePos(0), "x").unwrap();
    model.replace(BytePos(2)..BytePos(3), "z").unwrap();
    assert_eq!(model.change_since(0), Some(TextChangeKind::Reset));
}
#[test]
fn formatting_publishes_revision_but_keeps_committed_text() {
    on_main(|| {
        use openapp_text::{RichStyle, StyledString, StyledTextModel};
        let model = SharedTextModel::new(StyledString::with_text("abc", RichStyle::plain()));
        let text = model.text_signal();
        let mut style = RichStyle::plain();
        style.bold = true;
        model.borrow_mut().set_style(BytePos(0)..BytePos(3), style);
        assert_eq!(model.revision(), 1);
        assert_eq!(text.peek(), "abc");
        assert_eq!(model.change_since(0), Some(TextChangeKind::Style));
    });
}
#[test]
fn replacing_composing_storage_clears_old_committed_snapshot() {
    on_main(|| {
        let model = SharedTextModel::new(openapp_text::GapBuffer::from("old"));
        model.borrow_mut().set_composition(0..3, "仮");
        model.replace_model(openapp_text::GapBuffer::from("new"));
        assert_eq!(model.text_signal().peek(), "new");
    });
}

#[test]
fn dropping_plain_field_reclaims_owner_signals() {
    on_main(|| {
        SignalRuntime::drain_graveyard();
        let before = SignalRuntime::signal_count();
        let field = openapp_widgets::text_field(openapp_text::GapBuffer::from("seed")).build();
        drop(field);
        SignalRuntime::drain_graveyard();
        assert_eq!(SignalRuntime::signal_count(), before);
    });
}
