//! **Card B2 — RichDocArea paged cross-page selection + page/column-aware
//! keyboard navigation + find / spellcheck geometry parity.**
//!
//! Wave A gave the paged presentation a block-keyed view transform (A2), a
//! total point→caret `resolve` (A3), a framework `ScrollController` (A4), and
//! per-page chrome (A5); B1 made the CARET geometry page-aware. B2 closes the
//! remaining paged interaction seams:
//!
//!   (a) a cross-page DRAG selects the intermediate range and RENDERS both
//!       partial highlights — a split paragraph selected across the page
//!       boundary shows its page-1 lines' selection band on page 1's card and
//!       its page-2 lines' band on page 2's card (the per-fragment
//!       `block_origin` places each on its own card);
//!   (b) ArrowDown from the last line of a page lands on the first line of the
//!       next page (and ArrowUp is the inverse) — reading-order motion;
//!   (c) in a 2-column page ArrowDown from a column's bottom line lands in the
//!       NEXT column's top (same page), and from the last column's bottom on
//!       the next page's first column;
//!   (d) **PgDn / PgUp step one PAGE CARD** (not one viewport height) and clamp
//!       to the document ends — **RED at Wave-A/B1 HEAD** (the continuous
//!       viewport-height step under- / over-shoots the card);
//!   (e) a find hit on page 3 scrolls page 3 into view (the already page-aware
//!       `scroll_match_into_view_for_findable`, pinned);
//!   (f) a misspelling squiggle on a page-2 CONTINUATION fragment paints its
//!       bristles inside page 2's card at the fragment-local line — **RED at
//!       HEAD** (paged mode painted NO squiggles at all); and
//!   (g) CONTINUOUS mode is byte-for-byte the pre-B2 behavior (control).
//!
//! Witnesses (a), (b), (c), (e) PIN behavior Wave A's seam already delivers
//! (the continuous document axis IS the column-major reading axis, so the
//! caret RESULT of a linear vertical probe already lands the right paged
//! caret; selection bands and the find scroll already route through the
//! block-keyed paged geometry). Witnesses (d) and (f) are the B2 RED→GREEN
//! production deltas. See the card report for the empirical HEAD trace.
//!
//! # DO NOT
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_widgets_testkit::EditorProbeExt as _;
use openapp_widgets_testkit::RichDocProbe as _;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{paint_solid_color, MockPainter, PaintCall};
use openapp_paint::Color;
use openapp_platform::{EventResult, Key, Modifiers, MouseButton};
type UiEvent = openapp_platform::UiEvent<openapp_geo::space::Committed>;
use openapp_signals::SignalScope;
use openapp_style::Theme;
use openapp_text::{MisspelledSpan, PageSetup, RichDocModel, RichStyle};
use openapp_widget::{EventCtx, FindOptions, InterceptionStack, Widget};
use openapp_widgets::{rich_doc_area_shared, RichDocArea};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ── constants (mirror the widget) ───────────────────────────────────────────
const PAD: f32 = 16.0;
const CARET_W: f32 = openapp_style::stock_literals::STOCK_CARET_WIDTH;
const PAGE_H: f32 = 260.0;
const PAGE_GAP: f32 = 24.0;
const MARGIN: f32 = 20.0;

fn compact_setup(columns: u32) -> PageSetup {
    (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(400.0)
        .with_page_height(PAGE_H)
        .with_margin_top(MARGIN)
        .with_margin_right(MARGIN)
        .with_margin_bottom(MARGIN)
        .with_margin_left(MARGIN)
        .with_column_count(columns)
        .with_column_gap(24.0)
}

/// A long paragraph that wraps into many lines at the compact column width, so
/// ONE paragraph overflows a page and splits across the page boundary.
fn long_para() -> String {
    let mut s = String::new();
    for i in 0..40 {
        s.push_str(&format!(
            "Line segment number {i} wraps across the column. "
        ));
    }
    s
}

/// A single long paragraph (block 0) split across page 0 → page 1 → … by
/// natural overflow (single column, no forced breaks).
fn split_para_area() -> RichDocArea {
    let mut m = RichDocModel::new();
    assert!(m.set_page_setup(compact_setup(1)));
    m.push_paragraph(&long_para(), RichStyle::plain());
    rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m)).paged(true)
}

