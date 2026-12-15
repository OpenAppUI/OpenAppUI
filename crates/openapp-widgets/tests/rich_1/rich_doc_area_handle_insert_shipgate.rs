//! ══════════════════════════════════════════════════════════════════════════
//! Card K1 — `RichDocAreaHandle` caret/selection accessors + caret-addressed
//! block-insert ops (consumer gaps G28/G29 from the CoWriter shadow app).
//! Band-aid-immune behavioral ship-gate driving the REAL widget pipeline (a
//! `RichDocArea` mounted in a `HeadlessHarness`, plus a paged `paint_into_mock`
//! arm), mirroring the existing handle mutators (`set_alignment` &co) exactly.
//! ══════════════════════════════════════════════════════════════════════════
//!
//! The new surface:
//!   * `handle.caret() -> DocCaret` — the live caret, clamped through the model.
//!   * `handle.selection() -> Option<(DocCaret, DocCaret)>` — normalized
//!     (min, max), `None` when collapsed (mirrors `selection_for_test`).
//!   * five caret-addressed block-insert ops (`insert_rule`,
//!     `insert_page_break`, `insert_column_break`, `insert_embed`,
//!     `insert_table`) — each runs the widget's history+damage machinery
//!     (record → model op → caret to the op's returned position → anchor
//!     cleared → commit), forms ONE undo step, REFUSES during a live cell edit
//!     (returns `None`), and returns `Some(BlockId)` — the stable identity of
//!     the block it CREATED (the consumer's sidecar keys its
//!     `model BlockId -> app id` map on this).
//!
//! Witnesses map to the card:
//!   (0) caret/selection accessors track the widget's live state (clamped);
//!   (a) a mid-document caret makes `insert_rule` land AFTER the caret's block,
//!       NOT at document end, and the caret lands on the op's returned position;
//!   (b) exactly ONE new undo entry, and `undo()` restores the pre-insert doc;
//!   (c) the commit path fires end to end (relayout + full-damage repaint grows
//!       the rasterized ink);
//!   (d) all FIVE ops REFUSE during a live cell edit (return `None`, doc
//!       unchanged);
//!   (e) PAGED arm: the same insert updates the paged fragment carve;
//!   (f) `insert_table` geometry + `insert_embed` payload sanity (incl.
//!       degenerate rows/cols hardened to >= 1);
//!   (g) BlockId honesty: the returned id identifies the CREATED block (not a
//!       neighbor) and stays valid after a later unrelated edit (id stability).
//!
//! ── Why RED at HEAD (right reason, not a proxy) ─────────────────────────────
//! At HEAD `RichDocAreaHandle` has no `caret` / `selection` / `insert_rule` /
//! `insert_page_break` / `insert_column_break` / `insert_embed` / `insert_table`
//! methods, so this file is COMPILE-RED (the AP#15 source-presence idiom for a
//! not-yet-existing additive API). It greens ONLY when K1 lands those methods in
//! `rich_doc_area.rs`.
//!
//! ── AP#18 revert-replay ─────────────────────────────────────────────────────
//! Reverting the K1 production diff re-REDs this file (it stops compiling — the
//! handle accessors / insert ops vanish).
//!
//! ── DO NOT weaken ───────────────────────────────────────────────────────────
//! DO NOT `#[ignore]`, delete, comment out, or invert these assertions. Green
//! them ONLY by landing the K1 production seam in `rich_doc_area.rs`.

#![forbid(unsafe_code)]

use openapp_widget::Styled as _;
use openapp_widgets_testkit::EditorProbeExt as _;
use openapp_widgets_testkit::RichDocProbe as _;
use std::any::Any;
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_text::{BlockId, BytePos, DocCaret, PageSetup, RichDocModel, RichStyle};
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

// ── mount ─────────────────────────────────────────────────────────────────────

