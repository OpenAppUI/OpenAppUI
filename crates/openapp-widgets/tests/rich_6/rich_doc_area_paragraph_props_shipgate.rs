//! ══════════════════════════════════════════════════════════════════════════
//! Card RDA-PP C4 — `RichDocAreaHandle` paragraph-property ops + `CaretFormat`
//! read-back for `line_spacing` + `number_style`. Band-aid-immune behavioral
//! ship-gate driving the REAL widget pipeline (a `RichDocArea` mounted in a
//! `HeadlessHarness`), mirroring `set_alignment`'s handle seam exactly.
//! ══════════════════════════════════════════════════════════════════════════
//!
//! The two new handle ops (`set_line_spacing` / `set_number_style`) are the
//! toolbar/app-menu programmatic seam for the C1/C2/C3 model+layout work. Each
//! must:
//!   (a) apply to EVERY spanned paragraph and SKIP atomic blocks (a `Rule`
//!       between paragraphs stays a rule; both paragraphs flanking it change);
//!   (b) form exactly ONE `DocHistory` undo step — a single `handle.undo()`
//!       restores the whole ranged edit; `handle.redo()` re-applies it;
//!   (c) be reflected by `caret_format()`: a uniform span reads
//!       `Some(value)`, a mixed span reads `None`, a collapsed caret reads its
//!       own paragraph;
//!   (d) address the live cell paragraph through the native session, preserve
//!       the body and stable cell identities, and keep independent undo steps;
//!   (e) drive a real relayout + repaint: after doubling the line spacing the
//!       document's rasterized ink grows TALLER (the version-bump/full-damage
//!       path fired end to end, and layout honored the multiplier).
//!
//! ── Why RED at HEAD (right reason, not a proxy) ─────────────────────────────
//! At HEAD `RichDocAreaHandle` has no `set_line_spacing` / `set_number_style`
//! and `CaretFormat` has no `line_spacing` / `number_style` field, so this file
//! is COMPILE-RED (the AP#15 source-presence idiom for a not-yet-existing API).
//! It greens ONLY when C4 lands those methods + fields in `rich_doc_area.rs`.
//!
//! ── AP#18 revert-replay ─────────────────────────────────────────────────────
//! Reverting the C4 production diff re-REDs this file (it stops compiling —
//! the handle ops / `CaretFormat` fields vanish).
//!
//! ── DO NOT weaken ───────────────────────────────────────────────────────────
//! DO NOT `#[ignore]`, delete, comment out, or invert these assertions. Green
//! them ONLY by landing the C4 production seam in `rich_doc_area.rs`.

#![forbid(unsafe_code)]

use openapp_widget::Styled as _;
use std::any::Any;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_text::{DocCaret, NumberStyle, RichDocModel, RichStyle};
use openapp_widget::WidgetApp;
use openapp_widgets::{rich_doc_area_shared, RichDocArea, RichDocAreaHandle};

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};
/// `rich_doc_area::PAD` (content inset) — a click just inside it focuses the
/// widget and lands the caret in the leading paragraph.
const PAD: f32 = 16.0;

// ── mount ───────────────────────────────────────────────────────────────────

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

// ── model fixtures ────────────────────────────────────────────────────────────

/// `push_paragraph` seeds over the pristine empty block 0, so `"Alpha"` lands at
/// block 0, the horizontal `Rule` (ATOMIC) at block 1, and `"Bravo"` at block 2.
/// A `select_all` span covers blocks 0..=2, straddling the atomic rule.
fn model_para_rule_para() -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.push_paragraph("Alpha", RichStyle::plain());
    m.push_rule();
    m.push_paragraph("Bravo", RichStyle::plain());
    openapp_text::SharedRichDocModel::new(m)
}

/// `new()` seeds block 0; append `"Second line here"` (block 1). Two plain
/// paragraphs, no atomics.
fn model_two_paras() -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "First line here");
    m.push_paragraph("Second line here", RichStyle::plain());
    openapp_text::SharedRichDocModel::new(m)
}

/// A model with a `rows`×`cols` `DocBlock::Table` at block 1 (block 0 = leading
/// paragraph, block 2 = trailing paragraph).
fn model_with_table(rows: u32, cols: u32) -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.insert_table_block(DocCaret::start(), rows, cols);
    openapp_text::SharedRichDocModel::new(m)
}

// ── model prop readers (independent of the read-back under test) ──────────────

