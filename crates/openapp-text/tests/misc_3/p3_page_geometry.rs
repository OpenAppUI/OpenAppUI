//! **P3 page-geometry + inverse-query witnesses (Card A1).**
//!
//! The P2 engine ships only FORWARD queries (block -> y offset). This suite
//! pins the geometry + inverse layer every paged consumer needs:
//!
//! * [`PageSetup::content_rect`] / [`PageSetup::column_rect`] page-local
//!   geometry, including degenerate saturation and multi-column tiling;
//! * [`PageAssignment::slice_at_y`] as the INVERSE of
//!   [`PageAssignment::y_offset_for_block`] — a round-trip property over the
//!   house book corpus (splits, columns, breaks, empty paragraphs, atomic
//!   embeds/tables), gap-interior + past-end handling, and weightless-slice
//!   tolerance;
//! * [`PageAssignment::slices_in_column`] enumeration order;
//! * the `y_offset_for_block -> Option<f32>` hardening (absent block = `None`);
//! * [`DocPageLayout::slices_for_block`] across a 3-page split;
//! * [`DocPageLayout::page_for_block_line`] atomic/weightless semantics (a
//!   `line_count == 0` slice answers line 0 with its page);
//! * the [`DocLayoutIndex::block_gap`] getter echo + clamp.
//!
//! The round-trip is checked against an INDEPENDENT top oracle (`column_tops`),
//! never engine-vs-engine.

#[allow(unused_imports)]
use crate::e2e_p2_common;

use e2e_p2_common::{base, build_book, Rng};
use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Local>;
use openapp_text::{
    BlockId, DocLayoutIndex, DocPageLayout, PageAssignment, PageSetup, RichDocModel, RichStyle,
};
use std::collections::HashSet;
use std::rc::Rc;

const EPS: f32 = 0.05;

/// A small geometry matrix (label-free): letter-1col, letter-2col, a tall short
/// page, and a 3-column broadsheet.
fn geometries() -> Vec<PageSetup> {
    let letter = PageSetup::default();
    vec![
        letter.clone(),
        (letter.clone()).with_column_count(2).with_column_gap(24.0),
        (PageSetup::default())
            .with_column_rule(None)
            .with_columns(Default::default())
            .with_page_width(300.0)
            .with_page_height(220.0)
            .with_margin_top(16.0)
            .with_margin_bottom(16.0)
            .with_margin_left(16.0)
            .with_margin_right(16.0)
            .with_column_count(1)
            .with_column_gap(0.0),
        (PageSetup::default())
            .with_column_rule(None)
            .with_columns(Default::default())
            .with_page_width(900.0)
            .with_page_height(600.0)
            .with_margin_top(24.0)
            .with_margin_bottom(24.0)
            .with_margin_left(24.0)
            .with_margin_right(24.0)
            .with_column_count(3)
            .with_column_gap(30.0),
    ]
}

/// Independent oracle: `(index-into-page.slices, top-y)` for the slices in `col`,
/// in document order — gap charged before every same-column slice after the
/// first. `slice_at_y` / `y_offset_for_block` are checked AGAINST this, never
/// against each other.
fn column_tops(page: &PageAssignment, col: u32, block_gap: f32) -> Vec<(usize, f32)> {
    let mut out = Vec::new();
    let mut y = 0.0f32;
    let mut seen = false;
    for (i, s) in page.slices.iter().enumerate() {
        if s.column != col {
            continue;
        }
        if seen {
            y += block_gap;
        }
        out.push((i, y));
        y += s.height;
        seen = true;
    }
    out
}

// ─── PageSetup geometry ───────────────────────────────────────────────────────