/// Mount `model` and return the harness plus a handle sharing its state (grabbed
/// BEFORE the builder moves the area into the app closure) and the root id.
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
    // Focus + land the caret (collapsed) in the leading paragraph.
    h.click_at(openapp_geo::space::Point::new(PAD + 1.0, PAD + 8.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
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

// ── model fixtures ──────────────────────────────────────────────────────────────

/// Three plain paragraphs — blocks 0/1/2 = "Alpha"/"Bravo"/"Charlie". A caret in
/// block 0 makes a caret-addressed insert land at block 1 (mid-document).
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

// ── model readers (independent of the accessors under test) ──────────────────────

fn block_count(model: &openapp_text::SharedRichDocModel) -> usize {
    model.borrow().block_count()
}

fn doc_version(model: &openapp_text::SharedRichDocModel) -> u64 {
    model.borrow().version()
}

fn is_rule(model: &openapp_text::SharedRichDocModel, block: usize) -> bool {
    model.borrow().block(block).is_rule()
}

/// The document-order index of the block carrying `id`, or `None` if no block
/// does — the sidecar's `BlockId -> index` scan the consumer relies on.
fn index_of_id(model: &openapp_text::SharedRichDocModel, id: BlockId) -> Option<usize> {
    let m = model.borrow();
    (0..m.block_count()).find(|&i| m.block(i).id() == id)
}

// ── keyboard / mouse helpers ─────────────────────────────────────────────────────

/// The center of table cell (row, col) in window space (block 1 = the table).
fn cell_center(h: &HeadlessHarness<WidgetApp>, root: WidgetId, row: u32, col: u32) -> Point {
    let rect = with_area(h, root, |a| a.table_cell_rect_for_test(1, row, col))
        .expect("table cell rect published");
    openapp_geo::space::Point::new(
        rect.origin.x + rect.size.width / 2.0,
        rect.origin.y + rect.size.height / 2.0,
    )
}

// ── framebuffer ink-extent (real Skia raster) ────────────────────────────────────

fn px(rgba: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    let o = (y as usize * w as usize + x as usize) * 4;
    [rgba[o], rgba[o + 1], rgba[o + 2], rgba[o + 3]]
}
fn close(a: [u8; 4], b: [u8; 4], tol: u8) -> bool {
    (0..4).all(|i| a[i].abs_diff(b[i]) <= tol)
}

/// Vertical extent (`y_hi - y_lo`) of the painted ink — pixels differing from
/// the top-left background sample by more than `tol`. `None` when nothing ink'd.
fn ink_height(rgba: &[u8], w: u32, h: u32) -> Option<u32> {
    let bg = px(rgba, w, 1, 1);
    let (mut y_lo, mut y_hi, mut any) = (u32::MAX, 0u32, false);
    for y in 0..h {
        for x in 0..w {
            if !close(px(rgba, w, x, y), bg, 12) {
                y_lo = y_lo.min(y);
                y_hi = y_hi.max(y);
                any = true;
            }
        }
    }
    any.then_some(y_hi - y_lo)
}

// ══════════════════════════════════════════════════════════════════════════
// (0) CARET / SELECTION ACCESSORS — track the live widget state (clamped)
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn handle_caret_reports_clamped_live_caret_tracking_movement() {
    let model = model_three_paras();
    let (mut h, handle, root) = mount(model.clone());

    // After mount the caret sits (collapsed) in block 0.
    let c0 = handle.caret();
    assert_eq!(c0.block, 0, "mount lands the caret in block 0");
    assert_eq!(
        c0,
        with_area(&h, root, |a| a.probe().doc_caret()),
        "handle.caret() mirrors the widget's live caret"
    );

    // Move the caret into block 1; the handle tracks it.
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = Key::ArrowDown;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let k: Key = __w606_input_1;
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = Key::End;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let k: Key = __w606_input_1;
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    let c1 = handle.caret();
    assert_eq!(c1.block, 1, "caret moved into block 1");
    assert_eq!(
        c1,
        with_area(&h, root, |a| a.probe().doc_caret()),
        "handle.caret() still mirrors the widget's live caret after movement"
    );

    // The reported caret is always a clamped, in-range position.
    assert_eq!(
        c1,
        model.borrow().clamp(c1),
        "handle.caret() is clamped through the model"
    );
}

#[test]
fn handle_selection_is_normalized_and_none_when_collapsed() {
    let model = model_three_paras();
    let (_h, handle, root) = mount(model.clone());

    // Collapsed caret → None (mirrors selection_for_test).
    assert_eq!(handle.selection(), None, "collapsed caret → None");
    assert_eq!(
        handle.selection(),
        with_area(&_h, root, |a| a.selection_for_test()).map(|(a, b)| a..b),
        "handle.selection() mirrors selection_for_test (collapsed)"
    );

    // select_all → a normalized (min, max) spanning the whole document.
    handle.select_all();
    let sel = handle
        .selection()
        .expect("select_all yields a live selection");
    assert_eq!(
        sel.start,
        DocCaret::start(),
        "selection starts at the document top"
    );
    assert!(sel.start < sel.end, "selection is normalized (min, max)");
    assert_eq!(
        Some(sel.clone()),
        with_area(&_h, root, |a| a.selection_for_test()).map(|(a, b)| a..b),
        "handle.selection() mirrors selection_for_test (live selection)"
    );
    // The endpoints are clamped, in-range positions.
    assert_eq!(sel.start, model.borrow().clamp(sel.start), "min clamped");
    assert_eq!(sel.end, model.borrow().clamp(sel.end), "max clamped");
}

// ══════════════════════════════════════════════════════════════════════════
// (a) MID-DOCUMENT INSERT — lands AFTER the caret's block, not at the end
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn insert_rule_lands_after_caret_block_not_at_document_end() {
    let model = model_three_paras();
    let (_h, handle, _root) = mount(model.clone());

    // Caret is in block 0 (leading paragraph). Blocks: 0/1/2 = paragraphs.
    assert_eq!(handle.caret().block, 0);
    let n_before = block_count(&model);

    let id = handle.insert_rule().expect("insert_rule returns Some(id)");

    // The rule landed at block 1 (AFTER the caret's block 0), NOT appended at
    // the document end.
    assert_eq!(block_count(&model), n_before + 1, "one block added");
    assert!(
        is_rule(&model, 1),
        "the rule landed at block 1 (after the caret)"
    );
    assert_eq!(
        index_of_id(&model, id),
        Some(1),
        "the returned id is the block-1 rule"
    );
    // The LAST block stays the original trailing paragraph — the insert did NOT
    // append at the end (the consumer's whole complaint).
    let last = block_count(&model) - 1;
    assert!(
        model.borrow().block(last).as_paragraph().is_some(),
        "document still ends in the original trailing paragraph, not a rule"
    );

    // The caret lands on the model op's returned position: the paragraph after
    // the rule (block 2 = the original "Bravo").
    assert_eq!(
        handle.caret(),
        DocCaret {
            block: 2,
            pos: BytePos(0)
        },
        "caret lands at the start of the paragraph after the rule"
    );
}

// ══════════════════════════════════════════════════════════════════════════
// (b) ONE UNDO STEP — undo restores the pre-insert document
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn insert_rule_is_one_undo_step_and_undo_restores_document() {
    let model = model_three_paras();
    let (h, handle, root) = mount(model.clone());

    let n_before = block_count(&model);
    let undo_before = with_area(&h, root, |a| a.undo_len_for_test());

    // Arm a selection first to prove the op acts at the CARET and CLEARS the
    // anchor (no replace semantics — the selected text is NOT deleted).
    handle.select_all();
    assert!(handle.selection().is_some(), "a selection is armed");
    let _ = handle.insert_page_break();
    assert_eq!(
        handle.selection(),
        None,
        "the insert cleared the anchor (no live selection remains)"
    );

    // The insert grew the document (a page break at the doc end also mints the
    // guaranteed trailing paragraph — the exact count is not the point here; the
    // ONE-undo-step invariant and full restoration below are).
    assert!(
        block_count(&model) > n_before,
        "the insert added block(s) to the document"
    );
    let undo_after = with_area(&h, root, |a| a.undo_len_for_test());
    assert_eq!(
        undo_after - undo_before,
        1,
        "exactly ONE new undo entry (delta == 1)"
    );

    // ONE undo restores the pre-insert document.
    assert!(handle.undo(), "one undo step applied");
    assert_eq!(
        block_count(&model),
        n_before,
        "undo removed the inserted block"
    );
    // No page-break survives.
    let m = model.borrow();
    assert!(
        (0..m.block_count()).all(|i| !m.block(i).is_page_break()),
        "the inserted page break is gone after undo"
    );
}

// ══════════════════════════════════════════════════════════════════════════
// (c) COMMIT FIRES — relayout + full-damage repaint grows the rasterized ink
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn insert_rule_fires_commit_relayout_and_repaint() {
    let model = model_three_paras();
    let (mut h, handle, _root) = mount(model.clone());
    let w = WIN.width as u32;
    let hpx = WIN.height as u32;

    let before = ink_height(&h.framebuffer_rgba(), w, hpx).expect("text rasterizes before");
    let v_before = doc_version(&model);

    // Caret in block 0 → the rule inserts mid-document and pushes the trailing
    // paragraphs down; the commit path (version mirror + full_damage) drives a
    // relayout + repaint whose ink extent grows.
    let _ = handle.insert_rule().expect("insert_rule returns Some");
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    assert!(
        doc_version(&model) > v_before,
        "the model op bumped the document version"
    );
    let after = ink_height(&h.framebuffer_rgba(), w, hpx).expect("text rasterizes after");
    assert!(
        after > before,
        "inserting a rule mid-document relayouts + repaints, growing the ink \
         extent (commit fired end to end): before={before}, after={after}"
    );
}

// ══════════════════════════════════════════════════════════════════════════
// (d) CELL-EDIT REFUSAL — all five ops no-op (return None) while a cell edit lives
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn all_block_inserts_refuse_during_live_cell_edit() {
    let model = model_with_table(3, 2);
    let (mut h, handle, root) = mount(model.clone());

    // Enter a live cell edit (TEXT mode) by clicking into a cell + typing.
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
    let editing = with_area(&h, root, |a| a.editing_cell_for_test().peek());
    assert!(
        editing.is_some(),
        "cell edit is live (editing_cell SSOT = {editing:?})"
    );

    let n_before = block_count(&model);
    let v_before = doc_version(&model);
    let payload = Rc::new(());

    assert_eq!(handle.insert_rule(), None, "insert_rule refuses");
    assert_eq!(
        handle.insert_page_break(),
        None,
        "insert_page_break refuses"
    );
    assert_eq!(
        handle.insert_column_break(),
        None,
        "insert_column_break refuses"
    );
    assert_eq!(handle.insert_embed(payload), None, "insert_embed refuses");
    assert_eq!(handle.insert_table(2, 2), None, "insert_table refuses");

    assert_eq!(
        block_count(&model),
        n_before,
        "no block added while the cell edit is live"
    );
    assert_eq!(
        doc_version(&model),
        v_before,
        "the document version is untouched (every op no-op'd)"
    );
}

// ══════════════════════════════════════════════════════════════════════════
// (e) PAGED ARM — the same insert updates the paged fragment carve
// ══════════════════════════════════════════════════════════════════════════

/// A compact page so a forced break clearly adds a page.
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

#[test]
fn insert_page_break_updates_paged_carve() {
    on_main(|| {
        let mut m = RichDocModel::new();
        assert!(m.set_page_setup(compact_setup()));
        m.push_paragraph("Only paragraph.", RichStyle::plain());
        let mut area = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m)).paged(true);
        let handle = area.handle();

        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 500.0,
                height: 6000.0,
            },
        };
        // First paint carves the single-page layout. Since `b46801d00` the
        // pagination carve runs in `prepare_geometry`, not `paint`
        // (`geometry-implementation-report.md:66-68` — detached fixtures
        // "bind/prepare … before painting"; the paint-time fallback "was not
        // restored"), so bind + prepare the interaction geometry through the
        // sanctioned testkit helper before each paint, as the sibling
        // `rda_paged_caret.rs` fixture does. A re-prepare after the handle edit
        // re-carves against the mutated model.
        let bounds_source = common::prepare_widget_geometry(&mut area, bounds);
        let _ = paint_into_mock(&area, bounds);
        let pages_before = area.paged_page_count_for_test();
        assert_eq!(pages_before, 1, "the single paragraph carves ONE page");

        // The default caret sits in block 0; a forced page break splits the doc
        // onto a second page.
        let id = handle
            .insert_page_break()
            .expect("insert_page_break returns Some in paged mode");

        // Re-paint → the paged carve reflects the new break.
        // Card `w5-57`: the area is bound once; later frames publish through
        // its source and re-prepare (the testkit's documented path).
        bounds_source.set(Some(bounds));
        common::refresh_widget_geometry(&area, bounds);
        let _ = paint_into_mock(&area, bounds);
        let pages_after = area.paged_page_count_for_test();
        assert_eq!(
            pages_after,
            pages_before + 1,
            "the inserted page break carves an extra page in paged mode"
        );

        // BlockId honesty holds in paged mode too — the id names a real break
        // block in the (now longer) document.
        let m = area.model_rc_for_test();
        let idx = (0..m.borrow().block_count())
            .find(|&i| m.borrow().block(i).id() == id)
            .expect("the returned id names a live block");
        assert!(
            m.borrow().block(idx).is_page_break(),
            "the returned id is the created page break"
        );
    });
}