fn line_spacing_at(model: &openapp_text::SharedRichDocModel, block: usize) -> Option<f32> {
    model
        .borrow()
        .block(block)
        .as_paragraph()
        .map(|p| p.props().line_spacing)
}

fn number_style_at(model: &openapp_text::SharedRichDocModel, block: usize) -> Option<NumberStyle> {
    model
        .borrow()
        .block(block)
        .as_paragraph()
        .map(|p| p.props().number_style)
}

fn is_rule(model: &openapp_text::SharedRichDocModel, block: usize) -> bool {
    model.borrow().block(block).is_rule()
}

fn doc_version(model: &openapp_text::SharedRichDocModel) -> u64 {
    model.borrow().version()
}

// ── keyboard helpers ──────────────────────────────────────────────────────────

/// The center of table cell (row, col) in window space (block 1 = the table).
fn cell_center(h: &HeadlessHarness<WidgetApp>, root: WidgetId, row: u32, col: u32) -> Point {
    let rect = with_area(h, root, |a| a.table_cell_rect_for_test(1, row, col))
        .expect("table cell rect published");
    Point::new(
        rect.origin.x + rect.size.width / 2.0,
        rect.origin.y + rect.size.height / 2.0,
    )
}

// ── framebuffer ink-extent (real Skia raster) ─────────────────────────────────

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
// (a) RANGED APPLICATION + ATOMIC SKIP
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn set_line_spacing_over_selection_applies_to_every_paragraph_skips_rule() {
    let model = model_para_rule_para();
    let (mut _h, handle, _root) = mount(model.clone());

    handle.select_all();
    handle.set_line_spacing(2.0);

    // Both paragraphs flanking the atomic rule changed…
    assert_eq!(
        line_spacing_at(&model, 0),
        Some(2.0),
        "block 0 (before rule)"
    );
    assert_eq!(
        line_spacing_at(&model, 2),
        Some(2.0),
        "block 2 (after rule)"
    );
    // …and the atomic rule was SKIPPED (still a rule, not corrupted).
    assert!(is_rule(&model, 1), "block 1 stays an atomic rule");
}

#[test]
fn set_number_style_over_selection_applies_to_every_paragraph_skips_rule() {
    let model = model_para_rule_para();
    let (mut _h, handle, _root) = mount(model.clone());

    handle.select_all();
    handle.set_number_style(NumberStyle::Decimal);

    assert_eq!(
        number_style_at(&model, 0),
        Some(NumberStyle::Decimal),
        "block 0"
    );
    assert_eq!(
        number_style_at(&model, 2),
        Some(NumberStyle::Decimal),
        "block 2"
    );
    assert!(is_rule(&model, 1), "block 1 stays an atomic rule");
}

// ══════════════════════════════════════════════════════════════════════════
// (b) ONE UNDO STEP (restores the whole ranged edit) + REDO
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn set_line_spacing_is_one_undo_step_restoring_all_paragraphs() {
    let model = model_para_rule_para();
    let (mut _h, handle, _root) = mount(model.clone());

    handle.select_all();
    handle.set_line_spacing(2.0);
    assert_eq!(line_spacing_at(&model, 0), Some(2.0));
    assert_eq!(line_spacing_at(&model, 2), Some(2.0));

    // ONE undo restores EVERY spanned paragraph back to the 1.0 default.
    assert!(handle.undo(), "one undo step applied");
    assert_eq!(line_spacing_at(&model, 0), Some(1.0), "block 0 restored");
    assert_eq!(line_spacing_at(&model, 2), Some(1.0), "block 2 restored");

    // Redo re-applies the whole edit.
    assert!(handle.redo(), "redo re-applies");
    assert_eq!(line_spacing_at(&model, 0), Some(2.0), "block 0 re-applied");
    assert_eq!(line_spacing_at(&model, 2), Some(2.0), "block 2 re-applied");
}

#[test]
fn set_number_style_is_one_undo_step_restoring_all_paragraphs() {
    let model = model_para_rule_para();
    let (mut _h, handle, _root) = mount(model.clone());

    handle.select_all();
    handle.set_number_style(NumberStyle::LowerRoman);
    assert_eq!(number_style_at(&model, 0), Some(NumberStyle::LowerRoman));
    assert_eq!(number_style_at(&model, 2), Some(NumberStyle::LowerRoman));

    assert!(handle.undo(), "one undo step applied");
    assert_eq!(
        number_style_at(&model, 0),
        Some(NumberStyle::Auto),
        "block 0 restored"
    );
    assert_eq!(
        number_style_at(&model, 2),
        Some(NumberStyle::Auto),
        "block 2 restored"
    );

    assert!(handle.redo(), "redo re-applies");
    assert_eq!(number_style_at(&model, 0), Some(NumberStyle::LowerRoman));
    assert_eq!(number_style_at(&model, 2), Some(NumberStyle::LowerRoman));
}

