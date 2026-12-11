//! P2 pagination — boundary matrix.
//!
//! The edge cases of the carve, each realized with real blocks and page
//! geometry derived (where a line boundary is load-bearing) from MEASURED line
//! boxes. `block_gap = 0.0` throughout so the arithmetic matches the spec.

use openapp_geo::Size;
use openapp_paint::Color;
use openapp_text::{
    BlockId, DocLayoutIndex, DocPageLayout, PageSetup, RichDocModel, RichStyle, TextStyle,
    RULE_BLOCK_HEIGHT,
};
use std::rc::Rc;

const EPS: f32 = 0.05;

fn base() -> TextStyle {
    TextStyle::plain(14.0, Color::rgb(0, 0, 0))
}

fn page(content_h: f32, content_w: f32, cols: u32, gap: f32) -> PageSetup {
    (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(content_w)
        .with_page_height(content_h)
        .with_margin_top(0.0)
        .with_margin_right(0.0)
        .with_margin_bottom(0.0)
        .with_margin_left(0.0)
        .with_column_count(cols)
        .with_column_gap(gap)
}

fn cum_for(idx: &DocLayoutIndex, id: BlockId) -> Vec<f32> {
    let e = idx.entries().iter().find(|e| e.id == id).expect("present");
    let p = e.shaped().expect("paragraph");
    (0..p.line_count())
        .map(|i| {
            let (top, h) = p.line_box(i);
            top + h
        })
        .collect()
}

fn filler() -> String {
    "lorem ipsum dolor sit amet consectetur ".repeat(12)
}

// ─── Fill boundary ────────────────────────────────────────────────────────────

#[test]
fn block_exactly_fills_content_height() {
    let mut m = RichDocModel::new();
    let r = m.push_rule();
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base(), 400.0);

    // G77: the pristine seed paragraph (slid to the end by push_rule) now
    // charges its empty line box in the carve — the exact-fill budget is
    // rule + seed row.
    let seed_h = idx
        .entries()
        .iter()
        .find_map(|e| e.shaped().map(|p| p.height()))
        .expect("seed paragraph shaped");
    assert!(seed_h > 0.0);

    let mut pl = DocPageLayout::new();
    idx.set_block_gap(0.0);
    pl.paginate(&idx, page(RULE_BLOCK_HEIGHT + seed_h, 400.0, 1, 0.0));
    assert_eq!(pl.pages().len(), 1);
    assert_eq!(pl.pages()[0].first_block(), Some(r));
    assert!((pl.pages()[0].total_height() - (RULE_BLOCK_HEIGHT + seed_h)).abs() < EPS);
}

#[test]
fn one_over_breaks() {
    let mut m = RichDocModel::new();
    let r0 = m.push_rule();
    let r1 = m.push_rule();
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base(), 400.0);

    let mut pl = DocPageLayout::new();
    // 35 < 36: first rule fits, second tips over by a hair.
    idx.set_block_gap(0.0);
    pl.paginate(&idx, page(RULE_BLOCK_HEIGHT * 2.0 - 1.0, 400.0, 1, 0.0));
    assert_eq!(pl.pages().len(), 2);
    assert_eq!(pl.pages()[0].first_block(), Some(r0));
    assert_eq!(pl.pages()[1].first_block(), Some(r1));
}

// ─── Paragraph first-line placement ───────────────────────────────────────────

