//! ══════════════════════════════════════════════════════════════════════════
//! FT-5 (Phase 7.7 fix-tail-2, council correctness BLOCKER + MEDIUM) — complete
//! the in-cell edit DOCUMENT-MUTATION containment: the NON-KEY event paths.
//! Extended by FT-7 (fix-tail-3) with the EMBED / OBJECT holes the guard's
//! `_ => {}` fall-through still left open — see the FT-7 section at the bottom.
//! RED-first behavioral witness.
//! ══════════════════════════════════════════════════════════════════════════
//!
//! FT-1 (`behav_gr5_ft1_cell_edit_key_containment.rs`) contained the `KeyDown`
//! family during a live in-cell table edit. The re-council found the SAME
//! silent-doc-corruption class STILL reachable through the NON-key event arms
//! that fell through FT-1's `_ => {}`:
//!
//!   (a) BLOCKER — `MouseDown{Right}` during a live cell edit fell through and
//!       mounted the standard DOCUMENT context menu. Its Paste row calls the
//!       document `paste()` (at the STALE parked document caret that
//!       `begin_cell_edit` never moves), corrupting an unrelated paragraph;
//!       Select All + Paste replaces the WHOLE document.
//!
//!   (b) MEDIUM — `ImeComposition` fell through: the preedit was stored + painted
//!       at the stale document caret's block while the user composed INTO a cell.
//!       After the guard routed the non-empty `ImeCommit` into the cell,
//!       `self.preedit` was never cleared — a stale document preedit GHOST stayed
//!       rendered in the document (display-only, model untouched).
//!
//! ── The contract this witness PINS (the chosen structural containment) ────────
//! While `editing_cell` is `Some`, the WHOLE document-mutation event class is
//! contained at the single `handle_inner` chokepoint that owns the SSOT:
//!   (1) `MouseDown{Right}` is SUPPRESSED — NO document context menu mounts (its
//!       Paste / Select All rows are the corruption vector, and there is no
//!       cell-scoped menu yet). The document is untouched by the right-click.
//!   (2) With replacement text staged on the clipboard, the Select-All-then-Paste
//!       menu path is STRUCTURALLY UNREACHABLE (no menu mounts) — a multi-block
//!       document survives byte-for-byte.
//!   (3) `ImeComposition` anchors NO document preedit — `preedit` stays cleared,
//!       so no ghost paints at the stale caret block.
//!   (4) After an `ImeComposition` → `ImeCommit` sequence routes the committed
//!       text into the CELL, NO document preedit ghost is left behind.
//!
//! ── Why RED at HEAD (right reason, not a proxy) ─────────────────────────────
//!   • Right-click → at HEAD the doc menu MOUNTS (`mounted_popup_ids()` non-empty)
//!     → the `is_empty()` assertion FAILS.
//!   • ImeComposition → at HEAD `self.preedit` becomes `Some(("ni", _))`
//!     anchored at the document caret block → the `preedit_for_test().is_none()`
//!     assertion FAILS.
//!   • ImeComposition→ImeCommit → at HEAD the composition sets the doc preedit,
//!     the commit routes into the cell (FT-1) but never clears it → the ghost
//!     survives → the `preedit_for_test().is_none()` assertion FAILS.
//!
//! A control arm (`right_click_without_cell_edit_mounts_menu`) proves the harness
//! actually observes the mount — so the suppressed assertions are not vacuously
//! green.
//!
//! ── AP#18 revert-replay ─────────────────────────────────────────────────────
//! Reverting the FT-5 containment (restoring the guard's `MouseDown{Right}` /
//! `ImeComposition` fall-through) re-REDs every arm here.
//!
//! ── DO NOT weaken ───────────────────────────────────────────────────────────
//! DO NOT `#[ignore]`, delete, or invert these assertions. Green them ONLY by
//! landing the production containment in `rich_doc_area.rs`.
//!
//! macOS-gated: the drive needs the real text-layout + headless windowing stack
//! (the sibling `gr5_doctable_cell_edit.rs` behavioral module gates identically).
//! ══════════════════════════════════════════════════════════════════════════

#[path = "../style_support/native_doc_observer.rs"]
mod native_doc_observer;

use openapp_widget::Styled as _;
use openapp_widgets_testkit::EditorProbeExt as _;
use std::any::Any;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_model::CellAddr;
use openapp_paint::{Color, Paint};
use openapp_platform::clipboard::with_mock_backend;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Clipboard, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_text::{
    BytePos, DocCaret, DocEmbedEvent, DocEmbedRenderer, DocObjectRenderer, RichDocModel, TextAlign,
};
use openapp_widget::adapter_handle::{AdapterBackend, AdapterHandle};
use openapp_widget::{register_action_handler, ActionRequestRouter};
use openapp_widget::{EventCtx, FindOptions, Findable, WidgetApp};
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

