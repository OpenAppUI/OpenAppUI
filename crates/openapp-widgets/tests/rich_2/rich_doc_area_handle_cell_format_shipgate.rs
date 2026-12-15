//! ══════════════════════════════════════════════════════════════════════════
//! Ship-gate — **Card G112**: every run-format mutator ADDRESSES the live table
//! cell instead of refusing, so a cell's text can be formatted at all.
//! ══════════════════════════════════════════════════════════════════════════
//!
//! Before G112 each of the seven run-format mutators (`set_format`,
//! `toggle_format`, `set_color`, `set_highlight`, `set_font_family`,
//! `set_run_font_size`, `clear_run_style`) opened with
//! `if self.cell_edit_active() { return; }` — the FT-9 containment refusal,
//! correct for a parked-caret write but wrong for the user pressing ⌘B on text
//! inside the cell: the whole toolbar went inert in a cell.
//!
//! G112 replaces the refusal with a REDIRECT (the same one
//! `accessibility_text` performs — while a cell edit is live the widget's text
//! surface IS the cell buffer): a mutator addresses the cell IFF a cell edit is
//! live, acting on the cell's own ICS text selection, or — with a collapsed
//! in-cell caret — the whole cell. G178 now makes this intent explicit through
//! `edit_cell_characters`; ordinary collapsed commands arm native typing. The undo
//! is ONE step through wave 5's V3 history; the parked document runs are never
//! touched; `caret_format` reports the CELL run's format.
//!
//! The async-caller containment that survives — an in-cell run-format op never
//! mutates an UNRELATED document paragraph — is re-pinned here and in the two
//! re-pointed FT-9 refusal witnesses (set_format / clear_style shipgates). An
//! async caller's structured document edits still route through `with_history`,
//! which keeps its cell-edit refusal.
//!
//! Runs raw on nextest's process-per-test isolation (the sibling rich_2
//! shipgates' convention — no on_main serializer needed).

#![forbid(unsafe_code)]

use std::any::Any;

use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_model::CellAddr;
use openapp_paint::Color;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_text::{
    BytePos, DocCaret, FormatState, RichDocModel, RichStyle, RunFormat, StyledTextModel,
};
use openapp_widget::Styled as _;
use openapp_widget::WidgetApp;
use openapp_widgets::{rich_doc_area_shared, RichDocArea, RichDocAreaHandle};

const WIN: Size = Size {
    width: 900.0,
    height: 700.0,
};
/// `insert_table_block` at `DocCaret::start()` lands the table AFTER the leading
/// paragraph (block 0), so the table is block 1.
const TABLE_BLOCK: usize = 1;

// ── mount ─────────────────────────────────────────────────────────────────────

fn mount(
    model: openapp_text::SharedRichDocModel,
) -> (HeadlessHarness<WidgetApp>, RichDocAreaHandle, WidgetId) {
    let area = rich_doc_area_shared(model).font_size(16.0);
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let root = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .root()
        .expect("root set");
    (h, handle, root)
}

fn with_area<R>(
    h: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
    f: impl FnOnce(&RichDocArea) -> R,
) -> R {
    let runtime = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let arena = runtime.arena();
    let area = (arena.get(root).expect("root present") as &dyn Any)
        .downcast_ref::<RichDocArea>()
        .expect("root is a RichDocArea");
    f(area)
}

// ── fixtures ────────────────────────────────────────────────────────────────

/// A `rows`×`cols` table at block 1; block 0 is the leading empty paragraph.
fn model_with_table(rows: u32, cols: u32) -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.insert_table_block(DocCaret::start(), rows, cols);
    openapp_text::SharedRichDocModel::new(m)
}

/// A table at block 1 with the leading document paragraph (block 0) seeded with
/// `"ABC"` — the unrelated paragraph an in-cell format must never touch.
fn model_with_seeded_doc(rows: u32, cols: u32) -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.insert_table_block(DocCaret::start(), rows, cols);
    m.insert_text(DocCaret::start(), "ABC");
    openapp_text::SharedRichDocModel::new(m)
}