#[test]
fn first_line_does_not_fit_whole_para_moves_no_zero_slice() {
    // An embed leaves just under the paragraph's first-line height remaining, so
    // NOT EVEN the first line fits — the whole paragraph advances to a fresh
    // column and lands as a single (0, line_count) slice. No zero-line slice,
    // no continuation.
    let mut m = RichDocModel::new();
    let _e = m.push_embed(Rc::new(1u32)); // leads (block 0)
    let p = m.push_paragraph(&filler(), RichStyle::plain());
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base(), 120.0);

    let cum = cum_for(&idx, p);
    let n = cum.len();
    assert!(n >= 3);
    let para_total = cum[n - 1];
    let h0 = cum[0];

    // content = whole paragraph height (fits a fresh full column exactly).
    // embed leaves (h0 - 1) remaining < h0 → first line cannot fit.
    let content = para_total;
    let embed_h = content - h0 + 1.0;
    assert!(embed_h > 0.0);
    let embed_id = m.block(0).id();
    assert!(m.set_embed_display(
        0,
        Some(Size {
            width: 50.0,
            height: embed_h
        })
    ));
    idx.relayout(&m, &base(), 120.0);

    let mut pl = DocPageLayout::new();
    idx.set_block_gap(0.0);
    pl.paginate(&idx, page(content, 120.0, 1, 0.0));

    assert_eq!(pl.pages().len(), 2);
    assert_eq!(pl.pages()[0].slices.len(), 1);
    assert_eq!(pl.pages()[0].first_block(), Some(embed_id));

    // Whole paragraph on page 2, one slice, all lines, not a continuation.
    let para_slices: Vec<_> = pl.pages()[1]
        .slices
        .iter()
        .filter(|s| s.block == p)
        .collect();
    assert_eq!(para_slices.len(), 1);
    assert_eq!(para_slices[0].first_line, 0);
    assert_eq!(para_slices[0].line_count, n);
    assert!(!para_slices[0].is_continuation());

    // Contract: NO paragraph slice ever carries a zero line_count.
    for pg in pl.pages() {
        for s in &pg.slices {
            if s.block == p {
                assert!(s.line_count > 0, "paragraph slice must never be zero-line");
            }
        }
    }
}

#[test]
fn oversized_atomic_block_gets_own_page_overflow_allowed() {
    // A small paragraph, then an embed taller than the whole content box: the
    // embed advances to its own page and overflows it (v1: no atomic split).
    // push_paragraph consumes the pristine seed, so the embed appends at index
    // 1 (no trailing empty seed): blocks == [alpha, embed].
    let mut m = RichDocModel::new();
    let a = m.push_paragraph("alpha", RichStyle::plain());
    let embed_id = m.push_embed(Rc::new(2u32));
    assert!(m.set_embed_display(
        1,
        Some(Size {
            width: 50.0,
            height: 500.0
        })
    ));
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base(), 400.0);

    let cum_a = cum_for(&idx, a);
    let content = cum_a[cum_a.len() - 1] + 20.0; // room for alpha, not the embed

    let mut pl = DocPageLayout::new();
    idx.set_block_gap(0.0);
    pl.paginate(&idx, page(content, 400.0, 1, 0.0));

    assert_eq!(pl.pages().len(), 2);
    assert_eq!(pl.pages()[0].first_block(), Some(a));
    assert_eq!(pl.pages()[1].first_block(), Some(embed_id));
    assert!((pl.pages()[1].slices[0].height - 500.0).abs() < EPS);
    // Overflow: the slice is taller than the content box.
    assert!(pl.pages()[1].total_height() > content);
}

#[test]
fn oversized_single_line_forced_one_line_overflow() {
    // A one-line paragraph taller than a tiny content box: the split forces one
    // line (never zero, never an infinite loop) and lets it overflow.
    let (_m, mut idx, id) = para_doc_single_line();
    let cum = cum_for(&idx, id);
    assert_eq!(cum.len(), 1, "must be a single visual line");
    let line_h = cum[0];

    let mut pl = DocPageLayout::new();
    idx.set_block_gap(0.0);
    pl.paginate(&idx, page(line_h * 0.3, 400.0, 1, 0.0)); // content < line height

    assert_eq!(pl.pages().len(), 1);
    assert_eq!(pl.pages()[0].slices.len(), 1);
    assert_eq!(pl.pages()[0].slices[0].first_line, 0);
    assert_eq!(pl.pages()[0].slices[0].line_count, 1);
    assert!(pl.pages()[0].slices[0].height > line_h * 0.3);
}

fn para_doc_single_line() -> (RichDocModel, DocLayoutIndex, BlockId) {
    let mut m = RichDocModel::new();
    let id = m.push_paragraph("short", RichStyle::plain());
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base(), 4000.0); // very wide → no wrap → single line
    (m, idx, id)
}