/// The center of table cell (row, col) in window space.
fn cell_center(h: &HeadlessHarness<WidgetApp>, root: WidgetId, row: u32, col: u32) -> Point {
    let rect = with_area(h, root, |a| {
        a.table_cell_rect_for_test(TABLE_BLOCK, row, col)
    })
    .expect("table cell rect published");
    openapp_geo::space::Point::new(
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

/// The leading document paragraph's plain text (block 0).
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

/// CONTROL: right-click with NO cell edit MOUNTS the document context menu —
/// this proves the harness actually observes the mount, so the suppressed
/// assertions in the FT-5 arms below are not vacuously green.
#[test]
fn right_click_without_cell_edit_mounts_menu() {
    let model = model_with_seeded_doc(3, 2);
    let (mut h, _root) = harness(model);
    // Content on the clipboard so the Paste row is enabled (the menu is
    // non-empty regardless — Select All is always present on non-empty content).
    let _ = Clipboard::set_text("REPLACEMENT");

    assert!(
        h.mounted_popup_ids().is_empty(),
        "precondition: nothing mounted"
    );
    // Right-click in the document body (block 0's paragraph, near the top).
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = openapp_geo::space::Point::new(40.0, 20.0);
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let pos: Point = __w606_input_1;
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Right,
                    modifiers: Modifiers::default(),
                    click_count: 1,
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
    assert!(
        !h.mounted_popup_ids().is_empty(),
        "right-click WITHOUT a cell edit mounts the document context menu"
    );
}

/// (a) BLOCKER — right-click DURING a cell edit does NOT mount the document
/// context menu (its Paste / Select All rows are the corruption vector), and
/// leaves the document untouched.
#[test]
fn right_click_during_cell_edit_suppresses_document_menu() {
    let model = model_with_seeded_doc(3, 2);
    let (mut h, root) = harness(model.clone());
    let _ = Clipboard::set_text("REPLACEMENT");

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
        let __w606_input_1 = "x";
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
        editing_cell(&h, root),
        Some(CellAddr::new(1, 1)),
        "TEXT mode"
    );
    assert!(
        h.mounted_popup_ids().is_empty(),
        "precondition: no menu open at the start of the cell edit"
    );

    // Right-click on the same live cell.
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = target;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let pos: Point = __w606_input_1;
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Right,
                    modifiers: Modifiers::default(),
                    click_count: 1,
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

    assert!(
        h.mounted_popup_ids().is_empty(),
        "right-click during a cell edit mounts NO document context menu — the \
         Paste / Select All corruption vector is unreachable"
    );
    assert_eq!(
        doc_para0(&model),
        "ABC",
        "document paragraph untouched by the right-click"
    );
    assert_eq!(block_count(&model), 3, "block count unchanged");
    assert_eq!(cell_text(&model, 1, 1), "x", "cell buffer intact");
    assert_eq!(
        editing_cell(&h, root),
        Some(CellAddr::new(1, 1)),
        "still in TEXT mode after the right-click"
    );
}

/// (a/ii) BLOCKER — with replacement text staged on the clipboard, the
/// Select-All-then-Paste MENU path that would replace the WHOLE document is
/// structurally unreachable (no menu mounts): a multi-block document survives.
#[test]
fn select_all_then_paste_menu_path_cannot_replace_document() {
    let model = model_with_seeded_doc(3, 2);
    let (mut h, root) = harness(model.clone());
    // A distinctive replacement payload staged on the clipboard — what a
    // Select All + Paste would smear over the entire document.
    let _ = Clipboard::set_text("WHOLE-DOC-REPLACEMENT");

    let before_blocks = block_count(&model);
    let before_para0 = doc_para0(&model);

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

    // The right-click that would surface the Select All + Paste rows.
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = target;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let pos: Point = __w606_input_1;
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Right,
                    modifiers: Modifiers::default(),
                    click_count: 1,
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

    assert!(
        h.mounted_popup_ids().is_empty(),
        "no document menu mounts during a cell edit — Select All + Paste is \
         structurally unreachable"
    );
    assert_eq!(
        block_count(&model),
        before_blocks,
        "document block count unchanged (not replaced)"
    );
    assert_eq!(
        doc_para0(&model),
        before_para0,
        "leading paragraph unchanged (not replaced)"
    );
    assert!(
        !doc_para0(&model).contains("REPLACEMENT"),
        "the clipboard payload did NOT reach the document"
    );
}

/// The shared IME owner projects provisional text and active END into the native cell, off model.
#[test]
fn ime_composition_during_cell_edit_projects_only_the_native_cell_off_model() {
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

    let handle = with_area(&h, root, |area| area.handle());
    let before_version = doc_version(&model);
    let caret_before = with_area(&h, root, |area| area.probe().doc_caret());
    let stable = || {
        let document = model.borrow_untracked();
        let table = document.block(TABLE_BLOCK).as_table().unwrap();
        let bodies = document
            .blocks()
            .filter_map(|block| {
                block.as_paragraph().map(|paragraph| {
                    (
                        block.id(),
                        paragraph.text().as_str().to_owned(),
                        paragraph.props(),
                    )
                })
            })
            .collect::<Vec<_>>();
        let mut others = Vec::new();
        for row in 0..table.rows() {
            for col in 0..table.cols() {
                if (row, col) != (1, 0) {
                    let cell = table.cell_or_default(row, col);
                    others.push((row, col, cell.flat_text(), cell.paras[0].props));
                }
            }
        }
        (
            document
                .blocks()
                .map(|block| block.id())
                .collect::<Vec<_>>(),
            bodies,
            (0..table.rows())
                .map(|row| table.row_id(row).unwrap())
                .collect::<Vec<_>>(),
            (0..table.cols())
                .map(|col| table.col_id(col).unwrap())
                .collect::<Vec<_>>(),
            others,
        )
    };
    let stable_before = stable();
    // A live composition arrives while the user composes into the cell.
    {
        let _ = h.dispatch_event(&UiEvent::ImeComposition {
            preedit: "ni".into(),
            cursor: Some((0, 2)),
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    assert_eq!(
        with_area(&h, root, |area| area.preedit_for_test()),
        Some(("ni".into(), Some((0, 2)))),
        "the shared provisional owner preserves the input cursor range"
    );
    let content = {
        let runtime = h.app().runtime(WindowId::MAIN).unwrap();
        let arena = runtime.arena();
        arena
            .get(root)
            .unwrap()
            .accessibility_text()
            .expect("native active-cell provisional projection")
    };
    assert_eq!(
        content
            .runs
            .iter()
            .map(|run| run.text.as_str())
            .collect::<String>(),
        "ni",
        "native cell text contains the provisional projection, not parked body ABC"
    );
    let (anchor, focus) = content.selection.expect("provisional native selection");
    assert_eq!(
        (anchor.run, anchor.character, focus.run, focus.character),
        (0, 2, 0, 2),
        "native caret is at the composition's active END"
    );
    assert_eq!(
        cell_text(&model, 1, 0),
        "",
        "composition stays off the stored cell model"
    );
    assert_eq!(
        doc_version(&model),
        before_version,
        "provisional text never publishes a model edit"
    );
    assert_eq!(
        doc_para0(&model),
        "ABC",
        "body remains untouched by composition"
    );
    assert_eq!(
        stable(),
        stable_before,
        "body, table/axes identity and all other cells survive provisional projection"
    );
    assert_eq!(
        with_area(&h, root, |area| area.probe().doc_caret()),
        caret_before
    );
    assert_eq!(editing_cell(&h, root), Some(CellAddr::new(1, 0)));
    assert_eq!(
        handle.active_cell(),
        Some((handle.block_id_for_test(TABLE_BLOCK), CellAddr::new(1, 0)))
    );
}

/// (b) MEDIUM — after an `ImeComposition` → `ImeCommit` sequence routes the
/// committed text INTO the cell, NO document preedit ghost is left behind.
#[test]
fn ime_commit_after_composition_leaves_no_document_preedit_ghost() {
    let model = model_with_seeded_doc(3, 2);
    let (mut h, root) = harness(model.clone());

    let target = cell_center(&h, root, 2, 1);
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
        Some(CellAddr::new(2, 1)),
        "TEXT mode"
    );

    // Compose, then commit — the committed text must land in the CELL and the
    // document must carry no preedit ghost.
    {
        let _ = h.dispatch_event(&UiEvent::ImeComposition {
            preedit: "ni".into(),
            cursor: Some((0, 2)),
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(&UiEvent::ImeCommit { text: "你".into() });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    assert_eq!(
        cell_text(&model, 2, 1),
        "你",
        "committed IME text landed in the CELL"
    );
    assert_eq!(
        with_area(&h, root, |a| a.preedit_for_test()),
        None,
        "no document preedit ghost survives the commit"
    );
    assert_eq!(doc_para0(&model), "ABC", "document paragraph untouched");
    assert_eq!(block_count(&model), 3, "block count unchanged");
}

// ══════════════════════════════════════════════════════════════════════════
// FT-7 (Phase 7.7 fix-tail-3, council correctness BLOCKER + HIGH) — close the
// EMBED / OBJECT holes the FT-5 guard's `_ => {}` fall-through still left open.
//
// FT-1 contained the `KeyDown` family; FT-5 contained `MouseDown{Right}` +
// `ImeComposition`. Both left the guard as an ENUMERATE-KNOWN-MUTATIONS shape
// with a `_ => {}` fall-through — so the pointer arms it did NOT enumerate
// (`MouseDown{Left}`, `MouseMove`, `MouseUp`) fell through to the outer match
// and reached the embed / inline-object renderer forwarding, which mutates the
// document at the STALE parked caret:
//
//   (a) BLOCKER — a `MouseDown{Left}` (and `MouseMove`/`MouseUp`) during a live
//       cell edit fell through to `forward_to_embed`; its `DocEmbedEvent::Changed`
//       arm runs `touch_embed(block)` + `commit_edit` at the stale caret — an
//       interactive embed toggled and the document version bumped mid-cell-edit.
//   (b) HIGH — a `MouseDown{Left}` on an inline `U+FFFC` object reached
//       `select_object` BEFORE any cell-edit boundary management — it set a live
//       DOCUMENT selection + moved the parked caret while `editing_cell` stayed
//       `Some`. Sibling: a DOUBLE-click reached `forward_to_object`, whose
//       `Changed` arm runs `touch_object` + `commit_edit` at the stale caret.
//
// ── The pinned FT-7 contract (WHITELIST inversion) ──────────────────────────
// While `editing_cell` is `Some`, `handle_inner` admits ONLY an explicit
// allow-set; every other family is suppressed or routed through ONE deliberate
// `MouseDown{Left}` boundary. For the interactions below the boundary is:
//   • a `MouseDown{Left}` on an embed / object / plain area EXITS the cell edit
//     (`editing_cell` → `None`) and CONSUMES the press. It NEVER forwards to an
//     embed / object renderer, NEVER creates a document selection, and NEVER
//     moves the parked caret. (A press on a table cell would instead SWITCH the
//     live cell — not exercised here.)
//   • the document version is UNCHANGED by any of these presses (no
//     `touch_embed` / `touch_object` / `commit_edit` fires).
//
// ── Why RED at HEAD (right reason) ──────────────────────────────────────────
//   • embed click → HEAD forwards to the embed renderer → `handles == 1` and
//     `version` bumps → the `handles == 0` / version-unchanged asserts FAIL.
//   • object click → HEAD calls `select_object` → a selection appears and the
//     caret moves → the `selection.is_none()` / caret-unmoved asserts FAIL.
//   • object double-click → HEAD forwards to the object renderer → `handles == 1`
//     and `version` bumps → the asserts FAIL.
//
// ── AP#18 revert-replay ─────────────────────────────────────────────────────
// Reverting the FT-7 whitelist inversion (restoring the guard's `_ => {}`
// fall-through for the pointer family) re-REDs every FT-7 arm here.
// ══════════════════════════════════════════════════════════════════════════

/// A recording [`DocEmbedRenderer`]: captures every paint rect and counts
/// `handle` calls, returning [`DocEmbedEvent::Changed`] on a `MouseDown` (the
/// interactive-embed contract — the toggle the stale-caret commit rides).
#[derive(Clone)]
struct EmbedRec {
    handles: Rc<Cell<usize>>,
    paints: native_doc_observer::NativeRects,
}
impl EmbedRec {
    fn new() -> Self {
        Self {
            handles: Rc::new(Cell::new(0)),
            paints: native_doc_observer::NativeRects::new(Color::rgb(20, 160, 90), true),
        }
    }
}
impl DocEmbedRenderer for EmbedRec {
    fn measure(&self, _payload: &dyn Any, _wrap_width: f32) -> f32 {
        24.0
    }
    fn paint(
        &self,
        _payload: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
        self.paints.record_call();
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgb(20, 160, 90)));
    }
    fn handle(
        &self,
        _payload: &dyn Any,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) -> DocEmbedEvent {
        if let UiEvent::MouseDown { .. } = event {
            self.handles.set(self.handles.get() + 1);
            DocEmbedEvent::Changed
        } else {
            DocEmbedEvent::Ignored
        }
    }
}

/// A recording [`DocObjectRenderer`]: captures every paint rect and counts
/// `handle` calls, returning [`DocEmbedEvent::Changed`] on a `MouseDown` (the
/// interactive-object contract the widget forwards on a double-click).
#[derive(Clone)]
struct ObjRec {
    handles: Rc<Cell<usize>>,
    paints: native_doc_observer::NativeRects,
}
impl ObjRec {
    fn new() -> Self {
        Self {
            handles: Rc::new(Cell::new(0)),
            paints: native_doc_observer::NativeRects::new(Color::rgb(210, 20, 170), true),
        }
    }
}
impl DocObjectRenderer for ObjRec {
    fn measure(&self, _payload: &dyn Any, _ctx: &openapp_text::ObjectMeasureCtx) -> Size {
        Size {
            width: 30.0,
            height: 18.0,
        }
    }
    fn paint(
        &self,
        _payload: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
        self.paints.record_call();
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgb(210, 20, 170)));
    }
    fn handle(
        &self,
        _payload: &dyn Any,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) -> DocEmbedEvent {
        if let UiEvent::MouseDown { .. } = event {
            self.handles.set(self.handles.get() + 1);
            DocEmbedEvent::Changed
        } else {
            DocEmbedEvent::Ignored
        }
    }
}

/// A model with:
///   • block 0 — a paragraph `"he\u{FFFC}llo"` (an inline object spliced at
///     byte 2), the stale-caret paragraph;
///   • block 1 — a 3×2 `DocBlock::Table` (the cell edit is entered here);
///   • block 2 — an (empty) trailing paragraph;
///   • block 3 — an interactive `DocBlock::Embed`;
///   • block 4 — the trailing paragraph.
/// The object + embed are the FT-7 mutation vectors reachable while a cell of
/// block 1 is being edited.
fn model_ft7() -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "hello");
    let obj_payload: Rc<dyn Any> = Rc::new(());
    let _ = m.insert_object(
        DocCaret {
            block: 0,
            pos: BytePos(2),
        },
        obj_payload,
    );
    // Table AFTER block 0 → table at block 1, trailing paragraph at block 2.
    m.insert_table_block(
        DocCaret {
            block: 0,
            pos: BytePos(0),
        },
        3,
        2,
    );
    // Embed AFTER block 2 → embed at block 3, trailing paragraph at block 4.
    let embed_payload: Rc<dyn Any> = Rc::new(());
    m.insert_embed_after(
        DocCaret {
            block: 2,
            pos: BytePos(0),
        },
        embed_payload,
    );
    openapp_text::SharedRichDocModel::new(m)
}

fn harness_ft7(
    model: openapp_text::SharedRichDocModel,
    embed: EmbedRec,
    obj: ObjRec,
) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    let probes = [embed.paints.probe(), obj.paints.probe()];
    let app = WidgetApp::new(move || {
        let area = rich_doc_area_shared(model.clone())
            .font_size(16.0)
            .embed_renderer(embed.clone())
            .object_renderer(obj.clone());
        WidgetApp::root(area)
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    for probe in probes {
        h.observe_native_fills(probe);
    }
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

/// The center of a recorder's LAST painted rect (window space) — the block /
/// object geometry after the most recent frame.
fn last_paint_center(paints: &native_doc_observer::NativeRects) -> Point {
    let rect = *paints.borrow().last().expect("painted at least once");
    openapp_geo::space::Point::new(
        rect.origin.x + rect.size.width / 2.0,
        rect.origin.y + rect.size.height / 2.0,
    )
}

fn doc_version(model: &openapp_text::SharedRichDocModel) -> u64 {
    model.borrow().version()
}

/// CONTROL: the interactive embed IS toggleable when there is NO cell edit —
/// clicking it forwards to the renderer (`handles` bumps) and mutates the
/// document (`version` bumps). Proves the FT-7 embed asserts below are not
/// vacuously green (the vector is genuinely live absent the containment).
#[test]
fn embed_click_without_cell_edit_forwards_to_renderer() {
    let model = model_ft7();
    let embed = EmbedRec::new();
    let obj = ObjRec::new();
    let (mut h, _root) = harness_ft7(model.clone(), embed.clone(), obj);

    let before = doc_version(&model);
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = last_paint_center(&embed.paints);
        let __w606_input_2 = 1;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let pos: Point = __w606_input_1;
        let click_count: u8 = __w606_input_2;
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count,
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
        embed.handles.get(),
        1,
        "the embed IS toggleable absent a cell edit"
    );
    assert!(
        doc_version(&model) > before,
        "the toggle bumped the document version"
    );
}

/// (a) BLOCKER — a `MouseDown{Left}` on an interactive embed during a live cell
/// edit does NOT forward to the embed renderer and does NOT mutate the
/// document. Pinned contract: the press EXITS the cell edit and is consumed.
#[test]
fn embed_click_during_cell_edit_does_not_mutate_document() {
    let model = model_ft7();
    let embed = EmbedRec::new();
    let obj = ObjRec::new();
    let (mut h, root) = harness_ft7(model.clone(), embed.clone(), obj);

    // Enter a cell edit on table block 1.
    let cell = cell_center(&h, root, 1, 1);
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = cell;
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
        Some(CellAddr::new(1, 1)),
        "TEXT mode"
    );
    let version_before = doc_version(&model);

    // Click the embed while the cell edit is live.
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = last_paint_center(&embed.paints);
        let __w606_input_2 = 1;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let pos: Point = __w606_input_1;
        let click_count: u8 = __w606_input_2;
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count,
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
        embed.handles.get(),
        0,
        "the embed renderer is NOT reached during a cell edit — no toggle"
    );
    assert_eq!(
        doc_version(&model),
        version_before,
        "no touch_embed/commit_edit fired at the stale caret — version unchanged"
    );
    assert_eq!(
        editing_cell(&h, root),
        None,
        "the boundary press EXITED the cell edit (pinned FT-7 contract)"
    );
}

