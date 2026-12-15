//! **G86 — a table's explicit width + x_offset (the model + layout leg).**
//!
//! `docs/GAPS.md` G86: a table's left/top outer borders armed nothing and its
//! right outer border could not move the table's right edge, because the model
//! had no way to express "a table narrower than the wrap, positioned within it"
//! — `DocTable` carried only per-column WEIGHTS and `layout_table` always
//! scaled them to FILL the wrap. This leg pins the new expressibility the outer
//! resize is built on:
//!
//!   * [`RichDocModel::set_table_columns_px`] writes EXPLICIT per-column pixels +
//!     a left `x_offset`, stamping [`DocTable::width`] to their sum (the
//!     `width == Σ col_widths` contract);
//!   * `layout_table` HONOURS that width (the table lays out at its OWN width,
//!     not the wrap) and offsets the grid by `x_offset`, clamped so the grid
//!     never overflows the measure;
//!   * the AUTO-FILL default (`width == None`) is byte-identical to pre-G86.
//!
//! # Band-aid immunity
//!
//! Real f32 geometry off `DocLayoutIndex::relayout` (the same path the widget
//! paints from), and the model op's accept/reject/version-silent contract.
//!
//! # AP#18 revert-replay
//!
//! Reverting the `table_w`/`x_off` honouring in `layout_table` re-REDs
//! `explicit_width_lays_the_table_out_at_its_own_width` (columns snap back to
//! filling the wrap); reverting `set_table_columns_px` removes the symbol and
//! fails the whole file to compile.
//!
//! # DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken /
//! invert its assertions.

#![forbid(unsafe_code)]

use openapp_paint::Color;
use openapp_text::{
    BlockLayoutKind, BytePos, DocCaret, DocLayoutIndex, RichDocModel, TextStyle,
    TABLE_COL_MIN_WIDTH,
};

fn base_style() -> TextStyle {
    TextStyle::plain(14.0, Color::rgb(0, 0, 0))
}

/// A fresh `rows`×`cols` table at block index 1 (`RichDocModel::new` seeds one
/// paragraph; `insert_table_block` splices the table after it).
fn doc_with_table(rows: u32, cols: u32) -> (RichDocModel, usize) {
    let mut doc = RichDocModel::new();
    doc.insert_table_block(
        DocCaret {
            block: 0,
            pos: BytePos(0),
        },
        rows,
        cols,
    );
    (doc, 1)
}

/// The laid-out cells of a table block's row 0 (x/width), the geometry SSOT the
/// widget paints/hit-tests from.
fn row0_cells(idx: &DocLayoutIndex, block: usize) -> Vec<(f32, f32)> {
    match &idx.entries()[block].kind {
        BlockLayoutKind::Table(rows) => rows[0].cells.iter().map(|c| (c.x, c.width)).collect(),
        _ => panic!("block {block} is not a laid-out table"),
    }
}

// ══════════════════════════════════════════════════════════════════════════
// The auto-fill default is unchanged (the pre-G86 baseline).
// ══════════════════════════════════════════════════════════════════════════

/// A table that has NEVER had `set_table_columns_px` called fills the whole
/// wrap with an even split — byte-identical to pre-G86 — and reports no
/// explicit width / a zero offset.
#[test]
fn auto_fill_table_fills_the_wrap_and_has_no_explicit_geometry() {
    let (doc, idx_block) = doc_with_table(1, 3);
    {
        let t = doc.block(idx_block).as_table().unwrap();
        assert_eq!(
            t.sizing(),
            openapp_text::TableSizing::Fill,
            "a fresh table auto-fills (no explicit width)"
        );
        assert_eq!(t.x_offset(), 0.0, "a fresh table is left-aligned");
    }
    let mut idx = DocLayoutIndex::new();
    let wrap = 600.0;
    idx.relayout(&doc, &base_style(), wrap);
    let cells = row0_cells(&idx, idx_block);
    for (i, (x, w)) in cells.iter().enumerate() {
        assert!(
            (w - wrap / 3.0).abs() < 0.01,
            "col {i} even-split width, got {w}"
        );
        assert!(
            (x - (wrap / 3.0) * i as f32).abs() < 0.01,
            "col {i} even-split x, got {x}"
        );
    }
    let sum: f32 = cells.iter().map(|(_, w)| w).sum();
    assert!(
        (sum - wrap).abs() < 0.01,
        "auto-fill columns tile the full wrap, got {sum}"
    );
}

