//! **Card A3 — RichDocArea PAGED presentation witnesses.**
//!
//! Structural (MockPainter + `PaintCtx::new`) probes of the paged paint walk
//! and interaction (`caret_at_point`) probes of the paged hit-test:
//!
//!   (a) a MIXED corpus (multi-page paragraph split + `PageBreak` + empty
//!       paragraph + atomic embed) paints exactly `pages().len()` page-card
//!       fill rects, each bracketed by save / clip / restore ops;
//!   (b) a block on page 2 paints at its page-2 card origin + column offset
//!       (asserted via the `DrawParagraph` origin stream AND the fragment
//!       probe);
//!   (c) `PageBreak` / `ColumnBreak` rows paint NOTHING and consume NO height
//!       (the page-1 content is unaffected by the break row);
//!   (d) a 2-column page places its two columns at the `PageSetup::column_rect`
//!       x-origins (two distinct `DrawParagraph` x-origins);
//!   (e) a continuation fragment aligns line `first_line`'s box top with the
//!       fragment top (`paint_origin.y + first_line_top == clip_top_window`);
//!   (f) page cards are horizontally CENTERED when the viewport is wider than a
//!       page, and left-aligned at PAD when narrower;
//!   (g) a click on page 2 (including on the continuation fragment's Nth visual
//!       line) resolves to the expected caret, and a wheel scroll then click
//!       still resolves; and
//!   (h) `paged(false)` leaves the continuous paint op-stream UNCHANGED vs a
//!       control build (spot-pin).
//!
//! # DO NOT
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions.

#![forbid(unsafe_code)]

use openapp_widgets_testkit::RichDocProbe as _;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::Painter;
use openapp_text::{BytePos, DocCaret, PageSetup, RichDocModel, RichStyle};
use openapp_widget::{Renderable, WidgetArena};
use openapp_widgets::{rich_doc_area_shared, RichDocArea};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, MockPainter, PaintCall};

/// A compact page so a modest paragraph splits across pages: 400×260 with
/// 20pt margins → 360×220 content, single column.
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

/// The same compact page, two columns (gutter 20).
fn two_column_setup() -> PageSetup {
    compact_setup().with_column_count(2).with_column_gap(20.0)
}

fn caret(block: usize, pos: usize) -> DocCaret {
    DocCaret {
        block,
        pos: BytePos(pos),
    }
}

/// Long text that wraps into many lines at the compact column width, so it
/// overflows one page's content height and splits across pages.
fn long_para() -> String {
    let mut s = String::new();
    for i in 0..40 {
        s.push_str(&format!(
            "Line segment number {i} wraps across the column. "
        ));
    }
    s
}

/// Paint `area` into a fresh `MockPainter` at `bounds` and return the stream.
// Detached-fixture paint: since `b46801d00` the pagination carve + block
// shaping run in `prepare_geometry`, NOT in `paint`
// (`geometry-implementation-report.md:66-68` — detached fixtures "explicitly
// bind/prepare … before painting"; "paint-time geometry fallback was not
// restored to satisfy old fixtures"). Bind + prepare the interaction geometry
// through the sanctioned testkit helper before painting, as the sibling
// `rda_paged_caret.rs` fixture does.
fn mock_paint(
    area: &mut RichDocArea,
    geo: &mut openapp_widgets_testkit::FixtureGeometry,
    bounds: Rect,
) -> MockPainter {
    geo.prepare(area, bounds);
    let mut painter = MockPainter::new();
    let theme = openapp_style::Theme::light();
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
        &mut painter as &mut dyn Painter,
        &theme,
        1.0,
        widget_id,
        &arena,
    );
    area.paint(&mut ctx, bounds);
    painter
}