/// (b) HIGH — a single `MouseDown{Left}` on an inline `U+FFFC` object during a
/// live cell edit creates NO document selection and leaves the parked caret
/// UNMOVED (HEAD ran `select_object`).
#[test]
fn object_click_during_cell_edit_creates_no_selection_and_leaves_caret() {
    let model = model_ft7();
    let embed = EmbedRec::new();
    let obj = ObjRec::new();
    let (mut h, root) = harness_ft7(model.clone(), embed, obj.clone());

    let cell = cell_center(&h, root, 1, 0);
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = cell;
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
    let caret_before = with_area(&h, root, |a| a.probe().doc_caret());
    let version_before = doc_version(&model);

    // Single-click the inline object while the cell edit is live.
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = last_paint_center(&obj.paints);
        let __w606_input_2 = 1;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let pos: Point = __w606_input_1;
        let click_count: u8 = __w606_input_2;
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count,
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
        with_area(&h, root, |a| a.selection_for_test()),
        None,
        "no document selection was created by the object click"
    );
    assert_eq!(
        with_area(&h, root, |a| a.probe().doc_caret()),
        caret_before,
        "the parked document caret did not move"
    );
    assert_eq!(
        doc_version(&model),
        version_before,
        "the object click mutated nothing — version unchanged"
    );
    assert_eq!(
        editing_cell(&h, root),
        None,
        "the boundary press EXITED the cell edit (pinned FT-7 contract)"
    );
}

/// (b/sibling) HIGH — a DOUBLE-click on an inline object during a live cell
/// edit does NOT forward to the object renderer (no `touch_object`/`commit_edit`
/// at the stale caret).
#[test]
fn object_double_click_during_cell_edit_does_not_forward_to_renderer() {
    let model = model_ft7();
    let embed = EmbedRec::new();
    let obj = ObjRec::new();
    let (mut h, root) = harness_ft7(model.clone(), embed, obj.clone());

    let cell = cell_center(&h, root, 2, 1);
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = cell;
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
        Some(CellAddr::new(2, 1)),
        "TEXT mode"
    );
    let version_before = doc_version(&model);

    // Double-click the inline object while the cell edit is live.
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = last_paint_center(&obj.paints);
        let __w606_input_2 = 2;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let pos: Point = __w606_input_1;
        let click_count: u8 = __w606_input_2;
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count,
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
        obj.handles.get(),
        0,
        "the object renderer is NOT reached during a cell edit — no touch_object"
    );
    assert_eq!(
        doc_version(&model),
        version_before,
        "no commit_edit fired at the stale caret — version unchanged"
    );
    assert_eq!(
        with_area(&h, root, |a| a.selection_for_test()),
        None,
        "the double-click created no document selection"
    );
}

// ══════════════════════════════════════════════════════════════════════════
// FT-8 (Phase 7.7 fix-tail-4, council #4 correctness HIGH + MEDIUM + MINOR) —
// extend the in-cell-edit containment invariant from the `handle_inner`
// whitelist (which owns the whole `UiEvent` channel) to the NON-`UiEvent`
// inbound channels that BYPASS it. Council #4 confirmed the FT-7 whitelist is
// genuine (the `UiEvent` channel is fully contained) but found the invariant
// stopped AT `handle_inner` — other funnels reach a document-mutating widget
// method directly:
//
//   (a) HIGH/BLOCKER (probe-confirmed) — the a11y `Action::SetTextSelection`
//       funnel (runtime a11y drain → `WidgetArena::set_accessibility_text_selection`
//       → `RichDocArea::set_accessibility_text_selection`) moved the PARKED
//       document caret + created a live document selection while `editing_cell`
//       stayed `Some`. Composition harm: after `Esc`→CELL mode, printable keys
//       reach the document arms and typing replaces the AT-created selection —
//       silent content loss.
//   (b) MEDIUM (probe-confirmed reachable) — the `Findable` replace channel
//       (`FindBar` Replace / Replace-All → live `&dyn Findable` →
//       `replace_for_findable`) mutated the document + moved the parked caret. A
//       `FindBar` opened BEFORE the cell edit stays live; its Replace button is
//       NOT `handle_inner`-contained (a `Cmd+F` DURING the edit is).
//   (d) MINOR (land-readiness) — the cell-SWITCH branch of
//       `handle_cell_edit_left_press` (a `MouseDown{Left}` on ANOTHER table cell
//       while an edit is live re-enters `begin_cell_edit`) had no witness.
//
// ══ OWNER-COMMISSIONED CONTRACT SWAP (grid-a11y follow-on A11Y-2) ═══════════
// The FT-8 (a) arm ORIGINALLY pinned a *suppression* contract for the a11y
// `SetTextSelection` funnel: while a cell edit was live the funnel was a no-op
// (the honest-but-unsupportive v1 — an AT user had NO text-selection channel
// for the cell's own text, the residual FT-9 recorded). A11Y-2 replaces that
// suppression contract with a *redirect* contract commissioned by the owner:
// while `editing_cell` is `Some`, the widget's AX text surface BECOMES the cell
// edit buffer — `accessibility_text` publishes the CELL text and the inbound
// `SetTextSelection` funnel selects WITHIN the cell buffer. This is the ONE
// sanctioned witness-contract change in this wave: the (a) suppression arm
// (`set_text_selection_funnel_during_cell_edit_is_suppressed`) is REPLACED by
// the redirect arms below; EVERY other assertion in this file is unchanged. The
// containment invariant is UNWEAKENED and still absolute — the redirect targets
// ONLY cell-edit state: no document-model mutation, and the parked document
// caret / selection / preedit still never move (re-asserted in the redirect
// arm). The (b) Findable + (d) cell-switch contracts are untouched.
//
// ── The pinned FT-8 contract (channel-level containment) ────────────────────
// While `editing_cell` is `Some`, the SAME invariant `handle_inner` enforces —
// no document mutation, no move of the parked caret/selection — holds at EVERY
// inbound channel, via the single `RichDocArea::cell_edit_active` predicate
// whose rustdoc carries the full inbound-channel census:
//   (a) `set_accessibility_text_selection` is REDIRECTED (A11Y-2) — it selects
//       within the CELL edit buffer (`cell_text_selection`), NOT the document;
//       the parked document caret/selection stay frozen and no document text is
//       mutated. `accessibility_text` publishes the cell buffer as the AX text
//       surface while the edit is live and reverts to the document on exit.
//   (b) `replace_for_findable` returns `Err` (→ `Findable::replace` → `false`)
//       and `begin_replace_all_for_findable` returns `false` (no bracket, no
//       snapshot) — the document is byte-for-byte unchanged, the caret unmoved.
//   (d) a cell-SWITCH press commits/tears down the prior cell (its live buffer
//       persists) and makes the new cell live; the document is untouched.
//
// ── Why RED at HEAD (right reason) ──────────────────────────────────────────
//   • (a) redirect: the real arena funnel (the cell run, chars 1..3) leaves
//     `cell_text_selection == None` at HEAD (the suppression early-returns) →
//     the `cell_text_selection == Some((1, 3))` assert FAILS; and
//     `accessibility_text` still publishes the DOCUMENT text → the "run text ==
//     cell buffer" assert FAILS. The `_moves_caret` control proves the funnel is
//     observed (document caret DOES move absent an edit).
//   • (b): `Findable::replace` returned `true` and rewrote block 0 `"ABC"`→`"ZZZ"`
//     with a version bump → the `!replaced` / doc-unchanged asserts FAIL. The
//     `_mutates` control proves the channel is genuinely live absent the edit.
//   • (d) greens at HEAD — it is coverage of the EXISTING correct switch path
//     (the FT-8 guards do not touch it); it guards against a future regression.
//
// ── AP#18 revert-replay ─────────────────────────────────────────────────────
// Reverting the A11Y-2 redirect (restoring the `set_accessibility_text_selection`
// suppression early-return + the document-only `accessibility_text`) re-REDs the
// (a) redirect arms; reverting the `replace_for_findable` /
// `begin_replace_all_for_findable` guards re-REDs the (b) arms.
// ══════════════════════════════════════════════════════════════════════════

/// Text-run node id band (mirrors `TEXT_RUN_NODE_ID_BASE` / `OVERLAY_NODE_ID_BASE`).
const RUN_NODE_LO: u64 = 1u64 << 62;
const RUN_NODE_HI: u64 = 1u64 << 63;

/// A no-op AT backend — the outbound publish is irrelevant to the INBOUND
/// action funnel these arms exercise.
struct NoopAtBackend;
impl openapp_widget::AdapterBackendSeal for NoopAtBackend {}
impl AdapterBackend for NoopAtBackend {
    fn update_if_active(&self, _update: openapp_widget::AxTreeUpdate) {}
}

/// Install an AT-thread router + no-op adapter handle on MAIN; return the
/// router clone the test drives with `at_thread_send` (the CodeArea inbound
/// idiom — test files cannot import each other, so the helper is duplicated).
fn install_at(h: &mut HeadlessHarness<WidgetApp>) -> Arc<ActionRequestRouter> {
    let router = Arc::new(register_action_handler(|_req| {}));
    let router_for_test = Arc::clone(&router);
    h.app_mut()
        .runtime_mut(WindowId::MAIN)
        .unwrap()
        .set_adapter_handle(AdapterHandle::new(Box::new(NoopAtBackend), router));
    router_for_test
}

/// A real full-tree publish — (re)populates the run-owner reverse map the
/// `SetTextSelection` funnel resolves against.
fn full_tree(h: &HeadlessHarness<WidgetApp>) -> accesskit::TreeUpdate {
    h.app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .publish_full_ax_tree()
        .into_accesskit()
}

/// The `RichDocArea` node's per-block `TextRun` child ids (document order).
/// `RichDocArea` publishes `AxRole::MultilineTextField` → accesskit
/// `MultilineTextInput`; the run children live in the reserved `[1<<62, 1<<63)`
/// band.
fn richdoc_run_ids(update: &accesskit::TreeUpdate) -> Vec<accesskit::NodeId> {
    update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == accesskit::Role::MultilineTextInput)
        .expect("RichDocArea publishes a MultilineTextInput node")
        .1
        .children()
        .iter()
        .copied()
        .filter(|id| id.0 >= RUN_NODE_LO && id.0 < RUN_NODE_HI)
        .collect()
}

/// The document-order text of each published `RichDocArea` run node (the
/// synthetic `TextRun` children of the `MultilineTextInput`). While a cell edit
/// is live this is the cell edit buffer's single run; otherwise it is one run
/// per document block.
fn run_texts(update: &accesskit::TreeUpdate) -> Vec<String> {
    let ids = richdoc_run_ids(update);
    ids.iter()
        .filter_map(|id| {
            update
                .nodes
                .iter()
                .find(|(nid, _)| nid == id)
                .and_then(|(_, n)| n.value().map(|s| s.to_string()))
        })
        .collect()
}

/// Build a `SetTextSelection` request over one run node.
fn set_text_selection_req(
    target: accesskit::NodeId,
    anchor: (accesskit::NodeId, usize),
    focus: (accesskit::NodeId, usize),
) -> accesskit::ActionRequest {
    accesskit::ActionRequest {
        action: accesskit::Action::SetTextSelection,
        target_tree: accesskit::TreeId::ROOT,
        target_node: target,
        data: Some(accesskit::ActionData::SetTextSelection(
            accesskit::TextSelection {
                anchor: accesskit::TextPosition {
                    node: anchor.0,
                    character_index: anchor.1,
                },
                focus: accesskit::TextPosition {
                    node: focus.0,
                    character_index: focus.1,
                },
            },
        )),
    }
}

/// CONTROL for (a): the AT `SetTextSelection` funnel DOES move the document
/// caret + create a selection when there is NO cell edit — proves the funnel is
/// genuinely observed, so the suppression assert below is not vacuously green.
#[test]
fn set_text_selection_funnel_without_cell_edit_moves_caret() {
    let model = model_with_seeded_doc(3, 2);
    let (mut h, root) = harness(model);

    let caret_before = with_area(&h, root, |a| a.probe().doc_caret());
    let tree = full_tree(&h);
    let runs = richdoc_run_ids(&tree);
    assert!(!runs.is_empty(), "RichDocArea publishes run nodes");
    let run0 = runs[0];

    let router = install_at(&mut h);
    router.at_thread_send(set_text_selection_req(run0, (run0, 0), (run0, 3)));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let caret_after = with_area(&h, root, |a| a.probe().doc_caret());
    assert_ne!(
        caret_after, caret_before,
        "absent a cell edit the AT funnel moves the document caret"
    );
    assert!(
        with_area(&h, root, |a| a.selection_for_test()).is_some(),
        "absent a cell edit the AT funnel creates a document selection"
    );
}

