//! ══════════════════════════════════════════════════════════════════════════
//! Card K3 — `RichDocAreaHandle::with_history` — the sanctioned app-side
//! mutation BRACKET (consumer gaps G28/G29 from the CoWriter shadow app; the
//! shadow's module-doc gap 3 — "a DIRECT model mutation lands its history
//! `record()` AFTER the write, so an app-side append is not undoable, and the
//! version mirror only fires because `nudge_repaint` forces a no-op edit").
//!
//! Band-aid-immune behavioral ship-gate driving the REAL widget pipeline (a
//! `RichDocArea` mounted in a `HeadlessHarness`, plus a paged `paint_into_mock`
//! + direct-dispatch arm), mirroring the existing handle witnesses
//! (`rich_doc_area_handle_insert_shipgate.rs` / `..._signals_shipgate.rs`).
//! ══════════════════════════════════════════════════════════════════════════
//!
//! The new surface:
//!   * `handle.with_history(source, f) -> Option<R>` — snapshot the model into
//!     the widget's `DocHistory` at the clamped live caret with the CALLER's
//!     `SnapshotSource`, run `f(&mut RichDocModel)` in ONE `borrow_mut` scope,
//!     then commit (version mirror + caret re-clamp + `full_damage` bump), and
//!     return `Some(r)`. Refuses (returns `None`, `f` NOT run) while a table
//!     cell edit is live (FT-9).
//!
//! CONTRACT: ONE snapshot, ONE undo entry, no matter how many model ops `f`
//! performs — the WIDGET's own Cmd+Z restores the whole pre-bracket document in
//! ONE step. The consumer routes ALL app-side mutations (AI `apply_turn`
//! included) through this bracket, so the model write is undoable AND the
//! version mirror fires WITHOUT `nudge_repaint`.
//!
//! Witnesses map to the card:
//!   (a) an app-side mutation through the bracket is undone by the WIDGET's own
//!       Cmd+Z keyboard path — document restored, caret restored to the SNAPSHOT
//!       caret (not merely left unchanged);
//!   (b) `undo_len` delta == exactly 1 per bracket call;
//!   (c) the return value `R` passes through (`Some(r)`);
//!   (d) `None` + no model change + no history entry + `f` NOT run during a live
//!       cell edit;
//!   (e) `version_signal` (K2) fires after the bracket commit — the
//!       nudge-retirement proof for DIRECT model mutations;
//!   (f) PAGED arm: a bracket mutation in `.paged(true)` refragments the carve;
//!   (g) MULTI-OP composition: two model ops inside ONE bracket → exactly ONE
//!       undo entry, and the widget's Cmd+Z restores the FULL pre-bracket state
//!       in one step;
//!   (h) RE-ENTRANCY: re-entering `with_history` from inside `f` panics with a
//!       legible message naming `with_history` (the try_borrow_mut guard).
//!
//! ── Why RED at HEAD (right reason, not a proxy) ─────────────────────────────
//! At HEAD `RichDocAreaHandle` has no `with_history` method, so this file is
//! COMPILE-RED (the AP#15 source-presence idiom for a not-yet-existing additive
//! API). It greens ONLY when K3 lands `with_history` in `rich_doc_area.rs`.
//!
//! ── AP#18 revert-replay ─────────────────────────────────────────────────────
//! Reverting the K3 production diff re-REDs this file (it stops compiling — the
//! `with_history` accessor vanishes).
//!
//! ── DO NOT weaken ───────────────────────────────────────────────────────────
//! DO NOT `#[ignore]`, delete, comment out, or invert these assertions. Green
//! them ONLY by landing the K3 production seam in `rich_doc_area.rs`.

#![forbid(unsafe_code)]

use openapp_widget::Styled as _;
use openapp_widgets_testkit::EditorProbeExt as _;
use std::any::Any;
use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_signals::{guarded_effect, SignalRuntime, SignalScope};
use openapp_text::{DocCaret, PageSetup, RichDocModel, RichStyle, SnapshotSource};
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

