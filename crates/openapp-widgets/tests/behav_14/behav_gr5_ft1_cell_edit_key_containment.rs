//! ══════════════════════════════════════════════════════════════════════════
//! FT-1 (Phase 7.7 fix-tail, council CODE BLOCKER p7-7-27) — in-cell edit key
//! CONTAINMENT. RED-first behavioral witness.
//! ══════════════════════════════════════════════════════════════════════════
//!
//! THE BUG this pins: while a DocTable cell edit is live (TEXT mode —
//! `editing_cell` is `Some`), the in-cell guard in `RichDocArea::handle_inner`
//! intercepts ONLY `TextInput` / `ImeCommit` / `Escape`. EVERY other editing
//! `KeyDown` — Backspace / Delete / Enter / Tab / the ⌘-chords — falls THROUGH
//! to the DOCUMENT key arms and runs at the STALE PARKED DOCUMENT CARET (which
//! `begin_cell_edit` never moves; it parks `anchor`/`selected_block` but NOT
//! `caret`). So while a user edits a table cell:
//!   • Backspace / Delete mutate an unrelated document paragraph,
//!   • Enter SPLITS that paragraph (block count grows),
//!   • Tab inserts a `\t` into it,
//!   • ⌘A moves the document caret across the whole document,
//! all SILENTLY corrupting the document out from under a cell edit.
//!
//! WHAT THE FIX MUST DO (root mechanism, not per-key band-aids): while
//! `editing_cell` is `Some`, CONSUME every editing `KeyDown` in the TEXT-mode
//! guard so NONE reaches the document arms — with Backspace routed to EDIT THE
//! CELL BUFFER (the sane cell behavior), and the rest consumed as no-ops. The
//! TEXT-mode SSOT (`editing_cell`) stays `Some` throughout.
//!
//! ── The contract this witness PINS ──────────────────────────────────────────
//!   (1) Backspace edits the CELL buffer (removes its last char) and does NOT
//!       touch the document; TEXT mode is preserved.
//!   (2) Delete / Enter / Tab are CONSUMED — the document paragraph keeps its
//!       text, no split occurs, block count is unchanged, the cell is untouched,
//!       TEXT mode is preserved.
//!   (3) ⌘A (a document chord) is CONSUMED — the document caret does not move.
//!
//! ── Why RED at HEAD (right reason, not a proxy) ─────────────────────────────
//! Each arm drives a REAL cell edit (the `begin_cell_edit` path via a click),
//! then a `KeyDown`, and asserts on REAL model / SSOT state:
//!   • Delete → document paragraph text `"ABC"` becomes `"BC"` under the bug →
//!     the `== "ABC"` assertion FAILS.
//!   • Enter → block count `3` becomes `4` under the bug → the `== 3` assertion
//!     FAILS.
//!   • Tab → document paragraph gains a leading `\t` under the bug → FAILS.
//!   • Backspace → the cell buffer is NOT backspaced under the bug (the key
//!     leaked to the document as a no-op at caret pos 0) → the `== "h"`
//!     assertion FAILS.
//!   • ⌘A → the document caret jumps to the document end under the bug → the
//!     "caret unchanged" assertion FAILS.
//!
//! ── AP#18 revert-replay ─────────────────────────────────────────────────────
//! Reverting the containment (restoring the guard to intercept only
//! `TextInput`/`ImeCommit`/`Escape`) re-REDs every arm here — the editing keys
//! resume falling through to the document arms at the parked caret.
//!
//! ── DO NOT weaken ───────────────────────────────────────────────────────────
//! DO NOT `#[ignore]`, delete, or invert these assertions. Green them ONLY by
//! landing the production containment in `rich_doc_area.rs`.
//!
//! macOS-gated: the drive needs the real text-layout + headless windowing stack
//! (the sibling `gr5_doctable_cell_edit.rs` behavioral module gates identically).
//! ══════════════════════════════════════════════════════════════════════════

use openapp_widget::Styled as _;
use openapp_widgets_testkit::EditorProbeExt as _;

use openapp_geo::{Point, Size, WidgetId};
use openapp_model::CellAddr;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_text::{DocCaret, RichDocModel};
use openapp_widget::WidgetApp;
use openapp_widgets::{rich_doc_area_shared, RichDocArea};

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};
/// The table block index: `RichDocModel::new` seeds one paragraph (block 0),
/// `insert_table_block` splices the table after it (block 1) plus a trailing
/// paragraph (block 2).
const TABLE_BLOCK: usize = 1;