/// (a) REDIRECT (A11Y-2, replaces the FT-8 suppression arm) — driving the REAL
/// arena funnel (accesskit `Action::SetTextSelection` → runtime a11y drain →
/// arena → `set_accessibility_text_selection`) during a live cell edit selects
/// chars 1..3 of the CELL edit buffer (`cell_text_selection == Some((1, 3))`),
/// while the parked document caret does NOT move, NO document selection is
/// created, the document text is untouched, and the edit stays live. The
/// containment invariant holds absolutely — the redirect targets ONLY cell-edit
/// state.
#[test]
fn set_text_selection_funnel_during_cell_edit_redirects_to_cell_buffer() {
    let model = model_with_seeded_doc(3, 2);
    let (mut h, root) = harness(model.clone());

    // Enter a cell edit at (1, 0) and stage a multi-char cell buffer so chars
    // 1..3 are addressable.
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
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "hello";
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
        editing_cell(&h, root),
        Some(CellAddr::new(1, 0)),
        "TEXT mode"
    );
    assert_eq!(cell_text(&model, 1, 0), "hello", "cell buffer staged");
    let caret_before = with_area(&h, root, |a| a.probe().doc_caret());

    // Publish AFTER entering the edit — while the edit is live the widget's AX
    // text surface IS the cell buffer, so the sole published run node is the
    // cell run the funnel resolves against.
    let tree = full_tree(&h);
    let runs = richdoc_run_ids(&tree);
    assert_eq!(runs.len(), 1, "one published run = the live cell buffer");
    let run0 = runs[0];

    let router = install_at(&mut h);
    // AT selects chars 1..3 ("el") of the cell buffer.
    router.at_thread_send(set_text_selection_req(run0, (run0, 1), (run0, 3)));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    }; // the a11y drain routes the request into the CELL, not the doc

    assert_eq!(
        with_area(&h, root, |a| a.cell_text_selection_for_test()),
        Some((1, 3)),
        "the AT SetTextSelection funnel selected chars 1..3 of the CELL buffer"
    );
    // ── Containment invariant, unweakened ──
    assert_eq!(
        with_area(&h, root, |a| a.selection_for_test()),
        None,
        "the AT funnel created NO document selection during a cell edit"
    );
    assert_eq!(
        with_area(&h, root, |a| a.probe().doc_caret()),
        caret_before,
        "the parked document caret did not move"
    );
    assert_eq!(
        doc_para0(&model),
        "ABC",
        "document paragraph untouched by the AT funnel"
    );
    assert_eq!(block_count(&model), 3, "block count unchanged");
    assert_eq!(
        editing_cell(&h, root),
        Some(CellAddr::new(1, 0)),
        "still in TEXT mode after the AT funnel"
    );
}

/// (a/ii) REDIRECT surface (A11Y-2) — while a cell edit is live the widget's AX
/// text surface reflects the CELL edit buffer (so an AT reads/selects the cell's
/// own text); exiting the edit RESTORES the document AX text surface.
#[test]
fn accessibility_text_surface_reflects_cell_buffer_then_restores_on_exit() {
    let model = model_with_seeded_doc(3, 2);
    let (mut h, root) = harness(model.clone());

    // Document surface before the edit: the first run is the block-0 paragraph.
    let doc_runs_before = run_texts(&full_tree(&h));
    assert!(
        doc_runs_before
            .first()
            .map(|t| t.starts_with("ABC"))
            .unwrap_or(false),
        "before the edit the AX surface is the document (block 0 = \"ABC\")"
    );

    // Enter a cell edit and type a distinctive buffer.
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
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "widget";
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
        editing_cell(&h, root),
        Some(CellAddr::new(1, 0)),
        "TEXT mode"
    );

    // During the edit the published run surface IS the cell buffer.
    let editing_runs = run_texts(&full_tree(&h));
    assert_eq!(
        editing_runs,
        vec!["widget".to_string()],
        "during the edit the AX text surface is the cell edit buffer"
    );

    // Esc leaves TEXT mode → the document AX surface is restored.
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: openapp_platform::Key::Escape,
                modifiers: Modifiers::default(),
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
    assert_eq!(editing_cell(&h, root), None, "left TEXT mode");
    let doc_runs_after = run_texts(&full_tree(&h));
    assert!(
        doc_runs_after
            .first()
            .map(|t| t.starts_with("ABC"))
            .unwrap_or(false),
        "exiting the edit restored the document AX text surface"
    );
    assert!(
        doc_runs_after.len() >= 3,
        "the full multi-block document surface is back (one run per block)"
    );
}

/// CONTROL for (b): the `Findable` replace channel DOES mutate the document when
/// there is NO cell edit — proves the channel is genuinely live, so the
/// suppression asserts below are not vacuously green.
#[test]
fn findable_replace_without_cell_edit_mutates_document() {
    let model = model_with_seeded_doc(3, 2);
    let (h, root) = harness(model.clone());

    let replaced = with_area(&h, root, |a| {
        let m = a.find("ABC", FindOptions::default());
        assert_eq!(m.len(), 1, "one match for ABC");
        a.replace(m.into_iter().next().unwrap(), "ZZZ")
    });
    assert!(replaced, "absent a cell edit the Findable replace succeeds");
    assert_eq!(doc_para0(&model), "ZZZ", "the replace rewrote block 0");
}

/// (b) MEDIUM — a `FindBar` opened BEFORE the cell edit (its match resolved via
/// `Findable::find` first) drives `Findable::replace` DURING the edit; the
/// replace is refused (`false`) and the document is byte-for-byte unchanged with
/// the parked caret unmoved. `Findable::replace` is exactly what
/// `FindBarOverlay::replace_one` invokes on the resolved live `&dyn Findable`.
#[test]
fn findable_replace_during_cell_edit_leaves_document_untouched() {
    let model = model_with_seeded_doc(3, 2);
    let (mut h, root) = harness(model.clone());

    // The FindBar was opened + queried BEFORE the edit — resolve the match now.
    let m = with_area(&h, root, |a| {
        a.find("ABC", FindOptions::default()).into_iter().next()
    })
    .expect("one match for ABC");

    // Now begin a cell edit at (1, 0).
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
    let version_before = doc_version(&model);
    let caret_before = with_area(&h, root, |a| a.probe().doc_caret());

    // Click the bar's Replace button DURING the edit.
    let replaced = with_area(&h, root, |a| a.replace(m, "ZZZ"));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    assert!(
        !replaced,
        "Findable::replace is refused during a cell edit (returns false)"
    );
    assert_eq!(
        doc_para0(&model),
        "ABC",
        "the document paragraph was NOT mutated by the FindBar replace"
    );
    assert_eq!(
        doc_version(&model),
        version_before,
        "no commit_edit fired — version unchanged"
    );
    assert_eq!(
        with_area(&h, root, |a| a.probe().doc_caret()),
        caret_before,
        "the parked document caret did not move"
    );
    assert_eq!(
        editing_cell(&h, root),
        Some(CellAddr::new(1, 0)),
        "still in TEXT mode after the refused replace"
    );
}

/// (b/all) MEDIUM — the same channel via Replace-ALL: the transaction bracket is
/// a no-op during a cell edit (no snapshot, no per-match replace), so a
/// multi-match document survives byte-for-byte. Mirrors
/// `FindBarOverlay::replace_all`'s begin → per-match replace → commit sequence
/// on the resolved live `&dyn Findable`.
#[test]
fn findable_replace_all_during_cell_edit_is_a_noop() {
    let model = model_with_seeded_doc(3, 2);
    let (mut h, root) = harness(model.clone());

    let before_para0 = doc_para0(&model);
    let before_version = doc_version(&model);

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

    // The FindBar Replace-All sequence, driven during the edit.
    with_area(&h, root, |a| {
        let matches = a.find("ABC", FindOptions::default());
        let txn = a.begin_replace_all_transaction();
        for m in matches {
            let _ = a.replace(m, "ZZZ");
        }
        a.commit_replace_all_transaction(txn);
    });
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    assert_eq!(
        doc_para0(&model),
        before_para0,
        "Replace-All mutated nothing during a cell edit"
    );
    assert_eq!(
        doc_version(&model),
        before_version,
        "no snapshot / commit — version unchanged"
    );
    assert_eq!(
        editing_cell(&h, root),
        Some(CellAddr::new(0, 0)),
        "still in TEXT mode after Replace-All"
    );
}

/// (d) MINOR — the cell-SWITCH branch of `handle_cell_edit_left_press`: a
/// `MouseDown{Left}` on ANOTHER table cell while an edit is live re-enters
/// `begin_cell_edit` on that cell. Pin the contract: the prior cell's live
/// buffer persists (committed/torn down), the new cell is live, and the document
/// is untouched.
#[test]
fn cell_switch_press_commits_prior_cell_and_edits_new() {
    let model = model_with_seeded_doc(3, 2);
    let (mut h, root) = harness(model.clone());

    // Edit (1, 1) and type into it.
    let c11 = cell_center(&h, root, 1, 1);
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = c11;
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
        let __w606_input_1 = "x";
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
        editing_cell(&h, root),
        Some(CellAddr::new(1, 1)),
        "editing (1,1)"
    );
    let caret_before = with_area(&h, root, |a| a.probe().doc_caret());

    // Press on ANOTHER cell (2, 0) while (1, 1) is live — the SWITCH transition.
    let c20 = cell_center(&h, root, 2, 0);
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: c20,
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
                pos: c20,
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

    assert_eq!(
        editing_cell(&h, root),
        Some(CellAddr::new(2, 0)),
        "the new cell (2,0) is now live"
    );
    assert_eq!(
        cell_text(&model, 1, 1),
        "x",
        "the prior cell's buffer persisted across the switch (committed/torn down)"
    );
    assert_eq!(
        doc_para0(&model),
        "ABC",
        "the document paragraph is untouched by the cell switch"
    );
    assert_eq!(
        block_count(&model),
        3,
        "block count unchanged by the switch"
    );
    assert_eq!(
        with_area(&h, root, |a| a.probe().doc_caret()),
        caret_before,
        "the parked document caret did not move during the switch"
    );
}

