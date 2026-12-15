//! **Card B4 — the BOTH-MODE behaviour matrix for `RichDocArea`.**
//!
//! The paged presentation (Wave A + B) resolves paint / hit-test / caret / AX /
//! damage geometry onto page cards, while continuous mode keeps the linear
//! scroll axis. A large family of behaviours is MODE-AGNOSTIC by design — the
//! edit engine, caret motion, selection, undo/redo and inline formatting are the
//! SAME regardless of how the document is laid out on screen. This file runs
//! each such family through BOTH a `paged(false)` and a `paged(true)` widget with
//! ONE shared driver + a `paged` mode parameter, and asserts identical model /
//! caret outcomes.
//!
//! Where geometry differs by mode (click-to-caret coordinates, the damage band),
//! the EXPECTED value is derived from the widget's OWN exposed geometry — paged
//! coords from `paged_block_fragments_for_test` / `paged_page_card_rect_for_test`,
//! continuous coords from `view_transform_probe_for_test` — never a hardcoded
//! constant, so the matrix is band-aid-immune (it tracks whatever geometry the
//! widget actually paints).
//!
//! The families (each ×2 modes):
//!   * typing / backspace / enter (the edit engine);
//!   * arrow / Home / End caret motion within a page;
//!   * Shift+Arrow + mouse-drag selection within a page;
//!   * click-to-caret onto a later block (coords from the mode's own geometry);
//!   * undo / redo of a format op;
//!   * a format-toggle flow (set → clear, neighbours untouched);
//!   * damage-band minimality on a single-line edit — granular in BOTH modes,
//!     and in PAGED mode confined to the edited PAGE's band (the A2 view-transform
//!     seam already routes the damage band through the block's paged fragment, so
//!     an edit on a page-1 block damages page 1, not the continuous-y position;
//!     this pins that seam property from the widget's damage-observable tier).
//!
//! # DO NOT
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions.

#![forbid(unsafe_code)]

use openapp_widget::Styled as _;
use openapp_widgets_testkit::EditorProbeExt as _;
use openapp_widgets_testkit::RichDocProbe as _;

use openapp_geo::{Point, Size};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{paint_solid_color, MockPainter, PaintCall};
use openapp_paint::Color;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{EventResult, Key, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::SignalScope;
use openapp_style::Theme;
use openapp_text::{BytePos, PageSetup, RichDocModel, RichStyle, StyledTextModel};
use openapp_widget::{EventCtx, InterceptionStack, Widget, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, RichDocArea};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ── shared constants (mirror the widget) ─────────────────────────────────────
const PAD: f32 = 16.0;
const CARET_W: f32 = openapp_style::stock_literals::STOCK_CARET_WIDTH;
/// The compact page shared with the other paged witnesses (400×260, 20pt
/// margins, single column) so a modest corpus carves several pages.
const COMPACT_PAGE_H: f32 = 260.0;
const COMPACT_PAGE_GAP: f32 = 24.0;
const COMPACT_MARGIN: f32 = 20.0;

/// A wide viewport tall enough that every compact page card is on-screen at
/// scroll 0 (so click-to-caret needs no scrolling).
const TALL: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 520.0,
        height: 2400.0,
    },
};

/// The default-page viewport for the simple single-page families.
const WIN: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 700.0,
        height: 500.0,
    },
};

fn compact_setup() -> PageSetup {
    (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(400.0)
        .with_page_height(COMPACT_PAGE_H)
        .with_margin_top(COMPACT_MARGIN)
        .with_margin_right(COMPACT_MARGIN)
        .with_margin_bottom(COMPACT_MARGIN)
        .with_margin_left(COMPACT_MARGIN)
        .with_column_count(1)
        .with_column_gap(COMPACT_PAGE_GAP)
}

// ── construction + driving helpers (raw dispatch, mode-parametric) ───────────

fn area_over(paged: bool, model: openapp_text::SharedRichDocModel) -> RichDocArea {
    let a = rich_doc_area_shared(model);
    if paged {
        a.paged(true)
    } else {
        a
    }
}

fn single_para(text: &str) -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.push_paragraph(text, RichStyle::plain());
    openapp_text::SharedRichDocModel::new(m)
}