// ══════════════════════════════════════════════════════════════════════════
// (f) TABLE GEOMETRY + EMBED PAYLOAD — sanity + degenerate hardening
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn insert_table_creates_table_with_requested_geometry() {
    let model = model_three_paras();
    let (_h, handle, _root) = mount(model.clone());

    assert_eq!(handle.caret().block, 0);
    let id = handle
        .insert_table(3, 4)
        .expect("insert_table returns Some");

    let idx = index_of_id(&model, id).expect("returned id names a live block");
    assert_eq!(idx, 1, "the table landed at block 1 (after the caret)");
    let m = model.borrow();
    let table = m.block(idx).as_table().expect("block 1 is a table");
    assert_eq!(table.rows(), 3, "requested row count honored");
    assert_eq!(table.cols(), 4, "requested column count honored");
}

#[test]
fn insert_table_hardens_degenerate_rows_and_cols_to_at_least_one() {
    let model = model_three_paras();
    let (_h, handle, _root) = mount(model.clone());

    // 0×0 requested → the handle clamps each dimension up to >= 1 (never a
    // degenerate zero-sized table).
    let id = handle
        .insert_table(0, 0)
        .expect("insert_table returns Some");
    let idx = index_of_id(&model, id).expect("returned id names a live block");
    let m = model.borrow();
    let table = m.block(idx).as_table().expect("block is a table");
    assert!(
        table.rows() >= 1,
        "rows hardened to >= 1, got {}",
        table.rows()
    );
    assert!(
        table.cols() >= 1,
        "cols hardened to >= 1, got {}",
        table.cols()
    );
}