// ══════════════════════════════════════════════════════════════════════════
// FT-9 (Phase 7.7 fix-tail-5, council #5 correctness HIGH + HIGH + MEDIUM) —
// close the LAST uncovered inbound-channel family: the widget's own PROGRAMMATIC
// seams. Council #4 (FT-8) contained the `UiEvent` whitelist, the a11y funnel,
// and the `Findable` channel. Council #5 confirmed two families STILL bypassed
// the containment invariant:
//
//   (a) HIGH (probe-confirmed) — the documented toolbar / app-menu seam
//       `RichDocAreaHandle` and ALL its mutators (`toggle_format`,
//       `set_alignment`, `set_font_size`, `step_font_size`, `toggle_list`,
//       `select_all`, `cut`, `paste`, `insert_object`, `undo`, `redo`) carried NO
//       cell-edit state, so they could NOT consult the containment predicate.
//       During a live cell edit `handle.select_all()` created a document
//       selection + moved the PARKED document caret; `handle.select_all()` then
//       `handle.cut()` deleted document content; `handle.paste()` /
//       `handle.insert_object()` inserted at the parked caret; `handle.undo()`
//       restored a prior snapshot + moved the caret — all out from under the
//       live cell edit.
//   (b) HIGH (probe-confirmed) — the phase-added pub structure ops
//       `insert_table_row` / `delete_table_col` mutate the SAME table whose cell
//       is being edited: inserting a row shifts the parked `CellAddr`'s row (so
//       subsequent in-cell keystrokes land in the WRONG cell), and deleting the
//       edited cell's own column pulls it out from under the edit — `editing_cell`
//       stayed `Some(..)` unadjusted through both. `resize_table_col` is
//       geometry-only (records a per-column width, bumps the block version, but
//       perturbs NO cell address — see `RichDocModel::resize_col`'s "A resize
//       perturbs no cell or cell version" contract), so it is PROVEN-SAFE and
//       deliberately left UNGATED; the safety is pinned by a witness below.
//
// ── The pinned FT-9 contract ────────────────────────────────────────────────
//   (a) EVERY document-mutating handle mutator REFUSES (no-op) while a cell edit
//       is live — the precedented safe floor (the pinned FindBar Replace no-op,
//       FT-8). The handle is a document-tier seam with NO access to the in-cell
//       buffer / commit path (that lives in the widget's `handle_inner`), so
//       COMMIT-THEN-APPLY is not available at this seam; REFUSE is the sound
//       choice. Read-only accessors (`selected_text`, `copy`, `caret_format`)
//       stay ungated (doc-inert: `begin_cell_edit` clears the selection so they
//       observe a collapsed caret). `bool`-returning mutators return `false`;
//       `insert_object` returns `None` (its honest refused signature).
//   (b) `insert_table_row` / `delete_table_col` — and their K3 mirrors
//       `insert_table_col` / `delete_table_row` — REFUSE while a live edit
//       targets the SAME table block
//       (`cell_edit_active && editing_table == Some(block)`) — the
//       address-shift can never strand the parked `CellAddr`. A structure op on
//       a DIFFERENT table is ALLOWED (the gate is same-table-scoped, not
//       blanket). `resize_table_col` / `resize_table_row` are ungated and
//       proven safe: `editing_cell` is unchanged and a post-resize keystroke
//       lands in the RIGHT cell.
//
// ── Why RED at HEAD (right reason) ──────────────────────────────────────────
//   • (a): the ungated handle mutators mutate the document / move the parked
//     caret — the `doc unchanged` / `caret unmoved` / `false` asserts FAIL. The
//     `_without_cell_edit_` controls prove the channels are genuinely live.
//   • (b): the ungated structure op grows/shrinks the SAME table
//     (`rows()`/`cols()` change) — the `rows unchanged` / `cols unchanged`
//     asserts FAIL. The `_on_other_table_` arm proves the gate is not over-broad.
//     `resize_table_col_during_edit_is_safe` greens at HEAD — it pins the
//     deliberate prove-safe call (no gate), guarding against a future regression.
//
// ── AP#18 revert-replay ─────────────────────────────────────────────────────
// Reverting the handle `cell_edit_active` gate re-REDs the (a) arms; reverting
// the `insert_table_row` / `delete_table_col` same-table gate re-REDs the (b)
// arms. `resize_table_col_during_edit_is_safe` has NO gate to revert (proven
// safe) — it stays green either way.
//
// ── DO NOT weaken ───────────────────────────────────────────────────────────
// DO NOT `#[ignore]`, delete, or invert these assertions. Green them ONLY by
// landing the production gates in `rich_doc_area.rs`.
// ══════════════════════════════════════════════════════════════════════════

/// The block index of the trailing paragraph a single seeded table leaves after
/// itself — `new()` (block 0 para) + `insert_table_block` (block 1 table + block
/// 2 trailing para).
const TRAILING_PARA_BLOCK: usize = 2;

/// A model with TWO tables: table A at block 1 (the `TABLE_BLOCK` the shared
/// helpers key off), table B spliced after the trailing paragraph. Used to prove
/// the structure-op gate is SAME-table-scoped (an op on table B is allowed while
/// a cell of table A is live). Returns the model plus the resolved block indices
/// of the two tables.
fn model_with_two_tables() -> (openapp_text::SharedRichDocModel, usize, usize) {
    let mut m = RichDocModel::new();
    m.insert_table_block(DocCaret::start(), 3, 2); // → table A at block 1
    m.insert_text(DocCaret::start(), "ABC");
    // Splice table B after the trailing paragraph of table A.
    m.insert_table_block(
        DocCaret {
            block: TRAILING_PARA_BLOCK,
            pos: BytePos(0),
        },
        3,
        2,
    );
    // Resolve the table block indices structurally (no reliance on splice math).
    let tables: Vec<usize> = (0..m.block_count())
        .filter(|&b| m.block(b).as_table().is_some())
        .collect();
    assert_eq!(tables.len(), 2, "two tables spliced");
    (
        openapp_text::SharedRichDocModel::new(m),
        tables[0],
        tables[1],
    )
}

/// Read a table block's logical row count.
fn table_rows(model: &openapp_text::SharedRichDocModel, block: usize) -> u32 {
    model
        .borrow()
        .block(block)
        .as_table()
        .expect("table block")
        .rows()
}

/// Read a table block's logical column count.
fn table_cols(model: &openapp_text::SharedRichDocModel, block: usize) -> u32 {
    model
        .borrow()
        .block(block)
        .as_table()
        .expect("table block")
        .cols()
}

// ── (a) handle-mutator containment ──────────────────────────────────────────

/// CONTROL for (a): `handle.select_all()` DOES create a document selection +
/// move the caret when there is NO cell edit — proves the channel is genuinely
/// live, so the suppression assert below is not vacuously green.
#[test]
fn handle_select_all_without_cell_edit_moves_caret() {
    let model = model_with_seeded_doc(3, 2);
    let (h, root) = harness(model);

    let caret_before = with_area(&h, root, |a| a.probe().doc_caret());
    with_area(&h, root, |a| a.handle()).select_all();

    assert!(
        with_area(&h, root, |a| a.selection_for_test()).is_some(),
        "absent a cell edit the handle select_all creates a document selection"
    );
    assert_ne!(
        with_area(&h, root, |a| a.probe().doc_caret()),
        caret_before,
        "absent a cell edit the handle select_all moves the document caret"
    );
}

/// (a) HIGH — `handle.select_all()` during a live cell edit creates NO document
/// selection and does NOT move the parked document caret (the council probe).
#[test]
fn handle_select_all_during_cell_edit_creates_no_document_selection() {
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
    let caret_before = with_area(&h, root, |a| a.probe().doc_caret());

    with_area(&h, root, |a| a.handle()).select_all();

    assert_eq!(
        with_area(&h, root, |a| a.selection_for_test()),
        None,
        "the handle select_all created NO document selection during a cell edit"
    );
    assert_eq!(
        with_area(&h, root, |a| a.probe().doc_caret()),
        caret_before,
        "the parked document caret did not move"
    );
    assert_eq!(
        editing_cell(&h, root),
        Some(CellAddr::new(1, 0)),
        "still in TEXT mode after the refused select_all"
    );
}

/// Select-All and Cut address the current cell selection and preserve the document body.
#[test]
fn handle_select_all_then_cut_addresses_the_cell_and_preserves_the_document() {
    with_mock_backend(|| {
        let model = model_with_seeded_doc(3, 2);
        let (mut h, root) = harness(model.clone());

        let before_para0 = doc_para0(&model);
        let before_blocks = block_count(&model);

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
            let __w606_input_1 = "x";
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
            editing_cell(&h, root),
            Some(CellAddr::new(1, 1)),
            "TEXT mode"
        );
        let caret_before = with_area(&h, root, |a| a.probe().doc_caret());
        // Baseline AFTER the legitimate in-cell type: under K4 a cell edit
        // (correctly) bumps the doc version through `set_table_cell`, so the
        // "attack changed nothing" pin must measure from the state right before
        // the select_all + cut attack, not before the legit edit.
        let before_version = doc_version(&model);

        let handle = with_area(&h, root, |area| area.handle());
        let stable = || {
            let document = model.borrow_untracked();
            let table = document.block(TABLE_BLOCK).as_table().unwrap();
            let bodies = document
                .blocks()
                .filter_map(|block| {
                    block.as_paragraph().map(|paragraph| {
                        (
                            block.id(),
                            paragraph.text().as_str().to_owned(),
                            paragraph.props(),
                        )
                    })
                })
                .collect::<Vec<_>>();
            let mut others = Vec::new();
            for row in 0..table.rows() {
                for col in 0..table.cols() {
                    if (row, col) != (1, 1) {
                        let cell = table.cell_or_default(row, col);
                        others.push((row, col, cell.flat_text(), cell.paras[0].props));
                    }
                }
            }
            (
                document
                    .blocks()
                    .map(|block| block.id())
                    .collect::<Vec<_>>(),
                bodies,
                (0..table.rows())
                    .map(|row| table.row_id(row).unwrap())
                    .collect::<Vec<_>>(),
                (0..table.cols())
                    .map(|col| table.col_id(col).unwrap())
                    .collect::<Vec<_>>(),
                others,
            )
        };
        let stable_before = stable();
        assert_eq!(
            cell_text(&model, 1, 1),
            "x",
            "preserved native typed trigger"
        );
        Clipboard::set_text("sentinel").expect("mock clipboard set");
        handle.select_all();
        assert!(handle.cut(), "Cut removes the selected active cell text");
        assert!(
            doc_version(&model) > before_version,
            "Cut publishes the cell mutation"
        );
        for (step, expected) in [(0, ""), (1, "x"), (2, "")] {
            if step == 1 {
                assert!(handle.undo(), "one native Cut undo step");
            }
            if step == 2 {
                assert!(handle.redo(), "native Cut redo");
            }
            h.tick_until_idle();
            assert_eq!(cell_text(&model, 1, 1), expected);
            assert_eq!(
                Clipboard::get_text().as_deref(),
                Some("x"),
                "the clipboard contains the cell selection, never body ABC"
            );
            assert_eq!(
                stable(),
                stable_before,
                "body, table/axes IDs and every other cell survive Cut/history"
            );
            assert_eq!(doc_para0(&model), before_para0);
            assert_eq!(block_count(&model), before_blocks);
            assert_eq!(
                with_area(&h, root, |area| area.probe().doc_caret()),
                caret_before
            );
            assert_eq!(editing_cell(&h, root), Some(CellAddr::new(1, 1)));
            assert_eq!(
                handle.active_cell(),
                Some((handle.block_id_for_test(TABLE_BLOCK), CellAddr::new(1, 1)))
            );
        }
    });
}

/// CONTROL for (a): `handle.paste()` DOES mutate the document when there is NO
/// cell edit — proves the channel is genuinely live.
#[test]
fn handle_paste_without_cell_edit_mutates_document() {
    with_mock_backend(|| {
        let model = model_with_seeded_doc(3, 2);
        let (h, root) = harness(model.clone());
        Clipboard::set_text("PASTE").expect("mock clipboard set");

        let before = doc_para0(&model);
        let pasted = with_area(&h, root, |a| a.handle()).paste();

        assert!(pasted, "absent a cell edit the handle paste succeeds");
        assert_ne!(
            doc_para0(&model),
            before,
            "absent a cell edit the paste rewrote the paragraph"
        );
    });
}

/// Paste is a native cell command; unrelated body, stable axes and history remain intact.
#[test]
fn handle_paste_during_cell_edit_targets_the_cell_and_preserves_the_document() {
    with_mock_backend(|| {
        let model = model_with_seeded_doc(3, 2);
        let (mut h, root) = harness(model.clone());
        Clipboard::set_text("PASTE").expect("mock clipboard set");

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
        let before_para0 = doc_para0(&model);
        let before_version = doc_version(&model);
        let caret_before = with_area(&h, root, |a| a.probe().doc_caret());

        let handle = with_area(&h, root, |area| area.handle());
        let stable = || {
            let document = model.borrow_untracked();
            let table = document.block(TABLE_BLOCK).as_table().unwrap();
            let bodies = document
                .blocks()
                .filter_map(|block| {
                    block.as_paragraph().map(|paragraph| {
                        (
                            block.id(),
                            paragraph.text().as_str().to_owned(),
                            paragraph.props(),
                        )
                    })
                })
                .collect::<Vec<_>>();
            let mut others = Vec::new();
            for row in 0..table.rows() {
                for col in 0..table.cols() {
                    if (row, col) != (0, 0) {
                        let cell = table.cell_or_default(row, col);
                        others.push((row, col, cell.flat_text(), cell.paras[0].props));
                    }
                }
            }
            (
                document
                    .blocks()
                    .map(|block| block.id())
                    .collect::<Vec<_>>(),
                bodies,
                (0..table.rows())
                    .map(|row| table.row_id(row).unwrap())
                    .collect::<Vec<_>>(),
                (0..table.cols())
                    .map(|col| table.col_id(col).unwrap())
                    .collect::<Vec<_>>(),
                others,
            )
        };
        let stable_before = stable();
        assert_eq!(cell_text(&model, 0, 0), "", "original empty cell");
        assert!(
            handle.paste(),
            "Paste addresses the current native cell story"
        );
        assert!(
            doc_version(&model) > before_version,
            "the cell edit publishes a real model version"
        );
        for (step, expected) in [(0, "PASTE"), (1, ""), (2, "PASTE")] {
            if step == 1 {
                assert!(handle.undo(), "one native Paste undo step");
            }
            if step == 2 {
                assert!(handle.redo(), "native Paste redo");
            }
            h.tick_until_idle();
            assert_eq!(cell_text(&model, 0, 0), expected);
            assert_eq!(Clipboard::get_text().as_deref(), Some("PASTE"));
            assert_eq!(
                stable(),
                stable_before,
                "body, table/axes IDs and every other cell survive Paste/history"
            );
            assert_eq!(doc_para0(&model), before_para0);
            assert_eq!(
                with_area(&h, root, |area| area.probe().doc_caret()),
                caret_before
            );
            assert_eq!(editing_cell(&h, root), Some(CellAddr::new(0, 0)));
            assert_eq!(
                handle.active_cell(),
                Some((handle.block_id_for_test(TABLE_BLOCK), CellAddr::new(0, 0)))
            );
        }
    });
}