/// Three short paragraphs each forced onto its own page by an intervening page
/// break. Blocks: 0 = para (page 0), 1 = break, 2 = para (page 1), 3 = break,
/// 4 = para (page 2).
fn three_page_area() -> RichDocArea {
    let mut m = RichDocModel::new();
    assert!(m.set_page_setup(compact_setup(1)));
    m.push_paragraph("Alpha zero.", RichStyle::plain());
    m.push_page_break();
    m.push_paragraph("Bravo one.", RichStyle::plain());
    m.push_page_break();
    m.push_paragraph("Charlie two two two.", RichStyle::plain());
    rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m)).paged(true)
}

/// Many short paragraphs that flow column-major down a single page's columns
/// and onto the next page (2-column fixture).
fn two_col_area() -> RichDocArea {
    let mut m = RichDocModel::new();
    assert!(m.set_page_setup(compact_setup(2)));
    for i in 0..40 {
        m.push_paragraph(&format!("Paragraph number {i} here."), RichStyle::plain());
    }
    rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m)).paged(true)
}

/// Many short paragraphs, single column — the page-stepping fixture.
fn many_page_area() -> RichDocArea {
    let mut m = RichDocModel::new();
    assert!(m.set_page_setup(compact_setup(1)));
    for i in 0..60 {
        m.push_paragraph(
            &format!("Paragraph number {i} on its page."),
            RichStyle::plain(),
        );
    }
    rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m)).paged(true)
}

fn continuous_area() -> RichDocArea {
    let mut m = RichDocModel::new();
    for i in 0..40 {
        m.push_paragraph(
            &format!("Continuous paragraph number {i}."),
            RichStyle::plain(),
        );
    }
    rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m))
}

// Detached-fixture paint: since `b46801d00` the pagination carve + block
// shaping run in `prepare_geometry`, NOT in `paint`
// (`geometry-implementation-report.md:66-68` — detached fixtures "explicitly
// bind/prepare … before painting"; "paint-time geometry fallback was not
// restored to satisfy old fixtures"). Bind + prepare the interaction geometry
// through the sanctioned testkit helper before painting/querying, as the
// sibling `rda_paged_caret.rs` fixture does.
fn prepared_paint(
    area: &mut RichDocArea,
    geo: &mut openapp_widgets_testkit::FixtureGeometry,
    bounds: Rect,
) -> common::MockPainter {
    geo.prepare(area, bounds);
    openapp_widgets_testkit::paint_into_mock_focused(area, bounds)
}

fn dispatch(scope: &SignalScope, w: &dyn Widget, e: &UiEvent) -> EventResult {
    let mut interception = InterceptionStack::default();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(scope, &mut interception, &mut focus_request);
    w.handle(&mut ctx, e)
}

fn caret_color() -> Color {
    openapp_style::defaults::rich_doc_area(&Theme::light()).caret
}
fn selection_color() -> Color {
    openapp_style::defaults::rich_doc_area(&Theme::light()).selection
}
fn error_color() -> Color {
    Theme::light().error
}

/// Every caret-bar `FillRect` (a `CARET_W`-wide solid fill in the caret color).
fn caret_bars(mock: &MockPainter, caret: Color) -> Vec<Rect> {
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

/// Every `FillRect` painted in `color` (selection band / squiggle bristle).
fn fills_in(mock: &MockPainter, color: Color) -> Vec<Rect> {
    mock.calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::FillRect { rect, paint } if paint_solid_color(paint) == Some(color) => {
                Some(*rect)
            }
            _ => None,
        })
        .collect()
}

/// `true` when a rect's origin sits within `card` (small slop).
fn origin_inside(card: Rect, r: Rect) -> bool {
    r.origin.x >= card.origin.x - 1.0
        && r.origin.x <= card.origin.x + card.size.width + 1.0
        && r.origin.y >= card.origin.y - 1.0
        && r.origin.y <= card.origin.y + card.size.height + 1.0
}

// A tall viewport so every page card is on-screen.
const TALL: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 520.0,
        height: 8000.0,
    },
};

