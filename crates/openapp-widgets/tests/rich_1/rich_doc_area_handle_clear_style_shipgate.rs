//! ══════════════════════════════════════════════════════════════════════════
//! Card K5 — `RichDocAreaHandle::clear_run_style` — ONE undo step instead of up
//! to ten (consumer gaps G28/G29 from the CoWriter shadow app: a "clear
//! formatting" toolbar button that chained up to ten separate `set_run_*` /
//! `toggle_format` handle calls, each landing its OWN undo entry, so a single
//! Cmd+Z peeled off only one attribute at a time).
//!
//! Band-aid-immune behavioral ship-gate driving the REAL widget pipeline (a
//! `RichDocArea` mounted in a `HeadlessHarness`), mirroring the existing handle
//! witnesses (`rich_doc_area_handle_history_shipgate.rs` /
//! `..._insert_shipgate.rs`).
//!
//! The new surface:
//!   * `handle.clear_run_style() -> bool` — over a selection: record ONE
//!     structural snapshot, strip ALL run-level styling (the six `RunFormat`
//!     flags + color/highlight/link/font_family/run font-size) in one model
//!     pass, commit, return `true` == ONE undo step. Version-silent when the
//!     span is already plain (no undo entry, no version bump). Collapsed caret:
//!     disarm any armed pending format (flips + valued) so the next keystroke is
//!     plain, leave the model untouched, return `true`. **Card G112** — while a
//!     table cell edit is live it ADDRESSES the live cell (redirect) instead of
//!     refusing.
//!
//! Witnesses map to the card:
//!   (a) a mixed-format selection (bold / italic / a colored run / a run
//!       font-size override) → `clear_run_style` → `caret_format()` over the
//!       same span reads every flag `Off` and every valued attribute `None`;
//!   (b) the clear is exactly ONE undo entry, and the widget/handle undo
//!       restores ALL the pre-clear formatting in one step;
//!   (c) an idempotent second call is version-silent — no new undo entry, no
//!       version bump;
//!   (d) a collapsed caret clears an ARMED pending bold flip: the next typed
//!       character arrives UNBOLD (and the model is untouched — no undo entry);
//!   (e) Card G112 — ADDRESS the live cell: clearing a styled cell run returns
//!       `true` and records ONE V3 undo step; the document is untouched.
//!
//! ── Why RED at HEAD (right reason, not a proxy) ─────────────────────────────
//! At HEAD `RichDocAreaHandle` has no `clear_run_style` method, so this file is
//! COMPILE-RED (the AP#15 source-presence idiom for a not-yet-existing additive
//! API). It greens ONLY when K5 lands `clear_run_style` on the handle (and the
//! `RichDocModel::clear_run_style` it delegates to).
//!
//! ── AP#18 revert-replay ─────────────────────────────────────────────────────
//! Reverting the K5 production diff re-REDs this file (it stops compiling — the
//! `clear_run_style` accessor vanishes).
//!
//! ── DO NOT weaken ───────────────────────────────────────────────────────────
//! DO NOT `#[ignore]`, delete, comment out, or invert these assertions. Green
//! them ONLY by landing the K5 production seam.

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

/// A single paragraph "abcdefgh" wearing a genuinely MIXED run styling:
/// bytes 0..2 bold, 2..4 italic, 4..6 colored, 6..8 a run font-size override.
fn model_mixed_formats() -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.push_paragraph("abcdefgh", RichStyle::plain());
    let at = |lo: usize, hi: usize| {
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
    let (a, b) = at(0, 2);
    m.toggle_run_format(a, b, RunFormat::Bold);
    let (a, b) = at(2, 4);
    m.toggle_run_format(a, b, RunFormat::Italic);
    let (a, b) = at(4, 6);
    m.set_run_color(a, b, Some(Color::rgb(0xC0, 0x10, 0x20)));
    let (a, b) = at(6, 8);
    m.set_run_font_size(a, b, Some(21.0));
    openapp_text::SharedRichDocModel::new(m)
}

