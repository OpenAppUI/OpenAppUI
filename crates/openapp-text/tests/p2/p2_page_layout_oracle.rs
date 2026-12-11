//! P2 pagination — oracle ports.
//!
//! Ports every applicable case from the behavioral spec's test suite
//! (`Neo Project B/src/layout/page_layout.rs`, lines 347–604) onto the
//! framework engine [`DocPageLayout`], running with `block_gap = 0.0` so the
//! spec's gap-blind arithmetic reproduces exactly.
//!
//! The spec's legacy height-based cases used bare `f32` heights; here they are
//! realized with REAL blocks whose heights the layout tier decides:
//! [`RichDocModel::push_rule`] rows are a deterministic [`RULE_BLOCK_HEIGHT`]
//! (18.0) each, embeds carry a model-set display height, and paragraphs are
//! shaped at a wrap width giving a measurable line stack. Page geometry is a
//! zero-margin [`PageSetup`] whose `content_height()` equals `page_height`, so
//! the content box is an exact number we pick — but line-split boundaries are
//! computed from the paragraph's MEASURED line boxes (read back through
//! `line_box`), never from Skia float literals, so the assertions pin STRUCTURE
//! (page count, slice tuples, contiguity, sums-with-epsilon).

use openapp_geo::Size;
use openapp_paint::Color;
use openapp_text::{
    BlockId, DocCaret, DocLayoutIndex, DocPageLayout, PageSetup, RichDocModel, RichStyle,
    TextStyle, RULE_BLOCK_HEIGHT,
};
use std::rc::Rc;

const EPS: f32 = 0.05;

fn base() -> TextStyle {
    TextStyle::plain(14.0, Color::rgb(0, 0, 0))
}

/// A zero-margin page whose content box is exactly `content_h` × `content_w`.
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

/// Cumulative per-line bottoms of the shaped paragraph at `id` (paragraph-local),
/// mirroring the engine's `cum[i] = line_box(i).top + line_box(i).height`.
fn cum_for(idx: &DocLayoutIndex, id: BlockId) -> Vec<f32> {
    let e = idx
        .entries()
        .iter()
        .find(|e| e.id == id)
        .expect("block present in the index");
    let p = e.shaped().expect("block is a shaped paragraph");
    (0..p.line_count())
        .map(|i| {
            let (top, h) = p.line_box(i);
            top + h
        })
        .collect()
}

/// Build a single-paragraph document wrapped at `width`, relayout, return the
/// paragraph's block id + a relaid index.
fn para_doc(text: &str, width: f32) -> (RichDocModel, DocLayoutIndex, BlockId) {
    let mut m = RichDocModel::new();
    let id = m.push_paragraph(text, RichStyle::plain());
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base(), width);
    (m, idx, id)
}

/// Long filler that wraps to many visual lines at a narrow width.
fn filler() -> String {
    "lorem ipsum dolor sit amet consectetur ".repeat(12)
}

// ─── Legacy height-based cases, realized with rule/embed rows ─────────────────

// NOTE: `push_rule`/`push_embed` on a pristine doc leave the ≥1-paragraph
// invariant's empty seed paragraph TRAILING the document. That seed shapes to
// zero visual lines, so the engine places it as a WEIGHTLESS slice
// (`line_count == 0`, `height == 0`) — it never changes a page boundary, but it
// IS the document's last block, so `last_block()` on the final page is the seed,
// not the last rule. The rule-arithmetic assertions below account for that.

#[test]
fn single_block_single_page() {
    let mut m = RichDocModel::new();
    let r = m.push_rule();
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base(), 400.0);

    let mut pl = DocPageLayout::new();
    idx.set_block_gap(0.0);
    pl.paginate(&idx, page(200.0, 400.0, 1, 0.0));

    assert_eq!(pl.pages().len(), 1);
    assert_eq!(pl.pages()[0].first_block(), Some(r));
    assert!(pl.pages()[0].contains_block(r));
    assert_eq!(pl.page_for_block(r), Some(0));
}

#[test]
fn multiple_blocks_single_page() {
    let mut m = RichDocModel::new();
    let r0 = m.push_rule();
    let r1 = m.push_rule();
    let r2 = m.push_rule();
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base(), 400.0);

    let mut pl = DocPageLayout::new();
    // 3 × 18 = 54 <= 200
    idx.set_block_gap(0.0);
    pl.paginate(&idx, page(200.0, 400.0, 1, 0.0));

    assert_eq!(pl.pages().len(), 1);
    assert_eq!(pl.pages()[0].first_block(), Some(r0));
    assert!(pl.pages()[0].contains_block(r1));
    assert!(pl.pages()[0].contains_block(r2));
}