// ── (a) cross-page drag selection renders on BOTH cards ─────────────────────
#[test]
fn cross_page_drag_renders_partial_highlights_on_both_cards() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut area = split_para_area();
            let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();
            let _ = prepared_paint(&mut area, &mut area_geo, TALL);
            let frags = area.probe_paged_block_fragments(0);
            assert!(frags.len() >= 2, "the long paragraph splits across pages");
            let p0 = &frags[0];
            assert_eq!(p0.page, 0, "primary fragment on page 0");
            let p1 = frags
                .iter()
                .find(|f| f.page == 1)
                .expect("a page-1 tail fragment");

            // Drag from the TOP of the page-0 fragment (so line 0 is selected)
            // into the middle of the page-1 tail (through the inter-card gap).
            dispatch(&scope, &area, &{
                let __w606_input_0 = p0.paint_origin.x + 2.0;
                let __w606_input_1 = p0.clip_top_window + 2.0;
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
                let __w606_input_0 = p1.paint_origin.x + 12.0;
                let __w606_input_1 = p1.clip_top_window + p1.clip_height * 0.5;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseMove {
                    pos: openapp_geo::space::Point::new(x, y),
                    modifiers: Modifiers::NONE,
                }
                .build()
            });
            dispatch(&scope, &area, &{
                let __w606_input_0 = p1.paint_origin.x + 12.0;
                let __w606_input_1 = p1.clip_top_window + p1.clip_height * 0.5;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseUp {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build()
            });

            let (start, end) = area
                .selection_for_test()
                .expect("a live cross-page selection");
            assert_eq!(start.block, 0);
            assert_eq!(end.block, 0, "the split paragraph is one block");
            assert!(
                start.pos.0 < end.pos.0,
                "the selection spans a non-empty range"
            );

            let mock = prepared_paint(&mut area, &mut area_geo, TALL);
            let card0 = area.paged_page_card_rect_for_test(0).expect("page 0 card");
            let card1 = area.paged_page_card_rect_for_test(1).expect("page 1 card");
            let bands = fills_in(&mock, selection_color());
            assert!(!bands.is_empty(), "selection bands paint in paged mode");

            // The page-0 fragment renders line 0's band at its own card top; the
            // page-1 fragment renders its first line's band at ITS card top. Both
            // derive independently from the per-fragment block origin, so a band
            // exists at each fragment's clip top (unique to that fragment — no
            // other fragment's shifted origin reproduces it).
            let on_card0 = bands
                .iter()
                .any(|b| origin_inside(card0, *b) && (b.origin.y - p0.clip_top_window).abs() < 4.0);
            let on_card1 = bands
                .iter()
                .any(|b| origin_inside(card1, *b) && (b.origin.y - p1.clip_top_window).abs() < 4.0);
            assert!(
                on_card0,
                "a page-1-line selection band renders on page 0's card at its fragment top"
            );
            assert!(
                on_card1,
                "a continuation-line selection band renders on page 1's card at its fragment top"
            );
        });
    });
}

// ── (b) ArrowDown/Up cross the page boundary in reading order ────────────────
#[test]
fn arrow_down_up_cross_page_boundary_in_reading_order() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut area = many_page_area();
            let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();
            let _ = prepared_paint(&mut area, &mut area_geo, TALL);
            // The last block wholly on page 0 and the first block on page 1.
            let (mut last_p0, mut first_p1) = (None, None);
            for b in 0..60 {
                for f in area.probe_paged_block_fragments(b) {
                    if f.page == 0 {
                        last_p0 = Some(b);
                    }
                    if f.page == 1 && first_p1.is_none() {
                        first_p1 = Some(b);
                    }
                }
            }
            let (last_p0, first_p1) = (last_p0.unwrap(), first_p1.unwrap());
            assert_eq!(
                first_p1,
                last_p0 + 1,
                "consecutive blocks straddle the page boundary"
            );

            // Caret on the last line of page 0 → ArrowDown → first line of page 1.
            let f = area.probe_paged_block_fragments(last_p0);
            let f = f.last().unwrap();
            let goal_x = f.paint_origin.x + 6.0;
            dispatch(&scope, &area, &{
                let __w606_input_0 = goal_x;
                let __w606_input_1 = f.clip_top_window + 3.0;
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
                let __w606_input_0 = goal_x;
                let __w606_input_1 = f.clip_top_window + 3.0;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseUp {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build()
            });
            assert_eq!(area.probe().doc_caret().block, last_p0);
            dispatch(&scope, &area, &{
                let __w606_input_0 = Key::ArrowDown;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            assert_eq!(
                area.probe().doc_caret().block,
                first_p1,
                "ArrowDown from the last page-0 line lands on the first page-1 line"
            );

            // The caret bar now paints inside page 1's card, near the goal x.
            let mock = prepared_paint(&mut area, &mut area_geo, TALL);
            let card1 = area.paged_page_card_rect_for_test(1).expect("page 1 card");
            let bars = caret_bars(&mock, caret_color());
            assert_eq!(bars.len(), 1, "one caret bar on page 1");
            assert!(origin_inside(card1, bars[0]), "caret bar on page 1's card");

            // ArrowUp is the inverse — back onto the last page-0 line.
            dispatch(&scope, &area, &{
                let __w606_input_0 = Key::ArrowUp;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            assert_eq!(
                area.probe().doc_caret().block,
                last_p0,
                "ArrowUp from the first page-1 line lands back on page 0"
            );
        });
    });
}

