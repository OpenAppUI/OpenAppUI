//! Shared harness for the P2 pagination end-to-end suites: a deterministic
//! book builder, a global invariant auditor, and structural page equality.
//!
//! The auditor is the load-bearing piece: instead of golden tuples it checks
//! the CONTRACT over an arbitrary carve — every block surfaces, paragraph
//! slices partition their lines, document order and column-major fill hold,
//! columns never overfill except the sanctioned singleton overflow, forced
//! breaks advance the cursor, and every query helper agrees with the slices.
//! Any engine defect that matters to a consumer must trip at least one of
//! these (the sibling boundary file proves the sharpest ones RED against
//! sabotaged carves).

#[path = "../../../../tests/common/table_progress.rs"]
mod table_progress;

use openapp_geo::Size;
use openapp_paint::Color;
use openapp_text::{
    BlockId, BlockLayout, BlockLayoutKind, DocLayoutIndex, DocPageLayout, PageSetup, RichDocModel,
    RichStyle, TextStyle,
};
use std::collections::HashMap;
use std::rc::Rc;

pub const EPS: f32 = 0.05;
/// The engine's line-split tolerance (contract: a line overhangs its column by
/// up to this much and still "fits").
pub const SPLIT_SLACK: f32 = 0.5;

pub fn base() -> TextStyle {
    TextStyle::plain(14.0, Color::rgb(0, 0, 0))
}

/// Inner-loop scaling (house convention, mirrors `tests/phase*_e2e.rs`):
/// `OPENAPP_STRESS_DIVISOR=N` divides the big counts by N. The workspace
/// `.cargo/config.toml` defaults it to 10 for the fast loop; the full-fidelity
/// soak runs with the divisor cleared (=1).
pub fn stress_divisor() -> usize {
    use std::sync::OnceLock;
    static D: OnceLock<usize> = OnceLock::new();
    *D.get_or_init(|| {
        std::env::var("OPENAPP_STRESS_DIVISOR")
            .ok()
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|d| *d >= 1)
            .unwrap_or(1)
    })
}

// ─── Deterministic pseudo-randomness (no rand dep; fixed seeds) ───────────────

/// Tiny SplitMix64 — deterministic across platforms, seeded per test.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in `0..n` (n >= 1).
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    /// True with probability `pct`/100.
    pub fn chance(&mut self, pct: usize) -> bool {
        self.below(100) < pct
    }
}

// ─── Book builder ─────────────────────────────────────────────────────────────

const BODY_SENTENCES: &[&str] = &[
    "The pagination engine carves the laid-out document into fixed pages. ",
    "Ein Absatz bricht an Zeilengrenzen, niemals mitten in einer Zeile. ",
    "敏捷的棕色狐狸跳过了那只懒狗，然后继续沿着河岸奔跑。",
    "素早い茶色のキツネが怠け者の犬を飛び越えました。",
    "Long-form documents mix headings, body copy, rules, embeds and tables. ",
    "빠른 갈색 여우가 게으른 개를 뛰어넘습니다. ",
    "Columns fill top to bottom before the flow advances to the next one. ",
    "Emoji in running text: 🦊 🐕 ✨ — shaped through the fallback cascade. ",
];

