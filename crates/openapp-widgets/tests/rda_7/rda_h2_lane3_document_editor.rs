//! RichDocArea contracts, driven through the real runtime: the app mutation
//! bracket refuses on a gated editor like every other edit door; the cell-mode
//! chords form one symmetric map (insert row / column on the four arrows,
//! delete row on Backspace, delete column on Delete); the selection reads as
//! the same text view the whole-document read uses; and a context-menu policy
//! that falls back to the defaults gets the same rows, spelling rows included,
//! as no policy.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use openapp_async::{install_spawner, noop_spawner};
use openapp_geo::{Locale, Point, Size};
use openapp_model::CellAddr;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_text::{
    DocCaret, RichDocModel, RichStyle, SharedRichDocModel, SnapshotSource, SpellCheckProvider,
    StyledParagraphCell, WordVerdict,
};
use openapp_widget::{Styled as _, WidgetApp};
use openapp_widgets::WidgetContextMenu as _;
use openapp_widgets::{rich_doc_area_shared, MenuDefaults, MenuRequest};
use std::rc::Rc;

use crate::common::on_main;

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};

// SEAM-TEST-TAXONOMY: kind=behavioural; mechanism=with_history on a read-only area returns None without running the closure or recording a step; the same bracket on an editable area records exactly one undo step
#[test]
fn the_mutation_bracket_refuses_on_a_read_only_editor() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let mut m = RichDocModel::new();
        m.push_paragraph("base", RichStyle::plain());
        let model = SharedRichDocModel::new(m);
        let read_only = Signal::new(true);
        let area = rich_doc_area_shared(model.clone()).read_only(read_only.clone());
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
            .unpainted()
            .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        h.tick_until_idle();

        let ran = Rc::new(std::cell::Cell::new(false));
        let flag = ran.clone();
        let refused = handle.with_history(SnapshotSource::Structural, |e| {
            flag.set(true);
            e.insert_text(DocCaret::start(), "app ");
        });
        h.tick_until_idle();
        assert!(
            refused.is_none(),
            "with_history on a read-only editor returned Some"
        );
        assert!(!ran.get(), "the refused bracket ran its closure");
        assert_eq!(
            model.borrow().full_text(),
            "base",
            "the refused bracket mutated a read-only document"
        );
        read_only.set(false);
        h.tick_until_idle();
        assert!(!handle.undo(), "the refused bracket recorded an undo step");

        // Control: the open gate records exactly one step.
        let applied = handle.with_history(SnapshotSource::Structural, |e| {
            e.insert_text(DocCaret::start(), "app ");
        });
        h.tick_until_idle();
        assert!(applied.is_some(), "control: the open bracket applies");
        assert_eq!(model.borrow().full_text(), "app base");
        assert!(handle.undo(), "control: the bracket is one undo step");
        assert_eq!(model.borrow().full_text(), "base");
        assert!(!handle.undo(), "control: exactly one step");
    });
}

fn table_fixture() -> (HeadlessHarness<WidgetApp>, SharedRichDocModel) {
    openapp_text::install_default_text_model_registry_factory();
    let mut model = RichDocModel::new();
    model.push_table(3, 3);
    for row in 0..3 {
        for col in 0..3 {
            assert!(model.set_table_cell(
                0,
                CellAddr::new(row, col),
                StyledParagraphCell::with_text(format!("r{row}c{col}"), RichStyle::plain())
            ));
        }
    }
    let model = SharedRichDocModel::new(model);
    let area = rich_doc_area_shared(model.clone()).font_size(16.0);
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 600.0,
        height: 400.0,
    })
    .install(WidgetApp::new_once(move || WidgetApp::root(area)));
    h.tick_until_idle();
    (h, model)
}

fn rows_cols(model: &SharedRichDocModel) -> (u32, u32) {
    let m = model.borrow_untracked();
    let t = m.block(0).as_table().expect("block 0 is the table");
    (t.rows(), t.cols())
}

/// Click the middle cell, then Escape into CELL mode.
fn enter_cell_mode(h: &mut HeadlessHarness<WidgetApp>) {
    let tree = h
        .app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .publish_full_ax_tree();
    let (_, cell) = tree
        .nodes
        .iter()
        .find(|(_, n)| {
            n.role() == accesskit::Role::Cell
                && n.row_index() == Some(1)
                && n.column_index() == Some(1)
        })
        .expect("the middle cell is published");
    let b = cell.bounds().expect("cell bounds");
    h.click_at(Point::new(
        ((b.x0 + b.x1) / 2.0) as f32,
        ((b.y0 + b.y1) / 2.0) as f32,
    ));
    h.tick_until_idle();
    h.press_key(Key::Escape);
    h.tick_until_idle();
}

