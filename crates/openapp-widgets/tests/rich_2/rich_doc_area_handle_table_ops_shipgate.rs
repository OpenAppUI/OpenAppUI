//! ══════════════════════════════════════════════════════════════════════════
//! Card K8 — the six `RichDocAreaHandle` table-structure-op MIRRORS (consumer
//! gaps G28/G29 from the CoWriter shadow app). Band-aid-immune behavioral
//! ship-gate driving the REAL widget pipeline (a `RichDocArea` mounted in a
//! `HeadlessHarness`, plus a `.paged(true)` arm).
//! ══════════════════════════════════════════════════════════════════════════
//!
//! The gap: the widget-tier table ops (`RichDocArea::insert_table_row` et al.)
//! are `with_area`-only — a `'static` app closure (a context-menu row action, the
//! consumer's "right-click cell → Insert/Remove Row/Column" flow) cannot reach
//! them. K8 surfaces six handle mirrors, each routed through the handle's
//! record()/commit() machinery = ONE undo step + version bump + full_damage:
//!
//!   * `insert_table_row(block, at) -> bool`
//!   * `insert_table_col(block, at) -> bool`
//!   * `delete_table_row(block, row) -> bool`
//!   * `delete_table_col(block, col) -> bool`
//!   * `resize_table_col(block, col, width) -> bool`
//!   * `resize_table_row(block, row, min_height) -> bool`
//!
//! Witnesses map to the card:
//!   (a) each of the six ops mutates the table as specified + records EXACTLY ONE
//!       undo entry + `handle.undo()` restores the pre-op table;
//!   (b) repaint parity: post-op the widget-visible state reflects the change —
//!       `version_signal` fires AND a widget-visible geometry probe
//!       (`table_cell_rect_for_test`) updates;
//!   (c) stable cell identities admit same-table insertion/deletion: insertion
//!       preserves the live story, active-cell deletion exits to body, and Undo
//!       restores its original row/column identity and session. Operations on
//!       another table preserve the active story. Resizes remain admitted.
//!   (d) hardened-input matrix: a non-table block, an OOB row/col, and a
//!       non-finite width/min_height all return `false`, version-silent, no undo
//!       entry, NO panic;
//!   (e) PAGED arm: a structural op with `.paged(true)` refragments the carve;
//!   (f) the (c) fixture is a genuine TWO-table document.
//!
//! ── Why RED at HEAD (right reason, not a proxy) ─────────────────────────────
//! At HEAD `RichDocAreaHandle` has none of the six methods, so this file is
//! COMPILE-RED (the AP#15 source-presence idiom for a not-yet-existing additive
//! API). It greens ONLY when K8 lands the mirrors in `rich_doc_area.rs`.
//!
//! ── AP#18 revert-replay ─────────────────────────────────────────────────────
//! Reverting the K8 production diff re-REDs this file (it stops compiling — the
//! six methods vanish).
//!
//! ── DO NOT weaken ───────────────────────────────────────────────────────────
//! Preserve the behavioral obligations and use the shared handle doors. The
//! approved stable-identity contract supersedes the old numeric-address FT-9
//! refusal premise; insertion, deletion, history and cross-table coverage stay.

#![forbid(unsafe_code)]

use openapp_widget::Styled as _;
use std::any::Any;
use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::{guarded_effect, SignalRuntime};
use openapp_text::{DocCaret, PageSetup, RichDocModel};
use openapp_widget::WidgetApp;
use openapp_widgets::{rich_doc_area_shared, RichDocArea, RichDocAreaHandle};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock};

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};
/// `rich_doc_area::PAD` (content inset) — a click just inside it focuses the
/// widget and lands the caret in the leading paragraph.
const PAD: f32 = 16.0;
/// Block index of the (first) table in the fixtures below (block 0 = leading
/// paragraph, block 2 = trailing paragraph).
const TABLE: usize = 1;
/// Block index of the SECOND table in the two-table fixture.
const TABLE_B: usize = 3;

// ── mount ─────────────────────────────────────────────────────────────────────