// ── (c) 2-column ArrowDown: column bottom → next column / next page ──────────
#[test]
fn two_column_arrow_down_steps_columns_then_pages() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut area = two_col_area();
            let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();
            let _ = prepared_paint(&mut area, &mut area_geo, TALL);

            // Discover the block that SPLITS across the column boundary on page
            // 0 (a fragment in col 0 AND col 1), and the last block in page-0's
            // col 1, and the first block on page 1.
            let mut split_block = None; // col0→col1 on page 0
            let mut last_col1_p0 = None; // bottom-most page-0 col-1 fragment
            let mut last_col1_top = f32::NEG_INFINITY;
            let mut first_p1 = None;
            for b in 0..40 {
                let frags = area.probe_paged_block_fragments(b);
                let has_c0 = frags.iter().any(|f| f.page == 0 && f.column == 0);
                let has_c1 = frags.iter().any(|f| f.page == 0 && f.column == 1);
                if has_c0 && has_c1 && split_block.is_none() {
                    split_block = Some(b);
                }
                for f in &frags {
                    if f.page == 0 && f.column == 1 && f.clip_top_window > last_col1_top {
                        last_col1_top = f.clip_top_window;
                        last_col1_p0 = Some(b);
                    }
                    if f.page == 1 && first_p1.is_none() {
                        first_p1 = Some(b);
                    }
                }
            }
            let split_block = split_block.expect("a column-splitting block on page 0");

            // Card + column-1 x-origin for page 0.
            let card0 = area.paged_page_card_rect_for_test(0).expect("page 0 card");
            let col1_x = card0.origin.x + MARGIN + area.model_rc_for_test().borrow().page_setup().column_width()
                + 24.0; // + column_gap
            // The split block's col-0 fragment (its first line, at col-0 bottom).
            let sfrags = area.probe_paged_block_fragments(split_block);
            let c0 = sfrags.iter().find(|f| f.column == 0 && f.page == 0).unwrap();
            dispatch(&scope, &area, &{
    let __w606_input_0 = c0.paint_origin.x + 5.0;
    let __w606_input_1 = c0.clip_top_window + 3.0;
    let x: f32 = __w606_input_0;
    let y: f32 = __w606_input_1;

    openapp_platform::input_recipe::MouseDown {
        pos: openapp_geo::space::Point::new ( x, y ),
        button: MouseButton::Left,
        modifiers: Modifiers::NONE,
        click_count: 1,
    }.build()

});
            dispatch(&scope, &area, &{
    let __w606_input_0 = c0.paint_origin.x + 5.0;
    let __w606_input_1 = c0.clip_top_window + 3.0;
    let x: f32 = __w606_input_0;
    let y: f32 = __w606_input_1;

    openapp_platform::input_recipe::MouseUp {
        pos: openapp_geo::space::Point::new ( x, y ),
        button: MouseButton::Left,
        modifiers: Modifiers::NONE,
    }.build()

});
            // Caret is in col 0 now.
            {
                let mock = prepared_paint(&mut area, &mut area_geo, TALL);
                let bar = caret_bars(&mock, caret_color());
                assert_eq!(bar.len(), 1);
                assert!(bar[0].origin.x < col1_x - 1.0, "caret starts in column 0");
            }
            // ArrowDown → the caret's line moves into column 1 (same page).
            dispatch(&scope, &area, &{
    let __w606_input_0 = Key::ArrowDown; let k: Key = __w606_input_0;
    openapp_platform::input_recipe::KeyDown { key: k, modifiers: Modifiers::NONE, repeat: false, }.build()
});
            let mock = prepared_paint(&mut area, &mut area_geo, TALL);
            let bar = caret_bars(&mock, caret_color());
            assert_eq!(bar.len(), 1, "one caret bar after the column step");
            assert!(
                bar[0].origin.x >= col1_x - 1.0,
                "ArrowDown from column 0's bottom lands the caret in column 1 (x {} >= col1 origin {})",
                bar[0].origin.x, col1_x
            );
            assert!(origin_inside(card0, bar[0]), "still on page 0's card");

            // Now: ArrowDown from the bottom of column 1 → page 1, column 0.
            let last_c1 = last_col1_p0.expect("a page-0 col-1 block");
            let first_p1 = first_p1.expect("a page-1 block");
            let lf = area.probe_paged_block_fragments(last_c1);
            let lf = lf
                .iter()
                .rfind(|f| f.page == 0 && f.column == 1)
                .unwrap();
            // Click the LAST line of that fragment (bottom of column 1).
            let cy = lf.clip_top_window + (lf.clip_height - 4.0).max(0.0);
            dispatch(&scope, &area, &{
    let __w606_input_0 = lf.paint_origin.x + 5.0;
    let __w606_input_1 = cy;
    let x: f32 = __w606_input_0;
    let y: f32 = __w606_input_1;

    openapp_platform::input_recipe::MouseDown {
        pos: openapp_geo::space::Point::new ( x, y ),
        button: MouseButton::Left,
        modifiers: Modifiers::NONE,
        click_count: 1,
    }.build()

});
            dispatch(&scope, &area, &{
    let __w606_input_0 = lf.paint_origin.x + 5.0;
    let __w606_input_1 = cy;
    let x: f32 = __w606_input_0;
    let y: f32 = __w606_input_1;

    openapp_platform::input_recipe::MouseUp {
        pos: openapp_geo::space::Point::new ( x, y ),
        button: MouseButton::Left,
        modifiers: Modifiers::NONE,
    }.build()

});
            assert_eq!(area.probe().doc_caret().block, last_c1, "caret in the last col-1 block");
            dispatch(&scope, &area, &{
    let __w606_input_0 = Key::ArrowDown; let k: Key = __w606_input_0;
    openapp_platform::input_recipe::KeyDown { key: k, modifiers: Modifiers::NONE, repeat: false, }.build()
});
            assert_eq!(
                area.probe().doc_caret().block, first_p1,
                "ArrowDown from column 1's bottom lands on the first block of page 1"
            );
            let mock = prepared_paint(&mut area, &mut area_geo, TALL);
            let card1 = area.paged_page_card_rect_for_test(1).expect("page 1 card");
            let bar = caret_bars(&mock, caret_color());
            assert_eq!(bar.len(), 1);
            assert!(origin_inside(card1, bar[0]), "caret bar landed on page 1's card");
            assert!(bar[0].origin.x < card1.origin.x + MARGIN + 1.0 + 200.0, "in page 1 column 0 region");
        });
    });
}

