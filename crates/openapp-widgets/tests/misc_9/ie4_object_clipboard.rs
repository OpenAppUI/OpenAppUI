//! **Phase 8 / IE4 (clipboard — widget/handle tier).** A `RichDocArea`
//! selection containing inline objects copies to the system clipboard as the
//! objects' ALT TEXT (the `DocObjectRenderer::describe` hook — the SAME string
//! a screen reader reads), and a cut/paste of such a selection WITHIN the same
//! document round-trips the real objects (payload `Rc` identity preserved,
//! one undo step per op). An external clipboard overwrite falls back to plain
//! text — the declared cross-app seam degrades to the alt text.
//!
//! Band-aid-immune observables (AP#15): REAL state — the exact bytes on the
//! (mock) system clipboard, the object-table entries in the shared model
//! after a paste, and `Rc::ptr_eq` identity of the round-tripped payload.
//! Never a return-value or trace proxy.
//!
//! AP#18 — the load-bearing production reverts that re-RED each leg:
//! - `copy_substitutes_object_alt_text_onto_the_clipboard`: reverting
//!   `DocClipSlice::to_plain_text`'s substitution branch (or the
//!   `object_alt_text` call in `write_object_clipboard`) → the raw `U+FFFC`
//!   lands on the clipboard. RED at the `contains the description / no U+FFFC`
//!   assertion.
//! - `cut_then_paste_roundtrips_the_object_with_rc_identity`: reverting
//!   `resolve_paste_content`'s `PasteContent::Rich` arm (always take the
//!   plain path) → paste inserts the alt text as literal characters and the
//!   object is NOT re-materialized. RED at the `object survived / Rc::ptr_eq`
//!   assertion.
//! - `external_overwrite_of_the_clipboard_pastes_plain_text_not_the_object`:
//!   reverting the `carrier.system_text == sys` guard → a stale carrier would
//!   wrongly re-inject the object over unrelated external text. RED at the
//!   `object_count == 0` assertion.

#![forbid(unsafe_code)]
use std::any::Any;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_platform::clipboard::with_mock_backend;
use openapp_platform::Clipboard;
use openapp_text::{BytePos, DocCaret, DocObjectRenderer, RichDocModel, RichStyle};
use openapp_widgets::rich_doc_area_shared;

/// A distinguishable equation payload — its address is the `Rc::ptr_eq` key.
#[derive(Debug)]
struct Eq {
    label: &'static str,
}

/// A renderer whose `describe` returns a real, payload-specific description
/// (the alt text a copy substitutes and a screen reader announces).
struct EqRenderer;
impl DocObjectRenderer for EqRenderer {
    fn measure(&self, _p: &dyn Any, _ctx: &openapp_text::ObjectMeasureCtx) -> Size {
        Size {
            width: 40.0,
            height: 20.0,
        }
    }
    fn describe(&self, payload: &dyn Any) -> String {
        match payload.downcast_ref::<Eq>() {
            Some(e) => format!("equation {}", e.label),
            None => "equation".to_string(),
        }
    }
    fn paint(
        &self,
        _p: &dyn Any,
        _ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
    }
}

fn at(block: usize, pos: usize) -> DocCaret {
    DocCaret {
        block,
        pos: BytePos(pos),
    }
}

/// Seed a one-paragraph model `"pre<obj>post"` and return the shared model
/// plus the object's payload `Rc` (for identity checks).
fn seeded() -> (openapp_text::SharedRichDocModel, Rc<dyn Any>) {
    let mut m = RichDocModel::new();
    m.push_paragraph("prepost", RichStyle::plain());
    let payload: Rc<dyn Any> = Rc::new(Eq { label: "x squared" });
    m.insert_object(at(0, 3), payload.clone()); // "pre" | <obj> | "post"
    (openapp_text::SharedRichDocModel::new(m), payload)
}

/// Total inline objects across the whole document, and the first payload.
fn objects(m: &openapp_text::SharedRichDocModel) -> Vec<Rc<dyn Any>> {
    let m = m.borrow();
    let mut out = Vec::new();
    for i in 0..m.block_count() {
        if let Some(p) = m.block(i).as_paragraph() {
            out.extend(p.text().objects().map(|(_, _, pl)| pl));
        }
    }
    out
}

#[test]
fn copy_substitutes_object_alt_text_onto_the_clipboard() {
    with_mock_backend(|| {
        Clipboard::set_text("").expect("clear");
        let (model, _payload) = seeded();
        let area = rich_doc_area_shared(model).object_renderer(EqRenderer);
        let handle = area.handle();

        handle.select_all();
        assert!(handle.copy(), "copy of a non-empty selection succeeds");

        let clip = Clipboard::get_text().expect("clipboard holds text");
        assert_eq!(
            clip, "preequation x squaredpost",
            "the object's U+FFFC is replaced by its renderer description"
        );
        assert!(
            !clip.contains('\u{FFFC}'),
            "no raw object char leaks to the clipboard"
        );
    });
}