// ══════════════════════════════════════════════════════════════════════════
// (c) caret_format() READ-BACK — uniform Some, mixed None, collapsed = paragraph
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn caret_format_reads_uniform_line_spacing_and_number_style() {
    let model = model_two_paras();
    let (mut _h, handle, _root) = mount(model.clone());

    handle.select_all();
    handle.set_line_spacing(2.0);
    handle.set_number_style(NumberStyle::UpperAlpha);

    // Selection still spans both paragraphs; they agree → Some(value).
    let fmt = handle.caret_format();
    assert_eq!(fmt.line_spacing, Some(2.0), "uniform line spacing");
    assert_eq!(
        fmt.number_style,
        Some(NumberStyle::UpperAlpha),
        "uniform number style"
    );
}

#[test]
fn caret_format_reads_none_when_paragraphs_disagree() {
    let model = model_two_paras();
    let (mut _h, handle, _root) = mount(model.clone());

    // Uniform 2.0 / Decimal everywhere, then diverge block 1 DIRECTLY on the
    // model (fixture construction — independent of the read-back under test).
    handle.select_all();
    handle.set_line_spacing(2.0);
    handle.set_number_style(NumberStyle::Decimal);
    {
        let mut m = model.borrow_mut();
        let c = DocCaret {
            block: 1,
            pos: openapp_text::BytePos(0),
        };
        m.set_line_spacing(c, c, 1.5);
        m.set_number_style(c, c, NumberStyle::LowerRoman);
    }

    // The select_all span still covers both (disagreeing) paragraphs → None on
    // BOTH new axes.
    let fmt = handle.caret_format();
    assert_eq!(fmt.line_spacing, None, "mixed line spacing → None");
    assert_eq!(fmt.number_style, None, "mixed number style → None");
}

#[test]
fn caret_format_collapsed_caret_reads_its_own_paragraph() {
    let model = model_two_paras();
    // Distinct props per paragraph so the collapsed read is unambiguous.
    {
        let mut m = model.borrow_mut();
        let c0 = DocCaret {
            block: 0,
            pos: openapp_text::BytePos(0),
        };
        m.set_line_spacing(c0, c0, 2.0);
        m.set_number_style(c0, c0, NumberStyle::Decimal);
        let c1 = DocCaret {
            block: 1,
            pos: openapp_text::BytePos(0),
        };
        m.set_line_spacing(c1, c1, 1.5);
        m.set_number_style(c1, c1, NumberStyle::LowerRoman);
    }
    let (mut h, handle, _root) = mount(model.clone());

    // After mount the collapsed caret sits in block 0.
    let f0 = handle.caret_format();
    assert_eq!(
        f0.line_spacing,
        Some(2.0),
        "collapsed in block 0 → its spacing"
    );
    assert_eq!(
        f0.number_style,
        Some(NumberStyle::Decimal),
        "collapsed in block 0 → its style"
    );

    // Move the collapsed caret into block 1 (ArrowDown crosses the paragraph
    // boundary; no shift = no selection).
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
    let f1 = handle.caret_format();
    assert_eq!(
        f1.line_spacing,
        Some(1.5),
        "collapsed in block 1 → its spacing"
    );
    assert_eq!(
        f1.number_style,
        Some(NumberStyle::LowerRoman),
        "collapsed in block 1 → its style"
    );
}

