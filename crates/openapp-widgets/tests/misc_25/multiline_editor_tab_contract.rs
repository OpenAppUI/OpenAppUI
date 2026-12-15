//! One Tab contract for every multi-line editor, driven through the real
//! runtime: Tab edits the text and keeps focus; Shift+Tab outside a list moves
//! focus backward; Ctrl+Tab moves focus forward out of the editor and
//! Ctrl+Shift+Tab backward, whether or not Control is the host's accelerator;
//! Command/Super and Alt chords move no focus. Each editor sits between two buttons; it is reached
//! by Tab from the first one. The rustdoc of each editor states the contract.

use crate::common::on_main;
use openapp_a11y::AxRole;
use openapp_geo::{Size, WidgetId};
use openapp_platform::{query::Query, Key, Modifiers};
use openapp_text::{EditHistory, GapBuffer, RichStyle, StyledString};
use openapp_widget::{Sizable, Widget, WidgetApp};
use openapp_widgets::{button, code_area, column, rich_doc_area, rich_text_area, text_area};
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, Copy, Debug)]
enum Editor {
    Text,
    Code,
    RichText,
    RichDoc,
}

const EDITORS: [Editor; 4] = [
    Editor::Text,
    Editor::Code,
    Editor::RichText,
    Editor::RichDoc,
];

type Reader = Rc<RefCell<Option<Box<dyn Fn() -> String>>>>;

fn editor(kind: Editor, reader: &Reader) -> Box<dyn Widget> {
    let seed = "abc";
    match kind {
        Editor::Text => {
            let b = text_area(EditHistory::new(GapBuffer::from(seed.to_string())));
            let h = b.handle();
            *reader.borrow_mut() = Some(Box::new(move || h.text().to_string()));
            Box::new(b.build().width(300.0).height(120.0))
        }
        Editor::Code => {
            let w = code_area(EditHistory::new(GapBuffer::from(seed.to_string())));
            let h = w.handle();
            *reader.borrow_mut() = Some(Box::new(move || h.text().to_string()));
            Box::new(w.width(300.0).height(120.0))
        }
        Editor::RichText => {
            let b = rich_text_area(StyledString::with_text(seed, RichStyle::plain()));
            let h = b.handle();
            *reader.borrow_mut() = Some(Box::new(move || h.text().to_string()));
            Box::new(b.build().width(300.0).height(120.0))
        }
        Editor::RichDoc => {
            let w = rich_doc_area();
            let h = w.handle();
            h.set_text(seed);
            *reader.borrow_mut() = Some(Box::new(move || h.text().to_string()));
            Box::new(w.width(300.0).height(120.0))
        }
    }
}

struct Mounted {
    h: openapp_platform::headless::HeadlessHarness<WidgetApp>,
    before: WidgetId,
    after: WidgetId,
    editor: WidgetId,
    read: Reader,
}

fn mount(kind: Editor) -> Mounted {
    openapp_text::install_default_text_model_registry_factory();
    let read: Reader = Rc::new(RefCell::new(None));
    let slot = read.clone();
    let app = WidgetApp::new(move || {
        WidgetApp::root(
            column()
                .child(button("Before"))
                .child(editor(kind, &slot))
                .child(button("After")),
        )
    });
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 500.0,
        height: 400.0,
    })
    .unpainted()
    .install(app);
    h.tick_until_idle();
    let id = |h: &openapp_platform::headless::HeadlessHarness<WidgetApp>, label: &str| {
        h.find(Query::role(AxRole::Button, Some(label)))
            .unique_ax()
            .unwrap()
            .widget_id()
            .unwrap()
    };
    let (before, after) = (id(&h, "Before"), id(&h, "After"));
    let hit = h
        .find(Query::role(AxRole::Button, Some("Before")))
        .unique_ax()
        .unwrap();
    h.click_hit(&hit);
    h.tick_until_idle();
    assert_eq!(
        h.focused_widget(),
        Some(before),
        "{kind:?}: control, the first button takes the click"
    );
    h.press_key(Key::Tab);
    h.tick_until_idle();
    let editor = h
        .focused_widget()
        .expect("Tab from the first button focuses the editor");
    assert!(
        editor != before && editor != after,
        "{kind:?}: control, the editor is the next tab stop"
    );
    Mounted {
        h,
        before,
        after,
        editor,
        read,
    }
}

fn text(m: &Mounted) -> String {
    (m.read.borrow().as_ref().expect("reader"))()
}

#[test]
fn tab_edits_the_text_and_keeps_focus_in_every_multiline_editor() {
    on_main(|| {
        let mut wrong = Vec::new();
        for kind in EDITORS {
            let mut m = mount(kind);
            let before = text(&m);
            m.h.press_key(Key::Tab);
            m.h.tick_until_idle();
            let after = text(&m);
            if m.h.focused_widget() != Some(m.editor) {
                wrong.push(format!("{kind:?}: Tab moved focus out of the editor"));
            }
            if after == before || after.len() <= before.len() {
                wrong.push(format!(
                    "{kind:?}: Tab did not insert ({before:?} -> {after:?})"
                ));
            }
        }
        assert!(
            wrong.is_empty(),
            "Tab inserts a tab in a multi-line editor:\n{}",
            wrong.join("\n")
        );
    });
}

#[test]
fn ctrl_tab_moves_focus_forward_out_of_every_multiline_editor() {
    on_main(|| {
        let mut wrong = Vec::new();
        for kind in EDITORS {
            let mut m = mount(kind);
            let before = text(&m);
            m.h.chord(Modifiers::NONE.with_ctrl(true), Key::Tab);
            m.h.tick_until_idle();
            if m.h.focused_widget() != Some(m.after) {
                wrong.push(format!(
                    "{kind:?}: Ctrl+Tab left focus at {:?}, expected the next button",
                    m.h.focused_widget()
                ));
            }
            if text(&m) != before {
                wrong.push(format!("{kind:?}: Ctrl+Tab edited the text"));
            }
        }
        assert!(
            wrong.is_empty(),
            "Ctrl+Tab leaves a multi-line editor forward:\n{}",
            wrong.join("\n")
        );
    });
}