/// Three plain paragraphs — blocks 0/1/2 = "Alpha"/"Bravo"/"Charlie".
fn model_three_paras() -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.push_paragraph("Alpha", RichStyle::plain());
    m.push_paragraph("Bravo", RichStyle::plain());
    m.push_paragraph("Charlie", RichStyle::plain());
    openapp_text::SharedRichDocModel::new(m)
}

/// A model with a `rows`×`cols` `DocBlock::Table` at block 1 (block 0 = leading
/// paragraph, block 2 = trailing paragraph) — the FT-9 cell-edit fixture
/// (mirrors the K1 shipgate).
fn model_with_table(rows: u32, cols: u32) -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.insert_table_block(DocCaret::start(), rows, cols);
    openapp_text::SharedRichDocModel::new(m)
}

// ── model readers (independent of the API under test) ─────────────────────────────

fn block_count(model: &openapp_text::SharedRichDocModel) -> usize {
    model.borrow().block_count()
}

fn doc_version(model: &openapp_text::SharedRichDocModel) -> u64 {
    model.borrow().version()
}

/// The plain text of paragraph `block` (empty for a non-paragraph block).
fn para_text(model: &openapp_text::SharedRichDocModel, block: usize) -> String {
    let m = model.borrow();
    m.block(block)
        .as_paragraph()
        .map(|p| p.text().as_str().to_string())
        .unwrap_or_default()
}

fn any_rule(model: &openapp_text::SharedRichDocModel) -> bool {
    let m = model.borrow();
    (0..m.block_count()).any(|i| m.block(i).is_rule())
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

// ══════════════════════════════════════════════════════════════════════════
// (a) WIDGET Cmd+Z undoes a bracket mutation — doc + caret restored
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn widget_cmd_z_undoes_bracket_mutation_and_restores_snapshot_caret() {
    let model = model_three_paras();
    let (mut h, handle, root) = mount(model.clone());

    // Move the caret to a NON-trivial position (block 1, End) — this is the
    // position the snapshot captures, and the position Cmd+Z must restore.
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
    let snap_caret = handle.caret();
    assert_eq!(
        snap_caret.block, 1,
        "caret parked in block 1 (snapshot caret)"
    );
    assert!(snap_caret.pos.0 > 0, "caret at End of block 1, not pos 0");

    let n_before = block_count(&model);

    // App-side mutation THROUGH the bracket: a direct `insert_rule_after` at the
    // caret. (The consumer's exact shape — a model op the handle does not wrap.)
    let at = handle.caret();
    let out = handle.with_history(SnapshotSource::Structural, |m| {
        m.insert_rule_after(at);
    });
    assert_eq!(out, Some(()), "the bracket ran f and returned Some");
    assert_eq!(block_count(&model), n_before + 1, "the rule was inserted");
    assert!(any_rule(&model), "a rule block now exists");

    // Move the caret AWAY (Home + up to block 0) so the undo caret-restore is a
    // genuine move back to the snapshot, not a no-op.
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = Key::ArrowUp;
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
        let __w606_input_1 = Key::Home;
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
    let moved = with_area(&h, root, |a| a.probe().doc_caret());
    assert_eq!(moved.block, 0, "caret moved off the snapshot position");

    // The WIDGET's OWN Cmd+Z keyboard path undoes the whole bracket.
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("z".to_string()),
                    modifiers: primary(),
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
        block_count(&model),
        n_before,
        "Cmd+Z removed the bracket-inserted rule"
    );
    assert!(!any_rule(&model), "no rule survives the undo");
    // The caret is restored to the SNAPSHOT caret (block 1 End), NOT left at the
    // block-0 position we moved to.
    let restored = with_area(&h, root, |a| a.probe().doc_caret());
    assert_eq!(
        restored, snap_caret,
        "Cmd+Z restores the caret to the pre-bracket snapshot position"
    );
}