// SEAM-TEST-TAXONOMY: kind=behavioural; mechanism=the six cell-mode Alt+Shift chords on a 3x3 table: ArrowDown/ArrowUp insert a row, ArrowRight/ArrowLeft insert a column, Backspace deletes the active row, Delete deletes the active column
#[test]
fn the_cell_mode_chords_form_one_symmetric_map() {
    on_main(|| {
        let alt_shift = Modifiers::NONE.with_alt(true).with_shift(true);
        let mut wrong = Vec::new();
        for (key, want, what) in [
            (Key::ArrowDown, (4, 3), "insert a row below"),
            (Key::ArrowUp, (4, 3), "insert a row above"),
            (Key::ArrowRight, (3, 4), "insert a column after"),
            (Key::ArrowLeft, (3, 4), "insert a column before"),
            (Key::Backspace, (2, 3), "delete the active row"),
            (Key::Delete, (3, 2), "delete the active column"),
        ] {
            let (mut h, model) = table_fixture();
            enter_cell_mode(&mut h);
            assert_eq!(rows_cols(&model), (3, 3), "fixture");
            h.chord(alt_shift, key.clone());
            h.tick_until_idle();
            let got = rows_cols(&model);
            if got != want {
                wrong.push(format!(
                    "Alt+Shift+{key:?} should {what}: (rows, cols) {got:?}, want {want:?}"
                ));
            }
        }
        assert!(
            wrong.is_empty(),
            "cell-mode chord map:\n  {}",
            wrong.join("\n  ")
        );
    });
}

// SEAM-TEST-TAXONOMY: kind=behavioural; mechanism=a selected word reads back through selected_text as the word
#[test]
fn the_selection_reads_back_as_text() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let mut m = RichDocModel::new();
        m.push_paragraph("hello world", RichStyle::plain());
        let model = SharedRichDocModel::new(m);
        let area = rich_doc_area_shared(model);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
            .unpainted()
            .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        h.tick_until_idle();
        handle.select(
            DocCaret::start()..DocCaret {
                block: 0,
                pos: openapp_text::BytePos(5),
            },
        );
        h.tick_until_idle();
        assert_eq!(
            handle.selected_text().expect("a selection").to_string(),
            "hello"
        );
        assert_eq!(handle.text().to_string(), "hello world");
    });
}

/// Flags exactly `helo`; suggests `hello`.
struct FlagProvider;

impl SpellCheckProvider for FlagProvider {
    fn check_word(&self, w: &str, _l: &Locale) -> WordVerdict {
        if w == "helo" {
            WordVerdict::MisSpelled
        } else {
            WordVerdict::Correct
        }
    }
    fn suggestions(&self, _w: &str, _l: &Locale, _m: usize) -> Vec<String> {
        vec!["hello".to_string()]
    }
    fn supports_locale(&self, _l: &Locale) -> bool {
        true
    }
}

/// Mount a spell-checked document over `helo world`, optionally with a
/// policy that falls back to the defaults; right-click the misspelled word and
/// return the mounted menu's rows.
fn spelling_menu(with_policy: bool) -> Vec<String> {
    install_spawner(noop_spawner());
    openapp_text::install_default_text_model_registry_factory();
    let mut m = RichDocModel::new();
    m.push_paragraph("helo world", RichStyle::plain());
    let model = SharedRichDocModel::new(m);
    let app = WidgetApp::new_once(move || {
        let area = rich_doc_area_shared(model.clone())
            .font_size(16.0)
            .spellcheck(true)
            .spell_provider(FlagProvider);
        area.run_spellcheck_pass_for_test(FlagProvider, Locale::EN_US);
        if with_policy {
            WidgetApp::root(
                area.context_menu(|_req: &MenuRequest, defaults: MenuDefaults| {
                    Some(defaults.into_menu())
                }),
            )
        } else {
            WidgetApp::root(area)
        }
    });
    let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
        .unpainted()
        .install(app);
    h.tick_until_idle();
    h.tick_until_idle();
    // Inside "helo" (content padding 16, about 8 px a character at 16 px).
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: Point::new(16.0 + 8.0 * 2.0, 16.0 + 8.0),
            button: MouseButton::Right,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .build(),
    );
    let _ = h.tick();
    let rt = h.app().runtime(WindowId::MAIN).expect("rt");
    crate::common::popup_menu_labels(rt).expect("a context menu is mounted")
}