// ─── Break edges ──────────────────────────────────────────────────────────────

#[test]
fn consecutive_page_breaks_collapse() {
    // push_* keeps the two breaks ADJACENT (insert_*_break_after would sow an
    // empty paragraph between them).
    let mut m = RichDocModel::new();
    m.push_paragraph("a", RichStyle::plain());
    m.push_page_break();
    m.push_page_break();
    m.push_paragraph("b", RichStyle::plain());
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base(), 400.0);

    let mut pl = DocPageLayout::new();
    idx.set_block_gap(0.0);
    pl.paginate(&idx, page(400.0, 400.0, 1, 0.0));
    // Two paragraphs separated by two consecutive breaks → 2 pages, not 3.
    assert_eq!(pl.pages().len(), 2);
}

#[test]
fn page_break_at_head_one_leading_empty_page() {
    // push_page_break on a pristine doc leads; the seed slides to the end.
    let mut m = RichDocModel::new();
    m.push_page_break();
    // Replace the trailing pristine seed with real text.
    let p = m.push_paragraph("body", RichStyle::plain());
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base(), 400.0);

    let mut pl = DocPageLayout::new();
    idx.set_block_gap(0.0);
    pl.paginate(&idx, page(400.0, 400.0, 1, 0.0));
    assert_eq!(pl.pages().len(), 2);
    assert!(
        pl.pages()[0].slices.is_empty(),
        "leading break → one empty page"
    );
    assert_eq!(pl.pages()[1].first_block(), Some(p));
}

#[test]
fn page_break_at_tail_no_trailing_empty_page() {
    let mut m = RichDocModel::new();
    let p = m.push_paragraph("body", RichStyle::plain());
    m.push_page_break(); // appends after the paragraph (block 1)
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base(), 400.0);

    let mut pl = DocPageLayout::new();
    idx.set_block_gap(0.0);
    pl.paginate(&idx, page(400.0, 400.0, 1, 0.0));
    assert_eq!(
        pl.pages().len(),
        1,
        "trailing break → no trailing empty page"
    );
    assert_eq!(pl.pages()[0].first_block(), Some(p));
}

// ─── Column breaks ────────────────────────────────────────────────────────────

#[test]
fn column_break_at_page_head_is_noop() {
    let mut m = RichDocModel::new();
    m.push_column_break(); // leads (block 0); seed slides to end
    let p = m.push_paragraph("body", RichStyle::plain());
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base(), 200.0);

    let mut pl = DocPageLayout::new();
    idx.set_block_gap(0.0);
    pl.paginate(&idx, page(400.0, 400.0, 2, 24.0));
    // Column break at the head placed nothing → paragraph lands in column 0.
    assert_eq!(pl.pages().len(), 1);
    assert_eq!(pl.pages()[0].column_for_block(p), Some(0));
}

#[test]
fn column_break_in_last_column_starts_new_page() {
    // Single column → column 0 IS the last column → a column break there
    // finalizes the page (like a page break).
    let mut m = RichDocModel::new();
    let a = m.push_paragraph("alpha", RichStyle::plain());
    m.push_column_break();
    let beta = m.push_paragraph("beta", RichStyle::plain());
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base(), 400.0);

    let mut pl = DocPageLayout::new();
    idx.set_block_gap(0.0);
    pl.paginate(&idx, page(400.0, 400.0, 1, 0.0));
    assert_eq!(pl.pages().len(), 2);
    assert_eq!(pl.pages()[0].first_block(), Some(a));
    assert_eq!(pl.pages()[1].first_block(), Some(beta));
}

