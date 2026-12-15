//! Card T4 · finding **A4-02** — the default context-menu Cut/Copy WIPE the
//! clipboard and Paste/Select-All are no-ops, now reachable via right-click.
//!
//! # What this pins (auditor #3 of Card T4)
//!
//! > clipboard content after Copy/Cut equals the selected text and is never
//! > `""` unless nothing was selected.
//!
//! The four `DefaultTextContextMenu::new(..)` stub closures a `TextField`
//! builds in `build()` are (verbatim on `bd20dafc7`):
//! ```ignore
//! |_ecx| { let _ = Clipboard::set_text(""); },   // Cut   → wipes clipboard
//! |_ecx| { let _ = Clipboard::set_text(""); },   // Copy  → wipes clipboard
//! |_ecx| { let _ = Clipboard::get_text(); },     // Paste → reads + discards
//! |_ecx| { /* Select All structural reach. */ }, // Select All → no-op
//! ```
//! `handle_right_click` mounts this menu; choosing **Copy** therefore replaces
//! the user's system clipboard with `""` and copies nothing.
//!
//! # Driving path — the REAL stack (no `widget.handle()`)
//!
//! `HeadlessHarness<WidgetApp>` → click-to-focus → programmatic selection on
//! the bound caret → a **right** `MouseDown` (the production
//! `handle_right_click` mount) → tick (publishes the menu's AX rows) →
//! `click_label("Copy")` (the harness clicks the mounted menu row through the
//! runtime, firing the entry's action). The clipboard is a `with_mock_backend`
//! thread-local so the assertion reads exactly what the closure wrote.
//!
//! # RED-for-the-right-reason
//!
//! On `bd20dafc7` the Copy closure runs `Clipboard::set_text("")`, so after the
//! click the clipboard reads `Some("")` — the assertion `== Some("bcd")` FAILS.
//! The finding is real; the witness stays RED and un-`#[ignore]`d until the four
//! closures route to the widgets' real cut/copy/paste/select-all.

#[allow(unused_imports)]
use crate::common;

use openapp_geo::{Point, Size};
use openapp_platform::clipboard::with_mock_backend;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::Clipboard;
use openapp_signals::Signal;
use openapp_text::caret::install_default_text_model_registry_factory;
use openapp_text::CaretPos;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{
    column, container, rich_text_area_bound, rich_text_field_bound, text_area_bound,
    text_field_bound, TextFieldHandle,
};

use openapp_text::EditHistory;

const WINDOW: Size = Size {
    width: 480.0,
    height: 240.0,
};
const INSIDE: Point = Point::new(40.0, 24.0);

type Handle = TextFieldHandle<EditHistory<openapp_text::GapBuffer>>;

/// Install an en-US translator so the menu row is announced as "Copy" (the
/// `DefaultTextContextMenu` labels resolve through `tr!`). Mirrors the sibling
/// `text_field_default_menu` harness.
fn install_en_us() {
    let i18n_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n");
    openapp_i18n::install_translator(std::rc::Rc::new(
        openapp_i18n::FluentTranslator::from_roots(&[openapp_geo::Locale::EN_US], &[i18n_dir])
            .expect("en-US FluentTranslator over crates/openapp-widgets/i18n"),
    ));
}

fn build(value: Signal<String>) -> (WidgetApp, Handle) {
    install_default_text_model_registry_factory();
    let builder = text_field_bound(value);
    let handle = builder.handle();
    let field = builder.build();
    let well = openapp_widget::build_arena::paint_build(|| {
        container().width(360.0).height(40.0).body(field)
    });
    let root = move || WidgetApp::root(column().child(well));
    (WidgetApp::new_once(root), handle)
}