#[test]
fn ctrl_shift_tab_and_shift_tab_move_focus_backward_out_of_every_multiline_editor() {
    on_main(|| {
        let mut wrong = Vec::new();
        for (chord, mods) in [
            (
                "Ctrl+Shift+Tab",
                Modifiers::NONE.with_ctrl(true).with_shift(true),
            ),
            ("Shift+Tab", Modifiers::NONE.with_shift(true)),
        ] {
            for kind in EDITORS {
                let mut m = mount(kind);
                let before = text(&m);
                m.h.chord(mods, Key::Tab);
                m.h.tick_until_idle();
                if m.h.focused_widget() != Some(m.before) {
                    wrong.push(format!(
                        "{kind:?}: {chord} left focus at {:?}, expected the previous button",
                        m.h.focused_widget()
                    ));
                }
                if text(&m) != before {
                    wrong.push(format!("{kind:?}: {chord} edited the text"));
                }
            }
        }
        assert!(
            wrong.is_empty(),
            "backward focus out of a multi-line editor (outside a list):\n{}",
            wrong.join("\n")
        );
    });
}

/// Windows and Linux deliver physical Control with the portable accelerator
/// bit set, because Control is the command modifier there. The chord must
/// still move focus out of every editor, forward and backward, on every host.
#[test]
fn accelerator_ctrl_tab_moves_focus_out_of_every_multiline_editor() {
    on_main(|| {
        let ctrl = Modifiers::NONE.with_ctrl(true).with_accelerator(true);
        let mut wrong = Vec::new();
        for (chord, mods, forward) in [
            ("Ctrl+Tab (accelerator Control)", ctrl, true),
            (
                "Ctrl+Shift+Tab (accelerator Control)",
                ctrl.with_shift(true),
                false,
            ),
        ] {
            for kind in EDITORS {
                let mut m = mount(kind);
                let before = text(&m);
                m.h.chord(mods, Key::Tab);
                m.h.tick_until_idle();
                let expected = if forward { m.after } else { m.before };
                if m.h.focused_widget() != Some(expected) {
                    wrong.push(format!(
                        "{kind:?}: {chord} left focus at {:?}, expected the {} button",
                        m.h.focused_widget(),
                        if forward { "next" } else { "previous" }
                    ));
                }
                if text(&m) != before {
                    wrong.push(format!("{kind:?}: {chord} edited the text"));
                }
            }
        }
        assert!(
            wrong.is_empty(),
            "Control+Tab leaves a multi-line editor on every host:\n{}",
            wrong.join("\n")
        );
    });
}

/// Command/Super and Alt/Option chords are not focus traversal: Tab with
/// either held leaves focus in the editor.
#[test]
fn command_and_alt_tab_do_not_move_focus_out_of_a_multiline_editor() {
    on_main(|| {
        let mut wrong = Vec::new();
        for (chord, mods) in [
            (
                "Cmd+Tab",
                Modifiers::NONE.with_cmd(true).with_accelerator(true),
            ),
            ("Super+Tab", Modifiers::NONE.with_cmd(true)),
            ("Alt+Tab", Modifiers::NONE.with_alt(true)),
            (
                "Alt+Shift+Tab",
                Modifiers::NONE.with_alt(true).with_shift(true),
            ),
        ] {
            for kind in EDITORS {
                let mut m = mount(kind);
                m.h.chord(mods, Key::Tab);
                m.h.tick_until_idle();
                if m.h.focused_widget() != Some(m.editor) {
                    wrong.push(format!(
                        "{kind:?}: {chord} moved focus to {:?}",
                        m.h.focused_widget()
                    ));
                }
            }
        }
        assert!(
            wrong.is_empty(),
            "Command and Alt chords are not focus traversal:\n{}",
            wrong.join("\n")
        );
    });
}

/// The rustdoc on the editor's type, joined, read through the one source lexer.
fn type_doc(src: &str, decl: &str) -> String {
    let lexed = xtask::walk::lex(src).expect("lex the editor source");
    let at = lexed
        .code()
        .find(decl)
        .unwrap_or_else(|| panic!("`{decl}` declared"));
    let doc: Vec<&str> = lexed
        .doc_before(at)
        .iter()
        .map(|comment| comment.text.trim())
        .collect();
    doc.join(" ")
}

#[test]
fn every_multiline_editor_documents_the_tab_contract() {
    let sources = [
        (
            "TextArea",
            include_str!("../../src/text_area.rs"),
            "pub struct TextArea<",
        ),
        (
            "CodeArea",
            include_str!("../../src/code_area.rs"),
            "pub struct CodeArea<",
        ),
        (
            "RichTextArea",
            include_str!("../../src/rich_text_area.rs"),
            "pub struct RichTextArea<",
        ),
        (
            "RichDocArea",
            include_str!("../../src/rich_doc_area.rs"),
            "pub struct RichDocArea ",
        ),
    ];
    let mut wrong = Vec::new();
    for (name, src, decl) in sources {
        let doc = type_doc(src, decl);
        for needle in ["Shift+Tab", "Ctrl+Tab", "Ctrl+Shift+Tab", "every platform"] {
            if !doc.contains(needle) {
                wrong.push(format!("{name}: the type rustdoc does not name `{needle}`"));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "each multi-line editor states the Tab contract:\n{}",
        wrong.join("\n")
    );
}