#[test]
fn overflow_to_second_page() {
    let mut m = RichDocModel::new();
    let r0 = m.push_rule();
    let r1 = m.push_rule();
    let r2 = m.push_rule();
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base(), 400.0);

    let mut pl = DocPageLayout::new();
    // content 40: two rules (36) fit, third (18) overflows to page 2
    idx.set_block_gap(0.0);
    pl.paginate(&idx, page(40.0, 400.0, 1, 0.0));

    assert_eq!(pl.pages().len(), 2);
    assert_eq!(pl.pages()[0].last_block(), Some(r1));
    assert_eq!(pl.pages()[1].first_block(), Some(r2));
    assert_eq!(pl.pages()[0].slices.len(), 2);
    assert_eq!(pl.pages()[0].first_block(), Some(r0));
}

#[test]
fn exact_fit_stays_one_page() {
    let mut m = RichDocModel::new();
    m.push_rule();
    m.push_rule();
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base(), 400.0);

    // G77: the pristine seed paragraph (slid to the end by push_rule) now
    // charges its one empty line box in the carve, exactly like the
    // continuous index always did — include it in the exact-fit budget.
    let seed_h = idx
        .entries()
        .iter()
        .find_map(|e| e.shaped().map(|p| p.height()))
        .expect("seed paragraph shaped");
    assert!(seed_h > 0.0);

    let mut pl = DocPageLayout::new();
    // 2 × 18 + seed row exactly; `<=` fits.
    idx.set_block_gap(0.0);
    pl.paginate(&idx, page(RULE_BLOCK_HEIGHT * 2.0 + seed_h, 400.0, 1, 0.0));
    assert_eq!(pl.pages().len(), 1);
}

#[test]
fn just_over_breaks() {
    let mut m = RichDocModel::new();
    let r0 = m.push_rule();
    let r1 = m.push_rule();
    let r2 = m.push_rule();
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base(), 400.0);

    let mut pl = DocPageLayout::new();
    // content 36: r0+r1 fill exactly, r2 tips over to page 2
    idx.set_block_gap(0.0);
    pl.paginate(&idx, page(RULE_BLOCK_HEIGHT * 2.0, 400.0, 1, 0.0));
    assert_eq!(pl.pages().len(), 2);
    assert_eq!(pl.pages()[0].last_block(), Some(r1));
    assert_eq!(pl.pages()[1].first_block(), Some(r2));
    assert_eq!(pl.pages()[0].first_block(), Some(r0));
}

#[test]
fn tall_atomic_block_gets_own_page() {
    // Embed with display height 100 on a 36-tall content box: it overflows the
    // empty first column (own page, overflow allowed), then the rule advances.
    let mut m = RichDocModel::new();
    let _embed = m.push_embed(Rc::new(1u32));
    // push_embed leads on a pristine doc → embed is block 0.
    assert!(m.set_embed_display(
        0,
        Some(Size {
            width: 50.0,
            height: 100.0
        })
    ));
    let r = m.push_rule();
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base(), 400.0);

    let embed_id = m.block(0).id();
    let mut pl = DocPageLayout::new();
    idx.set_block_gap(0.0);
    pl.paginate(&idx, page(36.0, 400.0, 1, 0.0));

    assert_eq!(pl.pages().len(), 2);
    assert_eq!(pl.pages()[0].slices.len(), 1);
    assert_eq!(pl.pages()[0].first_block(), Some(embed_id));
    assert!((pl.pages()[0].slices[0].height - 100.0).abs() < EPS);
    assert_eq!(pl.pages()[1].first_block(), Some(r));
}

#[test]
fn many_pages() {
    let mut m = RichDocModel::new();
    let ids: Vec<BlockId> = (0..10).map(|_| m.push_rule()).collect();
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base(), 400.0);

    let mut pl = DocPageLayout::new();
    // content 36 → 2 rules/page → 10 rules → 5 pages of rules, plus the
    // pristine seed paragraph's empty row (G77: it now charges its line
    // box) overflowing onto a 6th page.
    idx.set_block_gap(0.0);
    pl.paginate(&idx, page(RULE_BLOCK_HEIGHT * 2.0, 400.0, 1, 0.0));
    assert_eq!(pl.pages().len(), 6);
    // Every rule placed exactly once; at most 2 rules per page.
    let placed: usize = pl
        .pages()
        .iter()
        .flat_map(|p| &p.slices)
        .filter(|s| ids.contains(&s.block))
        .count();
    assert_eq!(placed, 10);
    // Pages 0-4 carry 2 rules each; page 5 is the seed paragraph's empty
    // row alone (G77).
    for (i, pg) in pl.pages().iter().enumerate() {
        let rules = pg.slices.iter().filter(|s| ids.contains(&s.block)).count();
        let expect = if i < 5 { 2 } else { 0 };
        assert_eq!(
            rules, expect,
            "column-major fill packs 2 rules per page (page {i})"
        );
    }
}