/// A model with a `rows`×`cols` `DocBlock::Table` at block 1 and the leading
/// document paragraph (block 0) seeded with `"ABC"` — the unrelated paragraph
/// the stale parked caret sits inside, whose text/split MUST stay untouched
/// while a table cell is being edited.
fn model_with_seeded_doc(rows: u32, cols: u32) -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.insert_table_block(DocCaret::start(), rows, cols);
    // Seed the leading paragraph (block 0) — the widget's document caret is
    // parked here (pos 0) throughout a cell edit.
    m.insert_text(DocCaret::start(), "ABC");
    openapp_text::SharedRichDocModel::new(m)
}

fn harness(model: openapp_text::SharedRichDocModel) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    let app = WidgetApp::new(move || {
        let area = rich_doc_area_shared(model.clone()).font_size(16.0);
        WidgetApp::root(area)
    });
    let mut h = {
        let __w606_mount_app = app;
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
    (h, root)
}

fn with_area<R>(
    h: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
    f: impl FnOnce(&RichDocArea) -> R,
) -> R {
    let runtime = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let arena = runtime.arena();
    let area = (arena.get(root).expect("root present") as &dyn std::any::Any)
        .downcast_ref::<RichDocArea>()
        .expect("root is a RichDocArea");
    f(area)
}

fn key(h: &mut HeadlessHarness<WidgetApp>, k: Key) {
    {
        let __w606_input_0 = &mut *(h);
        let __w606_input_1 = k;
        let __w606_input_2 = Modifiers::default();
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let k: Key = __w606_input_1;
        let modifiers: Modifiers = __w606_input_2;
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers,
                    repeat: false,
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
}

/// The center of table cell (row, col) in window space.
fn cell_center(h: &HeadlessHarness<WidgetApp>, root: WidgetId, row: u32, col: u32) -> Point {
    let rect = with_area(h, root, |a| {
        a.table_cell_rect_for_test(TABLE_BLOCK, row, col)
    })
    .expect("table cell rect published");
    Point::new(
        rect.origin.x + rect.size.width / 2.0,
        rect.origin.y + rect.size.height / 2.0,
    )
}

/// Read a table cell's stored styled-paragraph text back from the model.
fn cell_text(model: &openapp_text::SharedRichDocModel, row: u32, col: u32) -> String {
    model
        .borrow()
        .block(TABLE_BLOCK)
        .as_table()
        .expect("block 1 is a table")
        .cell(CellAddr::new(row, col))
        .map(|c| c.flat_text())
        .unwrap_or_default()
}

/// The leading document paragraph's plain text (block 0) — the unrelated
/// paragraph the parked caret sits in.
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

fn block_count(model: &openapp_text::SharedRichDocModel) -> usize {
    model.borrow().block_count()
}

fn editing_cell(h: &HeadlessHarness<WidgetApp>, root: WidgetId) -> Option<CellAddr> {
    with_area(h, root, |a| a.editing_cell_for_test().peek())
}

/// Backspace during a cell edit edits the CELL buffer and leaves the document
/// paragraph at the parked caret completely untouched.
#[test]
fn backspace_during_cell_edit_edits_cell_not_document() {
    let model = model_with_seeded_doc(3, 2);
    let (mut h, root) = harness(model.clone());

    let target = cell_center(&h, root, 1, 1);
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = target;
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
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "h";
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let text: &str = __w606_input_1;

        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: text.into() }.build(),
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
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "i";
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let text: &str = __w606_input_1;

        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: text.into() }.build(),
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
    assert_eq!(
        cell_text(&model, 1, 1),
        "hi",
        "typed text landed in the cell"
    );
    assert_eq!(
        editing_cell(&h, root),
        Some(CellAddr::new(1, 1)),
        "TEXT mode"
    );

    key(&mut h, Key::Backspace);

    // The cell buffer lost its last char — the sane in-cell Backspace.
    assert_eq!(
        cell_text(&model, 1, 1),
        "h",
        "Backspace edits the CELL buffer (removed the last char)"
    );
    // The unrelated document paragraph is untouched.
    assert_eq!(doc_para0(&model), "ABC", "document paragraph untouched");
    assert_eq!(block_count(&model), 3, "block count unchanged");
    assert_eq!(
        editing_cell(&h, root),
        Some(CellAddr::new(1, 1)),
        "still in TEXT mode after Backspace"
    );
}

