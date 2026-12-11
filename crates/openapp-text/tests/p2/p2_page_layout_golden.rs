//! P2 pagination — mixed-document structural golden.
//!
//! One document exercising every block kind (six paragraphs — one splitting
//! across a column/page edge — a rule, a display-sized embed, a table, a
//! `PageBreak`, and a `ColumnBreak`) carved into a two-column page. The golden
//! pins the FULL structure — page count and, per page, the ordered
//! `(BlockId-role, first_line, line_count, column)` tuples expressed through ids
//! captured at model-build time (never raw indexes) — and cross-checks it with
//! backend-agnostic SUM INVARIANTS: per-column used height stays within the
//! content box (bar sanctioned overflow), and a split paragraph's slice line
//! counts re-sum to its whole line count with heights off the measured line
//! boxes.
//!
//! A second arm re-carves the SAME document with `block_gap = 8.0` and pins that
//! the gap participates in BOTH the fill (the tall paragraph that shared column 0
//! at gap 0 is tipped wholly into the next column) and in
//! [`PageAssignment::y_offset_for_block`].

use openapp_geo::Size;
use openapp_paint::Color;
use openapp_text::{
    BlockId, BlockSlice, DocLayoutIndex, DocPageLayout, PageAssignment, PageSetup, RichDocModel,
    RichStyle, TextStyle, RULE_BLOCK_HEIGHT,
};
use std::rc::Rc;

const EPS: f32 = 0.05;
const WRAP: f32 = 200.0;
const EMBED_H: f32 = 40.0;

fn base() -> TextStyle {
    TextStyle::plain(14.0, Color::rgb(0, 0, 0))
}

/// The captured ids of the mixed document, in build order.
struct Ids {
    p0: BlockId,
    p1: BlockId,
    rule: BlockId,
    embed: BlockId,
    p2: BlockId,
    p3: BlockId,
    p4: BlockId,
    p5: BlockId,
    table: BlockId,
}

/// Build the mixed document + relaid index at the column wrap width. `p2` is the
/// tall splitter (nine visual lines at [`WRAP`]).
fn mixed_doc() -> (RichDocModel, DocLayoutIndex, Ids) {
    let mut m = RichDocModel::new();
    let p0 = m.push_paragraph("Alpha one.", RichStyle::plain());
    let p1 = m.push_paragraph("Beta two.", RichStyle::plain());
    let rule = m.push_rule();
    let embed = m.push_embed(Rc::new(1u32));
    let ei = (0..m.block_count())
        .find(|&i| m.block(i).id() == embed)
        .expect("embed present");
    assert!(m.set_embed_display(
        ei,
        Some(Size {
            width: 40.0,
            height: EMBED_H,
        })
    ));
    let p2 = m.push_paragraph(
        &"lorem ipsum dolor sit amet consectetur adipiscing elit sed do ".repeat(4),
        RichStyle::plain(),
    );
    let p3 = m.push_paragraph("Gamma short line.", RichStyle::plain());
    m.push_column_break();
    let p4 = m.push_paragraph("Delta short line.", RichStyle::plain());
    m.push_page_break();
    let p5 = m.push_paragraph("Epsilon short line.", RichStyle::plain());
    let table = m.push_table(2, 2);

    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base(), WRAP);
    (
        m,
        idx,
        Ids {
            p0,
            p1,
            rule,
            embed,
            p2,
            p3,
            p4,
            p5,
            table,
        },
    )
}

