//! ══════════════════════════════════════════════════════════════════════════
//! Card K6 — `RichDocAreaHandle::commit_cell_edit` — a sanctioned programmatic
//! exit from the FT-9 refusal (consumer gaps G28/G29 from the CoWriter shadow
//! app). Band-aid-immune behavioral ship-gate driving the REAL widget pipeline
//! (a `RichDocArea` mounted in a `HeadlessHarness`, plus a paged `.paged(true)`
//! arm).
//! ══════════════════════════════════════════════════════════════════════════
//!
//! The consumer case: an async AI reply lands WHILE the user is mid-table-cell
//! edit. Body-only structural mutators + `with_history` REFUSE (FT-9), but
//! "wait forever" is not a contract — the app needs a sanctioned exit. `K6` adds
//!
//!   * `handle.commit_cell_edit() -> bool` — programmatically ends the live
//!     table-cell edit with the SAME semantics as the widget's click-elsewhere
//!     dismissal (`RichDocArea::exit_cell_edit`, the FT-7/GR3 path): cell edits
//!     write into the model LIVE, so exiting loses nothing. It clears the
//!     `editing_cell` SSOT, the CELL-mode `Selection2D`, `editing_table`, and the
//!     cell-buffer AT selection, then requests mounted repaint. Returns `true` if a
//!     live edit was ended, `false` when none was live (no-op). After a `true`
//!     return the mutators + `with_history` work again — that is the point.
//!
//! Witnesses map to the card:
//!   (a) begin a cell edit, type into the cell, `commit_cell_edit()` → `true`;
//!       the typed text is IN the model's table cell; `editing_cell` is `None`;
//!       the parked document caret did not move.
//!   (b) a previously-refused mutator (`insert_rule`) + `with_history` REFUSE
//!       while the edit is live, and SUCCEED after `commit_cell_edit`.
//!   (c) `commit_cell_edit` with no live edit → `false`, nothing changes (the
//!       model version is untouched — the behavioral proxy for "no damage").
//!   (d) parity with the click-elsewhere exit: after `commit_cell_edit` the
//!       CELL-mode selection is cleared, the cell-buffer AT selection is `None`,
//!       and a subsequent keystroke drives the DOCUMENT (not the cell).
//!   (e) PAGED arm: the same flow with `.paged(true)`.
//!
//! ── Why RED at HEAD (right reason, not a proxy) ─────────────────────────────
//! At HEAD `RichDocAreaHandle` has no `commit_cell_edit` method, so this file is
//! COMPILE-RED (the AP#15 source-presence idiom for a not-yet-existing additive
//! API). It greens ONLY when K6 lands `commit_cell_edit` in `rich_doc_area.rs`.
//!
//! ── AP#18 revert-replay ─────────────────────────────────────────────────────
//! Reverting the K6 production diff re-REDs this file (it stops compiling — the
//! `commit_cell_edit` accessor vanishes).
//!
//! ── DO NOT weaken ───────────────────────────────────────────────────────────
//! DO NOT `#[ignore]`, delete, comment out, or invert these assertions. Green
//! them ONLY by landing the K6 production seam in `rich_doc_area.rs`.

#![forbid(unsafe_code)]

use openapp_widget::Styled as _;
use openapp_widgets_testkit::EditorProbeExt as _;
use openapp_widgets_testkit::RichDocProbe as _;
use std::any::Any;
use std::sync::Arc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_grid::engine::Selection2D;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_text::{DocCaret, PageSetup, RichDocModel, RichStyle, SnapshotSource};
use openapp_widget::adapter_handle::{AdapterBackend, AdapterHandle};
use openapp_widget::WidgetApp;
use openapp_widget::{register_action_handler, ActionRequestRouter};
use openapp_widgets::{rich_doc_area_shared, RichDocArea, RichDocAreaHandle};

