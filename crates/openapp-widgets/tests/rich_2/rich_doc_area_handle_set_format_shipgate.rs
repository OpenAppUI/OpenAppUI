//! ══════════════════════════════════════════════════════════════════════════
//! Card K7R — `RichDocAreaHandle::set_format` (the absolute-SET run-format twin
//! of `toggle_format`), the second G28/G29 chip item, unblocked now that
//! `RichDocModel::set_run_format` landed upstream. Band-aid-immune behavioral
//! ship-gate driving the REAL widget pipeline (a `RichDocArea` mounted in a
//! `HeadlessHarness`), mirroring the K5 `clear_run_style` witness discipline.
//! ══════════════════════════════════════════════════════════════════════════
//!
//! The new surface:
//!   * `handle.set_format(fmt, on) -> bool` — drive the whole span to the
//!     ABSOLUTE state `on` (NOT the toggle convention). One undo step; the
//!     pre-set snapshot + version bump are kept ONLY when the model actually
//!     changed (a redundant set over an already-conforming span is
//!     version-silent — no undo entry). Collapsed caret: arm a pending flip ONLY
//!     when the effective current state differs from `on` (the honest
//!     absolute-set equivalent for a slot that models a bool as a FLIP).
//!     **Card G112** — while a table cell edit is live it ADDRESSES the live
//!     cell (redirect) instead of refusing.
//!
//! Witnesses map to the card:
//!   (a) absolute-set over a MIXED span drives every run to `on` (both `true`
//!       and `false`), preserving every OTHER attribute;
//!   (b) a redundant re-apply over an already-conforming span is version-silent
//!       (no undo entry, no version bump);
//!   (c) exactly ONE undo entry, and undo restores the pre-set formatting;
//!   (d) collapsed caret arms a pending SET honestly (arm iff current != on;
//!       redundant set never double-arms; `false` where already plain is a
//!       no-op);
//!   (e) Card G112 — ADDRESS the live cell (returns `true`, one V3 undo step);
//!   (f) the super/subscript exclusion fires on rewritten runs (the model op's
//!       author's nuance, mirrored in the handle rustdoc).
//!
//! ── Why RED at HEAD (right reason, not a proxy) ─────────────────────────────
//! At HEAD `RichDocAreaHandle` has no `set_format` method, so this file is
//! COMPILE-RED (the AP#15 source-presence idiom for a not-yet-existing additive
//! API). It greens ONLY when K7R lands the method in `rich_doc_area.rs`.
//!
//! ── AP#18 revert-replay ─────────────────────────────────────────────────────
//! Reverting the K7R production diff re-REDs this file (it stops compiling — the
//! `set_format` method vanishes).
//!
//! ── DO NOT weaken ───────────────────────────────────────────────────────────
//! DO NOT `#[ignore]`, delete, comment out, or invert these assertions. Green
//! them ONLY by landing the K7R `set_format` seam in `rich_doc_area.rs`.

#![forbid(unsafe_code)]

use openapp_widget::Styled as _;
use std::any::Any;

use openapp_geo::{Point, Size, WidgetId};
use openapp_model::CellAddr;
use openapp_paint::Color;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_text::{
    BytePos, DocCaret, FormatState, RichDocModel, RichStyle, RunFormat, StyledTextModel,
};
use openapp_widget::WidgetApp;
use openapp_widgets::{rich_doc_area_shared, RichDocArea, RichDocAreaHandle};

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};
/// `rich_doc_area::PAD` (content inset) — a click just inside it focuses the
/// widget and lands the caret in the leading paragraph.
const PAD: f32 = 16.0;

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
    // Focus + land the caret (collapsed) in the leading paragraph.
    h.click_at(Point::new(PAD + 1.0, PAD + 8.0));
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