// ══════════════════════════════════════════════════════════════════════════
// An explicit width lays the table out at its OWN width, offset within the wrap.
// ══════════════════════════════════════════════════════════════════════════

/// `set_table_columns_px` fixes the columns' px + a left offset, and the layout
/// lays the table out at its OWN width (< wrap), starting at the offset — the
/// expressibility G86 needs. This is the counterpart the auto-fill test above
/// discriminates against: revert the layout honouring and the columns snap back
/// to filling the wrap.
#[test]
fn explicit_width_lays_the_table_out_at_its_own_width() {
    let (mut doc, block) = doc_with_table(2, 3);
    // A 180px table (three 60px columns) inset 40px, inside a 600px wrap.
    assert!(doc.set_table_columns_px(block, &[60.0, 60.0, 60.0], 40.0));
    {
        let t = doc.block(block).as_table().unwrap();
        assert_eq!(
            t.sizing(),
            openapp_text::TableSizing::Fixed,
            "explicit px → Fixed"
        );
        assert_eq!(
            (0..3).map(|c| t.col_width(c)).sum::<f32>(),
            180.0,
            "width == Σ col px"
        );
        assert_eq!(t.x_offset(), 40.0);
        for c in 0..3 {
            assert!(
                (t.col_width(c) - 60.0).abs() < 0.01,
                "col {c} reads back its px, got {}",
                t.col_width(c)
            );
        }
    }
    let mut idx = DocLayoutIndex::new();
    let wrap = 600.0;
    idx.relayout(&doc, &base_style(), wrap);
    let cells = row0_cells(&idx, block);
    assert!(
        (cells[0].0 - 40.0).abs() < 0.5,
        "the grid starts at x_offset, got {}",
        cells[0].0
    );
    for (i, (_, w)) in cells.iter().enumerate() {
        assert!(
            (w - 60.0).abs() < 0.5,
            "col {i} lays out at its OWN px (60), not a share of the wrap, got {w}"
        );
    }
    let right = cells.last().map(|(x, w)| x + w).unwrap();
    assert!(
        (right - 220.0).abs() < 0.5,
        "the grid's right edge is x_offset + Σwidths = 220, well inside the 600 wrap, got {right}"
    );
    let span: f32 = cells.iter().map(|(_, w)| w).sum();
    assert!(
        span < wrap - 100.0,
        "the table is NARROWER than the wrap (its own width), got {span} vs wrap {wrap}"
    );
}

/// An explicit width + offset that would overflow the measure is clamped by the
/// layout so `x_offset + Σcells <= wrap` — the grid never spills past the
/// document's content width (the doc tier does not scroll horizontally).
#[test]
fn explicit_width_is_clamped_to_the_measure() {
    let (mut doc, block) = doc_with_table(1, 2);
    // Two 400px columns (800px) inset 100px would end at 900 — far past a 600
    // wrap.
    assert!(doc.set_table_columns_px(block, &[400.0, 400.0], 100.0));
    let mut idx = DocLayoutIndex::new();
    let wrap = 600.0;
    idx.relayout(&doc, &base_style(), wrap);
    let cells = row0_cells(&idx, block);
    let right = cells.last().map(|(x, w)| x + w).unwrap();
    assert!(
        right <= wrap + 0.5,
        "the clamped grid stays within the wrap (right {right} <= wrap {wrap})"
    );
    assert!(
        (cells[0].0 - 100.0).abs() < 0.5,
        "the offset is honoured; only the width is clamped, got x {}",
        cells[0].0
    );
}