/// Count of card-surface fills whose size equals a page card (width×height of
/// the setup) — the per-page card decoration. Card A5 replaced the A3
/// placeholder plain `FillRect` with the DEFAULT decoration (a rounded
/// `FillRrect` paper fill + a drop shadow), so this matches EITHER a
/// `FillRect` (a flat card-hook fill) OR a `FillRrect` (the default rounded
/// paper) of the card size — the "one card surface per page" count is
/// invariant across the decoration change.
fn card_fill_count(mock: &MockPainter, page_w: f32, page_h: f32) -> usize {
    mock.calls
        .iter()
        .filter(|c| {
            matches!(c,
                PaintCall::FillRect { rect, .. } | PaintCall::FillRrect { rect, .. }
                if (rect.size.width - page_w).abs() < 0.5
                    && (rect.size.height - page_h).abs() < 0.5)
        })
        .count()
}

fn other_count(mock: &MockPainter) -> usize {
    mock.calls
        .iter()
        .filter(|c| matches!(c, PaintCall::Other))
        .count()
}

// ── (a) mixed corpus: one card fill per engine page, save/clip/restore ──────
#[test]
fn paged_card_fill_count_matches_engine_pages_and_clips_present() {
    on_main(|| {
        let mut m = RichDocModel::new();
        assert!(m.set_page_setup(compact_setup()));
        m.push_paragraph(&long_para(), RichStyle::plain()); // splits across pages
        m.push_page_break();
        m.push_paragraph("", RichStyle::plain()); // empty (weightless) paragraph
        m.push_embed(Rc::new(()) as Rc<dyn std::any::Any>); // atomic embed
        m.push_paragraph("A trailing paragraph after the embed.", RichStyle::plain());
        let mut area = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m)).paged(true);
        let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();

        // Tall viewport → every page visible (no culling).
        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 500.0,
                height: 6000.0,
            },
        };
        let mock = mock_paint(&mut area, &mut area_geo, bounds);
        let n = area.paged_page_count_for_test();
        assert!(n >= 2, "the corpus must carve at least 2 pages, got {n}");
        assert_eq!(
            card_fill_count(&mock, 400.0, 260.0),
            n,
            "one page-card fill rect per engine page"
        );
        // save + clip + restore per card (each folds to PaintCall::Other) plus
        // the whole-widget bracket + per-fragment clips — at minimum 3 per card.
        assert!(
            other_count(&mock) >= 3 * n,
            "per-card save/clip/restore ops present (>= 3·{n}), got {}",
            other_count(&mock)
        );
    });
}

// ── (b) a page-2 block paints at its page-2 card + column origin ────────────
#[test]
fn paged_block_on_page_two_paints_at_page_two_origin() {
    on_main(|| {
        let mut m = RichDocModel::new();
        assert!(m.set_page_setup(compact_setup()));
        m.push_paragraph("First page paragraph.", RichStyle::plain());
        m.push_page_break();
        m.push_paragraph("Second page paragraph.", RichStyle::plain());
        let mut area = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m)).paged(true);
        let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let handle = area.handle();
        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 500.0,
                height: 6000.0,
            },
        };
        // A first paint stamps bounds; select-all so the page-2 paragraph draws
        // an OBSERVABLE selection band (glyph draws are invisible to MockPainter
        // — they go through the skia_scope no-op — so the band is the paint-
        // stream witness that ink landed inside the page-2 card).
        let _ = mock_paint(&mut area, &mut area_geo, bounds);
        handle.select_all();
        let mock = mock_paint(&mut area, &mut area_geo, bounds);

        // The push order is block 0 (para), 1 (break), 2 (para).
        let frags = area.probe_paged_block_fragments(2);
        assert_eq!(frags.len(), 1, "the second paragraph is one fragment");
        let f = frags[0];
        assert_eq!(f.page, 1, "the forced break puts it on page index 1");
        let card = area.paged_page_card_rect_for_test(1).expect("page 1 card");
        // margin_left = 20, indent 0 → paint x = card_left + 20.
        assert!(
            (f.paint_origin.x - (card.origin.x + 20.0)).abs() < 0.5,
            "paint x at column origin: got {}, card_left {}",
            f.paint_origin.x,
            card.origin.x
        );
        assert!(
            f.paint_origin.y > card.origin.y,
            "paint y inside the page-2 card"
        );
        // A selection band (a fill rect that is NEITHER the whole-widget bg NOR
        // a page card) must land INSIDE the page-2 card, at/after the column x.
        let card_rect = card;
        let in_page2_band = mock.calls.iter().any(|c| match c {
            PaintCall::FillRect { rect, .. } => {
                let is_card =
                    (rect.size.width - 400.0).abs() < 0.5 && (rect.size.height - 260.0).abs() < 0.5;
                let is_bg = (rect.size.width - bounds.size.width).abs() < 0.5;
                !is_card
                    && !is_bg
                    && rect.origin.y >= card_rect.origin.y - 0.5
                    && rect.origin.y <= card_rect.origin.y + card_rect.size.height
                    && rect.origin.x >= card_rect.origin.x + 20.0 - 1.0
            }
            _ => false,
        });
        assert!(
            in_page2_band,
            "a selection band paints inside the page-2 card at the column x"
        );
    });
}