// ── (d) PgDn / PgUp step one PAGE CARD + clamp — RED at HEAD ─────────────────
#[test]
fn page_down_up_steps_page_cards_and_clamps() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // A viewport SMALLER than a page card — the continuous
            // viewport-height step would stay on page 0.
            let win = openapp_geo::space::Rect { origin: openapp_geo::space::Point::new (  0.0,  0.0 ), size: Size { width: 520.0, height: 170.0 } };
            let mut area = many_page_area();
            let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();
            let _ = prepared_paint(&mut area, &mut area_geo, win);
            let npages = area.paged_page_count_for_test();
            assert!(npages >= 3, "need at least three pages");

            // The first block on each page.
            let mut first_of_page: Vec<Option<usize>> = vec![None; npages];
            for b in 0..60 {
                for f in area.probe_paged_block_fragments(b) {
                    if first_of_page[f.page].is_none() {
                        first_of_page[f.page] = Some(b);
                    }
                }
            }

            // Caret at the top of page 0.
            let f0 = area.probe_paged_block_fragments(first_of_page[0].unwrap());
            let f0 = &f0[0];
            dispatch(&scope, &area, &{
    let __w606_input_0 = f0.paint_origin.x + 4.0;
    let __w606_input_1 = f0.clip_top_window + 3.0;
    let x: f32 = __w606_input_0;
    let y: f32 = __w606_input_1;

    openapp_platform::input_recipe::MouseDown {
        pos: openapp_geo::space::Point::new ( x, y ),
        button: MouseButton::Left,
        modifiers: Modifiers::NONE,
        click_count: 1,
    }.build()

});
            dispatch(&scope, &area, &{
    let __w606_input_0 = f0.paint_origin.x + 4.0;
    let __w606_input_1 = f0.clip_top_window + 3.0;
    let x: f32 = __w606_input_0;
    let y: f32 = __w606_input_1;

    openapp_platform::input_recipe::MouseUp {
        pos: openapp_geo::space::Point::new ( x, y ),
        button: MouseButton::Left,
        modifiers: Modifiers::NONE,
    }.build()

});
            let page0_block = area.probe().doc_caret().block;
            assert_eq!(Some(page0_block), first_of_page[0]);

            // PgDn: caret onto page 1 (RED at HEAD — the viewport step keeps it
            // on page 0). We assert the caret's block is the block that page 1
            // carries at the same top-relative slot — i.e. page 1's first block.
            dispatch(&scope, &area, &{
    let __w606_input_0 = Key::PageDown; let k: Key = __w606_input_0;
    openapp_platform::input_recipe::KeyDown { key: k, modifiers: Modifiers::NONE, repeat: false, }.build()
});
            let after1 = area.probe().doc_caret().block;
            let page1_frag = area.probe_paged_block_fragments(after1);
            assert!(
                page1_frag.iter().any(|f| f.page == 1),
                "PgDn from page 0 lands the caret on a page-1 fragment (RED at HEAD: still page 0) — got block {after1}"
            );

            // PgDn again: onto page 2.
            dispatch(&scope, &area, &{
    let __w606_input_0 = Key::PageDown; let k: Key = __w606_input_0;
    openapp_platform::input_recipe::KeyDown { key: k, modifiers: Modifiers::NONE, repeat: false, }.build()
});
            let after2 = area.probe().doc_caret().block;
            assert!(
                area.probe_paged_block_fragments(after2).iter().any(|f| f.page == 2),
                "a second PgDn lands on page 2 — got block {after2}"
            );

            // PgUp: back onto page 1.
            dispatch(&scope, &area, &{
    let __w606_input_0 = Key::PageUp; let k: Key = __w606_input_0;
    openapp_platform::input_recipe::KeyDown { key: k, modifiers: Modifiers::NONE, repeat: false, }.build()
});
            let up1 = area.probe().doc_caret().block;
            assert!(
                area.probe_paged_block_fragments(up1).iter().any(|f| f.page == 1),
                "PgUp steps back onto page 1 — got block {up1}"
            );

            // Clamp at the bottom: PgDn from the LAST page parks at the document
            // end and does not advance further.
            for _ in 0..(npages + 4) {
                dispatch(&scope, &area, &{
    let __w606_input_0 = Key::PageDown; let k: Key = __w606_input_0;
    openapp_platform::input_recipe::KeyDown { key: k, modifiers: Modifiers::NONE, repeat: false, }.build()
});
            }
            let end_caret = area.probe().doc_caret();
            let last_block = area.model_rc_for_test().borrow().block_count() - 1;
            assert_eq!(end_caret.block, last_block, "PgDn clamps to the document's last block");
            let end_len = area.model_rc_for_test().borrow().paragraph(last_block).len();
            assert_eq!(end_caret.pos, end_len, "…at the document end position");

            // Clamp at the top: PgUp from the FIRST page parks at the start.
            for _ in 0..(npages + 4) {
                dispatch(&scope, &area, &{
    let __w606_input_0 = Key::PageUp; let k: Key = __w606_input_0;
    openapp_platform::input_recipe::KeyDown { key: k, modifiers: Modifiers::NONE, repeat: false, }.build()
});
            }
            let start_caret = area.probe().doc_caret();
            assert_eq!(start_caret.block, 0, "PgUp clamps to the document start block");
            assert_eq!(start_caret.pos.0, 0, "…at offset 0");
        });
    });
}