#[test]
fn consecutive_column_breaks_in_last_column_oracle_parity() {
    // ORACLE PARITY (deliberate): the ported spec's `advance_column` finalizes
    // the page on the last column and RESETS to column 0 with empty slices; a
    // following column break at a fresh page head is then a no-op. So in a
    // single (== last) column, consecutive column breaks COLLAPSE exactly like
    // consecutive page breaks — the ported oracle cannot emit an empty page
    // from a column break (it only ever finalizes a NON-empty column-0 stack).
    // The genuine PageBreak/ColumnBreak asymmetry lives at the LEADING edge and
    // is pinned by `leading_break_asymmetry` below. We pin the spec's real
    // behavior here rather than an idealized one.
    let mut m = RichDocModel::new();
    let a = m.push_paragraph("alpha", RichStyle::plain());
    m.push_column_break();
    m.push_column_break();
    let beta = m.push_paragraph("beta", RichStyle::plain());
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base(), 400.0);

    let mut pl = DocPageLayout::new();
    idx.set_block_gap(0.0);
    pl.paginate(&idx, page(400.0, 400.0, 1, 0.0));
    assert_eq!(pl.pages().len(), 2, "collapse, not an extra empty page");
    assert_eq!(pl.pages()[0].first_block(), Some(a));
    assert_eq!(pl.pages()[1].first_block(), Some(beta));
}

#[test]
fn leading_break_asymmetry() {
    // The real asymmetry: a leading PAGE break pushes exactly one empty page;
    // a leading COLUMN break at the page head is a no-op (no empty page).
    let mut mp = RichDocModel::new();
    mp.push_page_break();
    mp.push_paragraph("x", RichStyle::plain());
    let mut ip = DocLayoutIndex::new();
    ip.relayout(&mp, &base(), 400.0);
    let mut plp = DocPageLayout::new();
    ip.set_block_gap(0.0);
    plp.paginate(&ip, page(400.0, 400.0, 1, 0.0));
    assert_eq!(plp.pages().len(), 2);
    assert!(plp.pages()[0].slices.is_empty());

    let mut mc = RichDocModel::new();
    mc.push_column_break();
    mc.push_paragraph("x", RichStyle::plain());
    let mut ic = DocLayoutIndex::new();
    ic.relayout(&mc, &base(), 400.0);
    let mut plc = DocPageLayout::new();
    ic.set_block_gap(0.0);
    plc.paginate(&ic, page(400.0, 400.0, 1, 0.0));
    assert_eq!(plc.pages().len(), 1, "leading column break is a no-op");
    assert!(!plc.pages()[0].slices.is_empty());
}

// ─── Epsilon band ─────────────────────────────────────────────────────────────

#[test]
fn half_point_epsilon_band() {
    // The split's fit test is `line_bottom <= remaining + 0.5` — a line whose
    // bottom exceeds the remaining space by <= 0.5 STILL fits, by > 0.5 does not.
    let (_m, mut idx, id) = para_doc(&filler(), 120.0);
    let cum = cum_for(&idx, id);
    let n = cum.len();
    assert!(n >= 4, "need >= 4 lines to sit a boundary mid-paragraph");
    let k = 2; // boundary between line 1 and line 2

    // Within the band: content is cum[k] - 0.5, so line k's bottom exceeds the
    // remaining by exactly 0.5 → still fits → first slice includes line k.
    let mut pl_in = DocPageLayout::new();
    idx.set_block_gap(0.0);
    pl_in.paginate(&idx, page(cum[k] - 0.5, 120.0, 1, 0.0));
    assert_eq!(
        pl_in.pages()[0].slices[0].line_count,
        k + 1,
        "line at +0.5 still fits"
    );

    // Just outside: content is cum[k] - 0.6 → line k exceeds by 0.6 > 0.5 → does
    // not fit → first slice stops at line k.
    let mut pl_out = DocPageLayout::new();
    idx.set_block_gap(0.0);
    pl_out.paginate(&idx, page(cum[k] - 0.6, 120.0, 1, 0.0));
    assert_eq!(
        pl_out.pages()[0].slices[0].line_count,
        k,
        "line at +0.6 does not fit"
    );
}

// ─── Two-column fill order ────────────────────────────────────────────────────