#[test]
fn empty_doc_is_exactly_one_empty_page() {
    // A never-relaid index has zero entries — the engine's defensive contract:
    // the pages vec must never end up empty, so exactly one empty page.
    let mut idx = DocLayoutIndex::new();
    let mut pl = DocPageLayout::new();
    idx.set_block_gap(0.0);
    pl.paginate(&idx, page(200.0, 400.0, 1, 0.0));
    assert_eq!(pl.pages().len(), 1);
    assert!(pl.pages()[0].slices.is_empty());
    assert_eq!(pl.pages()[0].first_block(), None);
    assert_eq!(pl.pages()[0].last_block(), None);
}

#[test]
fn page_for_block_lookups_including_unknown() {
    let mut m = RichDocModel::new();
    let r0 = m.push_rule();
    let r1 = m.push_rule();
    let r2 = m.push_rule();
    let r3 = m.push_rule();
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base(), 400.0);

    let mut pl = DocPageLayout::new();
    // content 40 → 2 rules/page.
    idx.set_block_gap(0.0);
    pl.paginate(&idx, page(40.0, 400.0, 1, 0.0));
    assert_eq!(pl.page_for_block(r0), Some(0));
    assert_eq!(pl.page_for_block(r1), Some(0));
    assert_eq!(pl.page_for_block(r2), Some(1));
    assert_eq!(pl.page_for_block(r3), Some(1));
    assert_eq!(pl.page_for_block(BlockId::new(9999)), None);
}

// ─── Break + line-split cases (block-based) ───────────────────────────────────

#[test]
fn page_break_forces_new_page() {
    let mut m = RichDocModel::new();
    m.insert_text(DocCaret::start(), "page one");
    let c = m.insert_page_break_after(DocCaret {
        block: 0,
        pos: openapp_text::BytePos(8),
    });
    m.insert_text(c, "page two");
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base(), 400.0);

    let first = m.block(0).id();
    let third = m.block(2).id();

    let mut pl = DocPageLayout::new();
    idx.set_block_gap(0.0);
    pl.paginate(&idx, page(400.0, 400.0, 1, 0.0));
    assert_eq!(pl.pages().len(), 2);
    assert_eq!(pl.pages()[0].first_block(), Some(first));
    assert_eq!(pl.pages()[1].first_block(), Some(third));
}

#[test]
fn paragraph_splits_across_pages() {
    let (_m, mut idx, id) = para_doc(&filler(), 120.0);
    let cum = cum_for(&idx, id);
    let n = cum.len();
    assert!(n >= 6, "filler must wrap to several lines (got {n})");

    // Fit exactly the first `k` lines on page 1.
    let k = n / 2;
    let content = cum[k - 1];

    let mut pl = DocPageLayout::new();
    idx.set_block_gap(0.0);
    pl.paginate(&idx, page(content, 120.0, 1, 0.0));

    assert_eq!(pl.pages().len(), 2, "tall paragraph splits across 2 pages");

    let s1 = &pl.pages()[0].slices[0];
    assert_eq!(s1.block, id);
    assert_eq!(s1.first_line, 0);
    assert_eq!(s1.line_count, k);
    assert!(!s1.is_continuation());

    let s2 = &pl.pages()[1].slices[0];
    assert_eq!(s2.block, id);
    assert_eq!(s2.first_line, k);
    assert_eq!(s2.first_line + s2.line_count, n);
    assert!(s2.is_continuation());
}

#[test]
fn paragraph_before_and_after_split() {
    // Three-block sandwich: a short para, a tall para that splits, a short para.
    let mut m = RichDocModel::new();
    let a = m.push_paragraph("alpha", RichStyle::plain());
    let b = m.push_paragraph(&filler(), RichStyle::plain());
    let c = m.push_paragraph("omega", RichStyle::plain());
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base(), 120.0);

    let cum_a = cum_for(&idx, a);
    let cum_b = cum_for(&idx, b);
    let nb = cum_b.len();
    assert!(nb >= 6);

    // Page 1 = whole a + first k lines of b (k chosen to fit a + k lines).
    let k = nb / 2;
    let content = cum_a[cum_a.len() - 1] + cum_b[k - 1];

    let mut pl = DocPageLayout::new();
    idx.set_block_gap(0.0);
    pl.paginate(&idx, page(content, 120.0, 1, 0.0));

    assert_eq!(pl.pages().len(), 2);

    // Page 1: a whole + partial b.
    assert_eq!(pl.pages()[0].slices.len(), 2);
    assert_eq!(pl.pages()[0].slices[0].block, a);
    assert_eq!(pl.pages()[0].slices[0].first_line, 0);
    assert_eq!(pl.pages()[0].slices[1].block, b);
    assert_eq!(pl.pages()[0].slices[1].first_line, 0);
    assert_eq!(pl.pages()[0].slices[1].line_count, k);

    // Page 2: continuation of b + whole c.
    assert_eq!(pl.pages()[1].slices[0].block, b);
    assert!(pl.pages()[1].slices[0].is_continuation());
    assert_eq!(pl.pages()[1].slices.last().unwrap().block, c);
}

