//! Keyboard and focus contracts of the text-family editors, driven through
//! the real runtime: an undo or redo chord that changes nothing reaches the
//! application; CodeArea indents by its `tab_columns`, never consumes
//! Ctrl+Tab and folds consecutive typing into one undo step; a TextField's
//! `blurred` follows keyboard focus inside its window, not window
//! activation.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use crate::common::on_main;
use openapp_a11y::AxRole;
use openapp_geo::{Platform, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{query::Query, EventResult, Key, Modifiers};
use openapp_signals::SignalRuntime;
use openapp_text::{EditHistory, GapBuffer};
use openapp_widget::{Sizable, Widget, WidgetApp};
use openapp_widgets::{button, code_area, column, rich_doc_area_shared, text_area, text_field};
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, Copy, Debug)]
enum Editor {
    Field,
    Area,
    Code,
    Doc,
}

const EDITORS: [Editor; 4] = [Editor::Field, Editor::Area, Editor::Code, Editor::Doc];

type Reader = Rc<RefCell<Option<Box<dyn Fn() -> String>>>>;

fn seeded(text: &str) -> EditHistory<GapBuffer> {
    EditHistory::new(GapBuffer::from(text.to_string()))
}

fn editor(kind: Editor, seed: &str, reader: &Reader) -> Box<dyn Widget> {
    match kind {
        Editor::Field => {
            let b = text_field(seeded(seed));
            let h = b.handle();
            *reader.borrow_mut() = Some(Box::new(move || h.text().to_string()));
            Box::new(b.build().width(300.0))
        }
        Editor::Area => {
            let b = text_area(seeded(seed));
            let h = b.handle();
            *reader.borrow_mut() = Some(Box::new(move || h.text().to_string()));
            Box::new(b.build().width(300.0).height(120.0))
        }
        Editor::Code => {
            let w = code_area(seeded(seed));
            let h = w.handle();
            *reader.borrow_mut() = Some(Box::new(move || h.text().to_string()));
            Box::new(w.width(300.0).height(120.0))
        }
        Editor::Doc => {
            let mut doc = openapp_text::RichDocModel::new();
            doc.push_paragraph(seed, openapp_text::RichStyle::plain());
            let w = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(doc));
            let h = w.handle();
            *reader.borrow_mut() = Some(Box::new(move || h.text().to_string()));
            Box::new(w.width(300.0).height(120.0))
        }
    }
}

struct Mounted {
    h: HeadlessHarness<WidgetApp>,
    editor: WidgetId,
    read: Reader,
}

impl Mounted {
    fn text(&self) -> String {
        (self.read.borrow().as_ref().expect("reader"))()
    }
}