// ══════════════════════════════════════════════════════════════════════════
// (b) ONE UNDO ENTRY per bracket call (delta == 1)
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn one_bracket_call_records_exactly_one_undo_entry() {
    let model = model_three_paras();
    let (h, handle, root) = mount(model.clone());

    let undo_before = with_area(&h, root, |a| a.undo_len_for_test());
    let at = handle.caret();
    let _ = handle.with_history(SnapshotSource::Structural, |m| {
        m.insert_text(at, "XYZ");
    });
    let undo_after = with_area(&h, root, |a| a.undo_len_for_test());
    assert_eq!(
        undo_after - undo_before,
        1,
        "exactly ONE new undo entry per bracket call (delta == 1)"
    );
}

// ══════════════════════════════════════════════════════════════════════════
// (c) RETURN VALUE passes through
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn return_value_passes_through_as_some() {
    let model = model_three_paras();
    let (_h, handle, _root) = mount(model.clone());

    let at = handle.caret();
    let r = handle.with_history(SnapshotSource::Structural, |m| {
        m.insert_rule_after(at);
        4242_u32
    });
    assert_eq!(
        r,
        Some(4242),
        "the closure's return value passes through Some"
    );
}

// ══════════════════════════════════════════════════════════════════════════
// (d) CELL-EDIT REFUSAL — None, no model change, no history entry, f NOT run
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn refuses_during_live_cell_edit_without_running_f() {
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
        "cell edit is live (editing_cell = {editing:?})"
    );

    let n_before = block_count(&model);
    let v_before = doc_version(&model);
    let undo_before = with_area(&h, root, |a| a.undo_len_for_test());
    let ran = Rc::new(Cell::new(false));
    let ran_c = Rc::clone(&ran);

    let out: Option<u32> = handle.with_history(SnapshotSource::Structural, move |m| {
        ran_c.set(true);
        m.insert_rule_after(DocCaret::start());
        99
    });

    assert_eq!(out, None, "with_history refuses during a live cell edit");
    assert!(
        !ran.get(),
        "f was NOT run (the refusal short-circuits before f)"
    );
    assert_eq!(block_count(&model), n_before, "no block added");
    assert_eq!(doc_version(&model), v_before, "document version untouched");
    assert_eq!(
        with_area(&h, root, |a| a.undo_len_for_test()),
        undo_before,
        "no history entry recorded"
    );
}

// ══════════════════════════════════════════════════════════════════════════
// (e) VERSION SIGNAL fires after the bracket commit (nudge retirement)
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn version_signal_fires_after_bracket_commit_without_nudge() {
    on_main(|| {
        let model = model_three_paras();
        let (_h, handle, _root) = mount(model);

        let ver = handle.version_signal();
        let fires = Rc::new(Cell::new(0_u32));
        let fires_c = Rc::clone(&fires);
        let _sub = guarded_effect(move || {
            let _ = ver.get();
            fires_c.set(fires_c.get() + 1);
        });
        SignalRuntime::flush();
        let base = fires.get();

        // A DIRECT model mutation through the bracket — no nudge_repaint anywhere.
        let at = handle.caret();
        let _ = handle.with_history(SnapshotSource::Structural, |m| {
            m.insert_rule_after(at);
        });
        SignalRuntime::flush();
        assert!(
            fires.get() > base,
            "version_signal must fire after a bracket commit for a DIRECT model \
             mutation, with NO nudge_repaint (the gap-3 retirement)"
        );
    });
}