#[test]
fn very_tall_paragraph_spans_three_pages() {
    let (_m, mut idx, id) = para_doc(&"word ".repeat(60), 120.0);
    let cum = cum_for(&idx, id);
    let n = cum.len();
    assert!(n >= 9, "need enough lines to span 3 pages (got {n})");

    // ~n/3 lines per page.
    let per = n / 3;
    let content = cum[per - 1];

    let mut pl = DocPageLayout::new();
    idx.set_block_gap(0.0);
    pl.paginate(&idx, page(content, 120.0, 1, 0.0));

    assert!(pl.pages().len() >= 3, "should span 3+ pages");

    // All slices reference the one block.
    for pg in pl.pages() {
        assert_eq!(pg.slices[0].block, id);
    }
    // Contiguous line chain starting at 0.
    assert_eq!(pl.pages()[0].slices[0].first_line, 0);
    for i in 1..pl.pages().len() {
        let prev = pl.pages()[i - 1].slices.last().unwrap();
        let curr = &pl.pages()[i].slices[0];
        assert_eq!(curr.first_line, prev.first_line + prev.line_count);
    }
    // Total lines exact.
    let total: usize = pl
        .pages()
        .iter()
        .flat_map(|a| &a.slices)
        .filter(|s| s.block == id)
        .map(|s| s.line_count)
        .sum();
    assert_eq!(total, n);
}

#[test]
fn contains_block_across_split() {
    let (_m, mut idx, id) = para_doc(&filler(), 120.0);
    let cum = cum_for(&idx, id);
    let content = cum[cum.len() / 2 - 1];

    let mut pl = DocPageLayout::new();
    idx.set_block_gap(0.0);
    pl.paginate(&idx, page(content, 120.0, 1, 0.0));
    assert!(pl.pages().len() >= 2);
    assert!(pl.pages()[0].contains_block(id));
    assert!(pl.pages()[1].contains_block(id));
}

#[test]
fn y_offset_for_stacked_slices() {
    // Three rules stacked in one column → y offsets are the running height sum.
    let mut m = RichDocModel::new();
    let r0 = m.push_rule();
    let r1 = m.push_rule();
    let r2 = m.push_rule();
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base(), 400.0);

    let mut pl = DocPageLayout::new();
    idx.set_block_gap(0.0);
    pl.paginate(&idx, page(200.0, 400.0, 1, 0.0));
    let pg = &pl.pages()[0];
    assert!((pg.y_offset_for_block(r0).unwrap() - 0.0).abs() < EPS);
    assert!((pg.y_offset_for_block(r1).unwrap() - RULE_BLOCK_HEIGHT).abs() < EPS);
    assert!((pg.y_offset_for_block(r2).unwrap() - RULE_BLOCK_HEIGHT * 2.0).abs() < EPS);
    // G77: the trailing pristine seed paragraph adds its empty line box to
    // the page total (it always did in the continuous index).
    let seed_h = idx
        .entries()
        .iter()
        .find_map(|e| e.shaped().map(|p| p.height()))
        .expect("seed paragraph shaped");
    assert!((pg.total_height() - (RULE_BLOCK_HEIGHT * 3.0 + seed_h)).abs() < EPS);
}

#[test]
fn page_for_block_line_first_mid_last() {
    let (_m, mut idx, id) = para_doc(&filler(), 120.0);
    let cum = cum_for(&idx, id);
    let n = cum.len();
    let k = n / 2;
    let content = cum[k - 1];

    let mut pl = DocPageLayout::new();
    idx.set_block_gap(0.0);
    pl.paginate(&idx, page(content, 120.0, 1, 0.0));

    // Line 0 and a mid line (< k) on page 0; last line on page 1.
    assert_eq!(pl.page_for_block_line(id, 0), Some(0));
    assert_eq!(pl.page_for_block_line(id, k - 1), Some(0));
    assert_eq!(pl.page_for_block_line(id, n - 1), Some(1));
    // Unknown block / out-of-range line → None.
    assert_eq!(pl.page_for_block_line(BlockId::new(9999), 0), None);
    assert_eq!(pl.page_for_block_line(id, n + 100), None);
}
