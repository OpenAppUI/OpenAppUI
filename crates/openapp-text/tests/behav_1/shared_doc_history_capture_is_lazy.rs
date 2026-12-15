//! A plain-connection write guard captures the pre-edit document for the
//! editors' history only when it first mutates: a guard that only reads pays
//! no document copy, and a changing guard records exactly one step.
//!
//! The copy is observed through a shared object payload: cloning the document
//! clones every embedded payload's `Rc`, so the payload's strong count rises
//! by one while a copy is alive.
use openapp_text::{
    BytePos, DocCaret, ParagraphFormatting, ParagraphProps, RichDocModel, SharedRichDocModel,
    StyledString,
};
use std::{any::Any, cell::Cell, rc::Rc};

fn document_with_payload(payload: &Rc<dyn Any>) -> RichDocModel {
    let mut model = RichDocModel::new();
    let mut text = StyledString::with_text("body", Default::default());
    text.insert_object(BytePos(0), payload.clone());
    model
        .push_stored_paragraph(
            text,
            ParagraphProps::default(),
            ParagraphFormatting::default(),
        )
        .expect("stored paragraph");
    model
}

fn counting_capture(model: &SharedRichDocModel) -> Rc<Cell<u32>> {
    let calls = Rc::new(Cell::new(0));
    let seen = calls.clone();
    model.set_external_write_capture(Some(Rc::new(move |_before: &RichDocModel| {
        seen.set(seen.get() + 1);
        true
    })));
    calls
}

#[test]
fn a_reading_guard_copies_nothing_and_records_nothing() {
    openapp_test_worker::on_main(|| {
        let payload: Rc<dyn Any> = Rc::new(7_u32);
        let model = SharedRichDocModel::new(document_with_payload(&payload));
        let calls = counting_capture(&model);
        let at_rest = Rc::strong_count(&payload);
        {
            let guard = model.borrow_mut();
            let _ = guard.full_text();
            assert_eq!(
                Rc::strong_count(&payload),
                at_rest,
                "a guard that has not mutated holds no copy of the document"
            );
        }
        assert_eq!(
            calls.get(),
            0,
            "a guard that changed nothing records no step"
        );
        assert_eq!(Rc::strong_count(&payload), at_rest);
    });
}

#[test]
fn a_changing_guard_records_exactly_one_step() {
    openapp_test_worker::on_main(|| {
        let payload: Rc<dyn Any> = Rc::new(7_u32);
        let model = SharedRichDocModel::new(document_with_payload(&payload));
        let calls = counting_capture(&model);
        let before = model.revision();
        {
            let mut guard = model.borrow_mut();
            guard.insert_text(DocCaret::start(), "x");
            guard.insert_text(DocCaret::start(), "y");
        }
        assert_ne!(model.revision(), before, "the guard changed the document");
        assert_eq!(calls.get(), 1, "one changing guard is one history step");
        assert!(!model.last_write_unrecorded());
    });
}