// ── input helpers ─────────────────────────────────────────────────────────────

fn cell_rect(h: &HeadlessHarness<WidgetApp>, root: WidgetId, row: u32, col: u32) -> Rect {
    let local = with_area(h, root, |a| {
        a.table_cell_rect_for_test(TABLE_BLOCK, row, col)
    })
    .expect("table cell rect published");
    let owner = h.widget_bounds(root).expect("native editor allocation");
    Rect::new(
        owner.origin.x + local.origin.x,
        owner.origin.y + local.origin.y,
        local.size.width,
        local.size.height,
    )
}

fn cell_center(h: &HeadlessHarness<WidgetApp>, root: WidgetId, row: u32, col: u32) -> Point {
    let rect = cell_rect(h, root, row, col);
    openapp_geo::space::Point::new(
        rect.origin.x + rect.size.width / 2.0,
        rect.origin.y + rect.size.height / 2.0,
    )
}

/// Enter cell `(row, col)` in TEXT mode and type `text` into it.
fn enter_and_type(
    h: &mut HeadlessHarness<WidgetApp>,
    root: WidgetId,
    row: u32,
    col: u32,
    text: &str,
) {
    let c = cell_center(h, root, row, col);
    {
        let __w606_input_0 = &mut *h;
        let __w606_input_1 = c;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let pos: Point = __w606_input_1;

        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );
            h.tick()
        };
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    {
        let __w606_input_0 = &mut *h;
        let __w606_input_1 = text;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let s: &str = __w606_input_1;

        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: s.into() }.build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
}

/// Discover — through the PRODUCTION hit-test — the window point on cell
/// `(row, col)`'s text baseline that resolves to the cell-flat byte `want`
/// (never hard-codes shaped glyph geometry).
fn point_for_cell_offset(
    h: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
    row: u32,
    col: u32,
    want: usize,
) -> Point {
    let rect = cell_rect(h, root, row, col);
    let y = rect.origin.y + rect.size.height / 2.0;
    let addr = CellAddr::new(row, col);
    let left = rect.origin.x;
    let right = rect.origin.x + rect.size.width;
    let native_owner = h.widget_bounds(root).expect("native editor allocation");
    let canonical_owner = h
        .app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .bounds_for_test_support()
        .get(root)
        .unwrap();
    assert_eq!(
        native_owner.size, canonical_owner.size,
        "translation-only fixture"
    );
    let mut x = left;
    while x <= right {
        let pt: Point = openapp_geo::space::Point::new(x, y);
        let off = with_area(h, root, |a| {
            a.cell_offset_at_point_for_test(
                TABLE_BLOCK,
                addr,
                openapp_geo::space::Point::new(
                    canonical_owner.origin.x + (pt.x - native_owner.origin.x),
                    canonical_owner.origin.y + (pt.y - native_owner.origin.y),
                ),
            )
        });
        if off == want {
            return pt;
        }
        x += 0.5;
    }
    panic!("no scanned point on cell ({row}, {col}) maps to flat offset {want}");
}

/// Double-click the word under cell-flat offset `at` in cell `(row, col)` — the
/// ICS word-select gesture (selects the whole word into `cell_text_selection`).
fn double_click_word_in_cell(
    h: &mut HeadlessHarness<WidgetApp>,
    root: WidgetId,
    row: u32,
    col: u32,
    at: usize,
) {
    let p = point_for_cell_offset(h, root, row, col, at);
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: p,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 2,
            }
            .build(),
        );
        h.tick()
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: p,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

// ── model readers (independent of the API under test) ─────────────────────────

/// A cell's stored flat text (`\n`-joined paragraphs).
fn cell_flat(model: &openapp_text::SharedRichDocModel, row: u32, col: u32) -> String {
    model
        .borrow()
        .block(TABLE_BLOCK)
        .as_table()
        .expect("block 1 is a table")
        .cell(CellAddr::new(row, col))
        .map(|c| c.flat_text())
        .unwrap_or_default()
}