// ══════════════════════════════════════════════════════════════════════════
// The op's accept / reject / version-silent contract.
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn set_table_columns_px_contract() {
    let (mut doc, block) = doc_with_table(1, 3);

    // Clamp below the floor (never a sub-min column).
    assert!(doc.set_table_columns_px(block, &[2.0, 60.0, 60.0], 0.0));
    {
        let t = doc.block(block).as_table().unwrap();
        assert!(
            (t.col_width(0) - TABLE_COL_MIN_WIDTH).abs() < 0.01,
            "a below-floor px is clamped to TABLE_COL_MIN_WIDTH, got {}",
            t.col_width(0)
        );
        assert_eq!(t.sizing(), openapp_text::TableSizing::Fixed);
        assert_eq!(
            (0..t.cols()).map(|c| t.col_width(c)).sum::<f32>(),
            TABLE_COL_MIN_WIDTH + 120.0,
            "width == Σ of the CLAMPED px"
        );
    }

    // Same-value write is ACCEPTED but version-silent (no phantom damage).
    let v = doc.block(block).version();
    assert!(
        doc.set_table_columns_px(block, &[2.0, 60.0, 60.0], 0.0),
        "a same-value write is accepted"
    );
    assert_eq!(
        doc.block(block).version(),
        v,
        "a same-value write bumps NO version"
    );

    // Rejections — version-silent, document untouched.
    let v = doc.block(block).version();
    assert!(
        !doc.set_table_columns_px(block, &[60.0, 60.0], 0.0),
        "a len mismatch is rejected"
    );
    assert!(
        !doc.set_table_columns_px(block, &[60.0, 60.0, f32::NAN], 0.0),
        "a non-finite width is rejected"
    );
    assert!(
        !doc.set_table_columns_px(block, &[60.0, 60.0, 60.0], f32::INFINITY),
        "a non-finite x_offset is rejected"
    );
    assert!(
        !doc.set_table_columns_px(0, &[60.0], 0.0),
        "a non-table block is rejected"
    );
    assert!(
        !doc.set_table_columns_px(99, &[60.0], 0.0),
        "an out-of-range block is rejected"
    );
    assert_eq!(
        doc.block(block).version(),
        v,
        "every rejection leaves the block version untouched"
    );

    // A negative x_offset is clamped to 0 (accepted).
    assert!(doc.set_table_columns_px(block, &[60.0, 60.0, 60.0], -20.0));
    assert_eq!(
        doc.block(block).as_table().unwrap().x_offset(),
        0.0,
        "a negative x_offset clamps to 0"
    );
}

/// Interior [`RichDocModel::resize_col`] still trades WEIGHT with a preserved
/// pair sum AFTER a table is given an explicit width — the interior semantics
/// are untouched by the outer-width machinery.
#[test]
fn interior_resize_col_still_pair_sums_on_an_explicit_width_table() {
    let (mut doc, block) = doc_with_table(1, 3);
    assert!(doc.set_table_columns_px(block, &[80.0, 80.0, 80.0], 0.0));
    let pair_before = {
        let t = doc.block(block).as_table().unwrap();
        t.col_width(0) + t.col_width(1)
    };
    // Grow column 0 (interior boundary between 0 and 1): the delta comes out of
    // its right neighbour, the pair sum is invariant.
    assert!(doc.resize_col(block, 0, 110.0));
    let t = doc.block(block).as_table().unwrap();
    assert!(t.col_width(0) > 100.0, "col 0 grew, got {}", t.col_width(0));
    assert!(
        (t.col_width(0) + t.col_width(1) - pair_before).abs() < 0.5,
        "the interior pair sum is invariant ({pair_before} → {})",
        t.col_width(0) + t.col_width(1)
    );
    assert!(
        (t.col_width(2) - 80.0).abs() < 0.5,
        "the untouched column is unchanged, got {}",
        t.col_width(2)
    );
}