/// Run-node id band the `RichDocArea` publishes its per-run `TextRun` children in
/// (the reserved `[1<<62, 1<<63)` range — mirrors the FT-5 containment suite).
const RUN_NODE_LO: u64 = 1u64 << 62;
const RUN_NODE_HI: u64 = 1u64 << 63;

#[allow(unused_imports)]
use crate::common;

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};
/// `rich_doc_area::PAD` (content inset) — a click just inside it focuses the
/// widget and lands the caret in the leading paragraph.
const PAD: f32 = 16.0;
/// Block index of the table in the fixtures below (block 0 = leading paragraph,
/// block 2 = trailing paragraph, mirroring the K1 fixture layout).
const TABLE: usize = 1;

// ── mount ─────────────────────────────────────────────────────────────────────

/// Mount `model` (continuous unless `paged`) and return the harness plus a handle
/// sharing its state (grabbed BEFORE the builder moves the area into the app
/// closure) and the root id. In continuous mode a focusing click lands the caret
/// (collapsed) in the leading paragraph; in paged mode entry is via the cell
/// click itself, so the focusing click is skipped (the page card sits lower than
/// the continuous PAD inset).
fn mount_flag(
    model: openapp_text::SharedRichDocModel,
    paged: bool,
) -> (HeadlessHarness<WidgetApp>, RichDocAreaHandle, WidgetId) {
    let base = rich_doc_area_shared(model).font_size(16.0);
    let area = if paged { base.paged(true) } else { base };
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
    if !paged {
        h.click_at(Point::new(PAD + 1.0, PAD + 8.0));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }
    (h, handle, root)
}

fn mount(
    model: openapp_text::SharedRichDocModel,
) -> (HeadlessHarness<WidgetApp>, RichDocAreaHandle, WidgetId) {
    mount_flag(model, false)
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

// ── model fixtures ──────────────────────────────────────────────────────────────

/// Three plain paragraphs — blocks 0/1/2 = "Alpha"/"Bravo"/"Charlie".
fn model_three_paras() -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.push_paragraph("Alpha", RichStyle::plain());
    m.push_paragraph("Bravo", RichStyle::plain());
    m.push_paragraph("Charlie", RichStyle::plain());
    openapp_text::SharedRichDocModel::new(m)
}

/// A model with a `rows`×`cols` `DocBlock::Table` at block 1 (block 0 = leading
/// paragraph, block 2 = trailing paragraph) — the FT-9 cell-edit fixture.
fn model_with_table(rows: u32, cols: u32) -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.insert_table_block(DocCaret::start(), rows, cols);
    openapp_text::SharedRichDocModel::new(m)
}

/// A compact page so the leading paragraph + a small table fit on page 1.
fn compact_setup() -> PageSetup {
    (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(400.0)
        .with_page_height(260.0)
        .with_margin_top(20.0)
        .with_margin_right(20.0)
        .with_margin_bottom(20.0)
        .with_margin_left(20.0)
        .with_column_count(1)
        .with_column_gap(24.0)
}

/// The paged fixture — a table on a compact page (see [`compact_setup`]).
fn model_with_table_paged(rows: u32, cols: u32) -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    assert!(m.set_page_setup(compact_setup()), "page setup accepted");
    m.insert_table_block(DocCaret::start(), rows, cols);
    openapp_text::SharedRichDocModel::new(m)
}

// ── model readers (independent of the seam under test) ──────────────────────────

fn doc_version(model: &openapp_text::SharedRichDocModel) -> u64 {
    model.borrow().version()
}

/// The `\n`-joined flat text of table cell `(row, col)` in the block at `block`.
fn cell_flat_text(
    model: &openapp_text::SharedRichDocModel,
    block: usize,
    row: u32,
    col: u32,
) -> String {
    model
        .borrow()
        .block(block)
        .as_table()
        .expect("table block")
        .cell_or_default(row, col)
        .flat_text()
}