#[test]
fn insert_embed_payload_is_retrievable_via_the_returned_id() {
    let model = model_three_paras();
    let (_h, handle, _root) = mount(model.clone());

    // A concrete, downcastable payload so we can prove identity round-trips.
    #[derive(Debug, PartialEq)]
    struct Marker(u32);
    let payload = Rc::new(Marker(4242));

    let id = handle
        .insert_embed(payload)
        .expect("insert_embed returns Some");
    let idx = index_of_id(&model, id).expect("returned id names a live block");
    let m = model.borrow();
    let embed = m.block(idx).as_embed().expect("block is an embed");
    let got = embed
        .payload()
        .downcast_ref::<Marker>()
        .expect("payload retrievable + downcasts to the inserted type");
    assert_eq!(*got, Marker(4242), "the exact payload round-trips");
}

// ══════════════════════════════════════════════════════════════════════════
// (g) BLOCKID HONESTY — the id is the CREATED block, and it survives later edits
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn returned_id_identifies_the_created_block_not_a_neighbor() {
    let model = model_three_paras();
    let (_h, handle, _root) = mount(model.clone());

    // Neighbors' ids BEFORE the insert (block 0 = "Alpha", block 1 = "Bravo").
    let (id_alpha, id_bravo) = {
        let m = model.borrow();
        (m.block(0).id(), m.block(1).id())
    };

    let id = handle.insert_rule().expect("insert_rule returns Some");

    // The returned id is NEITHER neighbor — it is the fresh rule's own identity.
    assert_ne!(id, id_alpha, "returned id is not the preceding paragraph");
    assert_ne!(id, id_bravo, "returned id is not the following paragraph");
    let idx = index_of_id(&model, id).expect("returned id names a live block");
    assert!(
        model.borrow().block(idx).is_rule(),
        "the block carrying the returned id is the created rule, not a neighbor"
    );
}