// ══════════════════════════════════════════════════════════════════════════
// (f) PAGED ARM — a bracket mutation refragments the paged carve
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
fn bracket_mutation_refragments_paged_carve() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut m = RichDocModel::new();
            assert!(m.set_page_setup(compact_setup()));
            m.push_paragraph("Only paragraph.", RichStyle::plain());
            let mut area =
                rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m)).paged(true);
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
            // "bind/prepare … before painting"; the paint-time fallback "was
            // not restored"), so bind + prepare the interaction geometry through
            // the sanctioned testkit helper before each paint, as the sibling
            // `rda_paged_caret.rs` fixture does. A re-prepare after the bracket
            // mutation re-carves against the mutated model.
            let bounds_source = common::prepare_widget_geometry(&mut area, bounds);
            let _ = paint_into_mock(&area, bounds);
            let pages_before = area.paged_page_count_for_test();
            assert_eq!(pages_before, 1, "the single paragraph carves ONE page");

            // A DIRECT page-break insert through the bracket at the live caret.
            let at = handle.caret();
            let out = handle.with_history(SnapshotSource::Structural, |m| {
                m.insert_page_break_after(at);
            });
            assert_eq!(out, Some(()), "the bracket ran in paged mode");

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
                "the bracket-inserted page break refragments the carve (+1 page)"
            );
        });
    });
}

// ══════════════════════════════════════════════════════════════════════════
// (g) MULTI-OP COMPOSITION — two ops, ONE undo entry, ONE Cmd+Z restores all
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn multi_op_bracket_is_one_undo_step_restored_in_one_cmd_z() {
    let model = model_three_paras();
    let (mut h, handle, root) = mount(model.clone());

    let alpha_before = para_text(&model, 0);
    assert_eq!(alpha_before, "Alpha", "block 0 is Alpha before the bracket");
    let n_before = block_count(&model);
    let undo_before = with_area(&h, root, |a| a.undo_len_for_test());

    // TWO model ops inside ONE bracket: a text edit AND a structural rule insert.
    let at = handle.caret();
    let _ = handle.with_history(SnapshotSource::Structural, |m| {
        let c = m.insert_text(at, "HELLO");
        m.insert_rule_after(c);
    });

    // Both edits landed.
    assert_ne!(
        para_text(&model, 0),
        alpha_before,
        "the text edit changed block 0"
    );
    assert!(any_rule(&model), "the rule insert landed");
    assert!(block_count(&model) > n_before, "the document grew");

    // Still EXACTLY one undo entry, no matter that f did two ops.
    let undo_after = with_area(&h, root, |a| a.undo_len_for_test());
    assert_eq!(
        undo_after - undo_before,
        1,
        "two model ops in one bracket record exactly ONE undo entry"
    );

    // ONE Cmd+Z through the WIDGET restores the FULL pre-bracket state.
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("z".to_string()),
                    modifiers: primary(),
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
        para_text(&model, 0),
        alpha_before,
        "one Cmd+Z restored the text edit"
    );
    assert!(!any_rule(&model), "one Cmd+Z restored the rule insert too");
    assert_eq!(
        block_count(&model),
        n_before,
        "the whole pre-bracket document is back after one undo step"
    );
}

// ══════════════════════════════════════════════════════════════════════════
// (h) RE-ENTRANCY — nesting with_history inside f panics legibly
// ══════════════════════════════════════════════════════════════════════════

#[test]
#[should_panic(expected = "with_history")]
fn reentrant_with_history_from_inside_f_panics_legibly() {
    let model = model_three_paras();
    let (_h, handle, _root) = mount(model);

    let inner = handle.clone();
    let _ = handle.with_history(SnapshotSource::Structural, move |_m| {
        // Re-entering the bracket double-borrows the model RefCell; the
        // try_borrow_mut guard must panic with a message naming with_history.
        let _ = inner.with_history(SnapshotSource::Structural, |_m| ());
    });
}

/// The primary-accelerator chord a real keypress produces on this host: the
/// virtual accelerator bit plus the concrete key, ⌘ on macOS and Ctrl
/// elsewhere (linux-port lplat-09). A bare `cmd: true` is not an accelerator
/// off macOS, so a hand-built ⌘ chord would test nothing there.
fn primary() -> Modifiers {
    Modifiers::ACCELERATOR | Modifiers::accelerator_concrete(openapp_geo::Platform::current())
}