fn editing_cell_is_live(h: &HeadlessHarness<WidgetApp>, root: WidgetId) -> bool {
    with_area(h, root, |a| a.editing_cell_for_test().peek().is_some())
}

/// Capture the existing native body caret and authoritative model revision.
fn native_exit_snapshot(h: &HeadlessHarness<WidgetApp>, root: WidgetId) -> (DocCaret, u64) {
    with_area(h, root, |area| {
        let model = area.model_rc_for_test();
        let version = model.borrow_untracked().version();
        (area.probe().doc_caret(), version)
    })
}

/// Prove synchronous canonical teardown before receiving the normal frame that
/// settles retained compatibility observations. No global signal flush.
fn receive_native_full_exit(
    h: &mut HeadlessHarness<WidgetApp>,
    handle: &RichDocAreaHandle,
    root: WidgetId,
    before: (DocCaret, u64),
) {
    assert_eq!(native_exit_snapshot(h, root), before, "native exit immediately preserves the parked body caret and model version, before any receiving frame");
    assert_eq!(
        handle.active_cell(),
        None,
        "the canonical native cell/grid target ends immediately"
    );
    assert_eq!(
        handle.selection(),
        None,
        "the canonical native text anchor is cleared immediately"
    );
    let text = with_area(h, root, |area| {
        openapp_widget::Widget::accessibility_text(area)
            .expect("immediate native body AX surface")
            .runs
            .into_iter()
            .map(|run| run.text)
            .collect::<String>()
    });
    assert_eq!(text, "\n\n", "the three-block empty-body fixture immediately publishes its two body joins, without the edited cell text");
    let _ = h.tick();
}

/// The row count of the table block — the behavioral witness for `editing_table`
/// tear-down (an Alt+Shift+ArrowDown structure op on a still-`Some` `editing_table`
/// would grow this).
fn table_rows(model: &openapp_text::SharedRichDocModel, block: usize) -> u32 {
    model
        .borrow()
        .block(block)
        .as_table()
        .expect("table block")
        .rows()
}

// ── a11y AT-funnel plumbing (drives the REAL SetTextSelection inbound path) ──────
//
// These mirror the FT-5 cell-edit containment suite: a live cell edit REDIRECTS
// an inbound `Action::SetTextSelection` into the CELL buffer
// (`cell_text_selection`), so the funnel is how a test legitimately DIRTIES
// `cell_text_selection` before asserting `commit_cell_edit` drops it. Test files
// cannot import each other, so the helpers are duplicated here.

/// No-op AT backend — the funnel under test never reads back through it.
struct NoopAtBackend;
impl openapp_widget::AdapterBackendSeal for NoopAtBackend {}
impl AdapterBackend for NoopAtBackend {
    fn update_if_active(&self, _update: openapp_widget::AxTreeUpdate) {}
}

/// Install an AT-thread router + no-op adapter on MAIN; return the router clone
/// the test drives with `at_thread_send`.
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

/// The `RichDocArea` node's per-run `TextRun` child ids. While a cell edit is
/// live the sole published run node IS the cell edit buffer.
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

// ── keyboard / mouse helpers ─────────────────────────────────────────────────────

/// The center of table cell (row, col) in window space, CONTINUOUS mode
/// (block 1 = the table).
fn cell_center(h: &HeadlessHarness<WidgetApp>, root: WidgetId, row: u32, col: u32) -> Point {
    let rect = with_area(h, root, |a| a.table_cell_rect_for_test(TABLE, row, col))
        .expect("table cell rect published");
    Point::new(
        rect.origin.x + rect.size.width / 2.0,
        rect.origin.y + rect.size.height / 2.0,
    )
}