/// Mount `model` (continuous unless `paged`) and return the harness plus a handle
/// sharing its state (grabbed BEFORE the builder moves the area into the app
/// closure) and the root id. In continuous mode a focusing click lands the caret
/// (collapsed) in the leading paragraph.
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
        h.click_at(openapp_geo::space::Point::new(PAD + 1.0, PAD + 8.0));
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

/// A model with a `rows`×`cols` `DocBlock::Table` at block 1 (block 0 = leading
/// paragraph, block 2 = trailing paragraph).
fn model_with_table(rows: u32, cols: u32) -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.insert_table_block(DocCaret::start(), rows, cols);
    openapp_text::SharedRichDocModel::new(m)
}

/// A genuine TWO-table document: tables at block 1 and block 3 (blocks 0/2/4 are
/// paragraphs). Witness (f) fixture for the same-table gate (c).
fn model_two_tables(rows: u32, cols: u32) -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    // First table after the leading paragraph → block 1, trailing paragraph @ 2.
    m.insert_table_block(DocCaret::start(), rows, cols);
    // Second table after that trailing paragraph → block 3, trailing para @ 4.
    m.insert_table_after_block(2, rows, cols);
    let model = openapp_text::SharedRichDocModel::new(m);
    assert!(
        model.borrow().block(TABLE).as_table().is_some(),
        "fixture: block 1 is a table"
    );
    assert!(
        model.borrow().block(TABLE_B).as_table().is_some(),
        "fixture: block 3 is a table"
    );
    model
}

/// A compact page so a small table + paragraph fit page 1 (and a tall table
/// clearly spills onto more pages).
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

// ── model readers (independent of the seam under test) ──────────────────────────

fn doc_version(model: &openapp_text::SharedRichDocModel) -> u64 {
    model.borrow().version()
}

fn table_rows(model: &openapp_text::SharedRichDocModel, block: usize) -> u32 {
    model
        .borrow()
        .block(block)
        .as_table()
        .expect("table")
        .rows()
}

fn table_cols(model: &openapp_text::SharedRichDocModel, block: usize) -> u32 {
    model
        .borrow()
        .block(block)
        .as_table()
        .expect("table")
        .cols()
}

fn col_width(model: &openapp_text::SharedRichDocModel, block: usize, col: u32) -> f32 {
    model
        .borrow()
        .block(block)
        .as_table()
        .expect("table")
        .col_width(col)
}

fn row_min_height(model: &openapp_text::SharedRichDocModel, block: usize, row: u32) -> f32 {
    model
        .borrow()
        .block(block)
        .as_table()
        .expect("table")
        .row_min_height(row)
}

fn undo_len(h: &HeadlessHarness<WidgetApp>, root: WidgetId) -> usize {
    with_area(h, root, |a| a.undo_len_for_test())
}

// ── cell-edit entry (drives the REAL live-edit state the FT-9 gate reads) ────────

/// The center of table cell (row, col) in window space, CONTINUOUS mode.
fn cell_center(
    h: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
    block: usize,
    row: u32,
    col: u32,
) -> Point {
    let rect = with_area(h, root, |a| a.table_cell_rect_for_test(block, row, col))
        .expect("table cell rect published");
    openapp_geo::space::Point::new(
        rect.origin.x + rect.size.width / 2.0,
        rect.origin.y + rect.size.height / 2.0,
    )
}

fn editing_cell_is_live(h: &HeadlessHarness<WidgetApp>, root: WidgetId) -> bool {
    with_area(h, root, |a| a.editing_cell_for_test().peek().is_some())
}