/// F9f — object insertion addresses the live cell, keeps the body caret parked,
/// and restores the same native cell story with one Undo.
#[test]
fn handle_insert_object_during_cell_edit_targets_the_cell_and_preserves_body() {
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
    let before_para0 = doc_para0(&model);
    let before_cell = cell_text(&model, 0, 0);
    let before_version = doc_version(&model);
    let handle = with_area(&h, root, |a| a.handle());
    let parked = handle.caret();
    let payload: Rc<dyn Any> = Rc::new(42u32);
    let id = handle
        .insert_object(Rc::clone(&payload))
        .expect("the live original cell accepts an object");
    h.tick_until_idle();
    assert_eq!(
        doc_para0(&model),
        before_para0,
        "no inline object can land at the parked body caret"
    );
    assert_eq!(handle.caret(), parked);
    assert!(
        doc_version(&model) > before_version,
        "the addressed cell changed"
    );
    let cell = model
        .borrow_untracked()
        .block(TABLE_BLOCK)
        .as_table()
        .unwrap()
        .cell_or_default(0, 0);
    let objects: Vec<_> = cell.paras.iter().flat_map(|p| p.text.objects()).collect();
    assert_eq!(objects.len(), 1);
    assert_eq!(objects[0].0, id);
    assert!(Rc::ptr_eq(&objects[0].2, &payload));
    assert_eq!(
        editing_cell(&h, root),
        Some(CellAddr::new(0, 0)),
        "the same native cell remains active"
    );
    assert!(handle.undo());
    h.tick_until_idle();
    assert_eq!(cell_text(&model, 0, 0), before_cell);
    assert_eq!(doc_para0(&model), before_para0);
    assert_eq!(handle.caret(), parked);
    assert_eq!(editing_cell(&h, root), Some(CellAddr::new(0, 0)));
    assert!(
        !handle.undo(),
        "one object command records exactly one native Undo"
    );
}

/// Native cell history is admitted and preserves unrelated body text and formatting.
#[test]
fn handle_undo_redo_during_cell_edit_restores_its_native_story() {
    let model = model_with_seeded_doc(3, 2);
    let (mut h, root) = harness(model.clone());
    let handle = with_area(&h, root, |area| area.handle());
    let cells = || {
        let document = model.borrow_untracked();
        let table = document.block(TABLE_BLOCK).as_table().unwrap();
        let mut cells = Vec::new();
        for row in 0..table.rows() {
            for col in 0..table.cols() {
                cells.push((
                    table.row_id(row).unwrap(),
                    table.col_id(col).unwrap(),
                    table.cell_or_default(row, col).flat_text(),
                ));
            }
        }
        cells
    };
    let bodies = || {
        let document = model.borrow_untracked();
        document
            .blocks()
            .filter_map(|block| {
                block.as_paragraph().map(|paragraph| {
                    (
                        block.id(),
                        paragraph.text().as_str().to_owned(),
                        paragraph.props(),
                    )
                })
            })
            .collect::<Vec<_>>()
    };
    handle.set_alignment(TextAlign::Center);
    h.tick_until_idle();
    let body_before = bodies();
    let target = cell_center(&h, root, 1, 0);
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: target,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build(),
    );
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseUp {
            pos: target,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    h.tick_until_idle();
    assert_eq!(
        editing_cell(&h, root),
        Some(CellAddr::new(1, 0)),
        "actual TEXT precondition"
    );
    let before_cells = cells();
    h.dispatch_event(&openapp_platform::input_recipe::TextInput { text: "z".into() }.build());
    h.tick_until_idle();
    assert_eq!(
        cell_text(&model, 1, 0),
        "z",
        "real native cell history step"
    );
    assert!(handle.undo(), "native Undo is admitted from TEXT mode");
    h.tick_until_idle();
    assert_eq!(
        cells(),
        before_cells,
        "Undo restores cell content and every stable axis identity"
    );
    assert_eq!(editing_cell(&h, root), Some(CellAddr::new(1, 0)));
    assert_eq!(
        handle.active_cell(),
        Some((handle.block_id_for_test(TABLE_BLOCK), CellAddr::new(1, 0)))
    );
    assert_eq!(
        bodies(),
        body_before,
        "cell Undo must not consume the earlier body-format edit"
    );
    assert!(handle.redo());
    h.tick_until_idle();
    assert_eq!(editing_cell(&h, root), Some(CellAddr::new(1, 0)));
    assert_eq!(cell_text(&model, 1, 0), "z");
    h.dispatch_event(&openapp_platform::input_recipe::TextInput { text: "Q".into() }.build());
    h.tick_until_idle();
    assert_eq!(
        cell_text(&model, 1, 0),
        "zQ",
        "Redo restores the native byte caret as well as the story"
    );
    assert_eq!(bodies(), body_before);
    assert_eq!(block_count(&model), 3);
}

/// Alignment uses the current cell paragraph and one native Undo/Redo history step.
#[test]
fn handle_set_alignment_during_cell_edit_changes_only_the_native_cell_paragraph() {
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
    let before_version = doc_version(&model);
    let caret_before = with_area(&h, root, |a| a.probe().doc_caret());

    let handle = with_area(&h, root, |area| area.handle());
    let stable = || {
        let document = model.borrow_untracked();
        let table = document.block(TABLE_BLOCK).as_table().unwrap();
        let bodies = document
            .blocks()
            .filter_map(|block| {
                block.as_paragraph().map(|paragraph| {
                    (
                        block.id(),
                        paragraph.text().as_str().to_owned(),
                        paragraph.props(),
                    )
                })
            })
            .collect::<Vec<_>>();
        let mut others = Vec::new();
        for row in 0..table.rows() {
            for col in 0..table.cols() {
                if (row, col) != (1, 0) {
                    let cell = table.cell_or_default(row, col);
                    others.push((row, col, cell.flat_text(), cell.paras[0].props));
                }
            }
        }
        (
            document
                .blocks()
                .map(|block| block.id())
                .collect::<Vec<_>>(),
            bodies,
            (0..table.rows())
                .map(|row| table.row_id(row).unwrap())
                .collect::<Vec<_>>(),
            (0..table.cols())
                .map(|col| table.col_id(col).unwrap())
                .collect::<Vec<_>>(),
            others,
        )
    };
    let stable_before = stable();
    let props = || {
        model
            .borrow_untracked()
            .block(TABLE_BLOCK)
            .as_table()
            .unwrap()
            .cell_or_default(1, 0)
            .paras[0]
            .props
    };
    let original_props = props();
    let mut changed_props = original_props;
    changed_props.align = TextAlign::Center;
    handle.set_alignment(TextAlign::Center);
    assert!(
        doc_version(&model) > before_version,
        "the addressed paragraph command publishes a cell mutation"
    );
    for (step, expected) in [(0, changed_props), (1, original_props), (2, changed_props)] {
        if step == 1 {
            assert!(handle.undo(), "one native paragraph-property undo step");
        }
        if step == 2 {
            assert!(handle.redo(), "native paragraph-property redo");
        }
        h.tick_until_idle();
        assert_eq!(
            props(),
            expected,
            "the current cell paragraph has exactly the requested property"
        );
        assert_eq!(
            cell_text(&model, 1, 0),
            "",
            "formatting preserves the original empty cell text"
        );
        assert_eq!(
            stable(),
            stable_before,
            "body, table/axes IDs and every other cell survive property/history"
        );
        assert_eq!(
            with_area(&h, root, |area| area.probe().doc_caret()),
            caret_before
        );
        assert_eq!(editing_cell(&h, root), Some(CellAddr::new(1, 0)));
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(TABLE_BLOCK), CellAddr::new(1, 0)))
        );
    }
}

/// Paragraph size stepping uses the live cell and preserves its stable story through history.
#[test]
fn handle_step_font_size_during_cell_edit_changes_only_the_native_cell_paragraph() {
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
    let before_version = doc_version(&model);
    let caret_before = with_area(&h, root, |a| a.probe().doc_caret());

    let handle = with_area(&h, root, |area| area.handle());
    let stable = || {
        let document = model.borrow_untracked();
        let table = document.block(TABLE_BLOCK).as_table().unwrap();
        let bodies = document
            .blocks()
            .filter_map(|block| {
                block.as_paragraph().map(|paragraph| {
                    (
                        block.id(),
                        paragraph.text().as_str().to_owned(),
                        paragraph.props(),
                    )
                })
            })
            .collect::<Vec<_>>();
        let mut others = Vec::new();
        for row in 0..table.rows() {
            for col in 0..table.cols() {
                if (row, col) != (1, 0) {
                    let cell = table.cell_or_default(row, col);
                    others.push((row, col, cell.flat_text(), cell.paras[0].props));
                }
            }
        }
        (
            document
                .blocks()
                .map(|block| block.id())
                .collect::<Vec<_>>(),
            bodies,
            (0..table.rows())
                .map(|row| table.row_id(row).unwrap())
                .collect::<Vec<_>>(),
            (0..table.cols())
                .map(|col| table.col_id(col).unwrap())
                .collect::<Vec<_>>(),
            others,
        )
    };
    let stable_before = stable();
    let props = || {
        model
            .borrow_untracked()
            .block(TABLE_BLOCK)
            .as_table()
            .unwrap()
            .cell_or_default(1, 0)
            .paras[0]
            .props
    };
    let original_props = props();
    let mut changed_props = original_props;
    changed_props.font_size = Some(18.0);
    handle.step_paragraph_font_size(2.0);
    assert!(
        doc_version(&model) > before_version,
        "the addressed paragraph command publishes a cell mutation"
    );
    for (step, expected) in [(0, changed_props), (1, original_props), (2, changed_props)] {
        if step == 1 {
            assert!(handle.undo(), "one native paragraph-property undo step");
        }
        if step == 2 {
            assert!(handle.redo(), "native paragraph-property redo");
        }
        h.tick_until_idle();
        assert_eq!(
            props(),
            expected,
            "the current cell paragraph has exactly the requested property"
        );
        assert_eq!(
            cell_text(&model, 1, 0),
            "",
            "formatting preserves the original empty cell text"
        );
        assert_eq!(
            stable(),
            stable_before,
            "body, table/axes IDs and every other cell survive property/history"
        );
        assert_eq!(
            with_area(&h, root, |area| area.probe().doc_caret()),
            caret_before
        );
        assert_eq!(editing_cell(&h, root), Some(CellAddr::new(1, 0)));
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(TABLE_BLOCK), CellAddr::new(1, 0)))
        );
    }
}