/// A two-column page: `content_width` 448 split at a 48-pt gutter → 200-pt
/// columns (== [`WRAP`]); `content_height` 120.
fn two_col_page() -> PageSetup {
    (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(448.0)
        .with_page_height(120.0)
        .with_margin_top(0.0)
        .with_margin_right(0.0)
        .with_margin_bottom(0.0)
        .with_margin_left(0.0)
        .with_column_count(2)
        .with_column_gap(48.0)
}

fn tuple(s: &BlockSlice) -> (BlockId, usize, usize, u32) {
    (s.block, s.first_line, s.line_count, s.column)
}

/// Assert a page's ordered slice sequence exactly.
fn assert_page(pg: &PageAssignment, expect: &[(BlockId, usize, usize, u32)]) {
    let got: Vec<_> = pg.slices.iter().map(tuple).collect();
    assert_eq!(got, expect.to_vec(), "page slice sequence");
}

/// Measured entry height of a block.
fn entry_h(idx: &DocLayoutIndex, id: BlockId) -> f32 {
    idx.entries()
        .iter()
        .find(|e| e.id == id)
        .expect("entry present")
        .height
}

/// Cumulative per-line bottoms of the paragraph at `id`.
fn cum(idx: &DocLayoutIndex, id: BlockId) -> Vec<f32> {
    let p = idx
        .entries()
        .iter()
        .find(|e| e.id == id)
        .expect("present")
        .shaped()
        .expect("paragraph");
    (0..p.line_count())
        .map(|i| {
            let (t, h) = p.line_box(i);
            t + h
        })
        .collect()
}

/// Sum a column's used height (slice heights + `block_gap` between consecutive
/// slices), the same arithmetic the carve fills against.
fn column_used(pg: &PageAssignment, col: u32, block_gap: f32) -> f32 {
    let mut h = 0.0;
    for (n, s) in pg.slices.iter().filter(|s| s.column == col).enumerate() {
        if n > 0 {
            h += block_gap;
        }
        h += s.height;
    }
    h
}

// ─── Arm 1: block_gap = 0.0 ───────────────────────────────────────────────────

#[test]
fn mixed_golden_gap0() {
    let (_m, mut idx, id) = mixed_doc();
    let setup = two_col_page();
    let content_h = setup.content_height();

    let mut pl = DocPageLayout::new();
    idx.set_block_gap(0.0);
    pl.paginate(&idx, setup.clone());

    // ── Full structural golden ──
    // Card w5-171: the golden's premise — a 14 px line is R15's 1.2 em box on
    // the text grid (16.8 → 17), on every host face.
    assert_eq!(
        cum(&idx, id.p2)[0],
        (14.0_f32 * 1.2).round(),
        "R15 line box"
    );
    assert_eq!(pl.pages().len(), 3, "three pages");

    // Page 0: column 0 packs p0,p1,rule,embed (17+17+18+40 = 92) then p2's head:
    // the 28 px left hold ONE 17 px line; the split continues into column 1
    // (7 × 17 = 119 of 120), which leaves no room for p3.
    assert_page(
        &pl.pages()[0],
        &[
            (id.p0, 0, 1, 0),
            (id.p1, 0, 1, 0),
            (id.rule, 0, 0, 0),
            (id.embed, 0, 0, 0),
            (id.p2, 0, 1, 0),
            (id.p2, 1, 7, 1),
        ],
    );
    // Page 1: p2's ninth line and p3 open column 0; the column break then
    // advances to column 1, where p4 sits (before the page break).
    assert_page(
        &pl.pages()[1],
        &[(id.p2, 8, 1, 0), (id.p3, 0, 1, 0), (id.p4, 0, 1, 1)],
    );
    // Page 2: p5 then the table (atomic, whole-block line_count 0).
    assert_page(&pl.pages()[2], &[(id.p5, 0, 1, 0), (id.table, 0, 0, 0)]);

    // ── Sum invariants (backend-agnostic) ──
    // Every column stays within the content box (no sanctioned overflow here).
    for (pi, pg) in pl.pages().iter().enumerate() {
        let max_col = pg.slices.iter().map(|s| s.column).max().unwrap_or(0);
        for c in 0..=max_col {
            assert!(
                column_used(pg, c, 0.0) <= content_h + EPS,
                "page {pi} col {c} within content box"
            );
        }
    }

    // The split paragraph's slice line counts re-sum to its whole line count, and
    // its slice heights are exactly the measured line-box spans.
    let c2 = cum(&idx, id.p2);
    let n2 = c2.len();
    let head = &pl.pages()[0].slices[4];
    let tail = &pl.pages()[0].slices[5];
    assert_eq!(head.block, id.p2);
    assert_eq!(tail.block, id.p2);
    let placed: usize = pl
        .pages()
        .iter()
        .flat_map(|p| &p.slices)
        .filter(|s| s.block == id.p2)
        .map(|s| s.line_count)
        .sum();
    assert_eq!(placed, n2, "split re-sums");
    assert!(!head.is_continuation());
    assert!(tail.is_continuation());
    // Heights off the measured cumulative line bottoms, not float literals.
    assert!((head.height - c2[head.line_count - 1]).abs() < EPS);
    let tail_end = head.line_count + tail.line_count;
    assert!((tail.height - (c2[tail_end - 1] - c2[head.line_count - 1])).abs() < EPS);

    // Atomic block heights echo their measured entries.
    assert!((pl.pages()[0].slices[2].height - RULE_BLOCK_HEIGHT).abs() < EPS);
    assert!((pl.pages()[0].slices[3].height - EMBED_H).abs() < EPS);
    assert!((pl.pages()[2].slices[1].height - entry_h(&idx, id.table)).abs() < EPS);

    // total_height is the tallest column. With one 17 px head line column 0 is
    // 109 and column 1 (p2's 7-line tail, 119) is the taller, so the arm takes
    // the max of both.
    let expect_col0 =
        entry_h(&idx, id.p0) + entry_h(&idx, id.p1) + RULE_BLOCK_HEIGHT + EMBED_H + head.height;
    let expect_col1 = tail.height;
    assert!((pl.pages()[0].total_height() - expect_col0.max(expect_col1)).abs() < EPS);
}

// ─── Arm 2: block_gap = 8.0 ───────────────────────────────────────────────────

#[test]
fn mixed_golden_gap8_participates_in_fill_and_offset() {
    let (_m, mut idx, id) = mixed_doc();
    let setup = two_col_page();
    let gap = 8.0f32;

    let mut pl0 = DocPageLayout::new();
    idx.set_block_gap(0.0);
    pl0.paginate(&idx, setup.clone());
    let mut pl = DocPageLayout::new();
    idx.set_block_gap(gap);
    pl.paginate(&idx, setup.clone());

    assert_eq!(pl.pages().len(), 3, "three pages under the gap too");

    // ── The gap tips the fill ──
    // At gap 0, p2's head shares column 0 of page 0 (it begins in column 0).
    assert_eq!(
        pl0.pages()[0].column_for_block(id.p2),
        Some(0),
        "gap 0: p2 begins in column 0"
    );
    // At gap 8, the four inter-block gaps in column 0 (before p1/rule/embed and
    // the pre-split gap) leave too little room for even p2's first line, so the
    // whole paragraph tips into column 1 — its head no longer sits in column 0.
    assert_eq!(
        pl.pages()[0].column_for_block(id.p2),
        Some(1),
        "gap 8: p2 tipped wholly into column 1"
    );

    // Full structure under the gap. Column 1 holds 7 of p2's 17 px lines
    // (119 of 120).
    assert_page(
        &pl.pages()[0],
        &[
            (id.p0, 0, 1, 0),
            (id.p1, 0, 1, 0),
            (id.rule, 0, 0, 0),
            (id.embed, 0, 0, 0),
            (id.p2, 0, 7, 1),
        ],
    );
    // p2's last two lines spill to page 1 column 0, then p3, then p4 in column 1.
    assert_page(
        &pl.pages()[1],
        &[(id.p2, 7, 2, 0), (id.p3, 0, 1, 0), (id.p4, 0, 1, 1)],
    );
    assert_page(&pl.pages()[2], &[(id.p5, 0, 1, 0), (id.table, 0, 0, 0)]);

    // Split still re-sums under the gap.
    let c2 = cum(&idx, id.p2);
    let n2 = c2.len();
    let placed: usize = pl
        .pages()
        .iter()
        .flat_map(|p| &p.slices)
        .filter(|s| s.block == id.p2)
        .map(|s| s.line_count)
        .sum();
    assert_eq!(placed, n2, "split re-sums under gap");

    // Column used height honours the gap and stays within the box.
    let content_h = setup.content_height();
    for pg in pl.pages() {
        let max_col = pg.slices.iter().map(|s| s.column).max().unwrap_or(0);
        for c in 0..=max_col {
            assert!(column_used(pg, c, gap) <= content_h + EPS);
        }
    }

    // ── The gap participates in y_offset_for_block ──
    // Page 0 column 0 = [p0, p1, rule, embed]; each subsequent block's offset
    // carries one extra gap over the gap-0 stack.
    let pg0 = &pl.pages()[0];
    let h0 = entry_h(&idx, id.p0);
    let h1 = entry_h(&idx, id.p1);
    assert!((pg0.y_offset_for_block(id.p0).unwrap() - 0.0).abs() < EPS);
    assert!((pg0.y_offset_for_block(id.p1).unwrap() - (h0 + gap)).abs() < EPS);
    assert!((pg0.y_offset_for_block(id.rule).unwrap() - (h0 + gap + h1 + gap)).abs() < EPS);
    assert!(
        (pg0.y_offset_for_block(id.embed).unwrap()
            - (h0 + gap + h1 + gap + RULE_BLOCK_HEIGHT + gap))
            .abs()
            < EPS
    );
    // And the gap genuinely shifted the offset vs the gap-0 layout.
    let off0 = pl0.pages()[0].y_offset_for_block(id.embed).unwrap();
    assert!(
        pg0.y_offset_for_block(id.embed).unwrap() > off0 + EPS,
        "gap widens the y offset"
    );
}