// SEAM-TEST-TAXONOMY: kind=behavioural; mechanism=a context-menu policy returning defaults.into_menu() over a misspelled word mounts the same rows (the spelling suggestion included) as no policy
#[test]
fn a_policy_falling_back_to_the_defaults_keeps_the_spelling_rows() {
    on_main(|| {
        // Both menus read the clipboard live, so pin it: with the host's real
        // pasteboard the "Paste" row follows whatever it holds between mounts.
        let (plain, policy) = openapp_platform::clipboard::with_mock_backend(|| {
            openapp_platform::Clipboard::set_text("paste me").unwrap();
            (spelling_menu(false), spelling_menu(true))
        });
        assert!(
            plain.iter().any(|l| l == "hello"),
            "control: the default menu offers the suggestion; rows = {plain:?}"
        );
        assert!(
            plain.iter().any(|l| l == "Paste"),
            "control: a clipboard holding text offers Paste; rows = {plain:?}"
        );
        let sorted = |mut v: Vec<String>| {
            v.sort();
            v
        };
        assert_eq!(
            sorted(policy.clone()),
            sorted(plain.clone()),
            "a policy falling back to the defaults lost or gained rows: policy {policy:?} vs default {plain:?}"
        );
    });
}

// SEAM-TEST-TAXONOMY: kind=behavioural; mechanism=hovering a table's row insert "+" publishes a DocTableInsert whose table id feeds insert_table_row directly, and the id stays valid after a block is inserted above the table
#[test]
fn the_table_insert_hover_carries_the_id_the_table_doors_take() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let mut m = RichDocModel::new();
        m.push_paragraph("lead", RichStyle::plain());
        m.push_table(2, 2);
        m.push_paragraph("tail", RichStyle::plain());
        let model = SharedRichDocModel::new(m);
        let reporter = openapp_widgets::DocHoverReporter::new();
        let area = rich_doc_area_shared(model.clone())
            .font_size(16.0)
            .with_hover_reporter(reporter.clone());
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
            .unpainted()
            .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        h.tick_until_idle();
        let id = model.borrow_untracked().block(1).id();
        let band = handle
            .block_rects(id)
            .first()
            .expect("the table is placed")
            .rect;
        // The row "+" sits in the gutter on the grid's leading side.
        let mut found = None;
        'scan: for dy in 0..(band.size.height as i32) {
            for dx in 1..40 {
                let pos = Point::new(band.origin.x - dx as f32, band.origin.y + dy as f32);
                h.mouse_move(pos);
                if let Some(insert) = reporter.target().and_then(|t| t.table_insert) {
                    found = Some(insert);
                    break 'scan;
                }
            }
        }
        let insert = found.expect("a row insert \"+\" is published while hovered");
        // An insert above the table moves its index; the id does not.
        handle
            .with_history(SnapshotSource::Structural, |e| {
                e.split_paragraph(DocCaret::start());
            })
            .expect("an editable bracket applies");
        h.tick_until_idle();
        assert_eq!(
            model.borrow_untracked().blocks().position(|b| b.id() == id),
            Some(2),
            "fixture: the table moved down one block"
        );
        let rows = |model: &SharedRichDocModel| {
            let m = model.borrow_untracked();
            m.blocks()
                .find(|b| b.id() == id)
                .and_then(|b| b.as_table().map(|t| t.rows()))
                .expect("the table survives")
        };
        let before = rows(&model);
        assert!(
            handle.insert_table_row(insert.table(), 0),
            "the published table id addresses the table door directly"
        );
        assert_eq!(rows(&model), before + 1, "the door inserted one row");
    });
}

// SEAM-TEST-TAXONOMY: kind=behavioural; mechanism=a bound paged signal flips the live presentation: after one frame is_paged reads the new value, the page count appears or disappears accordingly, and the caret is unchanged
#[test]
fn a_bound_paged_signal_flips_the_live_presentation() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let mut m = RichDocModel::new();
        for i in 0..40 {
            m.push_paragraph(&format!("paragraph {i}"), RichStyle::plain());
        }
        let model = SharedRichDocModel::new(m);
        let paged = Signal::new(false);
        let area = rich_doc_area_shared(model).paged(paged.clone());
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
            .unpainted()
            .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        h.tick_until_idle();
        let caret = DocCaret {
            block: 3,
            pos: openapp_text::BytePos(4),
        };
        handle.set_caret(caret);
        h.tick_until_idle();
        assert!(!handle.is_paged(), "fixture: continuous");
        assert_eq!(
            handle.page_count(),
            None,
            "fixture: no pages while continuous"
        );

        paged.set(true);
        h.tick_until_idle();
        assert!(
            handle.is_paged(),
            "the bound signal switched to the page view"
        );
        assert!(
            handle.page_count().is_some_and(|n| n >= 1),
            "the page view lays out pages: {:?}",
            handle.page_count()
        );
        assert_eq!(handle.caret(), caret, "the flip keeps the caret");

        paged.set(false);
        h.tick_until_idle();
        assert!(!handle.is_paged(), "and back to continuous");
        assert_eq!(handle.page_count(), None, "no pages after flipping back");
        assert_eq!(handle.caret(), caret, "the flip back keeps the caret");
    });
}