#[test]
fn content_rect_and_column_rect_geometry() {
    // US-Letter default: content band inset by the margins.
    let s = PageSetup::default();
    let cr = s.content_rect();
    assert!((cr.origin.x - 72.0).abs() < EPS, "content x = left margin");
    assert!((cr.origin.y - 72.0).abs() < EPS, "content y = top margin");
    assert!(
        (cr.size.width - (612.0 - 144.0)).abs() < EPS,
        "content width"
    );
    assert!(
        (cr.size.height - (792.0 - 144.0)).abs() < EPS,
        "content height"
    );

    // Single column: column 0 == content band; col 1 out of range.
    let c0 = s.column_rect(0).expect("col 0 in range");
    assert!(
        (c0.origin.x - cr.origin.x).abs() < EPS,
        "col0 x == content x"
    );
    assert!((c0.size.width - s.column_width()).abs() < EPS, "col0 width");
    assert!(
        (c0.size.width - cr.size.width).abs() < EPS,
        "single-col: col0 spans the band"
    );
    assert_eq!(s.column_rect(1), None, "single-column: col 1 out of range");

    // Three columns: equal widths, gutters between, tiling the content band.
    let m = s.clone().with_column_count(3).with_column_gap(30.0);
    let cw = m.column_width();
    for col in 0..3u32 {
        let r = m.column_rect(col).expect("col in range");
        let want_x = m.margin_left + col as f32 * (cw + m.column_gap);
        assert!((r.origin.x - want_x).abs() < EPS, "col {col} x");
        assert!((r.origin.y - m.margin_top).abs() < EPS, "col {col} y");
        assert!((r.size.width - cw).abs() < EPS, "col {col} width");
        assert!(
            (r.size.height - m.content_height()).abs() < EPS,
            "col {col} height"
        );
    }
    // The last column's right edge lands on the content band's right edge.
    let last = m.column_rect(2).unwrap();
    let crm = m.content_rect();
    assert!(
        (last.origin.x + last.size.width - (crm.origin.x + crm.size.width)).abs() < EPS,
        "columns tile the content band"
    );
    assert_eq!(m.column_rect(3), None, "3-column: col 3 out of range");

    // column_count 0 is treated as max(1): col 0 valid, col 1 not.
    let zero = s.clone().with_column_count(0);
    assert!(
        zero.column_rect(0).is_some(),
        "count 0 => col 0 valid (max 1)"
    );
    assert_eq!(zero.column_rect(1), None, "count 0 => col 1 out of range");

    // Degenerate: margins exceed the page — saturate like `column_width`
    // (never negative garbage).
    let deg = s
        .clone()
        .with_page_width(100.0)
        .with_page_height(100.0)
        .with_margin_left(80.0)
        .with_margin_right(80.0)
        .with_margin_top(80.0)
        .with_margin_bottom(80.0);
    let dr = deg.content_rect();
    assert!(dr.size.width >= 1.0, "degenerate content width saturated");
    assert!(dr.size.height >= 1.0, "degenerate content height saturated");
    let dc = deg.column_rect(0).expect("col 0 always in range");
    assert!(dc.size.width >= 1.0, "degenerate column width saturated");
    assert!(dc.size.height >= 1.0, "degenerate column height saturated");

    // The content Rect is a genuine geo Rect (structural sanity).
    let _: Rect = deg.content_rect();
}

// ─── y_offset Option-ization ─────────────────────────────────────────────────

#[test]
fn y_offset_for_block_is_option() {
    let mut m = RichDocModel::new();
    let a = m.push_paragraph("Alpha", RichStyle::plain());
    let b = m.push_paragraph("Beta", RichStyle::plain());
    let setup = PageSetup::default();
    let mut idx = DocLayoutIndex::new();
    idx.set_block_gap(8.0);
    idx.relayout(&m, &base(), setup.column_width());
    let mut pl = DocPageLayout::new();
    idx.set_block_gap(8.0);
    pl.paginate(&idx, setup.clone());
    let page = &pl.pages()[0];
    assert!(page.y_offset_for_block(a).is_some(), "present block a");
    assert!(page.y_offset_for_block(b).is_some(), "present block b");
    // Absent block => None (NOT 0.0 — the hardening).
    assert_eq!(
        page.y_offset_for_block(BlockId::new(9999)),
        None,
        "absent block => None, not 0.0"
    );
}

// ─── slice_at_y round-trip ───────────────────────────────────────────────────

