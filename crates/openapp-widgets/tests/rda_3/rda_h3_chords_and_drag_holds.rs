//! Heat 3 lane C (RichDocArea) — RED-first (compiles at base).
//!
//! 1. **Formatting chords decode EXACT** (U5-3's chord door, carried to RDA's
//!    formatting table). The accelerator + B bolds the selection; the same
//!    chord with the OTHER physical command modifier (⌃⌘B on macOS, Super+Ctrl+B
//!    elsewhere) is not the bold chord and leaves the text unformatted. RED at
//!    base: the table guards with `!modifiers.command() || modifiers.alt`, a
//!    Superset that lets the extra modifier through.
//! 2. A text drag holds the I-beam for the whole drag; RichDocArea is a row of
//!    `behav_7::behav_h3_text_drag_holds_the_ibeam`.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use openapp_geo::Size;
use openapp_platform::{input_recipe, Key, Modifiers};
use openapp_text::{DocCaret, FormatState, RichDocModel, SharedRichDocModel};
use openapp_widgets::rich_doc_area_shared;

const WIN: Size = Size {
    width: 400.0,
    height: 300.0,
};

fn doc(text: &str) -> SharedRichDocModel {
    let mut model = RichDocModel::new();
    model.insert_text(DocCaret::start(), text);
    SharedRichDocModel::new(model)
}

/// The OTHER physical command modifier: Control where the accelerator is ⌘,
/// Super where it is Control.
fn other_physical() -> Modifiers {
    if Modifiers::accelerator_concrete(openapp_geo::Platform::current()).cmd {
        Modifiers::CTRL
    } else {
        Modifiers::CMD
    }
}

#[test]
fn rda_bold_chord_is_exact() {
    openapp_widgets_testkit::on_main(|| {
        let area = rich_doc_area_shared(doc("hello world"));
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::mount(WIN, move || area);
        let w = h.window_id();
        let root = h.app().runtime(w).unwrap().root().unwrap();
        h.app_mut().runtime_mut(w).unwrap().set_focus(Some(root));
        handle.select_all();
        let _ = h.tick();
        assert_eq!(
            handle.caret_format().bold,
            FormatState::Off,
            "precondition: plain text"
        );

        let exact = Modifiers::ACCELERATOR
            | Modifiers::accelerator_concrete(openapp_geo::Platform::current());
        let _ = h.dispatch_event(
            &input_recipe::KeyDown {
                key: Key::Character("b".into()),
                modifiers: exact | other_physical(),
                repeat: false,
            }
            .build(),
        );
        let _ = h.tick();
        assert_eq!(
            handle.caret_format().bold,
            FormatState::Off,
            "the bold chord plus the OTHER physical command modifier is not the bold chord (Exact match)"
        );

        let _ = h.dispatch_event(
            &input_recipe::KeyDown {
                key: Key::Character("b".into()),
                modifiers: exact,
                repeat: false,
            }
            .build(),
        );
        let _ = h.tick();
        assert_eq!(
            handle.caret_format().bold,
            FormatState::On,
            "the exact accelerator + B bolds the selection"
        );
    });
}