/// Build a deterministic "book": `chapters` chapters of heading + body
/// paragraphs with rules, embeds (one guaranteed OVERSIZED), multi-row tables,
/// scattered empty paragraphs, and forced page/column breaks. Returns the id
/// of one early heading (an anchor for identity checks).
pub fn build_book(m: &mut RichDocModel, chapters: usize, rng: &mut Rng) -> BlockId {
    let mut anchor = None;
    for c in 0..chapters {
        let heading = m.push_paragraph(
            &format!("Chapter {c} — on page carving"),
            RichStyle::plain(),
        );
        if anchor.is_none() {
            anchor = Some(heading);
        }
        for _ in 0..(2 + rng.below(3)) {
            let mut body = String::new();
            for _ in 0..(3 + rng.below(14)) {
                body.push_str(BODY_SENTENCES[rng.below(BODY_SENTENCES.len())]);
            }
            m.push_paragraph(&body, RichStyle::plain());
        }
        if rng.chance(30) {
            m.push_rule();
        }
        if rng.chance(35) {
            let id = m.push_embed(Rc::new(c as u32));
            let idx = (0..m.block_count())
                .find(|&i| m.block(i).id() == id)
                .expect("embed present");
            let height = if c == 2 {
                2400.0
            } else {
                40.0 + rng.below(360) as f32
            };
            assert!(m.set_embed_display(
                idx,
                Some(Size {
                    width: 120.0,
                    height,
                }),
            ));
        }
        if rng.chance(25) {
            let rows = 2 + rng.below(3) as u32;
            let id = m.push_table(rows, 2 + rng.below(2) as u32);
            let idx = (0..m.block_count())
                .find(|&i| m.block(i).id() == id)
                .expect("table present");
            for r in 0..rows {
                assert!(m.resize_row(idx, r, 24.0 + rng.below(60) as f32));
            }
        }
        if rng.chance(20) {
            m.push_paragraph("", RichStyle::plain());
        }
        if rng.chance(20) {
            m.push_column_break();
        }
        if rng.chance(30) {
            m.push_page_break();
        }
    }
    anchor.expect("at least one chapter")
}

// ─── Structural equality ──────────────────────────────────────────────────────

/// Structural page equality: same page count, slice-for-slice identical
/// `(block, first_line, line_count, column)` with heights within 1e-3.
pub fn assert_pages_eq(a: &DocPageLayout, b: &DocPageLayout, ctx: &str) {
    assert_eq!(a.pages().len(), b.pages().len(), "{ctx}: page count");
    for (p, (pa, pb)) in a.pages().iter().zip(b.pages().iter()).enumerate() {
        assert_eq!(
            pa.slices.len(),
            pb.slices.len(),
            "{ctx}: page {p} slice count"
        );
        for (i, (sa, sb)) in pa.slices.iter().zip(pb.slices.iter()).enumerate() {
            assert_eq!(sa.block, sb.block, "{ctx}: page {p} slice {i} block");
            assert_eq!(
                sa.first_line, sb.first_line,
                "{ctx}: page {p} slice {i} first_line"
            );
            assert_eq!(
                sa.line_count, sb.line_count,
                "{ctx}: page {p} slice {i} line_count"
            );
            assert_eq!(sa.column, sb.column, "{ctx}: page {p} slice {i} column");
            assert_eq!(
                sa.table_rows, sb.table_rows,
                "{ctx}: page {p} slice {i} original rows"
            );
            assert_eq!(
                sa.repeated_table_rows, sb.repeated_table_rows,
                "{ctx}: page {p} slice {i} repeated source prefix"
            );
            assert_eq!(
                sa.table_pieces, sb.table_pieces,
                "{ctx}: page {p} slice {i} original native windows"
            );
            assert!(
                (sa.leading - sb.leading).abs() < 1e-3,
                "{ctx}: page {p} slice {i} leading spacing"
            );
            assert!(
                (sa.trailing - sb.trailing).abs() < 1e-3,
                "{ctx}: page {p} slice {i} terminal spacing"
            );
            assert!(
                (sa.height - sb.height).abs() < 1e-3,
                "{ctx}: page {p} slice {i} height {} vs {}",
                sa.height,
                sb.height
            );
        }
    }
}

// ─── The invariant auditor ────────────────────────────────────────────────────

struct EntryInfo<'a> {
    pos: usize,
    entry: &'a BlockLayout,
    /// `Some(line_count)` for paragraphs, `None` for atomics.
    lines: Option<usize>,
    is_break: bool,
}