#[test]
fn slice_at_y_round_trips_every_slice() {
    let mut m = RichDocModel::new();
    let mut rng = Rng(0x5EED_D0C5);
    build_book(&mut m, 12, &mut rng);
    // Positive block-gap keeps weightless slices' tops distinct from neighbours.
    let block_gap = 8.0;
    for setup in geometries() {
        let mut idx = DocLayoutIndex::new();
        idx.set_block_gap(block_gap);
        idx.relayout(&m, &base(), setup.column_width());
        let mut pl = DocPageLayout::new();
        idx.set_block_gap(block_gap);
        pl.paginate(&idx, setup.clone());

        for (p, page) in pl.pages().iter().enumerate() {
            let Some(maxc) = page.slices.iter().map(|s| s.column).max() else {
                continue;
            };
            for col in 0..=maxc {
                let tops = column_tops(page, col, block_gap);
                for &(i, top) in &tops {
                    let got = page.slice_at_y(col, top);
                    assert_eq!(
                        got.map(|(gi, _)| gi),
                        Some(i),
                        "page {p} col {col}: slice_at_y({top}) recovers slice index {i} (got {got:?})",
                    );
                    let (_, goty) = got.unwrap();
                    assert!((goty - top).abs() < EPS, "returned top matches oracle");
                }
            }

            // The card's literal inverse: for every block on the page,
            // slice_at_y at its y_offset recovers a slice of that block.
            let blocks: HashSet<BlockId> = page.slices.iter().map(|s| s.block).collect();
            for bl in blocks {
                let col = page
                    .column_for_block(bl)
                    .expect("present block has a column");
                let off = page
                    .y_offset_for_block(bl)
                    .expect("present block has an offset");
                let (i, _) = page
                    .slice_at_y(col, off)
                    .expect("slice_at_y recovers a slice at the block's offset");
                assert_eq!(
                    page.slices[i].block, bl,
                    "slice_at_y(y_offset(b)) is b's slice"
                );
            }
        }
    }
}

#[test]
fn slice_at_y_gap_interior_and_out_of_range() {
    // Two atomic rules stacked in one column with a gap between them.
    let mut m = RichDocModel::new();
    let _r0 = m.push_rule();
    let _r1 = m.push_rule();
    let setup = PageSetup::default();
    let gap = 20.0;
    let mut idx = DocLayoutIndex::new();
    idx.set_block_gap(gap);
    idx.relayout(&m, &base(), setup.column_width());
    let mut pl = DocPageLayout::new();
    idx.set_block_gap(gap);
    pl.paginate(&idx, setup.clone());
    let page = &pl.pages()[0];

    let tops = column_tops(page, 0, gap);
    assert!(tops.len() >= 2, "two rules => two slices in column 0");
    let (_, t0) = tops[0];
    let (_, t1) = tops[1];
    let h0 = page.slices[0].height;

    // Inside slice 0 (at its top and mid-height).
    assert!(page.slice_at_y(0, t0).is_some(), "slice0 top owned");
    assert!(
        page.slice_at_y(0, t0 + h0 * 0.5).is_some(),
        "slice0 interior"
    );

    // Gap interior (strictly between slice0 bottom and slice1 top) => None.
    let gap_mid = t0 + h0 + gap * 0.5;
    assert!(gap_mid < t1, "constructed gap point precedes slice1 top");
    assert_eq!(
        page.slice_at_y(0, gap_mid),
        None,
        "gap interior belongs to no slice"
    );

    // Past the column end => None; before the start => None.
    let end = t1 + page.slices[1].height;
    assert_eq!(page.slice_at_y(0, end + 1.0), None, "past the column end");
    assert_eq!(page.slice_at_y(0, -1.0), None, "before the column start");

    // A column with no slices => None.
    assert_eq!(page.slice_at_y(7, 0.0), None, "empty column");
}

// ─── weightless slice tolerance ──────────────────────────────────────────────

