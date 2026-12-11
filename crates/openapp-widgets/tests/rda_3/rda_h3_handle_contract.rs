//! Heat 3 lane C — RichDocAreaHandle joins U6-11's positional editor-handle
//! contract (RED-first, compile-gated until the door lands).
//!
//! The sixth handle, in its own position unit (`DocCaret`):
//! 1. derived subscribers on `caret_signal()`, `selection_signal()` and
//!    `has_focus_signal()` observe a focus change, a keyboard caret move and a
//!    shift-selection with NO paint (one layout, then signal flushes) — the
//!    table-driven arm of heat 2's five handles, sixth row;
//! 2. `text_signal()` / `length_signal()` publish the document's plain text
//!    (typed input and a handle `replace`, no paint), and `text()` /
//!    `length()` read it;
//! 3. `replace(range, &str)` over a `DocCaret` range returns the caret after
//!    the replacement; an invalid range is `Err(TextError::InvalidByteRange)`
//!    and leaves the document untouched; `set_text` / `clear` rewrite it.
//!
//! RED at base: RichDocAreaHandle has no `has_focus_signal`, `text_signal`,
//! `length_signal`, `length`, `clear`, `replace`, `text`, `set_text` or
//! `select`, and its selection is a `(DocCaret, DocCaret)` tuple — this module
//! does not compile until the RDA-handle commit registers it.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_platform::{input_recipe, Key, Modifiers, WindowId};
use openapp_signals::{derived, SignalRuntime};
use openapp_text::{BytePos, DocCaret, RichDocModel, SharedRichDocModel, TextError};
use openapp_widget::Runtime;
use openapp_widgets::rich_doc_area_shared;
use openapp_widgets_testkit::on_main;

const SIZE: Size = Size {
    width: 320.0,
    height: 160.0,
};

fn at(pos: usize) -> DocCaret {
    DocCaret {
        block: 0,
        pos: BytePos(pos),
    }
}

#[test]
fn rda_handle_observes_caret_selection_focus_and_text_without_a_paint() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x6B11_0006).unwrap()));
        let (widget, handle, caret, selection, focus, text, length) = rt.scope_run(|| {
            let mut model = RichDocModel::new();
            model.insert_text(DocCaret::start(), "hello world");
            let area = rich_doc_area_shared(SharedRichDocModel::new(model));
            let handle = area.handle();
            let (c, s, f, t, l) = (
                handle.caret_signal(),
                handle.selection_signal(),
                handle.has_focus_signal(),
                handle.text_signal(),
                handle.length_signal(),
            );
            (
                area,
                handle,
                derived(move || c.get()),
                derived(move || s.get()),
                derived(move || f.get()),
                derived(move || t.get().to_string()),
                derived(move || l.get()),
            )
        });
        let (id, _h) = rt.insert_dyn_scoped(Box::new(widget));
        rt.set_root(id);
        rt.layout(SIZE);
        SignalRuntime::flush();
        assert!(!focus.get(), "unfocused before any transition");
        assert_eq!(
            text.get(),
            "hello world",
            "text_signal publishes the document's plain text"
        );
        assert_eq!(length.get(), 11);
        assert_eq!(
            (handle.text().to_string(), handle.length()),
            ("hello world".to_string(), 11)
        );

        rt.set_focus(Some(id));
        SignalRuntime::flush();
        assert!(
            focus.get(),
            "has_focus_signal observes the runtime FOCUS bit (no paint)"
        );

        let _ = rt.dispatch_event(
            &input_recipe::KeyDown {
                key: Key::Home,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        let _ = rt.dispatch_event(
            &input_recipe::KeyDown {
                key: Key::ArrowRight,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        SignalRuntime::flush();
        assert_eq!(
            caret.get(),
            at(1),
            "caret_signal observes a keyboard caret move (no paint)"
        );
        assert_eq!(selection.get(), None, "a bare caret has no selection");

        let shift = Modifiers::NONE.with_shift(true);
        let _ = rt.dispatch_event(
            &input_recipe::KeyDown {
                key: Key::ArrowRight,
                modifiers: shift,
                repeat: false,
            }
            .build(),
        );
        SignalRuntime::flush();
        assert_eq!(
            selection.get(),
            Some(at(1)..at(2)),
            "selection_signal observes the shift-selection as a Range<DocCaret>"
        );

        let _ = rt.dispatch_event(&input_recipe::TextInput { text: "E".into() }.build());
        SignalRuntime::flush();
        assert_eq!(
            text.get(),
            "hEllo world",
            "a typed replacement of the selection is published (no paint)"
        );
        assert_eq!(length.get(), 11);

        assert_eq!(
            handle.replace(at(6)..at(11), "there"),
            Ok(at(11)),
            "replace returns the caret after the text"
        );
        SignalRuntime::flush();
        assert_eq!(text.get(), "hEllo there");
        assert_eq!(
            handle.replace(at(3)..at(40), "x"),
            Err(TextError::InvalidByteRange),
            "a range past the block is rejected"
        );
        assert_eq!(
            handle.text().to_string(),
            "hEllo there",
            "a rejected replace leaves the document untouched"
        );

        handle.select(at(5)..at(0));
        SignalRuntime::flush();
        assert_eq!(
            selection.get(),
            Some(at(0)..at(5)),
            "select(anchor..focus): a reversed range is a backward selection, observed normalized"
        );
        assert_eq!(caret.get(), at(0), "the focus end is the caret");

        handle.set_text("new");
        SignalRuntime::flush();
        assert_eq!((text.get(), length.get()), ("new".to_string(), 3));
        handle.clear();
        SignalRuntime::flush();
        assert_eq!(
            (text.get(), length.get(), handle.length()),
            (String::new(), 0, 0)
        );

        rt.set_focus(None);
        SignalRuntime::flush();
        assert!(!focus.get(), "has_focus_signal observes the focus leaving");
    });
}