/// The window-space interior of table cell (0, 0) in PAGED mode: col 0 / row 0
/// sit at the table's paged fragment paint origin (col_x[0] == 0, row_top == 0),
/// so the fragment origin IS the cell's top-left. The cell SIZE is
/// presentation-independent, so the continuous `table_cell_rect_for_test` size
/// is reused to land safely inside the cell.
fn paged_cell00(h: &HeadlessHarness<WidgetApp>, root: WidgetId) -> Point {
    let origin = with_area(h, root, |a| {
        a.probe_paged_block_fragments(TABLE)
            .first()
            .map(|f| f.paint_origin)
    })
    .expect("the table has a paged fragment");
    let size = with_area(h, root, |a| a.table_cell_rect_for_test(TABLE, 0, 0))
        .expect("cell size published")
        .size;
    Point::new(origin.x + size.width * 0.4, origin.y + size.height * 0.4)
}

// ══════════════════════════════════════════════════════════════════════════
// (a) COMMIT ENDS THE EDIT — text kept, editing_cell cleared, doc caret parked
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn commit_cell_edit_ends_live_edit_keeps_text_and_parks_document_caret() {
    let model = model_with_table(3, 2);
    let (mut h, handle, root) = mount(model.clone());

    // Enter a live cell edit (TEXT mode) on cell (1,1) and type into it.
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
        let __w606_input_1 = "Zed";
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
    assert!(
        editing_cell_is_live(&h, root),
        "a cell edit is live after click + type"
    );
    // Cell edits write into the model LIVE.
    assert_eq!(
        cell_flat_text(&model, TABLE, 1, 1),
        "Zed",
        "the typed text is in the model's table cell BEFORE commit"
    );
    // The document caret is PARKED (begin_cell_edit did not move it).
    let parked = with_area(&h, root, |a| a.probe().doc_caret());

    // The sanctioned exit ends the live edit.
    let before_exit = native_exit_snapshot(&h, root);
    assert!(
        handle.commit_cell_edit(),
        "commit_cell_edit returns true when a live edit was ended"
    );
    receive_native_full_exit(&mut h, &handle, root, before_exit);

    // The live cell edit is gone.
    assert!(
        !editing_cell_is_live(&h, root),
        "editing_cell is None after commit_cell_edit"
    );
    // Exiting loses nothing — the live-written text stays in the model.
    assert_eq!(
        cell_flat_text(&model, TABLE, 1, 1),
        "Zed",
        "the typed text survives commit_cell_edit (cell edits write live)"
    );
    // The parked document caret did not move.
    assert_eq!(
        with_area(&h, root, |a| a.probe().doc_caret()),
        parked,
        "commit_cell_edit does not move the parked document caret"
    );
}

// ══════════════════════════════════════════════════════════════════════════
// (b) THE POINT — mutators + with_history refuse while live, work after commit
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn commit_cell_edit_reopens_the_refused_mutators_and_with_history() {
    let model = model_with_table(3, 2);
    let (mut h, handle, root) = mount(model.clone());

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
    assert!(editing_cell_is_live(&h, root), "cell edit is live");

    // While the edit is live the FT-9 refusal holds (the default — unchanged).
    assert_eq!(
        handle.insert_rule(),
        None,
        "insert_rule REFUSES while the cell edit is live"
    );
    assert!(
        handle
            .with_history(SnapshotSource::Structural, |_m| ())
            .is_none(),
        "with_history REFUSES while the cell edit is live"
    );

    // The sanctioned exit.
    assert!(handle.commit_cell_edit(), "commit_cell_edit ends the edit");

    // Now the same ops work again — that is the whole point.
    assert!(
        handle.insert_rule().is_some(),
        "insert_rule SUCCEEDS after commit_cell_edit"
    );
    let n = handle.with_history(SnapshotSource::Structural, |m| m.block_count());
    assert!(
        n.is_some(),
        "with_history SUCCEEDS after commit_cell_edit (returns Some)"
    );
}