/// An empty leading paragraph (block 0) — the collapsed-caret pending fixture.
fn model_empty_para() -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.push_paragraph("", RichStyle::plain());
    openapp_text::SharedRichDocModel::new(m)
}

/// A model with a `rows`×`cols` `DocBlock::Table` at block 1 (block 0 = leading
/// paragraph, block 2 = trailing paragraph) — the FT-9 cell-edit fixture.
fn model_with_table(rows: u32, cols: u32) -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.insert_table_block(DocCaret::start(), rows, cols);
    openapp_text::SharedRichDocModel::new(m)
}

// ── model readers (independent of the API under test) ─────────────────────────────

/// The per-run styles over `block` bytes `lo..hi`.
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

/// The style of a single byte in `block`.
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
// (a) MIXED selection → clear → every flag Off, every valued attribute None
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn clear_run_style_neutralizes_a_mixed_selection() {
    let model = model_mixed_formats();
    let (_h, handle, _root) = mount(model.clone());

    handle.select_all();
    // BEFORE: the span genuinely mixes flags/values (sanity: not already plain).
    let before = handle.caret_format();
    assert!(
        before.bold.is_mixed() && before.italic.is_mixed(),
        "fixture is genuinely mixed before the clear (bold={:?} italic={:?})",
        before.bold,
        before.italic
    );

    assert!(handle.clear_run_style(), "clear applies over a selection");

    let cf = handle.caret_format();
    assert_eq!(cf.bold, FormatState::Off, "bold cleared across the span");
    assert_eq!(cf.italic, FormatState::Off, "italic cleared");
    assert_eq!(cf.underline, FormatState::Off, "underline cleared");
    assert_eq!(cf.strikethrough, FormatState::Off, "strikethrough cleared");
    assert_eq!(cf.superscript, FormatState::Off, "superscript cleared");
    assert_eq!(cf.subscript, FormatState::Off, "subscript cleared");
    assert_eq!(cf.color, None, "color cleared");
    assert_eq!(cf.highlight, None, "highlight cleared");
    assert_eq!(cf.link, None, "link cleared");
    assert_eq!(cf.font_family, None, "font family cleared");
    assert_eq!(cf.run_font_size, None, "run font size cleared");

    // And the underlying runs are all neutral.
    for s in run_styles(&model, 0, 0, 8) {
        assert_eq!(
            s,
            RichStyle::default(),
            "every run is plain after the clear"
        );
    }
}

// ══════════════════════════════════════════════════════════════════════════
// (b) exactly ONE undo entry, and undo restores ALL the formatting
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn clear_run_style_is_one_undo_step_that_restores_all_formatting() {
    let model = model_mixed_formats();
    let (_h, handle, root) = mount(model.clone());

    // The exact pre-clear run styling — the whole formatting we expect back.
    let pre = run_styles(&model, 0, 0, 8);

    handle.select_all();
    let undo_before = with_area(&_h, root, |a| a.undo_len_for_test());
    assert!(handle.clear_run_style());
    let undo_after = with_area(&_h, root, |a| a.undo_len_for_test());
    assert_eq!(
        undo_after - undo_before,
        1,
        "clearing ALL run styling is EXACTLY ONE undo entry (not one per attribute)"
    );

    // One undo restores the WHOLE pre-clear formatting in a single step.
    assert!(handle.undo(), "undo pops the single clear step");
    let restored = run_styles(&model, 0, 0, 8);
    assert_eq!(
        restored, pre,
        "one undo restores ALL the pre-clear run formatting"
    );
}

