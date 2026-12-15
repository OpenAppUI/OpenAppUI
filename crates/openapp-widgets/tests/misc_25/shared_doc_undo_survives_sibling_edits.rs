//! Two editors on one shared document keep their undo history across each
//! other's edits.
//!
//! Every `RichDocArea` bound to the same `SharedRichDocModel` (a split view,
//! a second window on the same document) records its edits into the
//! document's one history, so an edit made in the other editor no longer
//! wipes this editor's Undo. Before the fix each editor owned a private
//! history and threw it away whenever any other connection wrote the
//! document: after the sibling's edit, Undo in the first editor did nothing.
//!
//! A write through the model itself or its `external_handle` (an app or a
//! sync layer) is recorded in that same history as one undo step instead of
//! resetting it.
use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_text::{DocCaret, RichDocModel, SharedRichDocModel};
use openapp_widget::{Styled as _, WidgetApp};
use openapp_widgets::{column, rich_doc_area_shared, RichDocAreaHandle};

use crate::common::on_main;

fn fixture() -> (
    HeadlessHarness<WidgetApp>,
    SharedRichDocModel,
    RichDocAreaHandle,
    RichDocAreaHandle,
) {
    openapp_text::install_default_text_model_registry_factory();
    let model = SharedRichDocModel::new(RichDocModel::new());
    let left = rich_doc_area_shared(model.clone()).font_size(16.0);
    let right = rich_doc_area_shared(model.clone()).font_size(16.0);
    let (a, b) = (left.handle(), right.handle());
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 600.0,
        height: 400.0,
    })
    .install(WidgetApp::new_once(move || {
        WidgetApp::root(column().child(left).child(right))
    }));
    h.tick_until_idle();
    (h, model, a, b)
}

fn text(model: &SharedRichDocModel) -> String {
    model.borrow_untracked().full_text()
}

// SEAM-TEST-TAXONOMY: cell=D9 × L3; kind=behavioural; mechanism=editor A inserts, editor B inserts on the same document, then A's Undo still steps back through both edits to the original text
#[test]
fn undo_in_one_editor_survives_an_edit_in_the_other() {
    on_main(|| {
        let (mut h, model, a, b) = fixture();
        a.insert_text(model.revision(), "A")
            .expect("editor A inserts");
        h.tick_until_idle();
        b.insert_text(model.revision(), "B")
            .expect("editor B inserts");
        h.tick_until_idle();
        assert_eq!(text(&model).len(), 2, "precondition: both edits landed");
        assert!(
            a.undo(),
            "editor A's Undo history was wiped by editor B's edit"
        );
        h.tick_until_idle();
        assert!(
            a.undo(),
            "editor A can still undo its own edit after the sibling's"
        );
        h.tick_until_idle();
        assert_eq!(
            text(&model),
            "",
            "two Undo steps restore the original (empty) document"
        );
        assert!(
            b.redo(),
            "the shared history redoes from the other editor too"
        );
        h.tick_until_idle();
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L3; kind=behavioural; mechanism=editor A inserts, the external handle inserts, editor B inserts; three Undo steps restore the original document, the external write being one of them
#[test]
fn an_external_write_is_an_undo_step_not_a_history_reset() {
    on_main(|| {
        let (mut h, model, a, b) = fixture();
        a.insert_text(model.revision(), "A")
            .expect("editor A inserts");
        h.tick_until_idle();
        let _ = model
            .external_handle()
            .borrow_mut()
            .insert_text(DocCaret::start(), "X");
        h.tick_until_idle();
        b.insert_text(model.revision(), "B")
            .expect("editor B inserts");
        h.tick_until_idle();
        assert_eq!(
            text(&model).len(),
            3,
            "precondition: all three edits landed"
        );
        assert!(a.undo(), "Undo steps back through editor B's edit");
        h.tick_until_idle();
        assert!(
            a.undo(),
            "the external write did not wipe the history: Undo steps back through it"
        );
        h.tick_until_idle();
        assert_eq!(text(&model), "A", "the external write is its own undo step");
        assert!(b.undo(), "editor A's edit is still in the shared history");
        h.tick_until_idle();
        assert_eq!(
            text(&model),
            "",
            "three Undo steps restore the original (empty) document"
        );
    });
}