/// Delete during a cell edit is consumed — the document paragraph keeps its
/// text (the bug deletes a char from it), the cell is untouched, TEXT mode holds.
#[test]
fn delete_during_cell_edit_does_not_touch_document() {
    let model = model_with_seeded_doc(3, 2);
    let (mut h, root) = harness(model.clone());

    let target = cell_center(&h, root, 0, 0);
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = target;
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
    assert_eq!(
        editing_cell(&h, root),
        Some(CellAddr::new(0, 0)),
        "TEXT mode"
    );

    key(&mut h, Key::Delete);

    assert_eq!(
        doc_para0(&model),
        "ABC",
        "Delete did NOT reach the document paragraph at the parked caret"
    );
    assert_eq!(block_count(&model), 3, "block count unchanged");
    assert_eq!(
        cell_text(&model, 0, 0),
        "",
        "empty cell untouched by Delete"
    );
    assert_eq!(
        editing_cell(&h, root),
        Some(CellAddr::new(0, 0)),
        "still in TEXT mode after Delete"
    );
}

/// Enter during a cell edit is CONTAINED to the cell — it does NOT split the
/// DOCUMENT paragraph (the FT-1 bug grows the block count). Under K1 (multi-
/// paragraph cells) Enter starts a NEW paragraph WITHIN the cell (word-processor
/// semantics), so the cell's flat text gains a `\n` — but the containment
/// invariant this test guards (no DOCUMENT mutation, stays in TEXT mode) still
/// holds exactly.
#[test]
fn enter_during_cell_edit_does_not_split_document() {
    let model = model_with_seeded_doc(3, 2);
    let (mut h, root) = harness(model.clone());

    let target = cell_center(&h, root, 2, 0);
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = target;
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
    assert_eq!(
        editing_cell(&h, root),
        Some(CellAddr::new(2, 0)),
        "TEXT mode"
    );

    key(&mut h, Key::Enter);

    // FT-1 containment invariant — the DOCUMENT is untouched:
    assert_eq!(
        block_count(&model),
        3,
        "Enter did NOT split a document paragraph"
    );
    assert_eq!(doc_para0(&model), "ABC", "document paragraph untouched");
    // K1 in-cell effect — Enter appends a new (empty) paragraph to the cell, so
    // its joined flat text is now two empty paragraphs `\n`-joined ("\n").
    assert_eq!(
        cell_text(&model, 2, 0),
        "\n",
        "K1: Enter added an in-cell paragraph (two empty paragraphs joined)"
    );
    assert_eq!(
        editing_cell(&h, root),
        Some(CellAddr::new(2, 0)),
        "still in TEXT mode after Enter"
    );
}

/// Tab during a cell edit is consumed — no `\t` is inserted into the document
/// paragraph (the bug inserts one at the parked caret).
#[test]
fn tab_during_cell_edit_does_not_insert_into_document() {
    let model = model_with_seeded_doc(3, 2);
    let (mut h, root) = harness(model.clone());

    let target = cell_center(&h, root, 1, 0);
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = target;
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
    assert_eq!(
        editing_cell(&h, root),
        Some(CellAddr::new(1, 0)),
        "TEXT mode"
    );

    key(&mut h, Key::Tab);

    assert_eq!(
        doc_para0(&model),
        "ABC",
        "Tab did NOT insert a tab into the document paragraph"
    );
    assert_eq!(block_count(&model), 3, "block count unchanged");
    assert_eq!(
        editing_cell(&h, root),
        Some(CellAddr::new(1, 0)),
        "still in TEXT mode after Tab"
    );
}

/// A document chord (⌘A) during a cell edit is consumed — the document caret
/// does not move (the bug select-alls the whole document, jumping the caret).
#[test]
fn cmd_a_during_cell_edit_does_not_move_document_caret() {
    let model = model_with_seeded_doc(3, 2);
    let (mut h, root) = harness(model.clone());

    let before = with_area(&h, root, |a| a.probe().doc_caret());

    let target = cell_center(&h, root, 0, 1);
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = target;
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
    assert_eq!(
        editing_cell(&h, root),
        Some(CellAddr::new(0, 1)),
        "TEXT mode"
    );

    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = Key::Character("a".into());
        let __w606_input_2 = Modifiers::NONE.with_cmd(true);
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let k: Key = __w606_input_1;
        let modifiers: Modifiers = __w606_input_2;
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers,
                    repeat: false,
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

    let after = with_area(&h, root, |a| a.probe().doc_caret());
    assert_eq!(
        before, after,
        "⌘A during a cell edit did NOT move the document caret"
    );
    assert_eq!(
        editing_cell(&h, root),
        Some(CellAddr::new(0, 1)),
        "still in TEXT mode after ⌘A"
    );
}