/// Three short paragraphs, each forced onto its own page by an intervening page
/// break (block indices: 0 para, 1 break, 2 para, 3 break, 4 para). In
/// continuous mode the breaks are inert and the three paragraphs stack; in
/// paged mode they carve three pages — so block 4 is the LAST paragraph in
/// either presentation.
fn three_para_broken() -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    assert!(m.set_page_setup(compact_setup()));
    m.push_paragraph("Alpha paragraph zero.", RichStyle::plain());
    m.push_page_break();
    m.push_paragraph("Bravo paragraph one.", RichStyle::plain());
    m.push_page_break();
    m.push_paragraph("Charlie paragraph two.", RichStyle::plain());
    openapp_text::SharedRichDocModel::new(m)
}

// Detached-fixture paint: since `b46801d00` the pagination carve + block
// shaping run in `prepare_geometry`, NOT in `paint`
// (`geometry-implementation-report.md:66-68` — detached fixtures "explicitly
// bind/prepare … before painting"; "paint-time geometry fallback was not
// restored to satisfy old fixtures"). Bind + prepare the interaction geometry
// through the sanctioned testkit helper before painting/querying, as the
// sibling `rda_paged_caret.rs` fixture does.
fn paint(
    area: &mut RichDocArea,
    geo: &mut openapp_widgets_testkit::FixtureGeometry,
    bounds: Rect,
) -> MockPainter {
    geo.prepare(area, bounds);
    openapp_widgets_testkit::paint_into_mock_focused(area, bounds)
}

fn dispatch(
    scope: &SignalScope,
    w: &dyn Widget,
    e: &UiEvent<openapp_geo::space::Committed>,
) -> EventResult {
    let mut interception = InterceptionStack::default();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(scope, &mut interception, &mut focus_request);
    w.handle(&mut ctx, e)
}

/// A WINDOW-space click point inside `block`'s FIRST visual line, derived from
/// the MODE's own exposed geometry (never hardcoded):
///   * paged   → the block's primary fragment `paint_origin` + `clip_top_window`;
///   * continuous → the block's `view_transform_probe` window text origin.
/// The widget must have painted at `bounds` already.
fn first_line_click(area: &RichDocArea, paged: bool, block: usize) -> Point {
    if paged {
        let frags = area.probe_paged_block_fragments(block);
        let f0 = frags
            .first()
            .expect("paged block has at least one fragment");
        openapp_geo::space::Point::new(
            f0.paint_origin.x + 4.0,
            f0.clip_top_window + (f0.clip_height.min(20.0) * 0.5).max(3.0),
        )
    } else {
        let p = area
            .probe_view_transform(block)
            .expect("continuous view-transform probe");
        openapp_geo::space::Point::new(p.window_origin.x + 4.0, p.window_origin.y + 6.0)
    }
}

/// Focus + park the caret in `block`'s first line, then return `area` painted.
fn focus_caret_in(
    scope: &SignalScope,
    area: &mut RichDocArea,
    geo: &mut openapp_widgets_testkit::FixtureGeometry,
    paged: bool,
    block: usize,
    bounds: Rect,
) {
    let _ = paint(area, geo, bounds);
    let click = first_line_click(area, paged, block);
    assert_eq!(
        dispatch(scope, area, &{
            let __w606_input_0 = click.x;
            let __w606_input_1 = click.y;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseDown {
                pos: openapp_geo::space::Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        }),
        EventResult::Handled,
        "the focusing click is handled ({} mode)",
        mode_name(paged)
    );
    // A completed focusing click releases the native drag before keyboard
    // formatting; an actual held gesture must still refuse programmatic edits.
    assert_eq!(
        dispatch(
            scope,
            area,
            &openapp_platform::input_recipe::MouseUp {
                pos: openapp_geo::space::Point::<openapp_geo::space::Committed>::new(
                    click.x, click.y
                ),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build()
        ),
        EventResult::Handled
    );
}

fn mode_name(paged: bool) -> &'static str {
    if paged {
        "paged"
    } else {
        "continuous"
    }
}

fn para_text(model: &openapp_text::SharedRichDocModel, block: usize) -> String {
    model.borrow().paragraph(block).text().as_str().to_string()
}
fn style_at(model: &openapp_text::SharedRichDocModel, block: usize, i: usize) -> RichStyle {
    model
        .borrow()
        .paragraph(block)
        .text()
        .style_at(BytePos(i))
        .clone()
}

/// The caret bar color the mock paint sees (`PaintCtx` seeds `Theme::light()`).
fn caret_color() -> Color {
    openapp_style::defaults::rich_doc_area(&Theme::light()).caret
}
/// Every caret-bar `FillRect` (a `CARET_W`-wide solid fill in the caret color).
fn caret_bars(mock: &MockPainter) -> Vec<Rect> {
    let caret = caret_color();
    mock.calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::FillRect { rect, paint }
                if (rect.size.width - CARET_W).abs() < 0.2
                    && paint_solid_color(paint) == Some(caret) =>
            {
                Some(*rect)
            }
            _ => None,
        })
        .collect()
}