/// G173: valued handle commands arm only the live original-cell typing slot.
/// Before typing they publish no source/history and never style the parked
/// body caret; insertion consumes all five attributes in one native Undo step.
#[test]
fn handle_valued_run_ops_during_cell_edit_target_only_the_live_cell() {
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
    let before_version = doc_version(&model);
    let caret_before = with_area(&h, root, |a| a.probe().doc_caret());

    with_area(&h, root, |a| a.handle()).set_color(Some(Color::from_rgba_u32(0xFF_FF_00_00)));
    with_area(&h, root, |a| a.handle()).set_highlight(Some(Color::from_rgba_u32(0xFF_FF_FF_00)));
    with_area(&h, root, |a| a.handle()).set_link(Some("https://x".into()));
    with_area(&h, root, |a| a.handle()).set_font_family(Some("Menlo".into()));
    with_area(&h, root, |a| a.handle()).set_run_font_size(Some(11.0));

    assert_eq!(
        doc_version(&model),
        before_version,
        "no run-style mutation — the document version is unchanged"
    );
    assert_eq!(
        with_area(&h, root, |a| a.probe().doc_caret()),
        caret_before,
        "the parked document caret did not move"
    );
    let handle = with_area(&h, root, |a| a.handle());
    let fmt = handle.caret_format();
    assert_eq!(fmt.color, Some(Color::from_rgba_u32(0xFF_FF_00_00)));
    assert_eq!(fmt.highlight, Some(Color::from_rgba_u32(0xFF_FF_FF_00)));
    assert_eq!(fmt.link.as_deref(), Some("https://x"));
    assert_eq!(fmt.font_family.as_deref(), Some("Menlo"));
    assert_eq!(fmt.run_font_size, Some(11.0));
    assert_eq!(editing_cell(&h, root), Some(CellAddr::new(1, 0)));
    let before = model.borrow_untracked().clone();
    h.dispatch_event(&openapp_platform::input_recipe::TextInput { text: "z".into() }.build());
    h.tick_until_idle();
    assert_eq!(cell_text(&model, 1, 0), "z");
    {
        use openapp_text::StyledTextModel as _;
        let document = model.borrow_untracked();
        let cell = document
            .block(TABLE_BLOCK)
            .as_table()
            .unwrap()
            .cell_or_default(1, 0);
        let style = cell.paras[0].text.style_at(openapp_text::BytePos(0));
        assert_eq!(style.color, fmt.color);
        assert_eq!(style.highlight, fmt.highlight);
        assert_eq!(style.link, fmt.link);
        assert_eq!(style.font_family, fmt.font_family);
        assert_eq!(style.font_size, fmt.run_font_size);
        for block in 0..document.block_count() {
            if block != TABLE_BLOCK {
                assert_eq!(
                    document.block(block).version(),
                    before.block(block).version(),
                    "parked body blocks are unchanged"
                );
            }
        }
        let table = document.block(TABLE_BLOCK).as_table().unwrap();
        let original = before.block(TABLE_BLOCK).as_table().unwrap();
        for row in 0..table.rows() {
            for col in 0..table.cols() {
                if (row, col) != (1, 0) {
                    assert_eq!(
                        table.cell_or_default(row, col).flat_text(),
                        original.cell_or_default(row, col).flat_text()
                    );
                }
            }
        }
    }
    assert_eq!(with_area(&h, root, |a| a.probe().doc_caret()), caret_before);
    assert!(handle.undo());
    h.tick_until_idle();
    assert_eq!(cell_text(&model, 1, 0), "");
    assert!(
        !handle.undo(),
        "pending commands create no additional source Undo steps"
    );
}

// ── (b) structure-op containment ────────────────────────────────────────────

/// Inserting a row before the live cell preserves its stable story and native history.
#[test]
fn insert_table_row_during_same_table_edit_follows_the_surviving_cell() {
    let model = model_with_seeded_doc(3, 2);
    let (mut h, root) = harness(model.clone());
    let handle = with_area(&h, root, |area| area.handle());
    let cells = || {
        let document = model.borrow_untracked();
        let table = document.block(TABLE_BLOCK).as_table().unwrap();
        let mut cells = Vec::new();
        for row in 0..table.rows() {
            for col in 0..table.cols() {
                cells.push((
                    table.row_id(row).unwrap(),
                    table.col_id(col).unwrap(),
                    table.cell_or_default(row, col).flat_text(),
                ));
            }
        }
        cells
    };
    let bodies = || {
        let document = model.borrow_untracked();
        document
            .blocks()
            .filter_map(|block| {
                block.as_paragraph().map(|paragraph| {
                    (
                        block.id(),
                        paragraph.text().as_str().to_owned(),
                        paragraph.props(),
                    )
                })
            })
            .collect::<Vec<_>>()
    };
    let target = cell_center(&h, root, 1, 0);
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: target,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build(),
    );
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseUp {
            pos: target,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    h.tick_until_idle();
    assert_eq!(
        editing_cell(&h, root),
        Some(CellAddr::new(1, 0)),
        "actual TEXT precondition"
    );
    h.dispatch_event(&openapp_platform::input_recipe::TextInput { text: "x".into() }.build());
    h.tick_until_idle();
    assert_eq!(cell_text(&model, 1, 0), "x");
    let before_cells = cells();
    let body_before = bodies();
    let parked_before = handle.caret();
    assert!(handle.insert_table_row(handle.block_id_for_test(TABLE_BLOCK), 0));
    h.tick_until_idle();
    assert_eq!(table_rows(&model, TABLE_BLOCK), 4);
    assert_eq!(editing_cell(&h, root), Some(CellAddr::new(2, 0)));
    assert_eq!(
        handle.active_cell(),
        Some((handle.block_id_for_test(TABLE_BLOCK), CellAddr::new(2, 0)))
    );
    let inserted_cells = cells();
    for cell in &before_cells {
        assert!(
            inserted_cells.contains(cell),
            "insertion preserves every existing cell identity and content"
        );
    }
    {
        let document = model.borrow_untracked();
        let table = document.block(TABLE_BLOCK).as_table().unwrap();
        let inserted = table.row_id(0).unwrap();
        assert!(before_cells.iter().all(|(row, _, _)| *row != inserted));
        for col in 0..table.cols() {
            assert_eq!(table.cell_or_default(0, col).flat_text(), "");
        }
    }
    assert_eq!(
        handle.caret(),
        parked_before,
        "structural relocation keeps the body return"
    );
    h.dispatch_event(&openapp_platform::input_recipe::TextInput { text: "y".into() }.build());
    h.tick_until_idle();
    assert_eq!(
        cell_text(&model, 2, 0),
        "xy",
        "typing follows the surviving stable cell"
    );
    assert!(handle.undo());
    h.tick_until_idle();
    assert_eq!(
        cells(),
        inserted_cells,
        "first Undo removes only the new cell text"
    );
    assert!(handle.undo());
    h.tick_until_idle();
    assert_eq!(
        cells(),
        before_cells,
        "second Undo restores original dimensions and stable identities"
    );
    assert_eq!(editing_cell(&h, root), Some(CellAddr::new(1, 0)));
    assert!(handle.redo());
    h.tick_until_idle();
    assert_eq!(
        cells(),
        inserted_cells,
        "Redo restores the same inserted identity"
    );
    assert_eq!(editing_cell(&h, root), Some(CellAddr::new(2, 0)));
    assert!(handle.redo());
    h.tick_until_idle();
    assert_eq!(cell_text(&model, 2, 0), "xy");
    assert_eq!(
        bodies(),
        body_before,
        "table edit/history never mutates unrelated body stories"
    );
    assert_eq!(block_count(&model), 3);
}

/// (b) HIGH — the gate is SAME-table-scoped: `insert_table_row` on a DIFFERENT
/// table is ALLOWED while a cell of table A is live (the op cannot strand table
/// A's parked address).
#[test]
fn insert_table_row_on_other_table_during_edit_is_allowed() {
    let (model, table_a, table_b) = model_with_two_tables();
    let (mut h, root) = harness(model.clone());

    let target = cell_center(&h, root, 1, 0); // a cell of table A (TABLE_BLOCK == table_a)
    assert_eq!(
        table_a, TABLE_BLOCK,
        "shared helpers key off table A at block 1"
    );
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
        "TEXT mode in table A"
    );

    let rows_b_before = table_rows(&model, table_b);
    with_area(&h, root, |a| {
        a.handle()
            .insert_table_row(a.handle().block_id_for_test(table_b), 0)
    });

    assert_eq!(
        table_rows(&model, table_b),
        rows_b_before + 1,
        "a structure op on a DIFFERENT table is allowed during the edit"
    );
    assert_eq!(
        editing_cell(&h, root),
        Some(CellAddr::new(1, 0)),
        "table A's live edit is untouched by the op on table B"
    );
}

/// Deleting the active col exits safely; Undo restores its exact identity, selection and session.
#[test]
fn delete_table_col_during_same_table_edit_restores_the_deleted_story_on_undo() {
    let model = model_with_seeded_doc(3, 2);
    let (mut h, root) = harness(model.clone());
    let handle = with_area(&h, root, |area| area.handle());
    let cells = || {
        let document = model.borrow_untracked();
        let table = document.block(TABLE_BLOCK).as_table().unwrap();
        let mut cells = Vec::new();
        for row in 0..table.rows() {
            for col in 0..table.cols() {
                cells.push((
                    table.row_id(row).unwrap(),
                    table.col_id(col).unwrap(),
                    table.cell_or_default(row, col).flat_text(),
                ));
            }
        }
        cells
    };
    let bodies = || {
        let document = model.borrow_untracked();
        document
            .blocks()
            .filter_map(|block| {
                block.as_paragraph().map(|paragraph| {
                    (
                        block.id(),
                        paragraph.text().as_str().to_owned(),
                        paragraph.props(),
                    )
                })
            })
            .collect::<Vec<_>>()
    };
    let target = cell_center(&h, root, 1, 1);
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: target,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build(),
    );
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseUp {
            pos: target,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    h.tick_until_idle();
    assert_eq!(
        editing_cell(&h, root),
        Some(CellAddr::new(1, 1)),
        "actual TEXT precondition"
    );
    h.dispatch_event(&openapp_platform::input_recipe::TextInput { text: "z".into() }.build());
    h.tick_until_idle();
    assert_eq!(cell_text(&model, 1, 1), "z");
    handle.select_all();
    h.tick_until_idle();
    assert_eq!(
        with_area(&h, root, |area| area.cell_text_selection_for_test()),
        Some((0, 1))
    );
    let before_cells = cells();
    let body_before = bodies();
    assert!(handle.delete_table_col(handle.block_id_for_test(TABLE_BLOCK), 1));
    h.tick_until_idle();
    assert_eq!(table_cols(&model, TABLE_BLOCK), 1);
    assert_eq!(
        editing_cell(&h, root),
        None,
        "deleting the active identity leaves TEXT mode"
    );
    assert_eq!(handle.active_cell(), None);
    assert_eq!(
        handle.caret(),
        DocCaret {
            block: 2,
            pos: BytePos(0)
        },
        "nearest following body fallback"
    );
    let survivors = cells();
    for cell in &survivors {
        assert!(
            before_cells.contains(cell),
            "deletion preserves every surviving cell identity/content"
        );
    }
    assert_eq!(bodies(), body_before);
    assert!(handle.undo());
    h.tick_until_idle();
    assert_eq!(
        cells(),
        before_cells,
        "Undo restores the deleted row/column identities and content"
    );
    assert_eq!(editing_cell(&h, root), Some(CellAddr::new(1, 1)));
    assert_eq!(
        handle.active_cell(),
        Some((handle.block_id_for_test(TABLE_BLOCK), CellAddr::new(1, 1)))
    );
    assert_eq!(
        with_area(&h, root, |area| area.cell_text_selection_for_test()),
        Some((0, 1)),
        "Undo restores the native cell selection"
    );
    assert!(handle.redo());
    h.tick_until_idle();
    assert_eq!(cells(), survivors);
    assert_eq!(handle.active_cell(), None);
    assert_eq!(handle.caret().block, 2);
    assert!(handle.undo());
    h.tick_until_idle();
    assert_eq!(cells(), before_cells);
    h.dispatch_event(
        &openapp_platform::input_recipe::TextInput {
            text: "restored".into(),
        }
        .build(),
    );
    h.tick_until_idle();
    assert_eq!(
        cell_text(&model, 1, 1),
        "restored",
        "restored native selection replaces the original cell text"
    );
    assert_eq!(
        bodies(),
        body_before,
        "cell/session history never mutates unrelated body stories"
    );
    assert_eq!(block_count(&model), 3);
}