// ── (e) a find hit on page 3 scrolls page 3 into view (pin) ──────────────────
#[test]
fn find_hit_on_third_page_scrolls_it_into_view() {
    on_main(|| {
        let win: Rect = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 520.0,
                height: 170.0,
            },
        };
        // w7-15c — MOUNTED: the find jump reveals through the engine
        // (`MountedNode::reveal_content`), drained at the next tick — the first
        // painted frame after the jump shows the match.
        let mut h = openapp_widgets_testkit::mount_at(win.size, win.size, three_page_area);
        h.tick_until_idle();
        assert_eq!(
            with_mounted_area(&h, |area| area.paged_page_count_for_test()),
            3
        );

        // Page index 2 (the third page) initially off-screen.
        let before = with_mounted_area(&h, |area| area.paged_page_card_rect_for_test(2))
            .expect("page 2 card");
        assert!(
            before.origin.y > win.size.height,
            "page 3 starts below the viewport"
        );

        with_mounted_area(&h, |area| {
            let findable = Widget::as_findable(area).expect("RichDocArea is findable");
            let matches = findable.find("Charlie", FindOptions::default());
            assert_eq!(matches.len(), 1, "one match, on the third page's paragraph");
            findable.scroll_to(matches[0].clone());
        });
        h.tick();

        let after = with_mounted_area(&h, |area| area.paged_page_card_rect_for_test(2))
            .expect("page 2 card");
        let top = after.origin.y;
        let bot = after.origin.y + after.size.height;
        assert!(
            bot > win.origin.y && top < win.origin.y + win.size.height,
            "the find scroll pulls page 3's card into the viewport (band [{top},{bot}])"
        );
    });
}