// ════════════════════════════════════════════════════════════════════════════
// FAMILY 1 — typing / backspace / enter (the edit engine)
// ════════════════════════════════════════════════════════════════════════════

fn run_typing_backspace_enter(paged: bool) {
    on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            let model = single_para("HELLO");
            let mut area = area_over(paged, model.clone());
            let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();
            focus_caret_in(&scope, &mut area, &mut area_geo, paged, 0, WIN);

            // Home, then type "AB" → "ABHELLO".
            dispatch(&scope, &area, &{
                let __w606_input_0 = Key::Home;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            dispatch(&scope, &area, &{
                let __w606_input_0 = "A";
                let s: &str = __w606_input_0;
                openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build()
            });
            dispatch(&scope, &area, &{
                let __w606_input_0 = "B";
                let s: &str = __w606_input_0;
                openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build()
            });
            assert_eq!(
                para_text(&model, 0),
                "ABHELLO",
                "typing inserts at the caret ({})",
                mode_name(paged)
            );

            // Backspace removes the char before the caret (the 'B').
            dispatch(&scope, &area, &{
                let __w606_input_0 = Key::Backspace;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            assert_eq!(
                para_text(&model, 0),
                "AHELLO",
                "backspace deletes the char before the caret ({})",
                mode_name(paged)
            );

            // Enter splits the paragraph at the caret (after 'A').
            assert_eq!(model.borrow().block_count(), 1, "one block before Enter");
            dispatch(&scope, &area, &{
                let __w606_input_0 = Key::Enter;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            assert_eq!(
                model.borrow().block_count(),
                2,
                "Enter splits into two blocks ({})",
                mode_name(paged)
            );
            assert_eq!(
                para_text(&model, 0),
                "A",
                "prefix block ({})",
                mode_name(paged)
            );
            assert_eq!(
                para_text(&model, 1),
                "HELLO",
                "suffix block ({})",
                mode_name(paged)
            );
        });
    });
}

#[test]
fn typing_backspace_enter_paged() {
    run_typing_backspace_enter(true);
}
#[test]
fn typing_backspace_enter_continuous() {
    run_typing_backspace_enter(false);
}

// ════════════════════════════════════════════════════════════════════════════
// FAMILY 2 — arrow / Home / End caret motion within a page
// ════════════════════════════════════════════════════════════════════════════

fn run_caret_motion(paged: bool) {
    on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            let model = single_para("HELLO WORLD");
            let mut area = area_over(paged, model.clone());
            let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();
            focus_caret_in(&scope, &mut area, &mut area_geo, paged, 0, WIN);

            dispatch(&scope, &area, &{
                let __w606_input_0 = Key::Home;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            let c = area.probe().doc_caret();
            assert_eq!(
                (c.block, c.pos.0),
                (0, 0),
                "Home → line start ({})",
                mode_name(paged)
            );

            dispatch(&scope, &area, &{
                let __w606_input_0 = Key::End;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            let c = area.probe().doc_caret();
            assert_eq!(
                (c.block, c.pos.0),
                (0, 11),
                "End → line end ({})",
                mode_name(paged)
            );

            dispatch(&scope, &area, &{
                let __w606_input_0 = Key::ArrowLeft;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            assert_eq!(
                area.probe().doc_caret().pos.0,
                10,
                "ArrowLeft ({})",
                mode_name(paged)
            );
            dispatch(&scope, &area, &{
                let __w606_input_0 = Key::ArrowRight;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            assert_eq!(
                area.probe().doc_caret().pos.0,
                11,
                "ArrowRight ({})",
                mode_name(paged)
            );

            // The caret never left block 0 (motion within a page).
            assert_eq!(
                area.probe().doc_caret().block,
                0,
                "still in block 0 ({})",
                mode_name(paged)
            );
        });
    });
}

#[test]
fn caret_motion_paged() {
    run_caret_motion(true);
}
#[test]
fn caret_motion_continuous() {
    run_caret_motion(false);
}

// ════════════════════════════════════════════════════════════════════════════
// FAMILY 3 — Shift+Arrow + mouse-drag selection within a page
// ════════════════════════════════════════════════════════════════════════════

fn run_selection(paged: bool) {
    on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            let model = single_para("HELLO WORLD");
            let mut area = area_over(paged, model.clone());
            let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();
            focus_caret_in(&scope, &mut area, &mut area_geo, paged, 0, WIN);

            // Shift+ArrowRight ×5 from Home selects "HELLO" (bytes 0..5).
            dispatch(&scope, &area, &{
                let __w606_input_0 = Key::Home;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            for _ in 0..5 {
                dispatch(&scope, &area, &{
                    let __w606_input_0 = Key::ArrowRight;
                    let k: Key = __w606_input_0;
                    openapp_platform::input_recipe::KeyDown {
                        key: k,
                        modifiers: Modifiers::NONE.with_shift(true),
                        repeat: false,
                    }
                    .build()
                });
            }
            let (a, b) = area
                .selection_for_test()
                .expect("Shift+Arrow forms a selection");
            let (lo, hi) = if a.pos.0 <= b.pos.0 { (a, b) } else { (b, a) };
            assert_eq!(
                (lo.block, lo.pos.0, hi.block, hi.pos.0),
                (0, 0, 0, 5),
                "Shift+Arrow×5 selects bytes 0..5 ({})",
                mode_name(paged)
            );

            // Collapse, then mouse-DRAG from the first-line start rightward.
            dispatch(&scope, &area, &{
                let __w606_input_0 = Key::Home;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            let start = first_line_click(&area, paged, 0);
            dispatch(&scope, &area, &{
                let __w606_input_0 = start.x;
                let __w606_input_1 = start.y;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            });
            dispatch(&scope, &area, &{
                let __w606_input_0 = start.x + 80.0;
                let __w606_input_1 = start.y;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseMove {
                    pos: openapp_geo::space::Point::new(x, y),
                    modifiers: Modifiers::NONE,
                }
                .build()
            });
            dispatch(&scope, &area, &{
                let __w606_input_0 = start.x + 80.0;
                let __w606_input_1 = start.y;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseUp {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build()
            });
            let (a, b) = area
                .selection_for_test()
                .expect("the drag forms a selection");
            assert_eq!(
                a.block,
                0,
                "drag selection in block 0 ({})",
                mode_name(paged)
            );
            assert!(
                a.pos.0 != b.pos.0,
                "the drag selection is non-empty ({})",
                mode_name(paged)
            );
        });
    });
}

#[test]
fn selection_paged() {
    run_selection(true);
}
#[test]
fn selection_continuous() {
    run_selection(false);
}

// ════════════════════════════════════════════════════════════════════════════
// FAMILY 4 — click-to-caret onto a later block (coords from the mode's geometry)
// ════════════════════════════════════════════════════════════════════════════

fn run_click_to_caret(paged: bool) {
    on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            let model = three_para_broken();
            let mut area = area_over(paged, model.clone());
            let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();
            // A tall viewport keeps every page card on-screen (paged) so no
            // scrolling is needed to reach the last paragraph.
            let _ = paint(&mut area, &mut area_geo, TALL);

            // Block 4 is the LAST paragraph in either presentation.
            let click = first_line_click(&area, paged, 4);
            assert_eq!(
                dispatch(&scope, &area, &{
                    let __w606_input_0 = click.x;
                    let __w606_input_1 = click.y;
                    let x: f32 = __w606_input_0;
                    let y: f32 = __w606_input_1;

                    openapp_platform::input_recipe::MouseDown {
                        pos: openapp_geo::space::Point::new(x, y),
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build()
                }),
                EventResult::Handled,
                "click on block 4 handled ({})",
                mode_name(paged)
            );
            assert_eq!(
                area.probe().doc_caret().block,
                4,
                "click-to-caret lands in the clicked block ({} — coords from its own geometry)",
                mode_name(paged)
            );
        });
    });
}

#[test]
fn click_to_caret_paged() {
    run_click_to_caret(true);
}
#[test]
fn click_to_caret_continuous() {
    run_click_to_caret(false);
}

// ════════════════════════════════════════════════════════════════════════════
// FAMILY 5 — undo / redo of a format op
// ════════════════════════════════════════════════════════════════════════════

/// Select block-0 bytes `0..n` via Home + Shift+ArrowRight×n (ASCII → 1 byte /
/// grapheme).
fn select_prefix(scope: &SignalScope, area: &RichDocArea, n: usize) {
    dispatch(scope, area, &{
        let __w606_input_0 = Key::Home;
        let k: Key = __w606_input_0;
        openapp_platform::input_recipe::KeyDown {
            key: k,
            modifiers: Modifiers::NONE,
            repeat: false,
        }
        .build()
    });
    for _ in 0..n {
        dispatch(scope, area, &{
            let __w606_input_0 = Key::ArrowRight;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::NONE.with_shift(true),
                repeat: false,
            }
            .build()
        });
    }
}

fn run_undo_redo(paged: bool) {
    on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            let model = single_para("ABCDEF");
            let mut area = area_over(paged, model.clone());
            let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();
            focus_caret_in(&scope, &mut area, &mut area_geo, paged, 0, WIN);

            // ⌘B bold over "ABC".
            select_prefix(&scope, &area, 3);
            dispatch(&scope, &area, &{
                let __w606_input_0 = "b";
                let __w606_input_1 = false;
                let c: &str = __w606_input_0;
                let shift: bool = __w606_input_1;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(c.to_string()),
                    modifiers: primary().with_shift(shift),
                    repeat: false,
                }
                .build()
            });
            assert!(
                style_at(&model, 0, 0).bold,
                "⌘B bolds the selection ({})",
                mode_name(paged)
            );
            assert!(
                !style_at(&model, 0, 3).bold,
                "byte 3 untouched ({})",
                mode_name(paged)
            );

            // ⌘Z undoes the bold.
            dispatch(&scope, &area, &{
                let __w606_input_0 = "z";
                let __w606_input_1 = false;
                let c: &str = __w606_input_0;
                let shift: bool = __w606_input_1;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(c.to_string()),
                    modifiers: primary().with_shift(shift),
                    repeat: false,
                }
                .build()
            });
            assert!(
                !style_at(&model, 0, 0).bold,
                "⌘Z restores plain ({})",
                mode_name(paged)
            );

            // ⇧⌘Z redoes it.
            dispatch(&scope, &area, &{
                let __w606_input_0 = "z";
                let __w606_input_1 = true;
                let c: &str = __w606_input_0;
                let shift: bool = __w606_input_1;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(c.to_string()),
                    modifiers: primary().with_shift(shift),
                    repeat: false,
                }
                .build()
            });
            assert!(
                style_at(&model, 0, 0).bold,
                "⇧⌘Z re-applies the bold ({})",
                mode_name(paged)
            );
            // Text is intact throughout.
            assert_eq!(
                para_text(&model, 0),
                "ABCDEF",
                "text unchanged ({})",
                mode_name(paged)
            );
        });
    });
}