/// (b) PROVEN-SAFE — `resize_table_col` is geometry-only (no cell-address shift),
/// so it is deliberately UNGATED. During a live edit it does NOT change
/// `editing_cell`, and a post-resize keystroke lands in the RIGHT cell. Greens at
/// HEAD and after — it pins the prove-safe call against a future regression.
#[test]
fn resize_table_col_during_edit_is_safe_no_gate() {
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
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "x";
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
        editing_cell(&h, root),
        Some(CellAddr::new(1, 0)),
        "TEXT mode"
    );

    let rows_before = table_rows(&model, TABLE_BLOCK);
    let cols_before = table_cols(&model, TABLE_BLOCK);
    with_area(&h, root, |a| {
        a.handle()
            .resize_table_col(a.handle().block_id_for_test(TABLE_BLOCK), 0, 200.0)
    });

    assert_eq!(
        table_rows(&model, TABLE_BLOCK),
        rows_before,
        "resize shifts no rows"
    );
    assert_eq!(
        table_cols(&model, TABLE_BLOCK),
        cols_before,
        "resize shifts no columns"
    );
    assert_eq!(
        editing_cell(&h, root),
        Some(CellAddr::new(1, 0)),
        "resize_table_col leaves editing_cell unchanged (no address shift)"
    );
    // A post-resize keystroke lands in the RIGHT cell (1, 0).
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "y";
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
        cell_text(&model, 1, 0),
        "xy",
        "the in-cell edit still targets (1,0) after a resize"
    );
}

/// Inserting a col before the live cell preserves its stable story and native history.
#[test]
fn insert_table_col_during_same_table_edit_follows_the_surviving_cell() {
    let model = model_with_seeded_doc(3, 2);
    let (mut h, root) = harness(model.clone());
    let handle = with_area(&h, root, |area| area.handle());
    let cells = || {
        let document = model.borrow_untracked();
        let table = document.block(TABLE_BLOCK).as_table().unwrap();
        let mut cells = Vec::new();
        for row in 0..table.rows() {
            for col in 0..table.cols() {
                cells.push((
                    table.row_id(row).unwrap(),
                    table.col_id(col).unwrap(),
                    table.cell_or_default(row, col).flat_text(),
                ));
            }
        }
        cells
    };
    let bodies = || {
        let document = model.borrow_untracked();
        document
            .blocks()
            .filter_map(|block| {
                block.as_paragraph().map(|paragraph| {
                    (
                        block.id(),
                        paragraph.text().as_str().to_owned(),
                        paragraph.props(),
                    )
                })
            })
            .collect::<Vec<_>>()
    };
    let target = cell_center(&h, root, 1, 1);
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: target,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build(),
    );
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseUp {
            pos: target,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    h.tick_until_idle();
    assert_eq!(
        editing_cell(&h, root),
        Some(CellAddr::new(1, 1)),
        "actual TEXT precondition"
    );
    h.dispatch_event(&openapp_platform::input_recipe::TextInput { text: "x".into() }.build());
    h.tick_until_idle();
    assert_eq!(cell_text(&model, 1, 1), "x");
    let before_cells = cells();
    let body_before = bodies();
    let parked_before = handle.caret();
    assert!(handle.insert_table_col(handle.block_id_for_test(TABLE_BLOCK), 0));
    h.tick_until_idle();
    assert_eq!(table_cols(&model, TABLE_BLOCK), 3);
    assert_eq!(editing_cell(&h, root), Some(CellAddr::new(1, 2)));
    assert_eq!(
        handle.active_cell(),
        Some((handle.block_id_for_test(TABLE_BLOCK), CellAddr::new(1, 2)))
    );
    let inserted_cells = cells();
    for cell in &before_cells {
        assert!(
            inserted_cells.contains(cell),
            "insertion preserves every existing cell identity and content"
        );
    }
    {
        let document = model.borrow_untracked();
        let table = document.block(TABLE_BLOCK).as_table().unwrap();
        let inserted = table.col_id(0).unwrap();
        assert!(before_cells.iter().all(|(_, col, _)| *col != inserted));
        for row in 0..table.rows() {
            assert_eq!(table.cell_or_default(row, 0).flat_text(), "");
        }
    }
    assert_eq!(
        handle.caret(),
        parked_before,
        "structural relocation keeps the body return"
    );
    h.dispatch_event(&openapp_platform::input_recipe::TextInput { text: "y".into() }.build());
    h.tick_until_idle();
    assert_eq!(
        cell_text(&model, 1, 2),
        "xy",
        "typing follows the surviving stable cell"
    );
    assert!(handle.undo());
    h.tick_until_idle();
    assert_eq!(
        cells(),
        inserted_cells,
        "first Undo removes only the new cell text"
    );
    assert!(handle.undo());
    h.tick_until_idle();
    assert_eq!(
        cells(),
        before_cells,
        "second Undo restores original dimensions and stable identities"
    );
    assert_eq!(editing_cell(&h, root), Some(CellAddr::new(1, 1)));
    assert!(handle.redo());
    h.tick_until_idle();
    assert_eq!(
        cells(),
        inserted_cells,
        "Redo restores the same inserted identity"
    );
    assert_eq!(editing_cell(&h, root), Some(CellAddr::new(1, 2)));
    assert!(handle.redo());
    h.tick_until_idle();
    assert_eq!(cell_text(&model, 1, 2), "xy");
    assert_eq!(
        bodies(),
        body_before,
        "table edit/history never mutates unrelated body stories"
    );
    assert_eq!(block_count(&model), 3);
}

/// (b) HIGH — the gate is SAME-table-scoped for the K3 mirrors too:
/// `insert_table_col` on a DIFFERENT table is ALLOWED while a cell of table A
/// is live.
#[test]
fn insert_table_col_on_other_table_during_edit_is_allowed() {
    let (model, table_a, table_b) = model_with_two_tables();
    let (mut h, root) = harness(model.clone());

    let target = cell_center(&h, root, 1, 0);
    assert_eq!(
        table_a, TABLE_BLOCK,
        "shared helpers key off table A at block 1"
    );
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
        "TEXT mode in table A"
    );

    let cols_b_before = table_cols(&model, table_b);
    with_area(&h, root, |a| {
        a.handle()
            .insert_table_col(a.handle().block_id_for_test(table_b), 0)
    });

    assert_eq!(
        table_cols(&model, table_b),
        cols_b_before + 1,
        "a column insert on a DIFFERENT table is allowed during the edit"
    );
    assert_eq!(
        editing_cell(&h, root),
        Some(CellAddr::new(1, 0)),
        "table A's live edit is untouched by the op on table B"
    );
}

/// Deleting the active row exits safely; Undo restores its exact identity, selection and session.
#[test]
fn delete_table_row_during_same_table_edit_restores_the_deleted_story_on_undo() {
    let model = model_with_seeded_doc(3, 2);
    let (mut h, root) = harness(model.clone());
    let handle = with_area(&h, root, |area| area.handle());
    let cells = || {
        let document = model.borrow_untracked();
        let table = document.block(TABLE_BLOCK).as_table().unwrap();
        let mut cells = Vec::new();
        for row in 0..table.rows() {
            for col in 0..table.cols() {
                cells.push((
                    table.row_id(row).unwrap(),
                    table.col_id(col).unwrap(),
                    table.cell_or_default(row, col).flat_text(),
                ));
            }
        }
        cells
    };
    let bodies = || {
        let document = model.borrow_untracked();
        document
            .blocks()
            .filter_map(|block| {
                block.as_paragraph().map(|paragraph| {
                    (
                        block.id(),
                        paragraph.text().as_str().to_owned(),
                        paragraph.props(),
                    )
                })
            })
            .collect::<Vec<_>>()
    };
    let target = cell_center(&h, root, 1, 0);
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: target,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build(),
    );
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseUp {
            pos: target,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    h.tick_until_idle();
    assert_eq!(
        editing_cell(&h, root),
        Some(CellAddr::new(1, 0)),
        "actual TEXT precondition"
    );
    h.dispatch_event(&openapp_platform::input_recipe::TextInput { text: "z".into() }.build());
    h.tick_until_idle();
    assert_eq!(cell_text(&model, 1, 0), "z");
    handle.select_all();
    h.tick_until_idle();
    assert_eq!(
        with_area(&h, root, |area| area.cell_text_selection_for_test()),
        Some((0, 1))
    );
    let before_cells = cells();
    let body_before = bodies();
    assert!(handle.delete_table_row(handle.block_id_for_test(TABLE_BLOCK), 1));
    h.tick_until_idle();
    assert_eq!(table_rows(&model, TABLE_BLOCK), 2);
    assert_eq!(
        editing_cell(&h, root),
        None,
        "deleting the active identity leaves TEXT mode"
    );
    assert_eq!(handle.active_cell(), None);
    assert_eq!(
        handle.caret(),
        DocCaret {
            block: 2,
            pos: BytePos(0)
        },
        "nearest following body fallback"
    );
    let survivors = cells();
    for cell in &survivors {
        assert!(
            before_cells.contains(cell),
            "deletion preserves every surviving cell identity/content"
        );
    }
    assert_eq!(bodies(), body_before);
    assert!(handle.undo());
    h.tick_until_idle();
    assert_eq!(
        cells(),
        before_cells,
        "Undo restores the deleted row/column identities and content"
    );
    assert_eq!(editing_cell(&h, root), Some(CellAddr::new(1, 0)));
    assert_eq!(
        handle.active_cell(),
        Some((handle.block_id_for_test(TABLE_BLOCK), CellAddr::new(1, 0)))
    );
    assert_eq!(
        with_area(&h, root, |area| area.cell_text_selection_for_test()),
        Some((0, 1)),
        "Undo restores the native cell selection"
    );
    assert!(handle.redo());
    h.tick_until_idle();
    assert_eq!(cells(), survivors);
    assert_eq!(handle.active_cell(), None);
    assert_eq!(handle.caret().block, 2);
    assert!(handle.undo());
    h.tick_until_idle();
    assert_eq!(cells(), before_cells);
    h.dispatch_event(
        &openapp_platform::input_recipe::TextInput {
            text: "restored".into(),
        }
        .build(),
    );
    h.tick_until_idle();
    assert_eq!(
        cell_text(&model, 1, 0),
        "restored",
        "restored native selection replaces the original cell text"
    );
    assert_eq!(
        bodies(),
        body_before,
        "cell/session history never mutates unrelated body stories"
    );
    assert_eq!(block_count(&model), 3);
}

/// (b) PROVEN-SAFE — `resize_table_row` is geometry-only (a per-row minimum;
/// no cell-address shift), so it is deliberately UNGATED — the row-axis mirror
/// of `resize_table_col_during_edit_is_safe_no_gate`. During a live edit it
/// does NOT change `editing_cell`, the minimum lands in the model, and a
/// post-resize keystroke lands in the RIGHT cell.
#[test]
fn resize_table_row_during_edit_is_safe_no_gate() {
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
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "x";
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
        editing_cell(&h, root),
        Some(CellAddr::new(1, 0)),
        "TEXT mode"
    );

    let rows_before = table_rows(&model, TABLE_BLOCK);
    with_area(&h, root, |a| {
        a.handle()
            .resize_table_row(a.handle().block_id_for_test(TABLE_BLOCK), 0, 64.0)
    });

    assert_eq!(
        table_rows(&model, TABLE_BLOCK),
        rows_before,
        "a row resize shifts no rows"
    );
    assert_eq!(
        model
            .borrow()
            .block(TABLE_BLOCK)
            .as_table()
            .unwrap()
            .row_min_height(0),
        64.0,
        "the minimum landed through the model op (the touch/damage SSOT)"
    );
    assert_eq!(
        editing_cell(&h, root),
        Some(CellAddr::new(1, 0)),
        "resize_table_row leaves editing_cell unchanged (no address shift)"
    );
    // A post-resize keystroke lands in the RIGHT cell (1, 0).
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "y";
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
        cell_text(&model, 1, 0),
        "xy",
        "the in-cell edit still targets (1,0) after a row resize"
    );
}