#[test]
fn returned_id_stays_valid_after_an_unrelated_later_edit() {
    let model = model_three_paras();
    let (_h, handle, _root) = mount(model.clone());

    // Insert a rule at block 1; remember its id.
    let id = handle.insert_rule().expect("insert_rule returns Some");
    assert_eq!(
        index_of_id(&model, id),
        Some(1),
        "rule at block 1 initially"
    );

    // An UNRELATED later edit that SHIFTS the rule's index: splice a page break
    // ahead of it directly on the model (fixture-style mutation, independent of
    // the accessor under test). The rule's block INDEX changes; its BlockId must
    // not.
    {
        let mut m = model.borrow_mut();
        m.insert_page_break_after(DocCaret::start());
    }

    let idx = index_of_id(&model, id).expect("the id is STILL valid after the edit");
    assert_ne!(
        idx, 1,
        "the rule's INDEX shifted (an unrelated block was spliced in)"
    );
    assert!(
        model.borrow().block(idx).is_rule(),
        "the SAME id still identifies the SAME rule block after the index shift \
         (BlockId is stable for the life of the model — the consumer's sidecar \
         mapping is load-bearing on this)"
    );
}

// ══════════════════════════════════════════════════════════════════════════
// (h) K7R — INDEX-ADDRESSED re-point: insert lands DIRECTLY after the SELECTED
//     atomic, between two adjacent atomics (unreachable via the caret-addressed
//     model ops, which clamp the caret FORWARD past the next atomic).
// ══════════════════════════════════════════════════════════════════════════