/// **A4-02 auditor #3 — Copy of a live selection must place the selected text
/// on the clipboard, never `""`.**
#[test]
fn context_menu_copy_places_selection_on_clipboard_not_empty() {
    common::on_main(|| {
        with_mock_backend(|| {
            install_en_us();
            // Seed a sentinel distinct from BOTH the selection ("bcd") and the
            // bug's wipe value ("") so the failure message discriminates the
            // cause: "" ⇒ Copy wiped (the finding), "SENTINEL" ⇒ the click
            // never reached the row.
            Clipboard::set_text("SENTINEL").expect("seed clipboard");

            let value = Signal::new("abcdef".to_string());
            let (app, handle) = build(value);
            let mut h = HeadlessHarness::new(app, WINDOW);
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };

            h.click_at(INSIDE);

            // Select "bcd" (USV 1..4) on the live bound caret.
            let caret = handle.caret().expect("caret installed after focus");
            caret.set_selection(CaretPos(1)..CaretPos(4));
            assert_eq!(
                caret.selection(),
                Some(1..4),
                "precondition: selection 1..4"
            );
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };

            // Open the production context menu and click its Copy row through
            // the real runtime.
            h.right_click_at(INSIDE);
            assert!(
                h.has_open_popup(),
                "right-click must mount the default context menu (handle_right_click)"
            );
            h.click_label("Copy");

            assert_eq!(
                Clipboard::get_text().as_deref(),
                Some("bcd"),
                "[A4-02 auditor #3] the Copy context-menu entry must copy the \
                 SELECTED text onto the clipboard. On bd20dafc7 the default \
                 menu's Copy closure runs `Clipboard::set_text(\"\")`, so the \
                 clipboard reads Some(\"\") after the click — the user's \
                 clipboard is destroyed and nothing is copied. Observed: {:?}",
                Clipboard::get_text()
            );
            // The model must be untouched by a Copy.
            assert_eq!(
                handle.text(),
                "abcdef",
                "[A4-02] Copy must not mutate the model"
            );
        });
    });
}

/// **A4-02 auditor #3 (Cut leg) — Cut of a live selection must place the
/// selected text on the clipboard AND shrink the model.**
#[test]
fn context_menu_cut_places_selection_on_clipboard_and_shrinks_model() {
    common::on_main(|| {
        with_mock_backend(|| {
            install_en_us();
            Clipboard::set_text("SENTINEL").expect("seed clipboard");

            let value = Signal::new("abcdef".to_string());
            let (app, handle) = build(value);
            let mut h = HeadlessHarness::new(app, WINDOW);
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };

            h.click_at(INSIDE);
            let caret = handle.caret().expect("caret installed after focus");
            caret.set_selection(CaretPos(1)..CaretPos(4));
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };

            h.right_click_at(INSIDE);
            assert!(h.has_open_popup(), "right-click must mount the menu");
            h.click_label("Cut");

            assert_eq!(
                Clipboard::get_text().as_deref(),
                Some("bcd"),
                "[A4-02 auditor #3] Cut must copy the selection onto the \
                 clipboard. bd20dafc7's Cut closure runs \
                 `Clipboard::set_text(\"\")`. Observed: {:?}",
                Clipboard::get_text()
            );
            assert_eq!(
                handle.text(),
                "aef",
                "[A4-02] Cut must delete exactly the selected range from the model"
            );
        });
    });
}

/// **A4-02 edge (Paste leg) — the Paste entry must INSERT the clipboard text
/// through the real edit path, not read it and discard it.**
///
/// Not pinned by the auditor's Copy/Cut arms; added by Card X4 to cover the
/// remaining two of the four default-menu actions the finding names.
#[test]
fn context_menu_paste_inserts_clipboard_text_at_caret() {
    common::on_main(|| {
        with_mock_backend(|| {
            install_en_us();
            Clipboard::set_text("XY").expect("seed clipboard payload");

            let value = Signal::new("abcdef".to_string());
            let (app, handle) = build(value);
            let mut h = HeadlessHarness::new(app, WINDOW);
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };

            h.click_at(INSIDE);
            // Collapse the caret to the document start so the insertion point is
            // deterministic.
            let caret = handle.caret().expect("caret installed after focus");
            caret.set_position(CaretPos(0));
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };

            h.right_click_at(INSIDE);
            assert!(h.has_open_popup(), "right-click must mount the menu");
            h.click_label("Paste");

            assert_eq!(
                handle.text(),
                "XYabcdef",
                "[A4-02 paste] the Paste entry must splice the clipboard text \
                 ('XY') in at the caret through the widget's real insert path. \
                 bd20dafc7's Paste closure ran `Clipboard::get_text()` and threw \
                 the result away, leaving the model untouched. Observed {:?}.",
                handle.text()
            );
        });
    });
}