#[test]
fn copy_without_a_renderer_substitutes_the_generic_label() {
    with_mock_backend(|| {
        Clipboard::set_text("").expect("clear");
        let (model, _payload) = seeded();
        // No renderer installed → the generic INLINE_OBJECT_AX_LABEL.
        let area = rich_doc_area_shared(model);
        let handle = area.handle();

        handle.select_all();
        assert!(handle.copy());
        let clip = Clipboard::get_text().expect("clipboard holds text");
        assert_eq!(
            clip, "preobjectpost",
            "no renderer → the generic 'object' label"
        );
        assert!(!clip.contains('\u{FFFC}'));
    });
}

#[test]
fn cut_then_paste_roundtrips_the_object_with_rc_identity() {
    with_mock_backend(|| {
        Clipboard::set_text("").expect("clear");
        let (model, payload) = seeded();
        let area = rich_doc_area_shared(model.clone()).object_renderer(EqRenderer);
        let handle = area.handle();

        handle.select_all();
        assert!(handle.cut(), "cut succeeds");
        assert_eq!(
            objects(&model).len(),
            0,
            "cut removed the object from the document"
        );
        assert_eq!(
            Clipboard::get_text().as_deref(),
            Some("preequation x squaredpost"),
            "cut wrote the alt-text plain form to the system clipboard"
        );

        // Paste at the (now collapsed) caret — the in-document round-trip.
        assert!(handle.paste(), "paste succeeds");
        let after = objects(&model);
        assert_eq!(
            after.len(),
            1,
            "the object was re-materialized, not pasted as alt text"
        );
        assert!(
            Rc::ptr_eq(&after[0], &payload),
            "the round-tripped payload is the SAME Rc — identity preserved"
        );
        assert!(
            !model.borrow().full_text().contains("equation x square"),
            "the alt text was NOT inserted as literal characters"
        );
    });
}

#[test]
fn copy_then_paste_also_roundtrips_the_object() {
    // Copy (non-destructive) leaves the original; paste at the end adds a
    // second object sharing the same payload Rc.
    with_mock_backend(|| {
        Clipboard::set_text("").expect("clear");
        let (model, payload) = seeded();
        let area = rich_doc_area_shared(model.clone()).object_renderer(EqRenderer);
        let handle = area.handle();

        handle.select_all();
        assert!(handle.copy());
        // Collapse the caret to the document end, then paste.
        handle.select_all();
        assert!(handle.paste());

        let after = objects(&model);
        assert_eq!(
            after.len(),
            1,
            "paste replaced the selection with the copied slice"
        );
        assert!(
            Rc::ptr_eq(&after[0], &payload),
            "identity preserved through copy/paste"
        );
    });
}

#[test]
fn cut_and_paste_are_one_undo_step_each() {
    with_mock_backend(|| {
        Clipboard::set_text("").expect("clear");
        let (model, _payload) = seeded();
        let area = rich_doc_area_shared(model.clone()).object_renderer(EqRenderer);
        let handle = area.handle();

        handle.select_all();
        handle.cut();
        handle.paste();
        assert_eq!(objects(&model).len(), 1, "post cut+paste: object present");

        assert!(handle.undo(), "first undo reverts the paste");
        assert_eq!(
            objects(&model).len(),
            0,
            "paste undone in ONE step → object gone"
        );

        assert!(handle.undo(), "second undo reverts the cut");
        assert_eq!(
            objects(&model).len(),
            1,
            "cut undone in ONE step → object restored"
        );
    });
}

#[test]
fn external_overwrite_of_the_clipboard_pastes_plain_text_not_the_object() {
    with_mock_backend(|| {
        Clipboard::set_text("").expect("clear");
        let (model, _payload) = seeded();
        let area = rich_doc_area_shared(model.clone()).object_renderer(EqRenderer);
        let handle = area.handle();

        handle.select_all();
        handle.cut(); // carrier armed; clipboard holds the alt text
        assert_eq!(objects(&model).len(), 0);

        // Simulate another app overwriting the system clipboard.
        Clipboard::set_text("foreign text").expect("external write");

        handle.select_all();
        assert!(handle.paste(), "paste of external text succeeds");
        assert_eq!(
            objects(&model).len(),
            0,
            "a stale carrier must NOT inject the object over unrelated external text"
        );
        assert_eq!(
            model.borrow().full_text(),
            "foreign text",
            "external plain text pasted verbatim"
        );
    });
}

#[test]
fn insert_object_via_handle_is_one_undoable_step() {
    // The toolbar 'insert equation / image' seam.
    with_mock_backend(|| {
        let model = openapp_text::SharedRichDocModel::new(RichDocModel::new());
        let area = rich_doc_area_shared(model.clone()).object_renderer(EqRenderer);
        let handle = area.handle();

        let payload: Rc<dyn Any> = Rc::new(Eq { label: "inserted" });
        let _id = handle.insert_object(payload.clone());
        assert_eq!(objects(&model).len(), 1, "insert_object minted one object");
        assert!(Rc::ptr_eq(&objects(&model)[0], &payload));

        assert!(handle.undo(), "insert is undoable");
        assert_eq!(
            objects(&model).len(),
            0,
            "undo removed the inserted object in one step"
        );
    });
}