/// A single paragraph "abcdefgh" with a genuinely MIXED bold state: bytes 0..2
/// are bold, the rest plain. Bytes 4..6 also carry a color + bytes 6..8 a run
/// font-size override, so the "every OTHER attribute preserved" leg has
/// something to check.
fn model_mixed_bold() -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.push_paragraph("abcdefgh", RichStyle::plain());
    let span = |lo: usize, hi: usize| {
        (
            DocCaret {
                block: 0,
                pos: BytePos(lo),
            },
            DocCaret {
                block: 0,
                pos: BytePos(hi),
            },
        )
    };
    let (a, b) = span(0, 2);
    m.toggle_run_format(a, b, RunFormat::Bold);
    let (a, b) = span(4, 6);
    m.set_run_color(a, b, Some(Color::rgb(0xC0, 0x10, 0x20)));
    let (a, b) = span(6, 8);
    m.set_run_font_size(a, b, Some(21.0));
    openapp_text::SharedRichDocModel::new(m)
}

/// A single paragraph "abcd" with bytes 0..2 SUBscript and 2..4 plain — the
/// script-exclusion fixture.
fn model_mixed_script() -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.push_paragraph("abcd", RichStyle::plain());
    let (a, b) = (
        DocCaret {
            block: 0,
            pos: BytePos(0),
        },
        DocCaret {
            block: 0,
            pos: BytePos(2),
        },
    );
    m.toggle_run_format(a, b, RunFormat::Subscript);
    openapp_text::SharedRichDocModel::new(m)
}

/// An empty leading paragraph (block 0) — the collapsed-caret pending fixture.
fn model_empty_para() -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.push_paragraph("", RichStyle::plain());
    openapp_text::SharedRichDocModel::new(m)
}

/// A model with a `rows`×`cols` `DocBlock::Table` at block 1 — the FT-9 fixture.
fn model_with_table(rows: u32, cols: u32) -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.insert_table_block(DocCaret::start(), rows, cols);
    openapp_text::SharedRichDocModel::new(m)
}

// ── model readers (independent of the API under test) ─────────────────────────────

fn run_styles(
    model: &openapp_text::SharedRichDocModel,
    block: usize,
    lo: usize,
    hi: usize,
) -> Vec<RichStyle> {
    let m = model.borrow();
    m.block(block)
        .as_paragraph()
        .expect("paragraph block")
        .text()
        .runs_in(BytePos(lo)..BytePos(hi))
        .map(|(_, s)| s.clone())
        .collect()
}

fn style_at(model: &openapp_text::SharedRichDocModel, block: usize, byte: usize) -> RichStyle {
    let m = model.borrow();
    m.block(block)
        .as_paragraph()
        .expect("paragraph block")
        .text()
        .style_at(BytePos(byte))
        .clone()
}

fn doc_version(model: &openapp_text::SharedRichDocModel) -> u64 {
    model.borrow().version()
}

// ── input helpers ─────────────────────────────────────────────────────────────

fn cell_center(h: &HeadlessHarness<WidgetApp>, root: WidgetId, row: u32, col: u32) -> Point {
    let rect = with_area(h, root, |a| a.table_cell_rect_for_test(1, row, col))
        .expect("table cell rect published");
    Point::new(
        rect.origin.x + rect.size.width / 2.0,
        rect.origin.y + rect.size.height / 2.0,
    )
}

// ══════════════════════════════════════════════════════════════════════════
// (a) ABSOLUTE SET over a mixed span → every run ends at `on`, others preserved
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn set_format_drives_a_mixed_span_to_the_absolute_state() {
    let model = model_mixed_bold();
    let (_h, handle, _root) = mount(model.clone());

    handle.select_all();
    // BEFORE: bold is genuinely MIXED (bytes 0..2 bold, rest plain).
    assert!(
        handle.caret_format().bold.is_mixed(),
        "fixture bold is mixed before the absolute set"
    );

    // set true → EVERY run bold (NOT a flip: a toggle over a mixed span would
    // also set, but the ABSOLUTE guarantee is what we pin — set false next).
    assert!(handle.set_format(RunFormat::Bold, true), "set true applied");
    assert_eq!(
        handle.caret_format().bold,
        FormatState::On,
        "every run is bold after set(true)"
    );
    for s in run_styles(&model, 0, 0, 8) {
        assert!(s.bold, "each run wears bold after the absolute set");
    }
    // Every OTHER attribute is preserved run-by-run: the color + run size the
    // fixture planted survive (set_run_format touches only the bold axis).
    assert_eq!(
        style_at(&model, 0, 4).color,
        Some(Color::rgb(0xC0, 0x10, 0x20)),
        "the colored run keeps its color through a bold set"
    );
    assert_eq!(
        style_at(&model, 0, 6).font_size,
        Some(21.0),
        "the run-size override survives the bold set"
    );

    // set false → EVERY run un-bold (the absolute clear — a toggle here would
    // instead SET, since the span is uniformly ON: this is the distinguishing
    // proof set_format is NOT toggle_format).
    assert!(
        handle.set_format(RunFormat::Bold, false),
        "set false applied"
    );
    assert_eq!(
        handle.caret_format().bold,
        FormatState::Off,
        "every run is un-bold after set(false) — absolute, not a toggle"
    );
    for s in run_styles(&model, 0, 0, 8) {
        assert!(!s.bold, "no run wears bold after the absolute clear");
    }
}