#[test]
fn two_column_fill_order_is_column_major() {
    // Five rules, content box 36 (2 rules per column), 2 columns: column 0 fills
    // (r0,r1), column 1 fills (r2,r3), then r4 spills to a second page.
    let mut m = RichDocModel::new();
    let ids: Vec<BlockId> = (0..5).map(|_| m.push_rule()).collect();
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base(), 400.0);

    let mut pl = DocPageLayout::new();
    idx.set_block_gap(0.0);
    pl.paginate(&idx, page(RULE_BLOCK_HEIGHT * 2.0, 400.0, 2, 24.0));

    assert_eq!(pl.pages().len(), 2);
    let p0 = &pl.pages()[0];
    assert_eq!(p0.column_for_block(ids[0]), Some(0));
    assert_eq!(p0.column_for_block(ids[1]), Some(0));
    assert_eq!(p0.column_for_block(ids[2]), Some(1));
    assert_eq!(p0.column_for_block(ids[3]), Some(1));
    // Second column only begins once the first is full.
    assert!(!p0.contains_block(ids[4]));
    assert_eq!(pl.pages()[1].column_for_block(ids[4]), Some(0));
}

fn para_doc(text: &str, width: f32) -> (RichDocModel, DocLayoutIndex, BlockId) {
    let mut m = RichDocModel::new();
    let id = m.push_paragraph(text, RichStyle::plain());
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base(), width);
    (m, idx, id)
}

// ─── Zero-line paragraphs never vanish (2026-08-21 e2e-hunt regression) ───────
//
// A zero-line paragraph (empty text — the model's seed invariant mints one)
// failed BOTH placement paths when the column's remaining height was below the
// gap (most simply: negative, after a sanctioned oversized overflow): the
// whole-fit check rejected it and the line loop had zero lines to run, so the
// block got NO slice on ANY page — `page_for_block` answered `None` for a block
// that exists, breaking every consumer's caret/outline anchoring. The engine
// must place the weightless slice unconditionally, advancing at most one
// column first (mirroring the first-line-does-not-fit rule for its non-empty
// siblings).

#[test]
fn zero_line_paragraph_after_oversized_block_never_vanishes() {
    let mut m = RichDocModel::new();
    let embed = m.push_embed(Rc::new(1u32));
    let embed_idx = (0..m.block_count())
        .find(|&i| m.block(i).id() == embed)
        .expect("embed present");
    assert!(m.set_embed_display(
        embed_idx,
        Some(Size {
            width: 100.0,
            height: 2000.0,
        }),
    ));
    let tail = m.push_paragraph("", RichStyle::plain());
    // The pristine doc's empty seed paragraph is also zero-line; collect every
    // non-break block id — ALL of them must surface in the pagination.
    let all_ids: Vec<BlockId> = m.blocks().map(|b| b.id()).collect();

    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base(), 400.0);

    let mut pl = DocPageLayout::new();
    idx.set_block_gap(0.0);
    pl.paginate(&idx, page(200.0, 400.0, 1, 0.0));

    for id in &all_ids {
        assert!(
            pl.page_for_block(*id).is_some(),
            "block {id:?} vanished from pagination (embed {embed:?}, tail {tail:?}; pages: {:?})",
            pl.pages()
        );
    }
    // The weightless tail must not share the oversized block's overflowed
    // column — it advances like a paragraph whose first line does not fit.
    let ep = pl.page_for_block(embed).unwrap();
    let tp = pl.page_for_block(tail).unwrap();
    assert!(tp > ep, "weightless tail advances past the overflowed page");
}

#[test]
fn zero_line_paragraph_in_gap_starved_column_never_vanishes() {
    // remaining >= 0 but below the gap charge: rule (18) into content 20 leaves
    // 2.0 < gap 8.0 — the weightless paragraph's fit check fails on the gap
    // alone, no overflow involved.
    let mut m = RichDocModel::new();
    let r = m.push_rule();
    let seed_and_tail: Vec<BlockId> = m.blocks().map(|b| b.id()).filter(|id| *id != r).collect();
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base(), 400.0);

    let mut pl = DocPageLayout::new();
    idx.set_block_gap(8.0);
    pl.paginate(&idx, page(20.0, 400.0, 1, 0.0));

    for id in &seed_and_tail {
        assert!(
            pl.page_for_block(*id).is_some(),
            "zero-line paragraph {id:?} vanished in a gap-starved column (pages: {:?})",
            pl.pages()
        );
    }
}