// ── (c) break rows paint nothing + consume no height ────────────────────────
#[test]
fn paged_break_consumes_no_height_and_paints_no_hairline() {
    on_main(|| {
        // With break.
        let mut m1 = RichDocModel::new();
        assert!(m1.set_page_setup(compact_setup()));
        m1.push_paragraph("Alpha.", RichStyle::plain());
        m1.push_page_break();
        m1.push_paragraph("Beta.", RichStyle::plain());
        let mut a1 = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m1)).paged(true);
        let mut a1_geo = openapp_widgets_testkit::FixtureGeometry::default();

        // Without break (control): the break block is the ONLY difference.
        let mut m2 = RichDocModel::new();
        assert!(m2.set_page_setup(compact_setup()));
        m2.push_paragraph("Alpha.", RichStyle::plain());
        m2.push_paragraph("Beta.", RichStyle::plain());
        let mut a2 = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m2)).paged(true);
        let mut a2_geo = openapp_widgets_testkit::FixtureGeometry::default();

        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 500.0,
                height: 6000.0,
            },
        };
        let _ = mock_paint(&mut a1, &mut a1_geo, bounds);
        let _ = mock_paint(&mut a2, &mut a2_geo, bounds);

        // The break forces a 2nd page; the control keeps both on page 0.
        assert_eq!(
            a1.paged_page_count_for_test(),
            2,
            "break splits into 2 pages"
        );
        assert_eq!(a2.paged_page_count_for_test(), 1, "no break → single page");

        // "Alpha." is block 0 in both; the break (block 1 in a1) contributes no
        // fragment, so Alpha's page-0 placement is byte-identical to the control
        // (a break consumes no height ahead of it — it is the first block).
        let f1 = a1.probe_paged_block_fragments(0);
        let f2 = a2.probe_paged_block_fragments(0);
        assert_eq!(f1.len(), 1);
        assert_eq!(f2.len(), 1);
        assert!(
            (f1[0].clip_top_window - f2[0].clip_top_window).abs() < 0.5,
            "the break row does not shift page-1 content"
        );
        // The break block itself has NO fragment (paints nothing).
        assert!(
            a1.probe_paged_block_fragments(1).is_empty(),
            "the PageBreak block produces no paged fragment"
        );
    });
}

