use openapp_signals::{derived, SignalRuntime};
use openapp_text::{DocCaret, RichDocModel, RichStyle, SharedRichDocModel};
use openapp_widgets_testkit::on_main;
use std::{cell::RefCell, rc::Rc};

#[test]
fn tracked_native_document_reads_follow_external_changes() {
    on_main(|| {
        let model = SharedRichDocModel::new(RichDocModel::new());
        let source = model.clone();
        let text = derived(move || source.borrow().full_text());
        assert_eq!(text.get(), "");
        model.borrow_mut().insert_text(DocCaret::start(), "native");
        SignalRuntime::settle_derived();
        assert_eq!(text.get(), "native");
    });
}
#[test]
fn native_batch_publishes_once_after_releasing_borrow() {
    on_main(|| {
        let model = SharedRichDocModel::new(RichDocModel::new());
        let source = model.clone();
        let log = Rc::new(RefCell::new(Vec::new()));
        let seen = log.clone();
        let _sub = model
            .changes()
            .subscribe(move |_| seen.borrow_mut().push(source.borrow().full_text()));
        model.edit(|m| {
            let end = m.insert_text(DocCaret::start(), "a");
            m.insert_text(end, "b");
        });
        assert!(log.borrow().is_empty());
        SignalRuntime::flush();
        assert_eq!(&*log.borrow(), &["ab"]);
    });
}
#[test]
fn rejected_table_mutation_does_not_publish() {
    on_main(|| {
        let model = SharedRichDocModel::new(RichDocModel::new());
        let revision = model.revision_signal();
        assert!(!model.borrow_mut().delete_col(0, 8));
        assert_eq!(revision.peek(), 0);
    });
}
#[test]
fn replacement_restamps_block_cache_identity() {
    on_main(|| {
        let model = SharedRichDocModel::new(RichDocModel::new());
        model.borrow_mut().insert_text(DocCaret::start(), "old");
        let before = model.borrow().block(0).version();
        let mut replacement = RichDocModel::new();
        replacement.insert_text(DocCaret::start(), "new");
        model.replace_model(replacement);
        assert!(model.borrow().block(0).version() > before);
        assert_eq!(model.borrow().full_text(), "new");
    });
}
#[test]
fn opaque_native_edit_restamps_and_publishes() {
    on_main(|| {
        let model = SharedRichDocModel::new(RichDocModel::new());
        let version = model.revision_signal();
        model.edit_storage(|m| {
            *m = RichDocModel::new();
            m.insert_text(DocCaret::start(), "opaque");
        });
        assert!(version.peek() > 0);
        assert_eq!(model.borrow().full_text(), "opaque");
    });
}
#[test]
fn editing_one_native_block_retains_sibling_versions() {
    on_main(|| {
        let model = SharedRichDocModel::new(RichDocModel::new());
        model.borrow_mut().insert_text(DocCaret::start(), "first");
        model
            .borrow_mut()
            .push_paragraph("second", RichStyle::plain());
        let sibling = model.borrow().block(1).version();
        model.borrow_mut().insert_text(DocCaret::start(), "first");
        assert_eq!(model.borrow().block(1).version(), sibling);
    });
}
#[test]
fn document_view_handles_observe_each_others_edits() {
    on_main(|| {
        let model = SharedRichDocModel::new(RichDocModel::new());
        let a = openapp_widgets::rich_doc_area_shared(model.clone());
        let b = openapp_widgets::rich_doc_area_shared(model.clone());
        let version = b.handle().version_signal();
        let before = version.peek();
        a.handle()
            .with_history(openapp_text::SnapshotSource::Structural, |m| {
                m.insert_text(DocCaret::start(), "peer");
            });
        assert!(version.peek() > before);
        assert_eq!(model.borrow().full_text(), "peer");
    });
}
#[test]
fn document_external_edit_is_an_undo_step_of_the_shared_history() {
    on_main(|| {
        let model = SharedRichDocModel::new(RichDocModel::new());
        let a = openapp_widgets::rich_doc_area_shared(model.clone());
        a.handle()
            .with_history(openapp_text::SnapshotSource::Structural, |m| {
                m.insert_text(DocCaret::start(), "local");
            });
        SignalRuntime::flush();
        model
            .borrow_mut()
            .insert_text(DocCaret::start(), "external ");
        SignalRuntime::flush();
        assert!(
            a.handle().undo(),
            "a write through the model itself does not wipe the editor's history"
        );
        assert_eq!(
            model.borrow().full_text(),
            "local",
            "the external write is its own undo step"
        );
        assert!(a.handle().undo(), "the editor's own step is still below it");
        assert_eq!(model.borrow().full_text(), "");
    });
}

#[test]
fn undo_before_event_delivery_steps_back_over_external_work() {
    on_main(|| {
        let model = SharedRichDocModel::new(RichDocModel::new());
        let area = openapp_widgets::rich_doc_area_shared(model.clone());
        let handle = area.handle();
        handle.with_history(openapp_text::SnapshotSource::Structural, |m| {
            m.insert_text(DocCaret::start(), "local");
        });
        model
            .borrow_mut()
            .insert_text(DocCaret::start(), "external ");
        // The pre-edit capture runs at write time, before deferred delivery.
        assert!(handle.undo(), "the external write is already an undo step");
        assert_eq!(model.borrow().full_text(), "local");
    });
}
#[test]
fn new_local_history_after_external_edit_survives_deferred_event_delivery() {
    on_main(|| {
        let model = SharedRichDocModel::new(RichDocModel::new());
        let area = openapp_widgets::rich_doc_area_shared(model.clone());
        let handle = area.handle();
        model
            .borrow_mut()
            .insert_text(DocCaret::start(), "external");
        handle.with_history(openapp_text::SnapshotSource::Structural, |m| {
            m.insert_text(DocCaret::start(), "local ");
        });
        SignalRuntime::flush();
        assert!(handle.undo());
        assert_eq!(model.borrow().full_text(), "external");
    });
}