#[test]
fn undo_redo_paged() {
    run_undo_redo(true);
}
#[test]
fn undo_redo_continuous() {
    run_undo_redo(false);
}

// ════════════════════════════════════════════════════════════════════════════
// FAMILY 6 — format-toggle flow (set → clear, neighbours untouched)
// ════════════════════════════════════════════════════════════════════════════

fn run_format_toggle(paged: bool) {
    on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            let model = single_para("ABCDEF");
            let mut area = area_over(paged, model.clone());
            let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();
            focus_caret_in(&scope, &mut area, &mut area_geo, paged, 0, WIN);

            // ⌘B over "ABC" turns bold ON for 0..3 only.
            select_prefix(&scope, &area, 3);
            dispatch(&scope, &area, &{
                let __w606_input_0 = "b";
                let __w606_input_1 = false;
                let c: &str = __w606_input_0;
                let shift: bool = __w606_input_1;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(c.to_string()),
                    modifiers: primary().with_shift(shift),
                    repeat: false,
                }
                .build()
            });
            for i in 0..3 {
                assert!(
                    style_at(&model, 0, i).bold,
                    "byte {i} bold ({})",
                    mode_name(paged)
                );
            }
            for i in 3..6 {
                assert!(
                    !style_at(&model, 0, i).bold,
                    "neighbour byte {i} stays plain ({})",
                    mode_name(paged)
                );
            }

            // ⌘B again over the SAME (all-set) range CLEARS it (toolbar convention).
            select_prefix(&scope, &area, 3);
            dispatch(&scope, &area, &{
                let __w606_input_0 = "b";
                let __w606_input_1 = false;
                let c: &str = __w606_input_0;
                let shift: bool = __w606_input_1;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(c.to_string()),
                    modifiers: primary().with_shift(shift),
                    repeat: false,
                }
                .build()
            });
            for i in 0..3 {
                assert!(
                    !style_at(&model, 0, i).bold,
                    "byte {i} cleared by the second ⌘B ({})",
                    mode_name(paged)
                );
            }
        });
    });
}