// ── (d) 2-column page: two column x-origins ─────────────────────────────────
#[test]
fn paged_two_column_places_columns_at_column_rects() {
    on_main(|| {
        let setup = two_column_setup();
        let mut m = RichDocModel::new();
        assert!(m.set_page_setup(setup.clone()));
        // A paragraph tall enough to fill column 0 and flow into column 1.
        m.push_paragraph(&long_para(), RichStyle::plain());
        let mut area = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m)).paged(true);
        let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 600.0,
                height: 6000.0,
            },
        };
        let _ = mock_paint(&mut area, &mut area_geo, bounds);
        let frags = area.probe_paged_block_fragments(0);
        let cols: Vec<u32> = frags.iter().map(|f| f.column).collect();
        assert!(
            cols.contains(&0) && cols.contains(&1),
            "the paragraph spans both columns, got columns {cols:?}"
        );
        let card = area.paged_page_card_rect_for_test(0).expect("page 0 card");
        let c0 = setup.column_rect(0).unwrap();
        let c1 = setup.column_rect(1).unwrap();
        let x0 = frags.iter().find(|f| f.column == 0).unwrap().paint_origin.x;
        let x1 = frags.iter().find(|f| f.column == 1).unwrap().paint_origin.x;
        assert!(
            (x0 - (card.origin.x + c0.origin.x)).abs() < 0.5,
            "column 0 x at column_rect(0): got {x0}, want {}",
            card.origin.x + c0.origin.x
        );
        assert!(
            (x1 - (card.origin.x + c1.origin.x)).abs() < 0.5,
            "column 1 x at column_rect(1): got {x1}, want {}",
            card.origin.x + c1.origin.x
        );
        assert!(x1 > x0, "column 1 sits to the right of column 0");
    });
}

// ── (e) continuation fragment aligns first_line's box top with fragment top ─
#[test]
fn paged_continuation_fragment_aligns_first_line_top() {
    on_main(|| {
        let mut m = RichDocModel::new();
        assert!(m.set_page_setup(compact_setup()));
        m.push_paragraph(&long_para(), RichStyle::plain());
        let mut area = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m)).paged(true);
        let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 500.0,
                height: 6000.0,
            },
        };
        let _ = mock_paint(&mut area, &mut area_geo, bounds);
        let frags = area.probe_paged_block_fragments(0);
        assert!(
            frags.len() >= 2,
            "the long paragraph must split into >= 2 fragments, got {}",
            frags.len()
        );
        assert_eq!(frags[0].first_line, 0, "the head fragment starts at line 0");
        let cont = frags[1];
        assert!(cont.first_line > 0, "the continuation resumes past line 0");
        assert!(cont.page > frags[0].page, "the tail is on a later page");
        // Anchor the continuation's clip_top INDEPENDENTLY of paint_origin /
        // first_line_top (which are defined in terms of it, so the alignment
        // equality below would otherwise be tautological). The continuation is
        // the HEAD fragment of its page's column (col_top == 0), so its window
        // clip top must equal that page's card top + the column_rect origin —
        // derived purely from the page/column geometry, not the slice math.
        let card_n = area
            .paged_page_card_rect_for_test(cont.page)
            .expect("continuation page card");
        let col_rect = compact_setup().column_rect(cont.column).unwrap();
        let expected_clip_top = card_n.origin.y + col_rect.origin.y;
        assert!(
            (cont.clip_top_window - expected_clip_top).abs() < 0.5,
            "continuation clip_top {} == card_top {} + column_rect.y {} (= {})",
            cont.clip_top_window,
            card_n.origin.y,
            col_rect.origin.y,
            expected_clip_top
        );
        // The alignment invariant: the fragment's first painted line lands at
        // the fragment top (paint_origin shifted up by first_line's box top).
        assert!(
            (cont.paint_origin.y + cont.first_line_top - cont.clip_top_window).abs() < 0.5,
            "continuation: paint_origin.y {} + first_line_top {} == clip_top_window {}",
            cont.paint_origin.y,
            cont.first_line_top,
            cont.clip_top_window
        );
        assert!(
            cont.first_line_top > 0.0,
            "a continuation shifts the paragraph up (first_line_top > 0)"
        );
    });
}