// ══════════════════════════════════════════════════════════════════════════
// (c) NO LIVE EDIT — commit returns false and changes nothing
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn commit_cell_edit_is_a_false_noop_when_no_edit_is_live() {
    let model = model_three_paras();
    let (_h, handle, root) = mount(model.clone());

    assert!(
        !editing_cell_is_live(&_h, root),
        "precondition: no cell edit is live"
    );
    let v_before = doc_version(&model);

    assert!(
        !handle.commit_cell_edit(),
        "commit_cell_edit returns false when no edit was live"
    );

    // Nothing changed — the model version is untouched (the behavioral proxy for
    // "no damage / no mutation").
    assert_eq!(
        doc_version(&model),
        v_before,
        "the document version is untouched by a no-op commit_cell_edit"
    );
    assert!(
        !editing_cell_is_live(&_h, root),
        "still no cell edit live after the no-op"
    );
}

// ══════════════════════════════════════════════════════════════════════════
// (d) PARITY WITH exit_cell_edit — CELL selection cleared, keystrokes hit the doc
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn commit_cell_edit_matches_click_elsewhere_exit_state_and_routes_to_document() {
    let model = model_with_table(3, 2);
    let (mut h, handle, root) = mount(model.clone());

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
        let __w606_input_1 = "AA";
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
    assert!(editing_cell_is_live(&h, root), "cell edit is live");

    let before_exit = native_exit_snapshot(&h, root);
    assert!(handle.commit_cell_edit(), "commit_cell_edit ends the edit");
    receive_native_full_exit(&mut h, &handle, root, before_exit);

    // Same tear-down state as the FT-7/GR3 `exit_cell_edit` (full exit, NOT the
    // Esc-to-CELL-mode path): the editing_cell SSOT, the CELL-mode selection, and
    // the cell-buffer AT selection are all cleared.
    assert!(
        !editing_cell_is_live(&h, root),
        "editing_cell None (parity with exit_cell_edit)"
    );
    assert_eq!(
        with_area(&h, root, |a| a.cell_selection_for_test()),
        Selection2D::default(),
        "the CELL-mode selection is cleared to default (full exit, not Esc-to-cell)"
    );
    assert_eq!(
        with_area(&h, root, |a| a.cell_text_selection_for_test()),
        None,
        "the cell-buffer AT selection is dropped"
    );

    // Behavioral parity: the next keystroke drives the DOCUMENT, not the cell.
    let cell_before = cell_flat_text(&model, TABLE, 1, 1);
    let doc_block0_before = model.borrow().block_flat_text(0);
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "Q";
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
        cell_flat_text(&model, TABLE, 1, 1),
        cell_before,
        "the cell did NOT grow — typing no longer routes into the cell"
    );
    assert_ne!(
        model.borrow().block_flat_text(0),
        doc_block0_before,
        "the keystroke landed in the DOCUMENT (block 0, the parked-caret paragraph)"
    );
    assert!(
        model.borrow().block_flat_text(0).contains('Q'),
        "the document's parked-caret paragraph gained the typed 'Q'"
    );
}

// ══════════════════════════════════════════════════════════════════════════
// (e) PAGED ARM — the same flow with .paged(true)
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn commit_cell_edit_ends_the_edit_in_paged_mode() {
    let model = model_with_table_paged(2, 2);
    let (mut h, handle, root) = mount_flag(model.clone(), true);
    assert!(
        with_area(&h, root, |a| a.presentation_is_paged_for_test()),
        "the area is in paged mode"
    );

    // Enter a live cell edit on the paged table's cell (0,0) + type into it.
    let target = paged_cell00(&h, root);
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
        let __w606_input_1 = "Pg";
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
    assert!(
        editing_cell_is_live(&h, root),
        "a cell edit is live in paged mode after click + type"
    );
    assert_eq!(
        cell_flat_text(&model, TABLE, 0, 0),
        "Pg",
        "the typed text is in the model's table cell (paged)"
    );

    // While live, the FT-9 refusal holds in paged mode too.
    assert_eq!(
        handle.insert_rule(),
        None,
        "insert_rule REFUSES during the live paged cell edit"
    );

    // The sanctioned exit behaves identically in paged mode.
    let before_exit = native_exit_snapshot(&h, root);
    assert!(
        handle.commit_cell_edit(),
        "commit_cell_edit returns true in paged mode"
    );
    receive_native_full_exit(&mut h, &handle, root, before_exit);
    assert!(
        !editing_cell_is_live(&h, root),
        "editing_cell is None after commit_cell_edit (paged)"
    );
    assert_eq!(
        cell_flat_text(&model, TABLE, 0, 0),
        "Pg",
        "the typed text survives commit_cell_edit in paged mode"
    );
    assert!(
        handle.insert_rule().is_some(),
        "insert_rule SUCCEEDS after commit_cell_edit (paged)"
    );
}