/// w7-15c — the MOUNTED `RichDocArea` (found by downcast).
fn with_mounted_area<R>(
    h: &openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    f: impl FnOnce(&RichDocArea) -> R,
) -> R {
    let runtime = h
        .app()
        .runtime(h.window_id())
        .expect("the harness window's runtime");
    let root = runtime.root().expect("mounted");
    let arena = runtime.arena();
    let area = runtime
        .descendants(root)
        .into_iter()
        .find_map(|id| {
            arena
                .get(id)
                .and_then(|w| (w as &dyn std::any::Any).downcast_ref::<RichDocArea>())
        })
        .expect("the RichDocArea is mounted");
    f(area)
}

// ── (f) squiggle on a page-2 continuation fragment paints inside page 2 ──────
#[test]
fn squiggle_on_page_two_continuation_paints_inside_page_two_card() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut area = split_para_area();
            let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();
            let _ = prepared_paint(&mut area, &mut area_geo, TALL);
            // The page-index-2 continuation fragment of the split paragraph.
            let frags = area.probe_paged_block_fragments(0);
            let f2 = frags.iter().find(|f| f.page == 2).expect("a page-2 continuation fragment");
            assert!(f2.first_line > 0, "it IS a continuation (not the primary fragment)");

            // Put the caret on the fragment's first line to learn a flat byte on
            // that line, then flag a short span there.
            dispatch(&scope, &area, &{
    let __w606_input_0 = f2.paint_origin.x + 8.0;
    let __w606_input_1 = f2.clip_top_window + 3.0;
    let x: f32 = __w606_input_0;
    let y: f32 = __w606_input_1;

    openapp_platform::input_recipe::MouseDown {
        pos: openapp_geo::space::Point::new ( x, y ),
        button: MouseButton::Left,
        modifiers: Modifiers::NONE,
        click_count: 1,
    }.build()

});
            dispatch(&scope, &area, &{
    let __w606_input_0 = f2.paint_origin.x + 8.0;
    let __w606_input_1 = f2.clip_top_window + 3.0;
    let x: f32 = __w606_input_0;
    let y: f32 = __w606_input_1;

    openapp_platform::input_recipe::MouseUp {
        pos: openapp_geo::space::Point::new ( x, y ),
        button: MouseButton::Left,
        modifiers: Modifiers::NONE,
    }.build()

});
            let b = area.probe().doc_caret();
            assert_eq!(b.block, 0);
            let start = b.pos.0;
            // Flag [start, start+8) — a chunk on the page-2 line (block 0 is the
            // first block, so its flat start is 0).
            area.set_squiggle_spans_for_test(vec![MisspelledSpan { start, end: start + 8 }]);

            let mock = prepared_paint(&mut area, &mut area_geo, TALL);
            let card2 = area.paged_page_card_rect_for_test(2).expect("page 2 card");
            let bristles = fills_in(&mock, error_color());
            assert!(
                !bristles.is_empty(),
                "the paged squiggle paints bristles (RED at HEAD: paged mode drew NO squiggles)"
            );
            // A bristle rides the flagged word on line `first_line`, whose top is
            // the fragment's clip top — so a bristle sits just below `clip_top`
            // inside page 2's card. Only the page-2 fragment's shifted origin
            // places the line there (bleed from other fragments lands at a
            // different y), so this pins fragment-local placement.
            let line_band_lo = f2.clip_top_window - 1.0;
            let line_band_hi = f2.clip_top_window + 30.0;
            let on_page2_line = bristles.iter().any(|r| {
                origin_inside(card2, *r)
                    && r.origin.y >= line_band_lo
                    && r.origin.y <= line_band_hi
                    && r.origin.x >= card2.origin.x + MARGIN - 2.0
            });
            assert!(
                on_page2_line,
                "a squiggle bristle renders inside page 2's card on the continuation fragment's line \
                 (card2 {card2:?}, clip_top {})",
                f2.clip_top_window
            );
            // And NO bristle rides that same line inside page 0's card (the whole
            // paragraph's squiggle is NOT dumped on the primary fragment).
            let card0 = area.paged_page_card_rect_for_test(0).expect("page 0 card");
            let primary = &frags[0];
            let bogus = bristles.iter().any(|r| {
                origin_inside(card0, *r)
                    && (r.origin.y - primary.clip_top_window).abs() < 6.0
            });
            assert!(!bogus, "the continuation squiggle does not paint on page 0's primary fragment line");
        });
    });
}