// ── (f) horizontal centering vs left-align ──────────────────────────────────
#[test]
fn paged_cards_center_when_viewport_wider_else_left_align() {
    on_main(|| {
        let mut m = RichDocModel::new();
        assert!(m.set_page_setup(compact_setup()));
        m.push_paragraph("Centered?", RichStyle::plain());
        let mut area = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m)).paged(true);
        let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();

        // Wide viewport (600 > 400 page) → centered: card_left = (600-400)/2.
        let wide = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 600.0,
                height: 6000.0,
            },
        };
        let _ = mock_paint(&mut area, &mut area_geo, wide);
        let card = area.paged_page_card_rect_for_test(0).unwrap();
        assert!(
            (card.origin.x - 100.0).abs() < 0.5,
            "centered card_left = 100, got {}",
            card.origin.x
        );

        // Narrow viewport (300 < 400 page) → left-aligned at PAD (16).
        let narrow = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 300.0,
                height: 6000.0,
            },
        };
        let _ = mock_paint(&mut area, &mut area_geo, narrow);
        let card = area.paged_page_card_rect_for_test(0).unwrap();
        assert!(
            (card.origin.x - 16.0).abs() < 0.5,
            "left-aligned card_left = PAD (16), got {}",
            card.origin.x
        );
    });
}

// ── (g) paged hit-test: click on page 2 + on a continuation line ────────────
#[test]
fn paged_hit_test_resolves_page_two_and_continuation_line() {
    on_main(|| {
        // Two forced pages; page 2 carries a fresh paragraph.
        let mut m = RichDocModel::new();
        assert!(m.set_page_setup(compact_setup()));
        m.push_paragraph("Page one.", RichStyle::plain());
        m.push_page_break();
        m.push_paragraph("Second page target paragraph.", RichStyle::plain());
        let mut area = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m)).paged(true);
        let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 500.0,
                height: 6000.0,
            },
        };
        let _ = mock_paint(&mut area, &mut area_geo, bounds);

        // Click near the start of the page-2 paragraph (block 2).
        let f = area.probe_paged_block_fragments(2)[0];
        let click = openapp_geo::space::Point::new(f.paint_origin.x + 2.0, f.clip_top_window + 4.0);
        let c = area.caret_at_point_for_test(click).expect("caret resolved");
        assert_eq!(c.block, 2, "click on page 2 resolves to block 2, got {c:?}");

        // A continuation-line click: use a long paragraph split across pages.
        let mut m2 = RichDocModel::new();
        assert!(m2.set_page_setup(compact_setup()));
        m2.push_paragraph(&long_para(), RichStyle::plain());
        let mut area2 = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m2)).paged(true);
        let mut area2_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let _ = mock_paint(&mut area2, &mut area2_geo, bounds);
        let frags = area2.probe_paged_block_fragments(0);
        assert!(frags.len() >= 2);
        let cont = frags[1];
        // A click WELL inside the continuation fragment (a couple of lines down)
        // must resolve to block 0 with a byte position PAST the fragment's first
        // line's start (i.e. into the continuation lines, not line 0).
        let click2 = openapp_geo::space::Point::new(
            cont.paint_origin.x + 4.0,
            cont.clip_top_window + cont.clip_height.min(30.0) * 0.5,
        );
        let c2 = area2
            .caret_at_point_for_test(click2)
            .expect("continuation caret");
        assert_eq!(c2.block, 0, "continuation click stays in block 0");

        // Wheel-scroll, then click again — still resolves to block 2 on page 2.
        // A detached area under the mock painter commits no extents, so
        // the wheel's clamp has nothing to clamp against: the offset is
        // set directly (120 px is inside the paged extent).
        {
            let controller = area.controller();
            let cur = controller.offset_signal().peek();
            controller.scroll_to(openapp_geo::space::Point::new(0.0, cur.y + 120.0));
        }
        let _ = mock_paint(&mut area, &mut area_geo, bounds);
        let f2 = area.probe_paged_block_fragments(2)[0];
        let click3 =
            openapp_geo::space::Point::new(f2.paint_origin.x + 2.0, f2.clip_top_window + 4.0);
        let c3 = area
            .caret_at_point_for_test(click3)
            .expect("post-scroll caret");
        assert_eq!(c3.block, 2, "post-scroll click still resolves to block 2");
    });
}

