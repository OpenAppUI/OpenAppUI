//! Heat 1 lane A — U5-3: the six edit commands are decoded by ONE typed
//! decoder (`EditCommand::from_key`, `ModifierMatch::Exact`, case-insensitive).
//!
//! RULING APPLIED (heat 1 PLAN, owner can veto): Exact. ⌘⌥V and ⌃⌘Z are not
//! edit commands; ⇧⌘Z with an uppercase `Z` payload is Redo.
//!
//! - Real-translated chords (`HeadlessHarness::raw_key`, the production
//!   translator) get ONE verdict in all six editors (TextField, TextArea,
//!   RichTextField, RichTextArea, CodeArea, RichDocArea). Before the door the
//!   four pull editors matched Superset (⌘⌥V pasted, ⌃⌘Z undid) and the field,
//!   area and code editors compared the letter case-sensitively (⇧⌘Z with a
//!   `Z` payload did not redo).
//! - Regression guard for the menu drain's reify (no `cfg!(target_os)`):
//!   Edit ▸ Copy from the menu and the real ⌘C give the same clipboard result
//!   in TextArea and CodeArea.

use crate::common::on_main;
use openapp_geo::{Platform, Size};
use openapp_platform::{Clipboard, Key, Modifiers};
use openapp_platform_services::{dispatch_menu_role, MenuRole};
use openapp_text::{EditHistory, RichDocModel, RichStyle, SharedRichDocModel, StyledString};
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::*;
use std::ops::Range;

const SEED: &str = "alpha beta";
const LABEL: &str = "Verdict editor";

#[derive(Clone, Copy, Debug)]
enum Kind {
    Field,
    Area,
    RichField,
    RichArea,
    Code,
    Doc,
}
const SIX: [Kind; 6] = [
    Kind::Field,
    Kind::Area,
    Kind::RichField,
    Kind::RichArea,
    Kind::Code,
    Kind::Doc,
];

struct Case {
    widget: Box<dyn Widget>,
    text: Box<dyn Fn() -> String>,
    select: Box<dyn Fn(Range<usize>)>,
}

fn fixture(kind: Kind) -> Case {
    macro_rules! plain {
        ($builder:expr) => {{
            let builder = $builder.accessibility_label(LABEL);
            let handle = builder.handle();
            let widget = builder.build();
            let text = handle.clone();
            Case {
                widget: Box::new(widget),
                text: Box::new(move || text.text().with(str::to_owned)),
                select: Box::new(move |r| handle.select(r)),
            }
        }};
    }
    match kind {
        Kind::Field => plain!(text_field(EditHistory::new(openapp_text::GapBuffer::from(
            SEED.to_owned()
        )))),
        Kind::Area => plain!(text_area(EditHistory::new(openapp_text::GapBuffer::from(
            SEED.to_owned()
        )))),
        Kind::RichField => plain!(rich_text_field(StyledString::with_text(
            SEED,
            RichStyle::plain()
        ))),
        Kind::RichArea => plain!(rich_text_area(StyledString::with_text(
            SEED,
            RichStyle::plain()
        ))),
        Kind::Code => {
            let widget = code_area(EditHistory::new(openapp_text::GapBuffer::from(
                SEED.to_owned(),
            )))
            .accessibility_label(LABEL);
            let handle = widget.handle();
            let text = handle.clone();
            Case {
                widget: Box::new(widget),
                text: Box::new(move || text.text().with(str::to_owned)),
                select: Box::new(move |r| handle.select(r)),
            }
        }
        Kind::Doc => {
            let mut seed = RichDocModel::new();
            seed.push_paragraph(SEED, RichStyle::plain());
            let model = SharedRichDocModel::new(seed);
            let widget = rich_doc_area_shared(model.clone()).accessibility_label(LABEL);
            let handle = widget.handle();
            Case {
                widget: Box::new(widget),
                text: Box::new(move || model.borrow_untracked().full_text()),
                select: Box::new(move |r| {
                    handle.select(
                        openapp_text::DocCaret {
                            block: 0,
                            pos: openapp_text::BytePos(r.start),
                        }..openapp_text::DocCaret {
                            block: 0,
                            pos: openapp_text::BytePos(r.end),
                        },
                    )
                }),
            }
        }
    }
}

type Harness = openapp_platform::headless::HeadlessHarness<WidgetApp>;

type ReadText = Box<dyn Fn() -> String>;
type Select = Box<dyn Fn(Range<usize>)>;