/// Enter a live TEXT-mode cell edit on `(block, row, col)`.
fn enter_cell_edit(
    h: &mut HeadlessHarness<WidgetApp>,
    root: WidgetId,
    block: usize,
    row: u32,
    col: u32,
) {
    let target = cell_center(h, root, block, row, col);
    {
        let __w606_input_0 = &mut *h;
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
    assert!(
        editing_cell_is_live(h, root),
        "a cell edit is live after clicking cell ({block},{row},{col})"
    );
}

// ══════════════════════════════════════════════════════════════════════════
// (a) EACH OP MUTATES + EXACTLY ONE UNDO ENTRY + undo restores the pre-op table
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn insert_table_row_mutates_one_undo_step_and_undo_restores() {
    let model = model_with_table(2, 2);
    let (mut h, handle, root) = mount(model.clone());
    let undo_before = undo_len(&h, root);
    assert_eq!(table_rows(&model, TABLE), 2, "precondition: 2 rows");

    assert!(
        handle.insert_table_row(handle.block_id_for_test(TABLE), 2),
        "append a bottom row"
    );
    assert_eq!(table_rows(&model, TABLE), 3, "the table grew a row");
    assert_eq!(
        undo_len(&h, root) - undo_before,
        1,
        "exactly ONE undo entry"
    );

    assert!(handle.undo(), "one undo step applied");
    assert_eq!(
        table_rows(&model, TABLE),
        2,
        "undo restored the pre-op rows"
    );
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

#[test]
fn insert_table_col_mutates_one_undo_step_and_undo_restores() {
    let model = model_with_table(2, 2);
    let (mut h, handle, root) = mount(model.clone());
    let undo_before = undo_len(&h, root);
    assert_eq!(table_cols(&model, TABLE), 2, "precondition: 2 cols");

    assert!(
        handle.insert_table_col(handle.block_id_for_test(TABLE), 2),
        "append a right column"
    );
    assert_eq!(table_cols(&model, TABLE), 3, "the table grew a column");
    assert_eq!(
        undo_len(&h, root) - undo_before,
        1,
        "exactly ONE undo entry"
    );

    assert!(handle.undo(), "one undo step applied");
    assert_eq!(
        table_cols(&model, TABLE),
        2,
        "undo restored the pre-op cols"
    );
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

#[test]
fn delete_table_row_mutates_one_undo_step_and_undo_restores() {
    let model = model_with_table(3, 2);
    let (mut h, handle, root) = mount(model.clone());
    let undo_before = undo_len(&h, root);
    assert_eq!(table_rows(&model, TABLE), 3, "precondition: 3 rows");

    assert!(
        handle.delete_table_row(handle.block_id_for_test(TABLE), 1),
        "delete the middle row"
    );
    assert_eq!(table_rows(&model, TABLE), 2, "the table lost a row");
    assert_eq!(
        undo_len(&h, root) - undo_before,
        1,
        "exactly ONE undo entry"
    );

    assert!(handle.undo(), "one undo step applied");
    assert_eq!(
        table_rows(&model, TABLE),
        3,
        "undo restored the pre-op rows"
    );
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

#[test]
fn delete_table_col_mutates_one_undo_step_and_undo_restores() {
    let model = model_with_table(2, 3);
    let (mut h, handle, root) = mount(model.clone());
    let undo_before = undo_len(&h, root);
    assert_eq!(table_cols(&model, TABLE), 3, "precondition: 3 cols");

    assert!(
        handle.delete_table_col(handle.block_id_for_test(TABLE), 1),
        "delete the middle column"
    );
    assert_eq!(table_cols(&model, TABLE), 2, "the table lost a column");
    assert_eq!(
        undo_len(&h, root) - undo_before,
        1,
        "exactly ONE undo entry"
    );

    assert!(handle.undo(), "one undo step applied");
    assert_eq!(
        table_cols(&model, TABLE),
        3,
        "undo restored the pre-op cols"
    );
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

#[test]
fn resize_table_col_mutates_one_undo_step_and_undo_restores() {
    let model = model_with_table(2, 3);
    let (mut h, handle, root) = mount(model.clone());
    let undo_before = undo_len(&h, root);
    let w0 = col_width(&model, TABLE, 0);

    // A genuine change (neighbor-scaled): grow column 0 well past its seed.
    assert!(
        handle.resize_table_col(handle.block_id_for_test(TABLE), 0, w0 + 40.0),
        "resize applied a real width change"
    );
    let w1 = col_width(&model, TABLE, 0);
    assert_ne!(w1, w0, "column 0's weight actually changed");
    assert_eq!(
        undo_len(&h, root) - undo_before,
        1,
        "exactly ONE undo entry"
    );

    assert!(handle.undo(), "one undo step applied");
    assert_eq!(
        col_width(&model, TABLE, 0),
        w0,
        "undo restored the pre-op column weight"
    );
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

#[test]
fn resize_table_row_mutates_one_undo_step_and_undo_restores() {
    let model = model_with_table(2, 3);
    let (mut h, handle, root) = mount(model.clone());
    let undo_before = undo_len(&h, root);
    assert_eq!(
        row_min_height(&model, TABLE, 1),
        0.0,
        "precondition: row 1 content-sized"
    );

    assert!(
        handle.resize_table_row(handle.block_id_for_test(TABLE), 1, 48.0),
        "resize applied a real min-height"
    );
    assert_eq!(
        row_min_height(&model, TABLE, 1),
        48.0,
        "row 1's minimum height was set"
    );
    assert_eq!(
        undo_len(&h, root) - undo_before,
        1,
        "exactly ONE undo entry"
    );

    assert!(handle.undo(), "one undo step applied");
    assert_eq!(
        row_min_height(&model, TABLE, 1),
        0.0,
        "undo restored the pre-op row minimum"
    );
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

/// The CONDITIONAL-COMMIT contract's no-change branch: a resize that leaves
/// the model at its current value (same-value target, or the model's own
/// single-column no-op) returns `false`, stays version-silent, and records
/// NO undo entry. Without this arm a regression that dropped the
/// version-equality guard (always snapshot) would mint a phantom undo step
/// on a no-op divider drag and still pass every other test.
#[test]
fn resize_no_change_is_version_silent_with_no_undo_entry() {
    let model = model_with_table(2, 3);
    let (mut h, handle, root) = mount(model.clone());

    // Establish real values first (each a genuine change = one undo entry).
    assert!(handle.resize_table_col(
        handle.block_id_for_test(TABLE),
        0,
        col_width(&model, TABLE, 0) + 40.0
    ));
    assert!(handle.resize_table_row(handle.block_id_for_test(TABLE), 1, 48.0));
    let undo_before = undo_len(&h, root);
    let v_before = doc_version(&model);

    // Same-value column resize: the model is already at exactly this width.
    let w_now = col_width(&model, TABLE, 0);
    assert!(
        !handle.resize_table_col(handle.block_id_for_test(TABLE), 0, w_now),
        "same-value col resize reports no change"
    );
    // Same-value row resize: the min-height is already 48.0.
    assert!(
        !handle.resize_table_row(handle.block_id_for_test(TABLE), 1, 48.0),
        "same-value row resize reports no change"
    );
    assert_eq!(
        doc_version(&model),
        v_before,
        "no-change resizes are version-silent"
    );
    assert_eq!(
        undo_len(&h, root),
        undo_before,
        "no-change resizes record NO undo entry"
    );
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

/// The model's own single-column no-op (`resize_col` has no neighbor to
/// trade with, rich_doc.rs) surfaces at the handle as the same honest
/// `false` / version-silent / no-undo contract.
#[test]
fn resize_single_column_table_is_a_no_op() {
    let model = model_with_table(2, 1);
    let (h, handle, root) = mount(model.clone());
    let undo_before = undo_len(&h, root);
    let v_before = doc_version(&model);
    let w0 = col_width(&model, TABLE, 0);

    assert!(
        !handle.resize_table_col(handle.block_id_for_test(TABLE), 0, w0 + 40.0),
        "single-column resize is the model's no-op"
    );
    assert_eq!(
        col_width(&model, TABLE, 0),
        w0,
        "the lone column is untouched"
    );
    assert_eq!(doc_version(&model), v_before, "version-silent");
    assert_eq!(undo_len(&h, root), undo_before, "no undo entry");
}

// ══════════════════════════════════════════════════════════════════════════
// (b) REPAINT PARITY — version_signal fires AND a widget-visible geometry probe
//     reflects the change
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn structural_op_fires_version_and_updates_widget_geometry() {
    on_main(|| {
        let model = model_with_table(2, 2);
        let (h, handle, root) = mount(model.clone());

        // A NEW bottom-row cell has no published geometry BEFORE the op.
        assert!(
            with_area(&h, root, |a| a.table_cell_rect_for_test(TABLE, 2, 0)).is_none(),
            "row 2 has no cell rect before the insert (2-row table)"
        );

        // Subscribe to the SAME version counter the widget's layout binds to.
        let ver = handle.version_signal();
        let fires = Rc::new(Cell::new(0_u32));
        let fires_c = Rc::clone(&fires);
        let _sub = guarded_effect(move || {
            let _ = ver.get();
            fires_c.set(fires_c.get() + 1);
        });
        SignalRuntime::flush();
        let base = fires.get();

        assert!(
            handle.insert_table_row(handle.block_id_for_test(TABLE), 2),
            "append a bottom row"
        );
        SignalRuntime::flush();

        assert!(
            fires.get() > base,
            "version_signal fired after the committed structure op (repaint parity)"
        );
        // The widget-visible geometry now includes the new row's cell.
        assert!(
            with_area(&h, root, |a| a.table_cell_rect_for_test(TABLE, 2, 0)).is_some(),
            "the new row's cell rect is published post-op (widget-visible)"
        );
    });
}

// ══════════════════════════════════════════════════════════════════════════
// (c)/(f) STABLE CELL SESSION — same-table edits reconcile by row/column ID;
//         operations on another table preserve the active story
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn stable_cell_identity_admits_same_table_and_other_table_ops() {
    let model = model_two_tables(2, 2);
    let (mut h, handle, root) = mount(model.clone());

    // Go live in a cell of table A (block 1).
    enter_cell_edit(&mut h, root, TABLE, 0, 0);
    let undo_before = undo_len(&h, root);
    let identity = {
        let m = model.borrow_untracked();
        let t = m.block(TABLE).as_table().unwrap();
        (t.row_id(0).unwrap(), t.col_id(0).unwrap())
    };
    for op in 0..4 {
        let version_before = doc_version(&model);
        let changed = match op {
            0 => handle.insert_table_row(handle.block_id_for_test(TABLE), 0),
            1 => handle.delete_table_row(handle.block_id_for_test(TABLE), 0),
            2 => handle.insert_table_col(handle.block_id_for_test(TABLE), 0),
            _ => handle.delete_table_col(handle.block_id_for_test(TABLE), 0),
        };
        assert!(
            changed,
            "stable addressing admits same-table structure op {op}"
        );
        h.tick_until_idle();
        assert!(doc_version(&model) > version_before);
        assert_eq!(
            undo_len(&h, root),
            undo_before + 1,
            "exactly one structural undo step"
        );
        let expected = match op {
            0 => Some((
                handle.block_id_for_test(TABLE),
                openapp_model::CellAddr::new(1, 0),
            )),
            2 => Some((
                handle.block_id_for_test(TABLE),
                openapp_model::CellAddr::new(0, 1),
            )),
            _ => None,
        };
        assert_eq!(handle.active_cell(), expected);
        assert_eq!(
            table_rows(&model, TABLE),
            if op == 0 {
                3
            } else if op == 1 {
                1
            } else {
                2
            }
        );
        assert_eq!(
            table_cols(&model, TABLE),
            if op == 2 {
                3
            } else if op == 3 {
                1
            } else {
                2
            }
        );
        if let Some((_, cell)) = expected {
            let m = model.borrow_untracked();
            let t = m.block(TABLE).as_table().unwrap();
            assert_eq!(
                (t.row_id(cell.row).unwrap(), t.col_id(cell.col).unwrap()),
                identity,
                "insertion moves the numeric position while preserving the editing identity"
            );
        } else {
            assert_eq!(
                handle.caret().block,
                2,
                "active-cell deletion exits to the following body paragraph"
            );
        }
        assert!(handle.undo());
        h.tick_until_idle();
        assert_eq!(
            handle.active_cell(),
            Some((
                handle.block_id_for_test(TABLE),
                openapp_model::CellAddr::new(0, 0)
            ))
        );
        assert_eq!(
            (table_rows(&model, TABLE), table_cols(&model, TABLE)),
            (2, 2)
        );
        let m = model.borrow_untracked();
        let t = m.block(TABLE).as_table().unwrap();
        assert_eq!(
            (t.row_id(0).unwrap(), t.col_id(0).unwrap()),
            identity,
            "Undo restores original cell identity and session"
        );
        assert_eq!(undo_len(&h, root), undo_before);
    }

    // PROCEEDS on the OTHER table (block 3) even while A is live-edited.
    assert!(
        handle.insert_table_row(handle.block_id_for_test(TABLE_B), 2),
        "insert PROCEEDS on the un-edited table B"
    );
    assert_eq!(table_rows(&model, TABLE_B), 3, "table B grew a row");
    assert_eq!(
        undo_len(&h, root) - undo_before,
        1,
        "the proceeding op recorded exactly one undo entry"
    );
    // Table A is still the live-edited one, untouched.
    assert!(editing_cell_is_live(&h, root), "the cell edit stays live");
    assert_eq!(table_rows(&model, TABLE), 2, "table A still untouched");
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

#[test]
fn resize_ops_are_ungated_during_a_live_cell_edit() {
    // Mirrors the widget's `resize_table_col_during_edit_is_safe_no_gate`: a
    // resize perturbs NO cell address, so it PROCEEDS during a live edit of the
    // SAME table.
    let model = model_with_table(2, 3);
    let (mut h, handle, root) = mount(model.clone());
    enter_cell_edit(&mut h, root, TABLE, 0, 0);

    let w0 = col_width(&model, TABLE, 0);
    assert!(
        handle.resize_table_col(handle.block_id_for_test(TABLE), 0, w0 + 40.0),
        "col resize PROCEEDS during a live edit of the same table"
    );
    assert_ne!(col_width(&model, TABLE, 0), w0, "the resize landed");

    assert!(
        handle.resize_table_row(handle.block_id_for_test(TABLE), 1, 50.0),
        "row resize PROCEEDS during a live edit of the same table"
    );
    assert_eq!(row_min_height(&model, TABLE, 1), 50.0, "the resize landed");

    assert!(
        editing_cell_is_live(&h, root),
        "the cell edit is undisturbed by the ungated resize"
    );
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

// ══════════════════════════════════════════════════════════════════════════
// (d) HARDENED-INPUT MATRIX — non-table block / OOB / non-finite → false,
//     version-silent, no undo entry, NO panic
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn hardened_inputs_are_false_version_silent_and_record_no_undo() {
    let model = model_with_table(2, 2);
    let (h, handle, root) = mount(model.clone());
    let undo_before = undo_len(&h, root);
    let v_before = doc_version(&model);

    // Block 0 is a PARAGRAPH, not a table.
    assert!(
        !handle.insert_table_row(handle.block_id_for_test(0), 0),
        "insert row on non-table block"
    );
    assert!(
        !handle.insert_table_col(handle.block_id_for_test(0), 0),
        "insert col on non-table block"
    );
    assert!(
        !handle.delete_table_row(handle.block_id_for_test(0), 0),
        "delete row on non-table block"
    );
    assert!(
        !handle.delete_table_col(handle.block_id_for_test(0), 0),
        "delete col on non-table block"
    );
    assert!(
        !handle.resize_table_col(handle.block_id_for_test(0), 0, 80.0),
        "resize col on non-table block"
    );
    assert!(
        !handle.resize_table_row(handle.block_id_for_test(0), 0, 40.0),
        "resize row on non-table block"
    );

    // A wildly out-of-range BLOCK index must not panic.
    assert!(
        !handle.insert_table_row(handle.block_id_for_test(999), 0),
        "insert row on OOB block index"
    );
    assert!(
        !handle.resize_table_col(handle.block_id_for_test(999), 0, 80.0),
        "resize col on OOB block index"
    );

    // OOB row/col targets on a real table.
    assert!(
        !handle.insert_table_row(handle.block_id_for_test(TABLE), 99),
        "insert row past the append slot (at > rows)"
    );
    assert!(
        !handle.insert_table_col(handle.block_id_for_test(TABLE), 99),
        "insert col past the append slot (at > cols)"
    );
    assert!(
        !handle.delete_table_row(handle.block_id_for_test(TABLE), 99),
        "delete row out of range"
    );
    assert!(
        !handle.delete_table_col(handle.block_id_for_test(TABLE), 99),
        "delete col out of range"
    );
    assert!(
        !handle.resize_table_col(handle.block_id_for_test(TABLE), 99, 80.0),
        "resize col out of range"
    );
    assert!(
        !handle.resize_table_row(handle.block_id_for_test(TABLE), 99, 40.0),
        "resize row out of range"
    );

    // Non-finite width / min-height.
    assert!(
        !handle.resize_table_col(handle.block_id_for_test(TABLE), 0, f32::NAN),
        "resize col with NaN width"
    );
    assert!(
        !handle.resize_table_col(handle.block_id_for_test(TABLE), 0, f32::INFINITY),
        "resize col with +inf width"
    );
    assert!(
        !handle.resize_table_row(handle.block_id_for_test(TABLE), 0, f32::NAN),
        "resize row with NaN min-height"
    );
    assert!(
        !handle.resize_table_row(handle.block_id_for_test(TABLE), 0, f32::NEG_INFINITY),
        "resize row with -inf min-height"
    );

    // Nothing mutated, nothing recorded.
    assert_eq!(table_rows(&model, TABLE), 2, "rows untouched");
    assert_eq!(table_cols(&model, TABLE), 2, "cols untouched");
    assert_eq!(
        doc_version(&model),
        v_before,
        "every refused op is version-silent"
    );
    assert_eq!(
        undo_len(&h, root),
        undo_before,
        "no refused op records an undo entry"
    );
}

// ══════════════════════════════════════════════════════════════════════════
// (e) PAGED ARM — a structural op refragments the paged carve
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn paged_structural_op_refragments_the_carve() {
    on_main(|| {
        let mut m = RichDocModel::new();
        assert!(m.set_page_setup(compact_setup()), "page setup accepted");
        // A 1-column table with a couple of rows on a compact page.
        m.insert_table_block(DocCaret::start(), 2, 1);
        let mut area = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m)).paged(true);
        let handle = area.handle();

        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 500.0,
                height: 6000.0,
            },
        };
        // First paint carves the initial page layout. Since `b46801d00` the
        // pagination carve runs in `prepare_geometry`, not `paint`
        // (`geometry-implementation-report.md:66-68` — detached fixtures
        // "bind/prepare … before painting"; the paint-time fallback "was not
        // restored"), so bind + prepare the interaction geometry through the
        // sanctioned testkit helper before each paint, as the sibling
        // `rda_paged_caret.rs` fixture does. A re-prepare after the row inserts
        // re-carves against the taller table.
        let bounds_source = common::prepare_widget_geometry(&mut area, bounds);
        let _ = paint_into_mock(&area, bounds);
        let pages_before = area.paged_page_count_for_test();

        // Grow the table well past one compact page (each op = one row).
        for _ in 0..40 {
            assert!(
                handle.insert_table_row(handle.block_id_for_test(TABLE), 1),
                "each paged row insert applies"
            );
        }
        // Re-paint → the paged carve reflects the taller table.
        // Card `w5-57`: the area is bound once; later frames publish through
        // its source and re-prepare (the testkit's documented path).
        bounds_source.set(Some(bounds));
        common::refresh_widget_geometry(&area, bounds);
        let _ = paint_into_mock(&area, bounds);
        let pages_after = area.paged_page_count_for_test();

        assert!(
            pages_after > pages_before,
            "the structural row inserts refragmented the paged carve \
             (pages {pages_before} → {pages_after})"
        );
    });
}