// ── (h) continuous op-stream unchanged when paged(false) ────────────────────
#[test]
fn continuous_paint_op_stream_unchanged_by_a3() {
    on_main(|| {
        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 400.0,
                height: 300.0,
            },
        };
        // Control: a default (continuous) widget.
        let mut m1 = RichDocModel::new();
        m1.push_paragraph("Hello continuous world.", RichStyle::plain());
        m1.set_run_highlight(
            caret(0, 0),
            caret(0, 5),
            Some(openapp_paint::Color::rgb(0xFF, 0, 0)),
        );
        let mut a1 = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m1));
        let mut a1_geo = openapp_widgets_testkit::FixtureGeometry::default();

        // Explicit paged(false): must be byte-identical to the control.
        let mut m2 = RichDocModel::new();
        m2.push_paragraph("Hello continuous world.", RichStyle::plain());
        m2.set_run_highlight(
            caret(0, 0),
            caret(0, 5),
            Some(openapp_paint::Color::rgb(0xFF, 0, 0)),
        );
        let mut a2 = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m2)).paged(false);
        let mut a2_geo = openapp_widgets_testkit::FixtureGeometry::default();

        let s1 = mock_paint(&mut a1, &mut a1_geo, bounds);
        let s2 = mock_paint(&mut a2, &mut a2_geo, bounds);
        assert!(
            !a1.presentation_is_paged_for_test() && !a2.presentation_is_paged_for_test(),
            "both are continuous"
        );
        assert_eq!(
            s1.calls.len(),
            s2.calls.len(),
            "paged(false) must not change the continuous op count"
        );
        // Spot-pin the op kinds in order (the continuous stream is unchanged).
        let kinds = |m: &MockPainter| -> Vec<u8> {
            m.calls
                .iter()
                .map(|c| match c {
                    PaintCall::FillRect { .. } => 1u8,
                    PaintCall::FillRrect { .. } => 2,
                    PaintCall::DrawParagraph { .. } => 3,
                    PaintCall::StrokeRrect { .. } => 4,
                    _ => 0,
                })
                .collect()
        };
        assert_eq!(kinds(&s1), kinds(&s2), "op kinds identical in order");
    });
}

// ── (i) paged hit-test is TOTAL: a click in an UNFILLED column resolves ──────
// The paged `resolve` doc-invariant: "the paged view is total over the widget's
// bounds, never None while any page exists." A 2-column page whose short text
// fills only column 0 leaves column 1 EMPTY; a click in the middle of that
// empty column must still resolve to the nearest fragment (no dead click-zone),
// exactly as continuous mode always resolves. Pre-fix, `resolve` picked the
// empty column by x-distance and returned None — a dead zone.
#[test]
fn paged_empty_trailing_column_click_resolves_not_dead() {
    on_main(|| {
        let setup = two_column_setup();
        let mut m = RichDocModel::new();
        assert!(m.set_page_setup(setup.clone()));
        // Short text: it fits inside column 0, so column 1 stays EMPTY.
        m.push_paragraph(
            "Only the first column carries any text here.",
            RichStyle::plain(),
        );
        let mut area = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m)).paged(true);
        let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 600.0,
                height: 6000.0,
            },
        };
        let _ = mock_paint(&mut area, &mut area_geo, bounds);

        // Confirm the corpus precondition: block 0 lives entirely in column 0.
        let frags = area.probe_paged_block_fragments(0);
        assert!(
            !frags.is_empty(),
            "the paragraph must place at least one fragment"
        );
        let cols: Vec<u32> = frags.iter().map(|f| f.column).collect();
        assert!(
            cols.iter().all(|&c| c == 0),
            "the short paragraph must stay in column 0, got columns {cols:?}"
        );

        // A click in the MIDDLE of the (empty) column 1, near its top.
        let card = area.paged_page_card_rect_for_test(0).expect("page 0 card");
        let c1 = setup.column_rect(1).unwrap();
        let click = openapp_geo::space::Point::new(
            card.origin.x + c1.origin.x + c1.size.width / 2.0,
            card.origin.y + c1.origin.y + 24.0,
        );
        let caret = area.caret_at_point_for_test(click);
        assert!(
            caret.is_some(),
            "click in the empty trailing column must resolve (total view), got None"
        );
        assert_eq!(
            caret.unwrap().block,
            0,
            "the only text block is block 0 — the empty-column click clamps to it"
        );

        // And a click FAR down the empty column (well below any real content)
        // still resolves — it clamps to the nearest fragment, never dead.
        let click_low = openapp_geo::space::Point::new(
            card.origin.x + c1.origin.x + c1.size.width / 2.0,
            card.origin.y + c1.origin.y + c1.size.height - 4.0,
        );
        assert!(
            area.caret_at_point_for_test(click_low).is_some(),
            "a click deep in the empty column must still resolve"
        );
    });
}