// ══════════════════════════════════════════════════════════════════════════
// (f) TEAR-DOWN RIGOR — editing_table is cleared (structure affordance disarmed)
// ══════════════════════════════════════════════════════════════════════════
//
// The card's central claim is "byte-identical tear-down" — but a tear-down that
// clears ONLY `editing_cell` leaves `editing_table = Some`, parking the widget in
// CELL mode: paint renders a cell-selection outline and Alt+Shift+Arrow runs the
// DocTable STRUCTURE ops keyed off `editing_table`. Arm (a)/(d) never observe
// `editing_table` (text routing keys off `editing_cell`), so this arm pins it
// BEHAVIORALLY: after commit the CELL-mode structure affordance
// (`editing_table` Some + `editing_cell` None) must be DISARMED, so an
// Alt+Shift+ArrowDown inserts NO row. A band-aid that leaves `editing_table` Some
// would insert one (RED).

#[test]
fn commit_cell_edit_clears_editing_table_so_no_structure_op_fires() {
    let model = model_with_table(3, 2);
    let (mut h, handle, root) = mount(model.clone());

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
    assert!(editing_cell_is_live(&h, root), "a cell edit is live");
    assert_eq!(table_rows(&model, TABLE), 3, "the table starts with 3 rows");

    let before_exit = native_exit_snapshot(&h, root);
    assert!(handle.commit_cell_edit(), "commit_cell_edit ends the edit");
    receive_native_full_exit(&mut h, &handle, root, before_exit);
    assert!(
        !editing_cell_is_live(&h, root),
        "editing_cell is None after commit"
    );

    // CONTROL: the affordance is genuinely live in CELL mode — proven by arm (h),
    // which sees the SAME chord clear a non-default selection. Here it must NOT
    // fire, because `editing_table` was cleared.
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = Key::ArrowDown;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let key: Key = __w606_input_1;
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::NONE.with_alt(true).with_shift(true),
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
    assert_eq!(
        table_rows(&model, TABLE),
        3,
        "no row was inserted — editing_table was cleared, so the CELL-mode \
         DocTable structure affordance is disarmed after commit_cell_edit \
         (a tear-down clearing only editing_cell would insert a row here)"
    );
}

// ══════════════════════════════════════════════════════════════════════════
// (g) TEAR-DOWN RIGOR — the cell-buffer AT selection is dropped (dirtied first)
// ══════════════════════════════════════════════════════════════════════════
//
// `begin_cell_edit` already sets `cell_text_selection = None`, and no text arm
// dirties it — so arm (d)'s "== None after commit" is VACUOUS. This arm first
// DIRTIES `cell_text_selection` to `Some` through the REAL a11y funnel (the
// A11Y-2 redirect: while a cell edit is live an inbound `SetTextSelection`
// selects WITHIN the cell buffer), THEN asserts commit drops it. A band-aid that
// leaves `cell_text_selection` untouched stays `Some` (RED).