/// A document with two ADJACENT atomic blocks: 0/1/2/3 =
/// "Alpha"/Rule/Rule/"Bravo". Selecting the FIRST rule (block 1) parks the
/// caret forward on "Bravo"; a caret-addressed insert would therefore land the
/// new block after "Bravo", NOT between the two rules.
fn model_adjacent_rules() -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.push_paragraph("Alpha", RichStyle::plain());
    m.push_rule();
    m.push_rule();
    m.push_paragraph("Bravo", RichStyle::plain());
    openapp_text::SharedRichDocModel::new(m)
}

#[test]
fn insert_after_selected_atomic_lands_between_two_adjacent_atomics() {
    let model = model_adjacent_rules();
    let (mut h, handle, root) = mount(model.clone());

    // Precondition: two adjacent rules at blocks 1 and 2.
    assert!(
        is_rule(&model, 1) && is_rule(&model, 2),
        "adjacent rules at 1,2"
    );
    let rule2_id = model.borrow().block(2).id();

    // Select the FIRST rule (block 1) by clicking its rendered row — the widget
    // parks the caret FORWARD on "Bravo" (clamp resolves past both atomics).
    let probe = with_area(&h, root, |a| a.probe_view_transform(1))
        .expect("block 1 (the first rule) has geometry");
    let rule_row = openapp_geo::space::Point::new(
        probe.window_origin.x + 20.0,
        probe.window_origin.y + probe.entry_height / 2.0,
    );
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = rule_row;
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
        with_area(&h, root, |a| a.selected_block_for_test()),
        Some(1),
        "clicking the first rule selects it as a unit (block 1)"
    );
    // The caret is parked FORWARD on the trailing paragraph "Bravo" — proof the
    // caret alone cannot address the splice point between the two rules.
    assert!(
        handle.caret().block > 2,
        "selecting the first rule parked the caret past BOTH atomics (block {} > 2)",
        handle.caret().block
    );

    // Insert a rule via the handle. The K7R re-point routes through the
    // index-addressed variant at the SELECTED atomic's index (1), so the new
    // rule slots DIRECTLY after block 1 — at index 2, BETWEEN the two original
    // rules (the guaranteed-following-paragraph convention then mints an empty
    // paragraph at index 3, pushing the second original rule to index 4).
    let id = handle.insert_rule().expect("insert_rule returns Some(id)");

    assert_eq!(
        index_of_id(&model, id),
        Some(2),
        "the new rule landed at index 2 — DIRECTLY after the selected block 1 \
         (RED against caret-addressed routing, which would land it after \
         'Bravo')"
    );
    assert!(is_rule(&model, 2), "index 2 is the newly inserted rule");
    // The invariant the re-point guarantees: inserted DIRECTLY after the block
    // the user selected.
    assert_eq!(
        index_of_id(&model, id),
        Some(1 + 1),
        "insert lands at selected_index + 1"
    );
    // The second ORIGINAL rule kept its identity and is still present, now past
    // the minted paragraph — the two rules are no longer adjacent (the new rule
    // + its guaranteed paragraph sit between them).
    let rule2_idx = index_of_id(&model, rule2_id).expect("the second rule survives");
    assert!(
        rule2_idx > 2,
        "the original second rule moved past the newly inserted rule (idx {rule2_idx} > 2)"
    );

    // The block selection was cleared by the insert (no stale outline), and the
    // caret landed on the op's returned paragraph.
    assert_eq!(
        with_area(&h, root, |a| a.selected_block_for_test()),
        None,
        "the insert cleared the block selection"
    );
    assert_eq!(
        handle.caret(),
        DocCaret {
            block: 3,
            pos: BytePos(0)
        },
        "caret lands at the start of the guaranteed paragraph after the new rule"
    );
}