#[test]
fn format_toggle_paged() {
    run_format_toggle(true);
}
#[test]
fn format_toggle_continuous() {
    run_format_toggle(false);
}

// ════════════════════════════════════════════════════════════════════════════
// FAMILY 7 — caret hit-test round-trip lands on the fragment's first line
//   (proves click-to-caret and the caret-bar publish agree, in BOTH modes)
// ════════════════════════════════════════════════════════════════════════════

fn run_hittest_caretbar_roundtrip(paged: bool) {
    on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            let model = three_para_broken();
            let mut area = area_over(paged, model.clone());
            let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();
            let _ = paint(&mut area, &mut area_geo, TALL);

            // Click block 4's first line; the painted caret bar must land back on
            // that same first line (its window y within a line-height of the click).
            let click = first_line_click(&area, paged, 4);
            dispatch(&scope, &area, &{
                let __w606_input_0 = click.x;
                let __w606_input_1 = click.y;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            });
            assert_eq!(
                area.probe().doc_caret().block,
                4,
                "caret in block 4 ({})",
                mode_name(paged)
            );

            let mock = paint(&mut area, &mut area_geo, TALL);
            let bars = caret_bars(&mock);
            assert_eq!(
                bars.len(),
                1,
                "exactly one caret bar paints ({})",
                mode_name(paged)
            );
            let bar = bars[0];
            // The bar's top sits within a generous line height of the click y (it
            // lands ON the clicked first line, not another line / page).
            assert!(
                (bar.origin.y - click.y).abs() < 40.0,
                "caret bar y {} within a line of the click y {} — the hit-test and \
                 caret-geometry publish agree ({})",
                bar.origin.y,
                click.y,
                mode_name(paged)
            );
        });
    });
}