fn mounted(kind: Kind) -> (Harness, ReadText, Select) {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    let Case {
        widget,
        text,
        select,
    } = fixture(kind);
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 400.0,
        height: 160.0,
    })
    .unpainted()
    .install(WidgetApp::new_once(move || {
        WidgetApp::root(column().child(widget))
    }));
    for _ in 0..4 {
        let _ = h.tick();
    }
    assert!(h.ax_focus(LABEL), "{kind:?}: fixture focus");
    assert_eq!(text(), SEED, "{kind:?}: fixture seed");
    (h, text, select)
}

/// The host's physical primary (⌘ on macOS, Ctrl elsewhere) and the OTHER
/// physical command-class key (⌃ on macOS, Super elsewhere).
fn primary() -> Modifiers {
    if Platform::current() == Platform::MacOs {
        Modifiers::CMD
    } else {
        Modifiers::CTRL
    }
}
fn other_physical() -> Modifiers {
    if Platform::current() == Platform::MacOs {
        Modifiers::CTRL
    } else {
        Modifiers::CMD
    }
}

/// Did ⌘⌥V paste?
fn alt_paste(kind: Kind) -> bool {
    let (mut h, text, select) = mounted(kind);
    select(SEED.len()..SEED.len());
    let _ = h.tick();
    Clipboard::set_text("PASTED").unwrap();
    h.raw_key(
        Key::Character("v".into()),
        true,
        primary() | Modifiers::ALT,
        None,
    );
    text() != SEED
}

/// After typing, did ⌃⌘Z undo?
fn other_undo(kind: Kind) -> bool {
    let (mut h, text, select) = mounted(kind);
    select(SEED.len()..SEED.len());
    let _ = h.tick();
    h.type_str("q");
    let typed = text();
    assert_ne!(typed, SEED, "{kind:?}: typing must edit the fixture");
    h.raw_key(
        Key::Character("z".into()),
        true,
        primary() | other_physical(),
        None,
    );
    text() != typed
}

/// After typing and ⌘Z, did ⇧⌘Z (uppercase `Z` payload) redo?
fn upper_redo(kind: Kind) -> bool {
    let (mut h, text, select) = mounted(kind);
    select(SEED.len()..SEED.len());
    let _ = h.tick();
    h.type_str("q");
    let typed = text();
    h.raw_key(Key::Character("z".into()), true, primary(), None);
    assert_eq!(
        text(),
        SEED,
        "{kind:?}: control — plain ⌘Z undoes the typed edit"
    );
    h.raw_key(
        Key::Character("Z".into()),
        true,
        primary() | Modifiers::SHIFT,
        None,
    );
    text() == typed
}

fn verdicts(name: &str, run: fn(Kind) -> bool, exact: bool) -> Vec<String> {
    let mut out = Vec::new();
    for kind in SIX {
        let acted =
            on_main(move || openapp_platform::clipboard::with_mock_backend(move || run(kind)));
        if acted != exact {
            out.push(format!(
                "{name} in {kind:?}: acted={acted}, Exact verdict={exact}"
            ));
        }
    }
    out
}

#[test]
fn real_translated_chords_get_one_exact_verdict_in_all_six_editors() {
    let mut failures = Vec::new();
    failures.extend(verdicts("⌘⌥V pastes", alt_paste, false));
    failures.extend(verdicts("⌃⌘Z undoes", other_undo, false));
    failures.extend(verdicts("⇧⌘Z (payload \"Z\") redoes", upper_redo, true));
    assert!(
        failures.is_empty(),
        "U5-3 (one EditCommand decoder, Exact, case-insensitive): {} editor verdict(s) diverge:\n  {}",
        failures.len(),
        failures.join("\n  ")
    );
}

/// Guard for the menu drain's reify: the synthesized Edit ▸ Copy and the
/// real ⌘C copy the same text.
fn menu_and_key_copy(kind: Kind) -> (Option<String>, Option<String>) {
    let (mut h, _text, select) = mounted(kind);
    select(0..SEED.len());
    let _ = h.tick();
    Clipboard::set_text("sentinel").unwrap();
    dispatch_menu_role(MenuRole::Copy);
    for _ in 0..2 {
        let _ = h.tick();
    }
    let menu = Clipboard::get_text();
    Clipboard::set_text("sentinel").unwrap();
    h.raw_key(Key::Character("c".into()), true, primary(), None);
    (menu, Clipboard::get_text())
}

#[test]
fn menu_copy_and_real_command_c_give_the_same_clipboard_in_text_area_and_code_area() {
    for kind in [Kind::Area, Kind::Code] {
        let (menu, key) = on_main(move || {
            openapp_platform::clipboard::with_mock_backend(move || menu_and_key_copy(kind))
        });
        assert_eq!(
            menu.as_deref(),
            Some(SEED),
            "{kind:?}: Edit ▸ Copy copies the selection"
        );
        assert_eq!(
            menu, key,
            "{kind:?}: Edit ▸ Copy and the real ⌘C must agree"
        );
    }
}