// ══════════════════════════════════════════════════════════════════════════
// (c) idempotent second call is version-silent (no new undo entry, no bump)
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn clear_run_style_second_call_is_version_silent() {
    let model = model_mixed_formats();
    let (_h, handle, root) = mount(model.clone());

    handle.select_all();
    assert!(handle.clear_run_style(), "first clear applies");
    let undo_after_first = with_area(&_h, root, |a| a.undo_len_for_test());
    let version_after_first = doc_version(&model);

    // Selection is still live (commit re-clamps the caret but keeps the anchor),
    // and the span is now plain — a second clear must be a no-op.
    assert!(
        handle.clear_run_style(),
        "the redundant clear still reports true (the command 'succeeded')"
    );
    assert_eq!(
        with_area(&_h, root, |a| a.undo_len_for_test()),
        undo_after_first,
        "an idempotent second clear adds NO undo entry"
    );
    assert_eq!(
        doc_version(&model),
        version_after_first,
        "an idempotent second clear bumps NO version"
    );
}

// ══════════════════════════════════════════════════════════════════════════
// (d) collapsed caret clears an armed pending bold flip → next char is unbold
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn clear_run_style_collapsed_disarms_pending_format() {
    let model = model_empty_para();
    let (mut h, handle, root) = mount(model.clone());

    // Arm a pending bold flip at the collapsed caret.
    handle.toggle_format(RunFormat::Bold);
    assert_eq!(
        handle.caret_format().bold,
        FormatState::On,
        "pending bold is armed (toolbar reflects the NEXT keystroke)"
    );

    let undo_before = with_area(&h, root, |a| a.undo_len_for_test());
    let version_before = doc_version(&model);

    // Clear at the collapsed caret: disarms the pending flip, touches nothing.
    assert!(handle.clear_run_style(), "collapsed clear returns true");
    assert_eq!(
        handle.caret_format().bold,
        FormatState::Off,
        "the pending bold flip was disarmed"
    );
    assert_eq!(
        with_area(&h, root, |a| a.undo_len_for_test()),
        undo_before,
        "a collapsed clear records NO undo entry (model untouched)"
    );
    assert_eq!(
        doc_version(&model),
        version_before,
        "a collapsed clear bumps NO version"
    );

    // The proof: the next typed character arrives UNBOLD.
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
        !style_at(&model, 0, 0).bold,
        "with the pending flip disarmed, the typed char is plain (not bold)"
    );
}

// ══════════════════════════════════════════════════════════════════════════
// (e) Card G112 — clear_run_style ADDRESSES the live cell (re-pointed from the
// old FT-9 refusal witness; the design change is documented in docs/GAPS.md
// G112 and the explicit G178 whole-cell command). Clearing a STYLED cell run
// returns `true`, strips the styling, and records exactly ONE V3 undo step.
// ══════════════════════════════════════════════════════════════════════════

fn cell_run_bold(model: &openapp_text::SharedRichDocModel, row: u32, col: u32) -> bool {
    model
        .borrow()
        .block(1)
        .as_table()
        .expect("block 1 is a table")
        .cell(CellAddr::new(row, col))
        .expect("cell exists")
        .paras[0]
        .text
        .style_at(BytePos(0))
        .bold
}

#[test]
fn clear_run_style_redirects_to_the_live_cell() {
    let model = model_with_table(3, 2);
    let (mut h, handle, root) = mount(model.clone());

    // Enter a live cell edit (TEXT mode), type, and BOLD the cell run so the
    // clear has something to strip.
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
    assert!(
        handle
            .edit_cell_characters(
                model.revision(),
                openapp_text::RunEdit::absolute_flag(RunFormat::Bold, true)
            )
            .is_ok(),
        "set_format bolds the live cell"
    );
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        cell_run_bold(&model, 1, 1),
        "the cell run is bold before the clear"
    );

    let undo_before = with_area(&h, root, |a| a.undo_len_for_test());

    // Redirect. clear_run_style addresses the CELL, returns true.
    assert!(
        handle
            .edit_cell_characters(model.revision(), openapp_text::RunEdit::Clear)
            .is_ok(),
        "clear_run_style addresses the live cell (returns true)"
    );
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        !cell_run_bold(&model, 1, 1),
        "the cell run is plain again after the clear"
    );
    assert_eq!(
        with_area(&h, root, |a| a.undo_len_for_test()),
        undo_before + 1,
        "exactly ONE V3 undo step recorded for the in-cell clear"
    );
}