/// `Before` button, the editor, `After` button; the editor is reached by Tab
/// from `Before`.
fn mount(build: impl Fn(&Reader) -> Box<dyn Widget> + 'static) -> Mounted {
    openapp_text::install_default_text_model_registry_factory();
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    let read: Reader = Rc::new(RefCell::new(None));
    let slot = read.clone();
    let app = WidgetApp::new(move || {
        WidgetApp::root(
            column()
                .child(button("Before"))
                .child(build(&slot))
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
    let hit = h
        .find(Query::role(AxRole::Button, Some("Before")))
        .unique_ax()
        .unwrap();
    h.click_hit(&hit);
    h.tick_until_idle();
    h.press_key(Key::Tab);
    h.tick_until_idle();
    let editor = h.focused_widget().expect("Tab focuses the editor");
    Mounted { h, editor, read }
}

fn z() -> Key {
    Key::Character("z".into())
}

// SEAM-TEST-TAXONOMY: kind=behavioural; mechanism=Accelerator+Z with an empty history returns Ignored from every editor so the chord reaches the application's own undo; with one step it is Handled and undoes it
#[test]
fn an_undo_chord_that_changes_nothing_reaches_the_app_in_every_editor() {
    on_main(|| {
        let mut wrong = Vec::new();
        for kind in EDITORS {
            let mut m = mount(move |r| editor(kind, "abc", r));
            let empty = m.h.chord(Modifiers::ACCELERATOR, z());
            m.h.tick_until_idle();
            if empty != EventResult::Ignored {
                wrong.push(format!(
                    "{kind:?}: Accelerator+Z with nothing to undo returned {empty:?}, not Ignored"
                ));
            }
            let redo = m.h.chord(Modifiers::ACCELERATOR | Modifiers::SHIFT, z());
            m.h.tick_until_idle();
            if redo != EventResult::Ignored {
                wrong.push(format!(
                    "{kind:?}: Accelerator+Shift+Z with nothing to redo returned {redo:?}, not Ignored"
                ));
            }
            // Control: one real step is undone and the chord is consumed.
            m.h.type_str("x");
            m.h.tick_until_idle();
            let typed = m.text();
            assert_ne!(typed, "abc", "{kind:?}: control, typing edits the text");
            let undo = m.h.chord(Modifiers::ACCELERATOR, z());
            m.h.tick_until_idle();
            if undo != EventResult::Handled || m.text() != "abc" {
                wrong.push(format!(
                    "{kind:?}: with one step Accelerator+Z returned {undo:?} and left {:?}",
                    m.text()
                ));
            }
        }
        assert!(wrong.is_empty(), "undo bubbling:\n  {}", wrong.join("\n  "));
    });
}

// SEAM-TEST-TAXONOMY: kind=behavioural; mechanism=CodeArea's Tab inserts tab_columns spaces and Shift+Tab on a selected block removes tab_columns spaces per line
#[test]
fn code_area_indents_by_its_tab_columns() {
    on_main(|| {
        let handle: Rc<RefCell<Option<openapp_widgets::CodeAreaHandle<EditHistory<GapBuffer>>>>> =
            Rc::default();
        let slot = handle.clone();
        let mut m = mount(move |r| {
            let w = code_area(seeded("ab\ncd")).tab_columns(2);
            let h = w.handle();
            *slot.borrow_mut() = Some(h.clone());
            *r.borrow_mut() = Some(Box::new(move || h.text().to_string()));
            Box::new(w.width(300.0).height(120.0))
        });
        let h = handle.borrow().clone().expect("handle");
        h.set_caret(0);
        m.h.tick_until_idle();
        m.h.press_key(Key::Tab);
        m.h.tick_until_idle();
        assert_eq!(
            m.text(),
            "  ab\ncd",
            "tab_columns(2): Tab at a line start inserts two spaces"
        );
        h.set_text("    ab\n    cd");
        m.h.tick_until_idle();
        h.select_all();
        m.h.tick_until_idle();
        m.h.chord(Modifiers::SHIFT, Key::Tab);
        m.h.tick_until_idle();
        assert_eq!(
            m.text(),
            "  ab\n  cd",
            "tab_columns(2): Shift+Tab on a selected block removes two spaces per line"
        );
    });
}

struct Pin;
impl Pin {
    fn new(platform: Platform) -> Self {
        openapp_widgets::caret_nav_platform_for_test(Some(platform));
        Pin
    }
}
impl Drop for Pin {
    fn drop(&mut self) {
        openapp_widgets::caret_nav_platform_for_test(None);
    }
}

// SEAM-TEST-TAXONOMY: kind=behavioural; mechanism=under each host's modifier map Ctrl+Tab and Ctrl+Shift+Tab are never consumed by CodeArea (nothing inserted, focus leaves the editor); plain Tab indents
#[test]
fn code_area_never_consumes_ctrl_tab_on_any_host() {
    for platform in [Platform::MacOs, Platform::Windows, Platform::Linux] {
        on_main(move || {
            let _pin = Pin::new(platform);
            for shift in [false, true] {
                let mut m = mount(|r| editor(Editor::Code, "abc", r));
                let mods = Modifiers::NONE.with_ctrl(true).with_shift(shift);
                m.h.chord(mods, Key::Tab);
                m.h.tick_until_idle();
                assert_eq!(
                    m.text(),
                    "abc",
                    "{platform:?} shift={shift}: Ctrl+Tab inserted text"
                );
                assert_ne!(
                    m.h.focused_widget(),
                    Some(m.editor),
                    "{platform:?} shift={shift}: Ctrl+Tab left focus in the editor"
                );
            }
            let mut m = mount(|r| editor(Editor::Code, "abc", r));
            m.h.press_key(Key::Tab);
            m.h.tick_until_idle();
            assert_ne!(m.text(), "abc", "{platform:?}: control, plain Tab indents");
        });
    }
}

// SEAM-TEST-TAXONOMY: kind=behavioural; mechanism=consecutive typed characters in CodeArea are ONE undo step; a caret move between two runs makes two
#[test]
fn code_area_typing_coalesces_like_the_other_editors() {
    on_main(|| {
        let mut m = mount(|r| editor(Editor::Code, "", r));
        m.h.type_str("abc");
        m.h.tick_until_idle();
        assert_eq!(m.text(), "abc", "fixture: typing lands");
        m.h.chord(Modifiers::ACCELERATOR, z());
        m.h.tick_until_idle();
        assert_eq!(
            m.text(),
            "",
            "one Accelerator+Z removes the whole typed run"
        );
        m.h.type_str("ab");
        m.h.press_key(Key::ArrowLeft);
        m.h.type_str("x");
        m.h.tick_until_idle();
        assert_eq!(m.text(), "axb", "fixture: second run after a caret move");
        m.h.chord(Modifiers::ACCELERATOR, z());
        m.h.tick_until_idle();
        assert_eq!(m.text(), "ab", "a caret move ends the typing run");
        m.h.chord(Modifiers::ACCELERATOR, z());
        m.h.tick_until_idle();
        assert_eq!(m.text(), "", "the first run is one step");
    });
}

// SEAM-TEST-TAXONOMY: kind=behavioural; mechanism=a window deactivation does not fire a focused TextField's blurred; Tab away inside the window fires it once with the text
#[test]
fn text_field_blur_follows_focus_inside_the_window_not_window_activation() {
    on_main(|| {
        let blurs: Rc<RefCell<Vec<String>>> = Rc::default();
        let sink = blurs.clone();
        let mut m = mount(move |r| {
            let b = text_field(seeded("draft"));
            let h = b.handle();
            let sink = sink.clone();
            let sub = b
                .blurred()
                .subscribe(move |s| sink.borrow_mut().push(s.to_string()));
            std::mem::forget(sub);
            *r.borrow_mut() = Some(Box::new(move || h.text().to_string()));
            Box::new(b.build().width(300.0))
        });
        m.h.env().set_window_focused(false);
        SignalRuntime::flush();
        m.h.tick_until_idle();
        assert!(
            blurs.borrow().is_empty(),
            "a window deactivation fired blurred: {:?}",
            blurs.borrow()
        );
        m.h.env().set_window_focused(true);
        SignalRuntime::flush();
        m.h.tick_until_idle();
        assert_eq!(
            m.h.focused_widget(),
            Some(m.editor),
            "the field keeps keyboard focus across the window cycle"
        );
        m.h.press_key(Key::Tab);
        SignalRuntime::flush();
        m.h.tick_until_idle();
        assert_eq!(
            blurs.borrow().as_slice(),
            &["draft".to_string()],
            "Tab away fires blurred once with the text"
        );
    });
}