// ── (g) CONTINUOUS mode nav + page jump unchanged (control) ──────────────────
#[test]
fn continuous_mode_nav_and_page_jump_unchanged() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let win = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: Size {
                    width: 520.0,
                    height: 200.0,
                },
            };
            let mut area = continuous_area();
            let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();
            let _ = prepared_paint(&mut area, &mut area_geo, win);
            // Click block 0, ArrowDown steps to block 1 (linear axis, unchanged).
            dispatch(&scope, &area, &{
                let __w606_input_0 = PAD + 4.0;
                let __w606_input_1 = PAD + 4.0;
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
                let __w606_input_0 = PAD + 4.0;
                let __w606_input_1 = PAD + 4.0;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseUp {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build()
            });
            assert_eq!(area.probe().doc_caret().block, 0);
            dispatch(&scope, &area, &{
                let __w606_input_0 = Key::ArrowDown;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            assert_eq!(
                area.probe().doc_caret().block,
                1,
                "continuous ArrowDown steps one block"
            );

            // PgDn moves by roughly a VIEWPORT (continuous), not a page card —
            // several blocks down, and the paged clamp semantics do NOT apply.
            dispatch(&scope, &area, &{
                let __w606_input_0 = Key::PageDown;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            let after = area.probe().doc_caret().block;
            assert!(
                after > 1,
                "continuous PgDn advances by a viewport-worth of blocks (got {after})"
            );
            assert!(after < 39, "…and does not jump to the document end");
        });
    });
}

// A silence-the-unused guard for the page constants.
#[test]
fn page_constants_are_the_engine_defaults() {
    assert!((PAGE_GAP - 24.0).abs() < f32::EPSILON);
    assert!((PAGE_H - 260.0).abs() < f32::EPSILON);
}