/// The stored [`RichStyle`] at byte `byte` of the FIRST paragraph of cell
/// `(row, col)`.
fn cell_style_at(
    model: &openapp_text::SharedRichDocModel,
    row: u32,
    col: u32,
    byte: usize,
) -> RichStyle {
    let m = model.borrow();
    let cell = m
        .block(TABLE_BLOCK)
        .as_table()
        .expect("block 1 is a table")
        .cell(CellAddr::new(row, col))
        .expect("cell exists");
    cell.paras[0].text.style_at(BytePos(byte)).clone()
}

/// Does ANY run of cell `(row, col)`'s first paragraph carry bold?
fn cell_any_bold(model: &openapp_text::SharedRichDocModel, row: u32, col: u32) -> bool {
    let m = model.borrow();
    let cell = m
        .block(TABLE_BLOCK)
        .as_table()
        .expect("block 1 is a table")
        .cell(CellAddr::new(row, col))
        .expect("cell exists");
    cell.paras
        .iter()
        .flat_map(|p| p.text.runs_in(BytePos(0)..BytePos(p.text.as_str().len())))
        .any(|(_, s)| s.bold)
}

/// The leading document paragraph's (block 0) plain text.
fn doc_para0(model: &openapp_text::SharedRichDocModel) -> String {
    model
        .borrow()
        .block(0)
        .as_paragraph()
        .expect("block 0 is a paragraph")
        .text()
        .as_str()
        .to_string()
}

/// The stored [`RichStyle`] at byte `byte` of the leading document paragraph.
fn doc_style_at(model: &openapp_text::SharedRichDocModel, byte: usize) -> RichStyle {
    let m = model.borrow();
    m.block(0)
        .as_paragraph()
        .expect("block 0 is a paragraph")
        .text()
        .style_at(BytePos(byte))
        .clone()
}

fn editing_cell(h: &HeadlessHarness<WidgetApp>, root: WidgetId) -> Option<CellAddr> {
    with_area(h, root, |a| a.editing_cell_for_test().peek())
}

// ══════════════════════════════════════════════════════════════════════════
// (1) ⌘B in a cell bolds the cell's text (the consumer's `bold_applies_inside_a
//     _table_cell`), and ONE undo restores it.
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn bold_applies_inside_a_table_cell_and_undo_restores_it() {
    let model = model_with_table(2, 2);
    let (mut h, handle, root) = mount(model.clone());

    enter_and_type(&mut h, root, 0, 0, "cell");
    assert_eq!(
        editing_cell(&h, root),
        Some(CellAddr::new(0, 0)),
        "TEXT mode"
    );
    assert!(!cell_any_bold(&model, 0, 0), "precondition: plain to start");

    // The toolbar's own op, and the ⌘B command's — now REDIRECTED to the cell.
    assert!(
        handle
            .edit_cell_characters(
                model.revision(),
                openapp_text::RunEdit::absolute_flag(RunFormat::Bold, true)
            )
            .is_ok(),
        "set_format applied to the live cell (returns true)"
    );
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        cell_any_bold(&model, 0, 0),
        "the cell's text is now bold (the mutator no longer refuses)"
    );
    assert_eq!(cell_flat(&model, 0, 0), "cell", "the cell text is intact");

    // Undo is FT-9-refused WHILE the cell edit is live, so exit first (cell
    // edits write LIVE — nothing is lost), then ONE undo restores the pre-bold
    // cell.
    assert!(handle.commit_cell_edit(), "the live cell edit ends");
    assert!(handle.undo(), "one undo step is available");
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        !cell_any_bold(&model, 0, 0),
        "undo restored the cell to plain (the bold was its own V3 step)"
    );
    assert_eq!(
        cell_flat(&model, 0, 0),
        "cell",
        "undo removed only the bold, not the typed text"
    );
}