#[test]
fn hittest_caretbar_roundtrip_paged() {
    run_hittest_caretbar_roundtrip(true);
}
#[test]
fn hittest_caretbar_roundtrip_continuous() {
    run_hittest_caretbar_roundtrip(false);
}

// ════════════════════════════════════════════════════════════════════════════
// FAMILY 8 — damage-band minimality on a single-line edit (Runtime observable)
// ════════════════════════════════════════════════════════════════════════════

const HWIN: Size = Size {
    width: 700.0,
    height: 500.0,
};

/// Mount `model` in `paged` mode in a headless harness and return it focused
/// (a click lands the caret in the leading paragraph). The harness is the ONLY
/// path that exposes `Runtime::last_damage_rects_for_test`.
fn mount(paged: bool, model: openapp_text::SharedRichDocModel) -> HeadlessHarness<WidgetApp> {
    let area = area_over(paged, model).font_size(16.0);
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = HWIN;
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
    h
}

fn damage_rects(h: &HeadlessHarness<WidgetApp>) -> Vec<openapp_geo::Rect> {
    h.app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .last_damage_rects_for_test()
}
fn is_full_widget(r: &openapp_geo::Rect) -> bool {
    r.size.width >= HWIN.width - 2.0 && r.size.height >= HWIN.height - 2.0
}