#[test]
fn weightless_slice_is_addressable() {
    let mut m = RichDocModel::new();
    let a = m.push_paragraph("Alpha alpha alpha", RichStyle::plain());
    let empty = m.push_paragraph("", RichStyle::plain());
    let b = m.push_paragraph("Beta beta", RichStyle::plain());
    let setup = PageSetup::default();
    let gap = 8.0;
    let mut idx = DocLayoutIndex::new();
    idx.set_block_gap(gap);
    idx.relayout(&m, &base(), setup.column_width());
    let mut pl = DocPageLayout::new();
    idx.set_block_gap(gap);
    pl.paginate(&idx, setup.clone());

    // The empty paragraph placed one slice — its ONE empty line box (G77:
    // an empty-but-shaped paragraph occupies a row; pre-G77 this slice was
    // weightless, which is exactly the paged double-Enter collapse).
    let frags = pl.slices_for_block(empty);
    assert_eq!(frags.len(), 1, "empty para => one slice");
    let (pg, sl) = frags[0];
    assert_eq!(sl.line_count, 1, "the empty row is one real line box");
    assert!(
        sl.height > 0.0,
        "the empty row consumes its line box height"
    );

    // y_offset resolves (Some), and slice_at_y at that offset recovers it.
    let page = &pl.pages()[pg];
    let off = page
        .y_offset_for_block(empty)
        .expect("weightless block has an offset");
    let (i, _) = page
        .slice_at_y(sl.column, off)
        .expect("weightless slice addressable by y");
    assert_eq!(
        page.slices[i].block, empty,
        "slice_at_y recovers the weightless slice"
    );

    // page_for_block_line: the weightless block answers line 0 with its page.
    assert_eq!(
        pl.page_for_block_line(empty, 0),
        Some(pg),
        "weightless: line 0 -> its page"
    );
    assert_eq!(
        pl.page_for_block_line(empty, 1),
        None,
        "weightless: no line 1"
    );

    // Neighbours still resolve.
    assert!(page.y_offset_for_block(a).is_some(), "neighbour a resolves");
    assert!(page.y_offset_for_block(b).is_some(), "neighbour b resolves");
}

// ─── slices_for_block across a 3-page split ──────────────────────────────────