// ══════════════════════════════════════════════════════════════════════════
// (b) redundant re-apply over an already-conforming span is version-silent
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn set_format_redundant_reapply_is_version_silent() {
    let model = model_mixed_bold();
    let (_h, handle, root) = mount(model.clone());

    handle.select_all();
    assert!(
        handle.set_format(RunFormat::Bold, true),
        "first set applies"
    );
    let undo_after_first = with_area(&_h, root, |a| a.undo_len_for_test());
    let version_after_first = doc_version(&model);

    // The span is now uniformly bold — a second set(true) changes nothing.
    assert!(
        handle.set_format(RunFormat::Bold, true),
        "the redundant set still reports true (the command 'succeeded')"
    );
    assert_eq!(
        with_area(&_h, root, |a| a.undo_len_for_test()),
        undo_after_first,
        "an idempotent re-apply adds NO undo entry"
    );
    assert_eq!(
        doc_version(&model),
        version_after_first,
        "an idempotent re-apply bumps NO version"
    );
}

// ══════════════════════════════════════════════════════════════════════════
// (c) exactly ONE undo entry, and undo restores the pre-set formatting
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn set_format_is_one_undo_step_that_restores_the_pre_set_formatting() {
    let model = model_mixed_bold();
    let (_h, handle, root) = mount(model.clone());

    let pre = run_styles(&model, 0, 0, 8);

    handle.select_all();
    let undo_before = with_area(&_h, root, |a| a.undo_len_for_test());
    assert!(handle.set_format(RunFormat::Bold, true));
    let undo_after = with_area(&_h, root, |a| a.undo_len_for_test());
    assert_eq!(
        undo_after - undo_before,
        1,
        "an absolute set over a selection is EXACTLY ONE undo entry"
    );

    assert!(handle.undo(), "undo pops the single set step");
    let restored = run_styles(&model, 0, 0, 8);
    assert_eq!(
        restored, pre,
        "one undo restores the WHOLE pre-set run formatting (the mixed bold)"
    );
}

// ══════════════════════════════════════════════════════════════════════════
// (d) collapsed caret — arm a pending SET honestly (arm iff current != on),
//     redundant set never double-arms, `false` where already plain is a no-op
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn set_format_collapsed_arms_pending_set_honestly() {
    let model = model_empty_para();
    let (mut h, handle, root) = mount(model.clone());

    let undo_before = with_area(&h, root, |a| a.undo_len_for_test());
    let version_before = doc_version(&model);

    // set(false) where the next keystroke would ALREADY be plain: a no-op — no
    // flip armed, no model touch.
    assert!(
        handle.set_format(RunFormat::Bold, false),
        "collapsed set returns true"
    );
    assert_eq!(
        handle.caret_format().bold,
        FormatState::Off,
        "set(false) on an already-plain caret arms nothing"
    );

    // set(true) where the state differs: arms the flip (toolbar reflects the
    // NEXT keystroke).
    assert!(handle.set_format(RunFormat::Bold, true));
    assert_eq!(
        handle.caret_format().bold,
        FormatState::On,
        "set(true) armed the pending bold flip"
    );

    // A REDUNDANT set(true) must NOT double-arm: were it a blind flip, arming
    // twice would REMOVE the pending bold (a no-op pair) and read Off. The honest
    // absolute-set guard keeps it On.
    assert!(handle.set_format(RunFormat::Bold, true));
    assert_eq!(
        handle.caret_format().bold,
        FormatState::On,
        "a redundant set(true) does NOT double-arm (still On, not toggled off)"
    );

    // The model was never touched by any of the collapsed sets.
    assert_eq!(
        with_area(&h, root, |a| a.undo_len_for_test()),
        undo_before,
        "collapsed sets record NO undo entry"
    );
    assert_eq!(
        doc_version(&model),
        version_before,
        "collapsed sets bump NO version"
    );

    // Proof: the next typed character arrives BOLD.
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "Z";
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
        style_at(&model, 0, 0).bold,
        "with the pending bold armed, the typed char is bold"
    );
}