// ══════════════════════════════════════════════════════════════════════════
// (2) a colour applies to the cell's run.
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn a_colour_applies_inside_a_table_cell() {
    let model = model_with_table(2, 2);
    let (mut h, handle, root) = mount(model.clone());

    enter_and_type(&mut h, root, 0, 0, "hi");
    let yellow = Color::rgb(0xFF, 0xD0, 0x00);
    handle
        .edit_cell_characters(model.revision(), openapp_text::RunEdit::Color(Some(yellow)))
        .unwrap();
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    assert_eq!(
        cell_style_at(&model, 0, 0, 0).color,
        Some(yellow),
        "set_color painted the cell run's foreground colour"
    );
}

// ══════════════════════════════════════════════════════════════════════════
// (3) caret_format reports the CELL run's format while a cell edit is live.
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn caret_format_reports_the_cell_run_format() {
    let model = model_with_table(2, 2);
    let (mut h, handle, root) = mount(model.clone());

    enter_and_type(&mut h, root, 0, 0, "hi");
    // Plain to start: the cell read-back shows Off / no colour.
    assert_eq!(
        handle.caret_format().bold,
        FormatState::Off,
        "the cell run is not bold yet"
    );

    handle
        .edit_cell_characters(
            model.revision(),
            openapp_text::RunEdit::absolute_flag(RunFormat::Bold, true),
        )
        .unwrap();
    let teal = Color::rgb(0x00, 0x80, 0x80);
    handle
        .edit_cell_characters(model.revision(), openapp_text::RunEdit::Color(Some(teal)))
        .unwrap();
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let cf = handle.caret_format();
    assert_eq!(
        cf.bold,
        FormatState::On,
        "caret_format reports the CELL run bold, not the parked document caret"
    );
    assert_eq!(cf.color, Some(teal), "caret_format reports the cell colour");
}

// ══════════════════════════════════════════════════════════════════════════
// (4) an in-cell format leaves the UNRELATED document paragraph untouched — the
//     async-containment invariant that survives the redirect.
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn an_in_cell_format_leaves_document_runs_untouched() {
    let model = model_with_seeded_doc(2, 2);
    let (mut h, handle, root) = mount(model.clone());

    enter_and_type(&mut h, root, 0, 0, "x");
    handle.set_format(RunFormat::Bold, true);
    handle.set_color(Some(Color::rgb(0x20, 0x40, 0x80)));
    handle.clear_run_style();
    handle.toggle_format(RunFormat::Italic);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    // The leading document paragraph "ABC" is byte- and style-identical: the
    // in-cell mutators never reached the parked document span.
    assert_eq!(doc_para0(&model), "ABC", "the document paragraph is intact");
    let s = doc_style_at(&model, 0);
    assert!(!s.bold, "document run not bolded by an in-cell set_format");
    assert!(
        !s.italic,
        "document run not italicised by an in-cell toggle"
    );
    assert_eq!(
        s.color, None,
        "document run not coloured by an in-cell set_color"
    );
}

// ══════════════════════════════════════════════════════════════════════════
// (5) bold applies to the SELECTED run inside a cell — only the ICS selection.
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn bold_applies_to_the_selected_run_inside_a_cell() {
    let model = model_with_table(2, 2);
    let (mut h, handle, root) = mount(model.clone());

    enter_and_type(&mut h, root, 0, 0, "foo bar");
    // Select the word "foo" (flat graphemes 0..3) through a real in-cell
    // double-click.
    double_click_word_in_cell(&mut h, root, 0, 0, 1);
    assert_eq!(
        with_area(&h, root, |a| a.cell_text_selection_for_test()),
        Some((0, 3)),
        "the ICS selection spans 'foo'"
    );

    handle.set_format(RunFormat::Bold, true);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    // Only the selected run is bold; the rest of the cell is untouched.
    assert!(cell_style_at(&model, 0, 0, 0).bold, "'f' is bold");
    assert!(cell_style_at(&model, 0, 0, 2).bold, "'o' is bold");
    assert!(
        !cell_style_at(&model, 0, 0, 5).bold,
        "'bar' is NOT bold — the format honoured the ICS selection, not the whole cell"
    );
    assert_eq!(
        cell_flat(&model, 0, 0),
        "foo bar",
        "the cell text is intact"
    );
}