// ══════════════════════════════════════════════════════════════════════════
// (d) CELL PARAGRAPH COMMANDS — native identity and independent history
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn paragraph_prop_ops_address_live_cell_with_independent_history() {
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

    let active = handle.active_cell();
    assert_eq!(
        active,
        Some((
            handle.block_id_for_test(1),
            openapp_model::CellAddr::new(1, 1)
        ))
    );
    let identities = || {
        let doc = model.borrow_untracked();
        let table = doc
            .block(1)
            .as_table()
            .expect("the addressed table survives");
        (
            table.id(),
            (0..3).map(|row| table.row_id(row)).collect::<Vec<_>>(),
            (0..2).map(|col| table.col_id(col)).collect::<Vec<_>>(),
        )
    };
    let original_ids = identities();
    let body = || {
        let doc = model.borrow_untracked();
        (0..doc.block_count())
            .filter_map(|block| {
                doc.block(block)
                    .as_paragraph()
                    .map(|p| (p.id(), p.props(), p.text().as_str().to_owned()))
            })
            .collect::<Vec<_>>()
    };
    let original_body = body();
    let check = |h: &HeadlessHarness<WidgetApp>, spacing, numbering| {
        assert_eq!(
            handle.active_cell(),
            active,
            "the native session still addresses the same cell"
        );
        assert_eq!(
            with_area(h, root, |a| a.editing_cell_for_test().peek()),
            editing,
            "paragraph commands and history keep text editing live"
        );
        assert_eq!(
            identities(),
            original_ids,
            "table, row and column identities survive every history step"
        );
        assert_eq!(
            body(),
            original_body,
            "all body paragraph text, properties and identities stay unchanged"
        );
        let doc = model.borrow_untracked();
        let table = doc.block(1).as_table().unwrap();
        for row in 0..3 {
            for col in 0..2 {
                let cell = table.cell_or_default(row, col);
                if (row, col) == (1, 1) {
                    assert_eq!(
                        cell.flat_text(),
                        "x",
                        "formatting never edits the addressed cell text"
                    );
                    assert_eq!(cell.paras.len(), 1);
                    assert_eq!(cell.paras[0].props, openapp_text::ParagraphProps::default()
                        .with_line_spacing(spacing)
                        .with_number_style(numbering), "the actual addressed paragraph carries precisely the expected two overrides");
                } else {
                    assert!(cell.flat_text().is_empty(), "other cells retain their text");
                    assert!(
                        cell.paras
                            .iter()
                            .all(|p| p.props == openapp_text::ParagraphProps::default()),
                        "other cells retain every paragraph property"
                    );
                }
            }
        }
        // Retain the original leading-body controls independently of the snapshot.
        assert_eq!(
            line_spacing_at(&model, 0),
            Some(1.0),
            "leading paragraph untouched"
        );
        assert_eq!(
            number_style_at(&model, 0),
            Some(NumberStyle::Auto),
            "leading paragraph untouched"
        );
    };
    check(&h, 1.0, NumberStyle::Auto);
    let v_before = doc_version(&model);
    handle.set_line_spacing(2.0);
    h.tick_until_idle();
    assert!(
        doc_version(&model) > v_before,
        "cell spacing is a real model mutation"
    );
    check(&h, 2.0, NumberStyle::Auto);
    let v_spacing = doc_version(&model);
    handle.set_number_style(NumberStyle::Decimal);
    h.tick_until_idle();
    assert!(
        doc_version(&model) > v_spacing,
        "cell numbering is a separate real mutation"
    );
    check(&h, 2.0, NumberStyle::Decimal);

    assert!(handle.undo(), "first native Undo removes only numbering");
    h.tick_until_idle();
    check(&h, 2.0, NumberStyle::Auto);
    assert!(
        handle.undo(),
        "second native Undo independently removes spacing"
    );
    h.tick_until_idle();
    check(&h, 1.0, NumberStyle::Auto);
    assert!(handle.redo(), "first Redo restores only spacing");
    h.tick_until_idle();
    check(&h, 2.0, NumberStyle::Auto);
    assert!(handle.redo(), "second Redo restores numbering");
    h.tick_until_idle();
    check(&h, 2.0, NumberStyle::Decimal);
}

// ══════════════════════════════════════════════════════════════════════════
// (e) LAYOUT INTEGRATION SMOKE — doubling line spacing grows the rasterized ink
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn doubling_line_spacing_relayouts_and_grows_rasterized_ink_height() {
    let model = model_two_paras();
    let (mut h, handle, _root) = mount(model.clone());
    let w = WIN.width as u32;
    let hpx = WIN.height as u32;

    let before = ink_height(&h.framebuffer_rgba(), w, hpx).expect("text rasterizes before");

    handle.select_all();
    handle.set_line_spacing(2.0);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let after = ink_height(&h.framebuffer_rgba(), w, hpx).expect("text rasterizes after");
    assert!(
        after > before,
        "doubling line spacing across the document grows the ink extent \
         (relayout + full-damage repaint fired): before={before}, after={after}"
    );
}