/// Audit every contract invariant of `pl` against the index it was carved
/// from. Panics with a labelled report on the first violation.
pub fn audit(
    idx: &DocLayoutIndex,
    pl: &DocPageLayout,
    setup: PageSetup,
    block_gap: f32,
    ctx: &str,
) {
    let content_h = setup.content_height();
    let col_count = setup.column_count.max(1);

    let mut info: HashMap<BlockId, EntryInfo> = HashMap::new();
    for (pos, entry) in idx.entries().iter().enumerate() {
        let (lines, is_break) = match &entry.kind {
            BlockLayoutKind::Paragraph(p) => (Some(p.line_count()), false),
            BlockLayoutKind::PageBreak | BlockLayoutKind::ColumnBreak => (None, true),
            _ => (None, false),
        };
        info.insert(
            entry.id,
            EntryInfo {
                pos,
                entry,
                lines,
                is_break,
            },
        );
    }

    // A. At least one page; empty index => exactly one empty page.
    assert!(!pl.pages().is_empty(), "{ctx}: no pages at all");
    if idx.entries().is_empty() {
        assert_eq!(pl.pages().len(), 1, "{ctx}: empty doc must be one page");
        assert!(
            pl.pages()[0].slices.is_empty(),
            "{ctx}: empty doc page not empty"
        );
        return;
    }

    // Flatten: (page, slice) in document paint order.
    let flat: Vec<(usize, &openapp_text::BlockSlice)> = pl
        .pages()
        .iter()
        .enumerate()
        .flat_map(|(p, page)| page.slices.iter().map(move |s| (p, s)))
        .collect();

    // B. Per-slice legality + per-block accounting.
    let mut slices_of: HashMap<BlockId, Vec<(usize, &openapp_text::BlockSlice)>> = HashMap::new();
    for &(p, s) in &flat {
        let inf = info
            .get(&s.block)
            .unwrap_or_else(|| panic!("{ctx}: slice references unknown block {:?}", s.block));
        assert!(
            !inf.is_break,
            "{ctx}: break block {:?} must never yield a slice",
            s.block
        );
        assert!(
            s.column < col_count,
            "{ctx}: slice column {} >= column count {col_count}",
            s.column
        );
        slices_of.entry(s.block).or_default().push((p, s));
    }

    for (id, inf) in &info {
        if inf.is_break {
            assert!(!slices_of.contains_key(id), "{ctx}: break {id:?} sliced");
            continue;
        }
        let slices = slices_of.get(id).unwrap_or_else(|| {
            panic!(
                "{ctx}: block {id:?} (pos {}) VANISHED from pagination",
                inf.pos
            )
        });
        if matches!(&inf.entry.kind, BlockLayoutKind::Table(_)) {
            table_progress::assert_table_coverage(
                inf.entry,
                slices.iter().map(|(_, slice)| *slice),
                ctx,
            );
            continue;
        }
        match inf.lines {
            None => {
                // Atomic: exactly one whole-block slice at the entry height.
                assert_eq!(
                    slices.len(),
                    1,
                    "{ctx}: atomic {id:?} sliced {} times",
                    slices.len()
                );
                let s = slices[0].1;
                assert_eq!(
                    (s.first_line, s.line_count),
                    (0, 0),
                    "{ctx}: atomic {id:?} slice shape"
                );
                assert!(
                    (s.height - inf.entry.height).abs() < EPS,
                    "{ctx}: atomic {id:?} height {} vs entry {}",
                    s.height,
                    inf.entry.height
                );
            }
            Some(0) => {
                // Zero-line paragraph: one weightless slice (the vanish fix).
                assert_eq!(
                    slices.len(),
                    1,
                    "{ctx}: zero-line {id:?} sliced {} times",
                    slices.len()
                );
                let s = slices[0].1;
                assert_eq!(
                    (s.first_line, s.line_count),
                    (0, 0),
                    "{ctx}: zero-line {id:?} slice shape"
                );
                assert!(
                    s.height.abs() < EPS,
                    "{ctx}: zero-line {id:?} height {}",
                    s.height
                );
            }
            Some(n) => {
                // Paragraph: slices chain a contiguous partition of 0..n.
                let shaped = inf.entry.shaped().expect("paragraph entry has a shape");
                let cum: Vec<f32> = (0..n)
                    .map(|i| {
                        let (top, h) = shaped.line_box(i);
                        top + h
                    })
                    .collect();
                let mut expect_first = 0usize;
                for &(_, s) in slices {
                    assert_eq!(
                        s.first_line, expect_first,
                        "{ctx}: paragraph {id:?} continuation chain broken (gap/overlap)"
                    );
                    assert!(s.line_count >= 1, "{ctx}: paragraph {id:?} zero-line slice");
                    let base = if s.first_line > 0 {
                        cum[s.first_line - 1]
                    } else {
                        0.0
                    };
                    let want = cum[s.first_line + s.line_count - 1] - base;
                    assert!(
                        (s.height - want).abs() < EPS,
                        "{ctx}: paragraph {id:?} slice [{}..{}) height {} vs measured {}",
                        s.first_line,
                        s.first_line + s.line_count,
                        s.height,
                        want
                    );
                    expect_first += s.line_count;
                }
                assert_eq!(
                    expect_first, n,
                    "{ctx}: paragraph {id:?} lines lost ({expect_first}/{n})"
                );
            }
        }
    }

    // C. Document order + contiguity of each block's run in the flat sequence.
    let mut last_pos = 0usize;
    let mut seen_done: HashMap<BlockId, bool> = HashMap::new();
    let mut prev: Option<BlockId> = None;
    for &(_, s) in &flat {
        let pos = info[&s.block].pos;
        assert!(
            pos >= last_pos,
            "{ctx}: document order violated at block {:?} (pos {pos} after {last_pos})",
            s.block
        );
        last_pos = pos;
        if prev != Some(s.block) {
            assert!(
                !seen_done.get(&s.block).copied().unwrap_or(false),
                "{ctx}: block {:?} slices are not one contiguous run",
                s.block
            );
            if let Some(p) = prev {
                seen_done.insert(p, true);
            }
        }
        prev = Some(s.block);
    }

    // D. Per page: column ids non-decreasing (column-major fill), and per
    // (page, column) fill legality with the sanctioned singleton overflow.
    for (p, page) in pl.pages().iter().enumerate() {
        let mut last_col = 0u32;
        for s in &page.slices {
            assert!(
                s.column >= last_col,
                "{ctx}: page {p} column order regressed ({} after {last_col})",
                s.column
            );
            last_col = s.column;
        }
        for col in 0..col_count {
            let in_col: Vec<_> = page.slices.iter().filter(|s| s.column == col).collect();
            if in_col.is_empty() {
                continue;
            }
            // Split maximality ("largest prefix that fits" is contract — a
            // one-line-early split is a legal-looking but WRONG carve with
            // ragged column bottoms): at a continuation boundary the next
            // line must NOT have fit the space the slice was placed into,
            // and the splitting slice closes its column.
            let mut used_prev = 0.0f32;
            for (i, s) in in_col.iter().enumerate() {
                let inf = &info[&s.block];
                if let Some(n) = inf.lines {
                    let end = s.first_line + s.line_count;
                    if n > 0 && end < n {
                        assert_eq!(
                            i,
                            in_col.len() - 1,
                            "{ctx}: page {p} col {col}: splitting slice of {:?} is not last in its column",
                            s.block
                        );
                        let shaped = inf.entry.shaped().expect("paragraph shape");
                        let cum: Vec<f32> = (0..n)
                            .map(|l| {
                                let (top, h) = shaped.line_box(l);
                                top + h
                            })
                            .collect();
                        let slice_base = if s.first_line > 0 {
                            cum[s.first_line - 1]
                        } else {
                            0.0
                        };
                        let next_rel = cum[end] - slice_base;
                        let gap_before = if i > 0 { block_gap } else { 0.0 };
                        let avail = content_h - used_prev - gap_before;
                        assert!(
                            next_rel > avail + SPLIT_SLACK - EPS,
                            "{ctx}: page {p} col {col}: split of {:?} not maximal — line {end} \
                             (bottom {next_rel}) still fit avail {avail}",
                            s.block
                        );
                    }
                }
                used_prev += (if i > 0 { block_gap } else { 0.0 }) + s.height;
            }
            let used: f32 = in_col.iter().map(|s| s.height).sum::<f32>()
                + block_gap * (in_col.len() - 1) as f32;
            if used > content_h + SPLIT_SLACK + EPS {
                assert_eq!(
                    in_col.len(),
                    1,
                    "{ctx}: page {p} col {col} overfilled ({used} > {content_h}) with {} slices",
                    in_col.len()
                );
                assert!(
                    in_col[0].height > content_h + SPLIT_SLACK - EPS,
                    "{ctx}: page {p} col {col} overflow slice is not itself oversized"
                );
            }
        }
    }

    // E. Forced breaks advance the (page, column) cursor between their placed
    // neighbors.
    let first_slice_of = |id: BlockId| -> Option<(usize, u32)> {
        slices_of.get(&id).map(|v| (v[0].0, v[0].1.column))
    };
    let last_slice_of = |id: BlockId| -> Option<(usize, u32)> {
        slices_of.get(&id).map(|v| {
            let (p, s) = v[v.len() - 1];
            (p, s.column)
        })
    };
    let entries = idx.entries();
    for (pos, entry) in entries.iter().enumerate() {
        let is_page = matches!(entry.kind, BlockLayoutKind::PageBreak);
        let is_col = matches!(entry.kind, BlockLayoutKind::ColumnBreak);
        if !is_page && !is_col {
            continue;
        }
        let before = entries[..pos]
            .iter()
            .rev()
            .find_map(|e| last_slice_of(e.id));
        let after = entries[pos + 1..].iter().find_map(|e| first_slice_of(e.id));
        if let (Some(b), Some(a)) = (before, after) {
            if is_page {
                assert!(
                    a.0 > b.0,
                    "{ctx}: PageBreak at pos {pos} did not advance the page ({b:?} -> {a:?})"
                );
            } else {
                assert!(
                    a > b,
                    "{ctx}: ColumnBreak at pos {pos} did not advance (page, col) ({b:?} -> {a:?})"
                );
            }
        }
    }

    // F. Query coherence for every placed block.
    for (id, slices) in &slices_of {
        let first_page = slices[0].0;
        assert_eq!(
            pl.page_for_block(*id),
            Some(first_page),
            "{ctx}: page_for_block({id:?})"
        );
        for &(p, s) in slices {
            let page = &pl.pages()[p];
            assert!(
                page.contains_block(*id),
                "{ctx}: contains_block({id:?}) false on page {p}"
            );
            let first_on_page = page
                .slices
                .iter()
                .find(|x| x.block == *id)
                .expect("slice present");
            assert_eq!(
                page.column_for_block(*id),
                Some(first_on_page.column),
                "{ctx}: column_for_block({id:?}) on page {p}"
            );
            // y offset of the block's FIRST slice on this page: heights of the
            // strictly-preceding same-column slices plus a gap before each
            // same-column slice after the column's first.
            let mut y = 0.0;
            let mut seen = 0usize;
            for x in &page.slices {
                if x.column != first_on_page.column {
                    continue;
                }
                if x.block == *id {
                    break;
                }
                if seen > 0 {
                    y += block_gap;
                }
                y += x.height;
                seen += 1;
            }
            if seen > 0 {
                y += block_gap;
            }
            // The helper reports the block's FIRST slice's offset (the walk
            // above stops at it), so the recompute compares against exactly
            // that.
            // The block is present on this page (contains_block asserted
            // above), so the offset resolves to Some.
            let got = page
                .y_offset_for_block(*id)
                .expect("present block has an offset");
            let want = if seen == 0 { 0.0 } else { y };
            assert!(
                (got - want).abs() < EPS,
                "{ctx}: y_offset_for_block({id:?}) page {p}: {got} vs {want}"
            );
            // Every line of a paragraph slice resolves to this page.
            for l in s.first_line..s.first_line + s.line_count {
                assert_eq!(
                    pl.page_for_block_line(*id, l),
                    Some(p),
                    "{ctx}: page_for_block_line({id:?}, {l})"
                );
            }
        }
    }
}
