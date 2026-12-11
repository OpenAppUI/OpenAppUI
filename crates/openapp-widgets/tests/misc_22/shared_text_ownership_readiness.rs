//! Shared storage mutations must publish without notifying an individual view.
use openapp_geo::Size;
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::WindowId;
use openapp_text::{BytePos, EditHistory, TextModel};
use openapp_widget::Runtime;
use openapp_widgets_testkit::on_main;

#[test]
fn external_code_model_edit_repaints_without_input_or_manual_notification() {
    on_main(|| {
        let model = openapp_text::SharedTextModel::new(EditHistory::new(
            openapp_text::GapBuffer::from("before"),
        ));
        let mut rt = Runtime::new(WindowId::MAIN);
        let area = rt.scope_run(|| openapp_widgets::code_area_shared(model.clone()));
        let (root, _) = rt.insert_dyn_scoped(Box::new(area));
        rt.set_root(root);
        let size = Size {
            width: 400.0,
            height: 200.0,
        };
        let mut initial = MockPainter::new();
        rt.tick(&[], size, &mut initial);
        assert!(initial.rect_fill_calls().count() > 0);
        let mut idle = MockPainter::new();
        rt.tick(&[], size, &mut idle);
        assert_eq!(
            idle.rect_fill_calls().count(),
            0,
            "premise: idle frame skips painting"
        );
        model
            .borrow_mut()
            .replace(BytePos(0)..BytePos(6), "after\nsecond line")
            .unwrap();
        let mut changed = MockPainter::new();
        rt.tick(&[], size, &mut changed);
        assert!(
            changed.rect_fill_calls().count() > 0,
            "model mutation must wake the observing editor without a handle notification"
        );
    });
}

#[test]
fn external_rich_document_edit_updates_model_revision_observation() {
    on_main(|| {
        let model = openapp_text::SharedRichDocModel::new(openapp_text::RichDocModel::new());
        let area = openapp_widgets::rich_doc_area_shared(model.clone());
        let revision = area.handle().version_signal();
        let before = revision.peek();
        model
            .borrow_mut()
            .insert_text(openapp_text::DocCaret::start(), "shared edit");
        assert_ne!(
            revision.peek(),
            before,
            "the shared model owns publication, not the editor handle"
        );
    });
}