/// **A4-02 edge (Select-All leg) — the Select All entry must select the whole
/// document, not run an empty body.**
#[test]
fn context_menu_select_all_selects_whole_document() {
    common::on_main(|| {
        with_mock_backend(|| {
            install_en_us();
            Clipboard::set_text("SENTINEL").expect("seed clipboard");

            let value = Signal::new("abcdef".to_string());
            let (app, handle) = build(value);
            let mut h = HeadlessHarness::new(app, WINDOW);
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };

            h.click_at(INSIDE);
            // Collapse any focus selection so the assertion pins Select-All, not
            // a pre-existing range.
            let caret = handle.caret().expect("caret installed after focus");
            caret.set_position(CaretPos(0));
            assert_eq!(caret.selection(), None, "precondition: no selection");
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };

            h.right_click_at(INSIDE);
            assert!(h.has_open_popup(), "right-click must mount the menu");
            h.click_label("Select All");

            assert_eq!(
                caret.selection(),
                Some(0..6),
                "[A4-02 select-all] the Select All entry must select the whole \
                 document (USV 0..6). bd20dafc7's closure had an empty body, so \
                 nothing was selected. Observed {:?}.",
                caret.selection()
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Card Y1 — sibling arms (TextArea / RichTextField / RichTextArea).
//
// A4-02 names all four field widgets: each builds the SAME four
// `DefaultTextContextMenu::new(..)` stub closures (`Clipboard::set_text("")` for
// Cut/Copy, a discarded `get_text()` for Paste, an empty Select-All body). Card
// X4 wired TextField's four rows to its real edit core; these arms pin the same
// contract on the three un-mirrored siblings — Copy/Cut place the SELECTION on
// the clipboard (never ""), Paste inserts, Select-All selects the document.
// RED against the stub closures on 15dcfa8f1.
// ─────────────────────────────────────────────────────────────────────────

/// The four default-menu actions over one built field, driven through the real
/// runtime: seed clipboard, select "bcd" (or collapse), right-click, click the
/// row, and assert the clipboard / model / selection. `app`/`handle` come from a
/// per-widget builder; `text`/`selection` are read via the widget handle.
macro_rules! menu_action_suite {
    ($name_copy:ident, $name_cut:ident, $name_paste:ident, $name_sa:ident, $build:expr, $widget:literal) => {
        #[test]
        fn $name_copy() {
            common::on_main(|| {
                with_mock_backend(|| {
                    install_en_us();
                    Clipboard::set_text("SENTINEL").expect("seed clipboard");
                    let (app, handle) = $build("abcdef");
                    let mut h = HeadlessHarness::new(app, WINDOW);
                    {
                        let _ = h.tick();
                    }
                    let caret = handle.caret().expect("caret installed after focus");
                    caret.set_selection(CaretPos(1)..CaretPos(4));
                    {
                        let _ = h.tick();
                    }
                    h.right_click_at(INSIDE);
                    assert!(
                        h.has_open_popup(),
                        "{}: right-click must mount the menu",
                        $widget
                    );
                    h.click_label("Copy");
                    assert_eq!(
                        Clipboard::get_text().as_deref(),
                        Some("bcd"),
                        "[A4-02 {}] Copy must place the SELECTION on the clipboard, \
                         never `\"\"` (the stub closure wiped it). Observed {:?}.",
                        $widget,
                        Clipboard::get_text()
                    );
                    assert_eq!(
                        handle.text(),
                        "abcdef",
                        "[A4-02 {}] Copy must not mutate",
                        $widget
                    );
                });
            });
        }

        #[test]
        fn $name_cut() {
            common::on_main(|| {
                with_mock_backend(|| {
                    install_en_us();
                    Clipboard::set_text("SENTINEL").expect("seed clipboard");
                    let (app, handle) = $build("abcdef");
                    let mut h = HeadlessHarness::new(app, WINDOW);
                    {
                        let _ = h.tick();
                    }
                    let caret = handle.caret().expect("caret installed after focus");
                    caret.set_selection(CaretPos(1)..CaretPos(4));
                    {
                        let _ = h.tick();
                    }
                    h.right_click_at(INSIDE);
                    assert!(
                        h.has_open_popup(),
                        "{}: right-click must mount the menu",
                        $widget
                    );
                    h.click_label("Cut");
                    assert_eq!(
                        Clipboard::get_text().as_deref(),
                        Some("bcd"),
                        "[A4-02 {}] Cut must copy the selection onto the clipboard \
                         (not `\"\"`). Observed {:?}.",
                        $widget,
                        Clipboard::get_text()
                    );
                    assert_eq!(
                        handle.text(),
                        "aef",
                        "[A4-02 {}] Cut must delete exactly the selected range",
                        $widget
                    );
                });
            });
        }

        #[test]
        fn $name_paste() {
            common::on_main(|| {
                with_mock_backend(|| {
                    install_en_us();
                    Clipboard::set_text("XY").expect("seed clipboard payload");
                    let (app, handle) = $build("abcdef");
                    let mut h = HeadlessHarness::new(app, WINDOW);
                    {
                        let _ = h.tick();
                    }
                    let caret = handle.caret().expect("caret installed after focus");
                    caret.set_position(CaretPos(0));
                    {
                        let _ = h.tick();
                    }
                    h.right_click_at(INSIDE);
                    assert!(
                        h.has_open_popup(),
                        "{}: right-click must mount the menu",
                        $widget
                    );
                    h.click_label("Paste");
                    assert_eq!(
                        handle.text(),
                        "XYabcdef",
                        "[A4-02 {}] Paste must splice the clipboard text ('XY') at \
                         the caret through the real insert path; the stub closure \
                         read the clipboard and discarded it. Observed {:?}.",
                        $widget,
                        handle.text()
                    );
                });
            });
        }

        #[test]
        fn $name_sa() {
            common::on_main(|| {
                with_mock_backend(|| {
                    install_en_us();
                    Clipboard::set_text("SENTINEL").expect("seed clipboard");
                    let (app, handle) = $build("abcdef");
                    let mut h = HeadlessHarness::new(app, WINDOW);
                    {
                        let _ = h.tick();
                    }
                    let caret = handle.caret().expect("caret installed after focus");
                    caret.set_position(CaretPos(0));
                    assert_eq!(
                        caret.selection(),
                        None,
                        "{}: precondition no selection",
                        $widget
                    );
                    {
                        let _ = h.tick();
                    }
                    h.right_click_at(INSIDE);
                    assert!(
                        h.has_open_popup(),
                        "{}: right-click must mount the menu",
                        $widget
                    );
                    h.click_label("Select All");
                    assert_eq!(
                        caret.selection(),
                        Some(0..6),
                        "[A4-02 {}] Select All must select the whole document \
                         (USV 0..6); the stub closure had an empty body. Observed {:?}.",
                        $widget,
                        caret.selection()
                    );
                });
            });
        }
    };
}

fn build_text_area(
    initial: &str,
) -> (
    WidgetApp,
    openapp_widgets::TextAreaHandle<EditHistory<openapp_text::GapBuffer>>,
) {
    install_default_text_model_registry_factory();
    let builder = text_area_bound(Signal::new(initial.to_string()));
    let handle = builder.handle();
    let field = builder.build();
    let well = openapp_widget::build_arena::paint_build(|| {
        container().width(360.0).height(60.0).body(field)
    });
    let root = move || WidgetApp::root(column().child(well));
    (WidgetApp::new_once(root), handle)
}

fn build_rich_text_field(
    initial: &str,
) -> (
    WidgetApp,
    openapp_widgets::RichTextFieldHandle<openapp_text::StyledString>,
) {
    install_default_text_model_registry_factory();
    let builder = rich_text_field_bound(Signal::new(initial.to_string()));
    let handle = builder.handle();
    let field = builder.build();
    let well = openapp_widget::build_arena::paint_build(|| {
        container().width(360.0).height(40.0).body(field)
    });
    let root = move || WidgetApp::root(column().child(well));
    (WidgetApp::new_once(root), handle)
}

fn build_rich_text_area(
    initial: &str,
) -> (
    WidgetApp,
    openapp_widgets::RichTextAreaHandle<openapp_text::StyledString>,
) {
    install_default_text_model_registry_factory();
    let builder = rich_text_area_bound(Signal::new(initial.to_string()));
    let handle = builder.handle();
    let field = builder.build();
    let well = openapp_widget::build_arena::paint_build(|| {
        container().width(360.0).height(60.0).body(field)
    });
    let root = move || WidgetApp::root(column().child(well));
    (WidgetApp::new_once(root), handle)
}

menu_action_suite!(
    text_area_menu_copy_places_selection_on_clipboard,
    text_area_menu_cut_places_selection_and_shrinks_model,
    text_area_menu_paste_inserts_clipboard_text,
    text_area_menu_select_all_selects_whole_document,
    build_text_area,
    "TextArea"
);

menu_action_suite!(
    rich_text_field_menu_copy_places_selection_on_clipboard,
    rich_text_field_menu_cut_places_selection_and_shrinks_model,
    rich_text_field_menu_paste_inserts_clipboard_text,
    rich_text_field_menu_select_all_selects_whole_document,
    build_rich_text_field,
    "RichTextField"
);

menu_action_suite!(
    rich_text_area_menu_copy_places_selection_on_clipboard,
    rich_text_area_menu_cut_places_selection_and_shrinks_model,
    rich_text_area_menu_paste_inserts_clipboard_text,
    rich_text_area_menu_select_all_selects_whole_document,
    build_rich_text_area,
    "RichTextArea"
);