// (a) BOTH modes: a single-line no-selection edit is GRANULAR (never a
//     full-widget repaint).
fn run_single_line_edit_is_granular(paged: bool) {
    let model = single_para("The quick brown fox");
    let mut h = mount(paged, model.clone());
    h.click_at(openapp_geo::space::Point::new(PAD + 1.0, PAD + 8.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "Z".into() }.build(),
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
    let rects = damage_rects(&h);
    assert!(
        !rects.is_empty(),
        "a single-line edit raises damage ({})",
        mode_name(paged)
    );
    assert!(
        !rects.iter().any(is_full_widget),
        "a single-line no-selection edit stays a BAND, never a full-widget repaint ({}): {rects:?}",
        mode_name(paged)
    );
}

#[test]
fn single_line_edit_is_granular_paged() {
    on_main(|| run_single_line_edit_is_granular(true));
}
#[test]
fn single_line_edit_is_granular_continuous() {
    on_main(|| run_single_line_edit_is_granular(false));
}

// (b) PAGED: the damage band is confined to the EDITED page — an edit on a
//     block that sits on page 1 must damage page 1's card band, NOT the
//     continuous-y position near the top (which would leave the typed glyph
//     unpainted). The A2 view-transform seam routes the paged damage through the
//     block's page-1 fragment, so the band lands on the page-1 card. This is a
//     regression guard on that seam property: a continuous-y misplacement would
//     put the band near y≈50, far above the page-1 card top (≈300), and fail the
//     confinement assertion below.
#[test]
fn paged_single_line_edit_damage_confined_to_edited_page() {
    on_main(|| {
        // Derive the page-1 card band + the block-2 click point from a TWIN raw
        // area (identical model + bounds + scroll 0) — never hardcoded.
        let (click, card1) = {
            let scope = SignalScope::new();
            scope.run(|| {
                let mut twin = area_over(true, three_para_broken());
                let mut twin_geo = openapp_widgets_testkit::FixtureGeometry::default();
                let bounds = openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(0.0, 0.0),
                    size: HWIN,
                };
                let _ = paint(&mut twin, &mut twin_geo, bounds);
                let frag = twin.probe_paged_block_fragments(2);
                let f0 = frag.first().expect("block 2 fragment");
                assert_eq!(f0.page, 1, "block 2 sits on page index 1");
                let click = openapp_geo::space::Point::new(
                    f0.paint_origin.x + 4.0,
                    f0.clip_top_window + 3.0,
                );
                let card1 = twin
                    .paged_page_card_rect_for_test(1)
                    .expect("page 1 card rect");
                (click, card1)
            })
        };

        // Harness edit: click block 2 (page 1), type one char, read damage.
        let model = three_para_broken();
        let mut h = mount(true, model.clone());
        h.click_at(click);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: "Z".into() }.build(),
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
        // The edit really landed in block 2.
        assert_eq!(
            para_text(&model, 2),
            "ZBravo paragraph one.",
            "the typed char landed at the start of block 2 (page 1)"
        );

        let rects = damage_rects(&h);
        assert!(!rects.is_empty(), "the edit raised damage");
        assert!(
            !rects.iter().any(is_full_widget),
            "paged single-line edit is a band, not a full repaint: {rects:?}"
        );
        // Confinement: every damage rect's top sits at/below the page-1 card top
        // (minus the ±6 band slack). A continuous-y misplacement would sit near
        // y≈50, far above card1.y≈300, and trip this guard.
        let slack = 12.0;
        let deepest_top = rects
            .iter()
            .map(|r| r.origin.y)
            .fold(f32::INFINITY, f32::min);
        assert!(
            deepest_top >= card1.origin.y - slack,
            "damage band top {deepest_top} must be within the EDITED page-1 card band \
         (card top {}) — a continuous-y band near the top would fail here",
            card1.origin.y
        );
        // And the band actually reaches the edited content on page 1.
        let deepest_bottom = rects
            .iter()
            .map(|r| r.origin.y + r.size.height)
            .fold(0.0f32, f32::max);
        assert!(
            deepest_bottom > card1.origin.y,
            "the damage band reaches into the page-1 card (bottom {deepest_bottom} > card top {})",
            card1.origin.y
        );
    });
}

/// The primary-accelerator chord a real keypress produces on this host: the
/// virtual accelerator bit plus the concrete key, ⌘ on macOS and Ctrl
/// elsewhere (linux-port lplat-09). A bare `cmd: true` is not an accelerator
/// off macOS, so a hand-built ⌘ chord would test nothing there.
fn primary() -> Modifiers {
    Modifiers::ACCELERATOR | Modifiers::accelerator_concrete(openapp_geo::Platform::current())
}