#[test]
fn slices_for_block_spans_a_three_page_split() {
    let mut m = RichDocModel::new();
    let mut text = String::new();
    for i in 0..400 {
        text.push_str(&format!("Sentence number {i} in a very long paragraph. "));
    }
    let big = m.push_paragraph(&text, RichStyle::plain());
    let setup = (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(300.0)
        .with_page_height(160.0)
        .with_margin_top(16.0)
        .with_margin_bottom(16.0)
        .with_margin_left(16.0)
        .with_margin_right(16.0)
        .with_column_count(1)
        .with_column_gap(0.0);
    let mut idx = DocLayoutIndex::new();
    idx.set_block_gap(0.0);
    idx.relayout(&m, &base(), setup.column_width());
    let mut pl = DocPageLayout::new();
    idx.set_block_gap(0.0);
    pl.paginate(&idx, setup.clone());

    let frags = pl.slices_for_block(big);
    assert!(
        frags.len() >= 3,
        "long para splits across >= 3 pages (got {})",
        frags.len()
    );

    // Fragments in ascending page order, contiguous & increasing first_lines.
    let mut expect_first = 0usize;
    let mut last_page: Option<usize> = None;
    for (p, s) in &frags {
        if let Some(lp) = last_page {
            assert!(*p > lp, "fragments in ascending page order");
        }
        last_page = Some(*p);
        assert_eq!(s.first_line, expect_first, "contiguous line partition");
        assert!(s.line_count > 0, "each fragment carries lines");
        expect_first += s.line_count;
    }
    let total_lines: usize = frags.iter().map(|(_, s)| s.line_count).sum();
    assert_eq!(total_lines, expect_first, "partition covers all lines");

    // page_for_block finds the first fragment's page.
    assert_eq!(pl.page_for_block(big), Some(frags[0].0));
    // Every line of the paragraph resolves to some page.
    for l in 0..total_lines {
        assert!(
            pl.page_for_block_line(big, l).is_some(),
            "line {l} resolves to a page"
        );
    }
}

// ─── page_for_block_line atomic semantics ────────────────────────────────────

#[test]
fn page_for_block_line_atomic_answers_line_zero() {
    let mut m = RichDocModel::new();
    let p = m.push_paragraph("Intro", RichStyle::plain());
    let embed = m.push_embed(Rc::new(0u32));
    let ei = (0..m.block_count())
        .find(|&i| m.block(i).id() == embed)
        .expect("embed present");
    assert!(m.set_embed_display(
        ei,
        Some(Size {
            width: 100.0,
            height: 60.0,
        })
    ));
    let rule = m.push_rule();
    let setup = PageSetup::default();
    let mut idx = DocLayoutIndex::new();
    idx.set_block_gap(8.0);
    idx.relayout(&m, &base(), setup.column_width());
    let mut pl = DocPageLayout::new();
    idx.set_block_gap(8.0);
    pl.paginate(&idx, setup.clone());

    let ep = pl.page_for_block(embed).expect("embed placed");
    assert_eq!(
        pl.page_for_block_line(embed, 0),
        Some(ep),
        "atomic embed: line 0 -> its page"
    );
    assert_eq!(
        pl.page_for_block_line(embed, 1),
        None,
        "atomic embed: no line 1"
    );

    let rp = pl.page_for_block(rule).expect("rule placed");
    assert_eq!(
        pl.page_for_block_line(rule, 0),
        Some(rp),
        "atomic rule: line 0 -> its page"
    );
    assert_eq!(
        pl.page_for_block_line(rule, 1),
        None,
        "atomic rule: no line 1"
    );

    // Absent block still None; a real paragraph still resolves per-line.
    assert_eq!(pl.page_for_block_line(BlockId::new(4242), 0), None);
    assert_eq!(pl.page_for_block_line(p, 0), pl.page_for_block(p));
}

// ─── slices_in_column enumeration ────────────────────────────────────────────

#[test]
fn slices_in_column_enumerates_in_document_order() {
    let mut m = RichDocModel::new();
    let mut rng = Rng(0xC01D_CAFE);
    build_book(&mut m, 6, &mut rng);
    let setup = PageSetup::default()
        .with_column_count(2)
        .with_column_gap(24.0);
    let gap = 8.0;
    let mut idx = DocLayoutIndex::new();
    idx.set_block_gap(gap);
    idx.relayout(&m, &base(), setup.column_width());
    let mut pl = DocPageLayout::new();
    idx.set_block_gap(gap);
    pl.paginate(&idx, setup.clone());

    for page in pl.pages() {
        for col in 0..setup.column_count {
            let via_iter: Vec<(BlockId, usize)> = page
                .slices_in_column(col)
                .map(|s| (s.block, s.first_line))
                .collect();
            let via_filter: Vec<(BlockId, usize)> = page
                .slices
                .iter()
                .filter(|s| s.column == col)
                .map(|s| (s.block, s.first_line))
                .collect();
            assert_eq!(
                via_iter, via_filter,
                "slices_in_column matches the document-order filter"
            );
        }
    }
}

// ─── block_gap getter ────────────────────────────────────────────────────────

#[test]
fn block_gap_getter_echoes_and_clamps() {
    let mut idx = DocLayoutIndex::new();
    assert_eq!(idx.block_gap(), 8.0, "default gap");
    idx.set_block_gap(20.0);
    assert_eq!(idx.block_gap(), 20.0, "echoes the set value");
    idx.set_block_gap(-5.0);
    assert_eq!(idx.block_gap(), 0.0, "clamps negative to 0");

    // SSOT smoke: feeding the getter back into paginate is the consistent path.
    let mut m = RichDocModel::new();
    m.push_paragraph("body", RichStyle::plain());
    let setup = PageSetup::default();
    idx.set_block_gap(12.0);
    idx.relayout(&m, &base(), setup.column_width());
    let mut pl = DocPageLayout::new();
    pl.paginate(&idx, setup.clone());
    assert!(!pl.pages().is_empty(), "paginate under the getter gap");
}