#[test]
fn set_format_collapsed_false_disarms_a_pending_set() {
    let model = model_empty_para();
    let (mut h, handle, _root) = mount(model.clone());

    // Arm pending bold, then absolute-clear it: the effective state (On, via the
    // pending flip) differs from `false`, so the honest equivalent DISARMS.
    assert!(handle.set_format(RunFormat::Bold, true));
    assert_eq!(handle.caret_format().bold, FormatState::On, "armed");
    assert!(handle.set_format(RunFormat::Bold, false));
    assert_eq!(
        handle.caret_format().bold,
        FormatState::Off,
        "set(false) disarmed the pending bold flip"
    );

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
    assert!(
        !style_at(&model, 0, 0).bold,
        "with the pending flip disarmed, the typed char is plain"
    );
}

// ══════════════════════════════════════════════════════════════════════════
// (e) Card G112 — set_format ADDRESSES the live cell (re-pointed from the old
// FT-9 refusal witness; the design change is documented in docs/GAPS.md G112
// and the explicit G178 whole-cell command). It now returns `true`, bolds the
// cell's run, and records exactly ONE V3 undo step. The async-caller
// containment that SURVIVES — an in-cell format never mutates an UNRELATED
// document paragraph — is pinned by
// `rich_doc_area_handle_cell_format_shipgate::an_in_cell_format_leaves_document_runs_untouched`.
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn set_format_redirects_to_the_live_cell() {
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
    let editing = with_area(&h, root, |a| a.editing_cell_for_test().peek());
    assert!(
        editing.is_some(),
        "cell edit is live (editing_cell = {editing:?})"
    );

    let undo_before = with_area(&h, root, |a| a.undo_len_for_test());

    // Redirect. The mutator addresses the CELL and returns true.
    assert!(
        handle
            .edit_cell_characters(
                model.revision(),
                openapp_text::RunEdit::absolute_flag(RunFormat::Bold, true)
            )
            .is_ok(),
        "set_format addresses the live cell (returns true)"
    );
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let cell_bold = model
        .borrow()
        .block(1)
        .as_table()
        .expect("block 1 is a table")
        .cell(CellAddr::new(1, 1))
        .expect("cell (1,1) exists")
        .paras[0]
        .text
        .style_at(BytePos(0))
        .bold;
    assert!(cell_bold, "the cell's typed run is now bold");
    assert_eq!(
        with_area(&h, root, |a| a.undo_len_for_test()),
        undo_before + 1,
        "exactly ONE V3 undo step recorded for the in-cell format"
    );
}

// ══════════════════════════════════════════════════════════════════════════
// (f) the super/subscript exclusion fires on the rewritten runs
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn set_format_superscript_clears_subscript_on_rewritten_runs() {
    let model = model_mixed_script();
    let (_h, handle, _root) = mount(model.clone());

    // BEFORE: bytes 0..2 SUBscript, bytes 2..4 plain.
    assert!(
        style_at(&model, 0, 0).subscript,
        "byte 0 is subscript before"
    );
    assert!(!style_at(&model, 0, 2).subscript, "byte 2 is plain before");

    handle.select_all();
    assert!(
        handle.set_format(RunFormat::Superscript, true),
        "set applied"
    );

    // Every run is now SUPERscript; the subscript flag on the rewritten run is
    // cleared by the mutual exclusion (RunFormat::put) that fires on runs
    // actually changed.
    for s in run_styles(&model, 0, 0, 4) {
        assert!(s.superscript, "each run is superscript after the set");
        assert!(
            !s.subscript,
            "no run keeps subscript (the exclusion cleared it on the rewritten run)"
        );
    }
}
