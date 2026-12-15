//! **a11y coverage (Wave 3) — `CodeArea`'s IME preedit cursor char-boundary
//! walk-back.**
//!
//! `CodeArea::accessibility_text()` (code_area.rs:2990) splices a live IME
//! preedit into the caret line and anchors a collapsed caret at the composition
//! cursor. The IME cursor `(start, end)` is UNTRUSTED — a malformed backend can
//! hand an `end` byte that lands MID-CHARACTER of the multibyte preedit. The
//! walk-back (code_area.rs ~:3127) floors that byte to a char boundary before
//! locating the caret:
//!
//! ```ignore
//! while !pre.is_char_boundary(cursor_end) { cursor_end -= 1; }
//! ```
//!
//! This pins the walk-back through the REAL runtime dispatch + the REAL
//! `accesskit_consumer`: an `ImeComposition` whose cursor `end` sits at byte 1
//! of a 3-byte ideograph is floored to the composition START, so the published
//! caret sits at the model prefix (USV = the 5 latin graphemes before it), NOT
//! one grapheme deeper — and the publish does not panic on a mid-char offset.
//!
//! AP#18: deleting the `while !pre.is_char_boundary(cursor_end)` walk-back
//! leaves `cursor_end = 1`, so the caret lands one grapheme past the
//! composition start (USV = 6) — REDing this witness.

#![forbid(unsafe_code)]

use openapp_widgets::Accessible as _;
use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::MockPainter;
use openapp_platform::{UiEvent, WindowId};
use openapp_widget::{Runtime, Widget, WidgetHandle};
use openapp_widgets::code_area_shared;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WIN: Size = Size {
    width: 320.0,
    height: 160.0,
};

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(n).unwrap())
}

/// Role-descent to the editor node in a built consumer tree.
fn find_editor<'a>(n: accesskit_consumer::Node<'a>) -> Option<accesskit_consumer::Node<'a>> {
    if n.role() == accesskit::Role::MultilineTextInput {
        return Some(n);
    }
    n.children().find_map(find_editor)
}

/// Mount a focused, AX-published `code_area` over `model` with the caret at
/// `caret`. (Mirrors `behav_ca_composition_ax_republish`'s harness — test
/// files cannot import each other.)
fn mount_focused_published(
    win: u64,
    model: openapp_text::SharedTextModel<openapp_text::GapBuffer>,
    caret: usize,
) -> (Runtime, WidgetId) {
    openapp_text::caret::install_default_text_model_registry_factory();
    let mut runtime = Runtime::new(wid(win));
    let area = runtime.scope_run(|| code_area_shared(model).accessibility_label("editor"));
    let handle = area.handle();
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(area));
    runtime.set_root(id);
    runtime.layout(WIN);
    runtime
        .focus_mut()
        .focus(WidgetHandle::<dyn Widget>::from_id(id));
    runtime.layout(WIN);
    handle.set_caret(caret);
    let _ = runtime.flush_signals();
    let mut painter = MockPainter::default();
    runtime.paint(&mut painter);
    let _ = runtime.flush_signals();
    (runtime, id)
}

#[test]
fn mid_char_ime_cursor_end_floors_to_the_composition_start() {
    on_main(|| {
        // Model "hello world"; caret after "hello" (byte 5). The preedit is two
        // ideographs (each 3 bytes: byte offsets 0, 3, 6 within the preedit).
        let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(
            "hello world".to_string(),
        ));
        let (mut runtime, _id) = mount_focused_published(0xCA_B0, model, 5);

        // Cursor END = byte 1 — MID-'に' (not a char boundary). The untrusted
        // cursor a malformed IME backend can send.
        let _ = runtime.dispatch_event(&UiEvent::ImeComposition {
            preedit: "にほ".to_string(),
            cursor: Some((0, 1)),
        });
        let _ = runtime.flush_signals();

        // Publish must NOT panic on the mid-char offset, and the caret is
        // floored to the composition START — USV = the 5 latin graphemes before
        // the preedit, NOT 6 (one grapheme past the start, the un-floored bug).
        let full = runtime.publish_full_ax_tree().into_accesskit();
        let tree = accesskit_consumer::Tree::new(full, true);
        let editor = find_editor(tree.state().root()).expect("editor node accepted by consumer");
        let focus = editor
            .text_selection_focus()
            .expect("composition caret visible to the consumer");
        assert_eq!(
            focus.to_global_usv_index(),
            5,
            "a mid-char IME cursor end must floor to the composition start (5 latin graphemes), \
             not advance one grapheme into the preedit (6)"
        );
        assert_eq!(focus.to_line_index(), 0, "composition caret is on line 0");
    });
}