#[test]
fn commit_cell_edit_drops_the_at_dirtied_cell_text_selection() {
    let model = model_with_table(3, 2);
    let (mut h, handle, root) = mount(model.clone());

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
    assert!(editing_cell_is_live(&h, root), "a cell edit is live");

    // DIRTY cell_text_selection through the REAL inbound a11y path: while the edit
    // is live the sole published run node IS the cell edit buffer, so an inbound
    // SetTextSelection selects chars 1..3 ("el") WITHIN it.
    let tree = full_tree(&h);
    let runs = richdoc_run_ids(&tree);
    assert_eq!(runs.len(), 1, "one published run = the live cell buffer");
    let run0 = runs[0];
    let router = install_at(&mut h);
    router.at_thread_send(set_text_selection_req(run0, (run0, 1), (run0, 3)));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        with_area(&h, root, |a| a.cell_text_selection_for_test()),
        Some((1, 3)),
        "precondition: the AT funnel dirtied cell_text_selection to Some((1, 3))"
    );

    let before_exit = native_exit_snapshot(&h, root);
    assert!(handle.commit_cell_edit(), "commit_cell_edit ends the edit");
    receive_native_full_exit(&mut h, &handle, root, before_exit);

    // The tear-down must DROP the cell-buffer AT selection (not merely clear
    // editing_cell) — it was Some((1, 3)) an instant ago.
    assert_eq!(
        with_area(&h, root, |a| a.cell_text_selection_for_test()),
        None,
        "commit_cell_edit clears the cell-buffer AT selection (was Some before)"
    );
}

// ══════════════════════════════════════════════════════════════════════════
// (h) TEAR-DOWN RIGOR — CELL-mode selection cleared; the editing_table-only guard
// ══════════════════════════════════════════════════════════════════════════
//
// `begin_cell_edit` sets `cell_selection = default`, and no text arm dirties it —
// so arm (d)'s "== default after commit" is VACUOUS. This arm reaches CELL mode
// (Esc from TEXT mode: `editing_cell` None, `editing_table` Some, `cell_selection`
// now COVERS the cell — non-default), which ALSO exercises `commit_cell_edit`'s
// `editing_cell`-None / `editing_table`-Some guard branch that no other arm
// reaches. A band-aid clearing only `editing_cell` leaves `cell_selection`
// non-default (RED).

#[test]
fn commit_cell_edit_clears_cell_selection_entered_via_cell_mode() {
    let model = model_with_table(3, 2);
    let (mut h, handle, root) = mount(model.clone());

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
        let __w606_input_1 = "AA";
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
    assert!(
        editing_cell_is_live(&h, root),
        "TEXT mode: editing_cell is live"
    );

    // Esc → CELL mode: editing_cell None, editing_table STILL Some, cell_selection
    // set to cover the just-edited cell.
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Escape,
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
    };
    assert!(
        !editing_cell_is_live(&h, root),
        "Esc left TEXT mode (editing_cell None)"
    );
    assert_ne!(
        with_area(&h, root, |a| a.cell_selection_for_test()),
        Selection2D::default(),
        "precondition: CELL mode set a NON-default cell_selection covering the cell"
    );

    // commit_cell_edit reaches the editing_cell-None / editing_table-Some guard
    // branch and STILL ends the session (returns true — an edit was in progress).
    assert!(
        handle.commit_cell_edit(),
        "commit_cell_edit returns true from CELL mode (editing_table still Some)"
    );
    assert_eq!(
        with_area(&h, root, |a| a.cell_selection_for_test()),
        Selection2D::default(),
        "commit_cell_edit cleared the CELL-mode selection to default (was non-default)"
    );

    // editing_table cleared too — the structure affordance is disarmed. (CONTROL
    // for arm (f): the SAME chord DID fire a moment ago in CELL mode.)
    let rows_before = table_rows(&model, TABLE);
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = Key::ArrowDown;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let key: Key = __w606_input_1;
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::NONE.with_alt(true).with_shift(true),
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
    assert_eq!(
        table_rows(&model, TABLE),
        rows_before,
        "no row inserted — the CELL-mode commit cleared editing_table too"
    );
}
