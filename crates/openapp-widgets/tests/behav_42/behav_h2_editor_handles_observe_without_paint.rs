//! Heat 2 lane C — hunt U6-11 (RED-first, compile-gated until the door lands).
//!
//! Table-driven over the five editor handles (TextField, TextArea,
//! RichTextField, RichTextArea, CodeArea): derived subscribers on the handle's
//! `caret_signal()`, `selection_signal()` and `has_focus_signal()` observe a
//! focus change, a keyboard caret move and a shift-selection through the
//! production dispatch — with NO paint (one layout, then signal flushes only).
//!
//! The positions are each editor's own unit (USV for the four pull editors,
//! bytes for CodeArea); the content is ASCII, so both read the same numbers.
//!
//! RED at base: `CodeAreaHandle` has no `caret_signal` / `selection_signal` /
//! `has_focus_signal` (its focus cannot be observed at all) — this module does
//! not compile until the U6-11 commit registers it.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::num::NonZeroU64;
use std::ops::Range;

use openapp_geo::Size;
use openapp_platform::{input_recipe, Key, Modifiers, WindowId};
use openapp_signals::{derived, ReadSignal, SignalRuntime};
use openapp_text::{EditHistory, GapBuffer, RichStyle, StyledString};
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{code_area, rich_text_area, rich_text_field, text_area, text_field};
use openapp_widgets_testkit::on_main;

const SIZE: Size = Size {
    width: 320.0,
    height: 120.0,
};
const CONTENT: &str = "hello world";

/// One mounted editor's observers: the caret index, the normalized selection
/// and the focus flag, each a `derived` over the handle's read signal.
struct Observed {
    name: &'static str,
    widget: Box<dyn Widget>,
    caret: ReadSignal<usize>,
    selection: ReadSignal<Option<Range<usize>>>,
    focus: ReadSignal<bool>,
}

fn plain() -> EditHistory<GapBuffer> {
    EditHistory::new(GapBuffer::from(CONTENT.to_string()))
}

fn styled() -> StyledString {
    StyledString::with_text(CONTENT, RichStyle::default())
}

/// The pull editors' `caret_signal` carries the bound `Caret`; its tracked
/// position is the caret index.
macro_rules! pull_editor {
    ($name:expr, $builder:expr) => {{
        let builder = $builder;
        let handle = builder.handle();
        let carets = handle.caret_signal();
        let selections = handle.selection_signal();
        let focus = handle.has_focus_signal();
        Observed {
            name: $name,
            widget: Box::new(builder.build()),
            caret: derived(move || carets.get().map_or(usize::MAX, |c| c.position_value().0)),
            selection: derived(move || selections.get()),
            focus: derived(move || focus.get()),
        }
    }};
}

fn table() -> Vec<Observed> {
    let code = code_area(GapBuffer::from(CONTENT.to_string()));
    let handle = code.handle();
    let (carets, selections, focus) = (
        handle.caret_signal(),
        handle.selection_signal(),
        handle.has_focus_signal(),
    );
    vec![
        pull_editor!("TextField", text_field(plain())),
        pull_editor!("TextArea", text_area(plain())),
        pull_editor!("RichTextField", rich_text_field(styled())),
        pull_editor!("RichTextArea", rich_text_area(styled())),
        Observed {
            name: "CodeArea",
            widget: Box::new(code),
            caret: derived(move || carets.get()),
            selection: derived(move || selections.get()),
            focus: derived(move || focus.get()),
        },
    ]
}

#[test]
fn caret_selection_and_focus_signals_follow_input_without_a_paint_on_all_five_handles() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        for row in 0..5usize {
            let mut rt = Runtime::new(WindowId::from_raw(
                NonZeroU64::new(0x6B11_0000 + row as u64).unwrap(),
            ));
            let Observed {
                name,
                widget,
                caret,
                selection,
                focus,
            } = rt.scope_run(|| table().swap_remove(row));
            let (id, _h) = rt.insert_dyn_scoped(widget);
            rt.set_root(id);
            rt.layout(SIZE);
            SignalRuntime::flush();
            assert!(!focus.get(), "{name}: unfocused before any transition");

            rt.set_focus(Some(id));
            SignalRuntime::flush();
            assert!(
                focus.get(),
                "{name}: has_focus_signal observes the focus transition (no paint)"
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
                1,
                "{name}: caret_signal observes a keyboard caret move (no paint)"
            );
            assert_eq!(
                selection.get(),
                None,
                "{name}: a bare caret has no selection"
            );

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
                caret.get(),
                2,
                "{name}: the shift-extended caret is observed"
            );
            assert_eq!(
                selection.get(),
                Some(1..2),
                "{name}: selection_signal observes the shift-selection (no paint)"
            );

            rt.set_focus(None);
            SignalRuntime::flush();
            assert!(
                !focus.get(),
                "{name}: has_focus_signal observes the focus leaving"
            );
        }
    });
}