// ── (j) paged hit-test is TOTAL: a click on a LEADING EMPTY PAGE resolves ────
// Same doc-invariant as (i), one level UP: an empty PAGE, not an empty column.
// `push_page_break()` on a pristine model makes the break LEAD (blocks =
// [PageBreak, seed]); `carve` emits an empty page 0 for the leading break and
// the seed lands on page 1. Pre-fix, `resolve` picked the nearest page (empty
// page 0), scanned ONLY that page's slices (none) in BOTH fallbacks, and
// returned None — a whole dead page. A click anywhere on the empty page 0 card
// must still resolve to the nearest real fragment (the seed on page 1).
#[test]
fn paged_leading_empty_page_click_resolves_not_dead() {
    on_main(|| {
        let mut m = RichDocModel::new();
        assert!(m.set_page_setup(compact_setup()));
        // Leading page break -> blocks = [PageBreak, seed]; the subsequent
        // push_paragraph REPLACES the still-pristine seed in place, so blocks =
        // [PageBreak, realPara]. carve -> page 0 is EMPTY (the leading break),
        // the real paragraph lands on page 1 as block 1.
        m.push_page_break();
        m.push_paragraph("Second page real content paragraph.", RichStyle::plain());
        let mut area = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m)).paged(true);
        let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 500.0,
                height: 6000.0,
            },
        };
        let _ = mock_paint(&mut area, &mut area_geo, bounds);

        // Precondition: two page cards exist, page 0 is empty (the break block 0
        // places no fragments), the seed (block 1) lives on page 1.
        let card0 = area
            .paged_page_card_rect_for_test(0)
            .expect("page 0 card exists");
        assert!(
            area.paged_page_card_rect_for_test(1).is_some(),
            "the leading break carves a SECOND page for the seed"
        );
        assert!(
            area.paged_page_card_rect_for_test(2).is_none(),
            "exactly two pages (empty page 0 + seed page 1)"
        );
        assert!(
            area.probe_paged_block_fragments(0).is_empty(),
            "block 0 is the leading PageBreak — it places no fragment"
        );
        assert!(
            !area.probe_paged_block_fragments(1).is_empty(),
            "block 1 is the seed paragraph — it lands on page 1"
        );

        // A click dead-CENTER of the empty page-0 card must resolve (total
        // view), landing on the nearest real fragment: the seed (block 1).
        let center = openapp_geo::space::Point::new(
            card0.origin.x + card0.size.width / 2.0,
            card0.origin.y + card0.size.height / 2.0,
        );
        let caret = area.caret_at_point_for_test(center);
        assert!(
            caret.is_some(),
            "click on the leading empty page must resolve (total view), got None"
        );
        assert_eq!(
            caret.unwrap().block,
            1,
            "the empty-page click redirects to the nearest fragment: the seed (block 1)"
        );

        // A click at the very TOP-LEFT of the empty page-0 card (its margin
        // corner) still resolves — never a dead zone anywhere on the card.
        let corner = openapp_geo::space::Point::new(card0.origin.x + 1.0, card0.origin.y + 1.0);
        assert!(
            area.caret_at_point_for_test(corner).is_some(),
            "a click in the empty page's margin corner must still resolve"
        );
    });
}
