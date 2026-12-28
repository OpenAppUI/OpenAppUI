//! GR5 — DocTable block layout witness (AP#15 diagnostic + behavioral gate).
//!
//! ============================ LANDED — REGRESSION GATE ============================
//! GREEN as of phase7.7 p7-7-26 (BlockLayoutKind::Table + the `DocBlock::Table`
//! arm in the doc_layout.rs block-layout switch, content-sized rows within the
//! doc wrap width). This file lands the SOURCE-PRESENCE surface asserts AND —
//! post-phase8, per the D11 deferred-authoring contract below — the BEHAVIORAL
//! f32-geometry asserts (`table_block_height_is_summed_content_sized_grid_rows`
//! / `table_row_stacks_and_hit_tests_like_any_block`). It is KEPT as a standing
//! regression gate: reverting the production wiring re-REDs it (see the AP#18
//! section). It was authored as an INTENTIONAL RED at planning time and greened
//! by the p7-7-26 production mechanism, never by editing the assertions.
//!
//! ## What it pins (band-aid-immune SOURCE-PRESENCE surface)
//! GR5 (ENTRIES.md §GR5 — "DocTable: the doc-tier consumer") adds a table
//! BLOCK to the RichDocModel doc tier: a `DocBlock::Table(DocTable)` model
//! variant hosting a GR1 GridModel of styled-paragraph cells, laid out by
//! `DocLayoutIndex` as content-sized rows within the doc wrap width. This
//! witness reads `crates/openapp-text/src/doc_layout.rs` (plus `rich_doc.rs`
//! for precondition anchors only), strips comments (so a doc-comment
//! MENTION of "table"/"Table" — of which the rustdoc has several — cannot
//! false-green it), and asserts the LAYOUT PRODUCTION SURFACE:
//!   1. LAYOUT/kind — the closed `BlockLayoutKind` enum (doc_layout.rs:167)
//!      DECLARES a `Table` variant. Today it is exactly
//!      `Paragraph | Rule | Embed` (doc_layout.rs:169-178).
//!   2. LAYOUT/switch — the block-layout `match block` in
//!      `relayout_with_embeds` (doc_layout.rs:287) NAMES a `DocBlock::Table`
//!      arm (the arm that emits the table row's `BlockLayout`). Today the
//!      match has only `DocBlock::Paragraph`/`Rule`/`Embed` arms
//!      (doc_layout.rs:288/327/328).
//! The MODEL surface this layout leg consumes — `DocBlock::Table(DocTable)`,
//! `struct DocTable`, `as_table`, the RichDocModel structure ops — is pinned
//! by the SIBLING witness `crates/openapp-text/tests/gr5_doctable_model.rs`
//! (card p7-7-25); this file does not re-assert it.
//!
//! ## The source-presence legs (RED at planning time, now GREEN)
//! At planning time both `BlockLayoutKind::Table` and the `DocBlock::Table`
//! match arm were ABSENT, so each source-presence assertion failed at its
//! genuine downstream `assert!` (not a compile / setup / proxy error): those
//! legs read the source text of `doc_layout.rs`, strip comments, and reference
//! NO crate symbols. p7-7-26 landed both surfaces, so they are GREEN. The
//! precondition assertions (the `DocBlock`/`BlockLayoutKind` enum + `match
//! block` + the `total_height`/`block_at_y` query surface) still guard that a
//! future RED means "the table surface regressed", not "a moved/renamed
//! anchor".
//!
//! ## Behavioral f32-geometry leg (AUTHORED post-phase8 — the real gate)
//! The full GR5 acceptance observable is BEHAVIORAL and band-aid-immune on
//! real f32 geometry. It was DEFERRED-AUTHORING at planning time (phase8 was
//! unlanded and GR1/GR2 did not exist), and is now authored in-file (phase8 +
//! p7-7-25 + GR1/GR2 landed on this branch):
//!   * `table_block_height_is_summed_content_sized_grid_rows` builds a 2×2
//!     `DocBlock::Table`, fills its GR1 grid cells (one row one-line, one row
//!     carrying a larger-font cell so it measures TALLER), runs
//!     `DocLayoutIndex::relayout` at wrap 400, and asserts the emitted
//!     `BlockLayout.kind` is `BlockLayoutKind::Table`, its columns resolve to
//!     the EVEN split of the wrap (200 each), the taller row's height exceeds
//!     the shorter row's (content-sizing, not a fixed constant), and
//!     `BlockLayout.height` equals the SUMMED content-sized grid-row heights +
//!     `TABLE_BORDER × (rows + 1)` (K4) — never a placeholder height.
//!   * `table_row_stacks_and_hit_tests_like_any_block` asserts `total_height()`
//!     and `block_at_y()` account for the table row in the vertical stack.
//! These read the real production surface: `DocBlock::Table(DocTable)` +
//! `BlockLayoutKind::Table` (p7-7-25 / p7-7-26) over a GR1
//! `SparseGridModel<StyledParagraphCell>`, measured through the SAME styled
//! paragraph path a `DocBlock::Paragraph` uses.
//!
//! ## AP#18 revert-replay (reproduced at land)
//! Structural: reverting the `BlockLayoutKind::Table` variant or the
//! `DocBlock::Table` match arm re-REDs the source-presence legs (and, because
//! the `DocBlock`/`BlockLayoutKind` enums are CLOSED with no wildcard, fails
//! the crate compile — the precondition/anchor asserts frame that as the real
//! gap). Behavioral: replacing the summed content-sized block height
//! (`rows.iter().map(|r| r.height).sum()` in `DocLayoutIndex::layout_table`)
//! with a fixed placeholder makes `bl.height` diverge from
//! `row0 + row1 + TABLE_BORDER × 3`
//! → `table_block_height_is_summed_content_sized_grid_rows` re-REDs; restore →
//! GREEN. The maker reproduced this arm at land (placeholder-height revert →
//! re-RED → restore → GREEN) as the witness-of-the-witness.
//!
//! ## LANDED — kept as a standing regression gate (DO NOT `#[ignore]` / weaken)
//! Per docs/build/WORKFLOW_PLANNING_GUIDE.md §"RED tests are the point": this
//! file is a falsifiable executable acceptance gate on the phase branch. It is
//! now GREEN via the p7-7-26 production wiring and is KEPT as a regression
//! gate. Do not add `#[ignore]`, delete it, comment it out, or invert/weaken
//! the assertions. Any future RED means the p7-7-26 table-layout surface (or
//! its summed content-sized geometry) regressed — fix the production code, not
//! the test.
//!
//! ## Registry
//! docs/build/phase7.7/INDEX.md — GR5 (DocTable: the doc-tier consumer),
//! RED-test registry.
//! ========================================================================

use std::fs;

use openapp_model::CellAddr;
use openapp_paint::Color;
use openapp_text::{
    BlockLayoutKind, BytePos, CellParagraph, DocCaret, DocLayoutIndex, RichDocModel, RichStyle,
    StyledParagraphCell, StyledString, TextStyle, TABLE_CELL_PADDING,
};

/// The stock table grid-line width: the doc layout index's input default
/// (hunt U5-19 — no public `TABLE_BORDER` constant).
fn table_rule() -> f32 {
    openapp_text::DocLayoutIndex::new().table_rule_width()
}

/// Read a file relative to this crate's manifest dir (`crates/openapp-text`).
fn read_rel(rel: &str) -> String {
    let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("must be readable: {path}: {e}"))
}

/// Source of a crate file with comments removed.
///
/// Cuts each line at its first `//` (dropping line + doc + trailing inline
/// comments) so a doc-comment MENTION of `Table` etc. can never satisfy a
/// source-presence assertion. Verified: neither `rich_doc.rs` nor
/// `doc_layout.rs` carries a `://`-bearing string literal in code, so
/// first-`//` cutting is safe for both files.
fn code_of(rel: &str) -> String {
    openapp_test_source::walk::lex(&read_rel(rel))
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse all whitespace runs to single spaces (leaving `::` intact) so a
/// construct split across indentation reads as one canonical token stream.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// True iff a NON-COMMENT line declares the enum variant `variant` in any
/// form: a bare unit (`Table` / `Table,`) OR a payload variant
/// (`Table(...)`) — the enum-declaration line, never a `X::Table => …` match
/// arm and never a comment.
fn declares_variant(code: &str, variant: &str) -> bool {
    let unit = format!("{variant},");
    let payload = format!("{variant}(");
    code.lines().any(|l| {
        let t = l.trim();
        t == variant || t == unit || t.starts_with(&payload)
    })
}

/// Precondition — the anchors this witness pins against must exist TODAY, so a
/// RED means "the table surface is absent", never "the file moved/renamed".
#[test]
fn precondition_doc_layout_and_model_anchors_exist() {
    let model = code_of("src/rich_doc.rs");
    let layout = code_of("src/doc_layout.rs");

    assert!(
        normalize_ws(&model).contains("pub enum DocBlock {"),
        "precondition: the closed `DocBlock` enum must exist in \
         crates/openapp-text/src/rich_doc.rs (:284) — the model variant GR5 grows."
    );
    assert!(
        normalize_ws(&layout).contains("pub enum BlockLayoutKind {"),
        "precondition: the closed `BlockLayoutKind` enum must exist in \
         crates/openapp-text/src/doc_layout.rs (:167) — the kind GR5 grows."
    );
    assert!(
        normalize_ws(&layout).contains("for (block_i, block) in model.blocks().enumerate() {")
            && normalize_ws(&layout).contains("match block {"),
        "precondition: the block-layout `match block` switch must exist in \
         relayout_with_embeds at crates/openapp-text/src/doc_layout.rs (:287) — \
         the switch GR5 adds a `DocBlock::Table` arm to. (The loop enumerates \
         since the positional-reuse fast path; the anchor tracks its form.)"
    );
    assert!(
        layout.contains("pub fn total_height") && layout.contains("pub fn block_at_y"),
        "precondition: the `total_height`/`block_at_y` query surface (the \
         geometry the deferred behavioral witness drives) must exist in \
         crates/openapp-text/src/doc_layout.rs (:428/:438)."
    );
}

// NOTE: the MODEL surface this layout leg consumes — the `DocBlock::Table(DocTable)`
// variant, the `struct DocTable` payload, `as_table`, and the RichDocModel
// structure ops — is owned by the SIBLING witness
// `crates/openapp-text/tests/gr5_doctable_model.rs` (card p7-7-25). This file
// (card p7-7-26) deliberately does NOT re-assert that model surface; it pins the
// LAYOUT surface that consumes it (the `BlockLayoutKind::Table` kind + the
// `DocBlock::Table` block-layout arm). The `DocBlock::Table` name appears here
// only inside the doc_layout.rs match-arm assertion below.

/// LAYOUT/kind leg — `BlockLayoutKind` must DECLARE a `Table` variant.
///
/// RED today: `BlockLayoutKind` (crates/openapp-text/src/doc_layout.rs:167) is
/// exactly `Paragraph | Rule | Embed` — no `Table`. Greens when p7-7-26 adds
/// the `Table` kind carrying the laid-out grid rows (ENTRIES.md §GR5).
#[test]
fn block_layout_kind_declares_table_variant() {
    let layout = code_of("src/doc_layout.rs");
    assert!(
        declares_variant(&layout, "Table"),
        "GR5 (phase7.7 p7-7-26): the closed `BlockLayoutKind` enum must declare \
         a `Table` variant so `DocLayoutIndex` can emit a table row \
         (ENTRIES.md §GR5). Absent at crates/openapp-text/src/doc_layout.rs:167 \
         (today: Paragraph | Rule | Embed)."
    );
}

/// LAYOUT/switch leg — the block-layout `match block` must NAME a
/// `DocBlock::Table` arm (the arm that emits the table row's `BlockLayout`).
///
/// RED today: the `match block` in `relayout_with_embeds`
/// (crates/openapp-text/src/doc_layout.rs:287) has only
/// `DocBlock::Paragraph`/`Rule`/`Embed` arms — none for `DocBlock::Table`.
/// Greens when p7-7-26 adds the arm resolving GR2 column widths across the doc
/// wrap width and setting the block height to the sum of content-sized cell
/// row heights (ENTRIES.md §GR5). NOTE: this asserts the arm is WIRED; the
/// content-sized f32 height it computes is the DEFERRED behavioral leg (see
/// the module banner) authored post-phase8.
#[test]
fn block_layout_switch_names_docblock_table_arm() {
    let layout = code_of("src/doc_layout.rs");
    assert!(
        normalize_ws(&layout).contains("DocBlock::Table"),
        "GR5 (phase7.7 p7-7-26): the block-layout `match block` switch in \
         relayout_with_embeds must name a `DocBlock::Table` arm to lay out the \
         table row (content-sized rows within the doc wrap width, GR2 col-width \
         resolution). Absent at crates/openapp-text/src/doc_layout.rs:287 \
         (today: Paragraph/Rule/Embed arms only)."
    );
}

// ======================= BEHAVIORAL f32-GEOMETRY LEG =======================
// The DEFERRED-AUTHORING gate (module banner): the real, band-aid-immune GR5
// acceptance observable — a `DocBlock::Table` lays out as content-sized grid
// rows within the doc wrap width, and its `BlockLayout.height` is the SUMMED
// row heights (each row = the tallest of its cells), never a placeholder.

/// A plain 14px base style.
fn base_style() -> TextStyle {
    TextStyle::plain(14.0, Color::rgb(0, 0, 0))
}

/// Insert a fresh `rows`×`cols` table AFTER the seed paragraph and return its
/// block index. `RichDocModel::new()` seeds one empty paragraph;
/// `insert_table_block` splices the table after it (and a trailing paragraph),
/// so the table lands at block index 1.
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

/// Write `cell` into the table block at `(row, col)` through the K4 write door
/// [`RichDocModel::set_table_cell`] (bumps the block version + stamps the
/// per-row/col damage — the sanctioned out-of-crate cell write).
fn set_cell(
    doc: &mut RichDocModel,
    table_idx: usize,
    row: u32,
    col: u32,
    cell: StyledParagraphCell,
) {
    assert!(doc.set_table_cell(table_idx, CellAddr::new(row, col), cell));
}

/// A cell whose paragraph is forced TALLER via a paragraph-level font-size
/// override (the same lever `paragraph_font_size_override_grows_the_shaped_height`
/// proves grows a paragraph's measured height) — a deterministic, font-metric-
/// robust way to make one grid row measure taller than another.
fn tall_cell(text: &str, font_size: f32) -> StyledParagraphCell {
    let mut c = StyledParagraphCell::with_text(text, RichStyle::plain());
    c.paras[0].props.font_size = Some(font_size);
    c
}

#[test]
fn table_block_height_is_summed_content_sized_grid_rows() {
    // 2×2 table: row 0 both cells 14px (short); row 1 col-0 a 40px cell (tall),
    // col-1 short. Row 1 must therefore measure taller than row 0.
    let (mut doc, table_idx) = doc_with_table(2, 2);
    set_cell(
        &mut doc,
        table_idx,
        0,
        0,
        StyledParagraphCell::with_text("one", RichStyle::plain()),
    );
    set_cell(
        &mut doc,
        table_idx,
        0,
        1,
        StyledParagraphCell::with_text("uno", RichStyle::plain()),
    );
    set_cell(&mut doc, table_idx, 1, 0, tall_cell("big", 40.0));
    set_cell(
        &mut doc,
        table_idx,
        1,
        1,
        StyledParagraphCell::with_text("short", RichStyle::plain()),
    );

    let mut idx = DocLayoutIndex::new();
    idx.relayout(&doc, &base_style(), 400.0);

    let bl = &idx.entries()[table_idx];
    let rows = match &bl.kind {
        BlockLayoutKind::Table(rows) => rows,
        _ => panic!(
            "GR5 (p7-7-26): a table block must lay out as BlockLayoutKind::Table, \
             not a placeholder kind"
        ),
    };
    assert_eq!(rows.len(), 2, "two grid rows laid out");
    assert_eq!(rows[0].cells.len(), 2, "two columns");
    assert_eq!(rows[1].cells.len(), 2, "two columns");

    // Columns SHARE the wrap width: an even 2-col split of 400 → 200 each,
    // with prefix-sum x-offsets 0 and 200.
    for (r, row) in rows.iter().enumerate() {
        for (c, cell) in row.cells.iter().enumerate() {
            assert!(
                (cell.width - 200.0).abs() < 0.01,
                "GR5 (p7-7-26): columns share the wrap width evenly \
                 (row {r} col {c} width {}, expected 200)",
                cell.width
            );
            assert!(
                (cell.x - 200.0 * c as f32).abs() < 0.01,
                "GR5 (p7-7-26): cell x is the prefix sum of column widths \
                 (row {r} col {c} x {}, expected {})",
                cell.x,
                200.0 * c as f32
            );
        }
    }

    // Content-sizing, NOT a fixed per-row constant: the 40px-cell row is
    // strictly taller than the all-14px row.
    assert!(
        rows[1].height > rows[0].height + 1.0,
        "GR5 (p7-7-26): the row with the larger-font cell must measure taller \
         (row0 {}, row1 {})",
        rows[0].height,
        rows[1].height
    );

    // The block height is the SUMMED content-sized grid-row heights + one
    // TABLE_BORDER per boundary AND both outer edges (K4) — a real f32 geometry
    // value, never a placeholder.
    let expected = rows[0].height + rows[1].height + table_rule() * 3.0;
    assert!(
        (bl.height - expected).abs() < 0.01,
        "GR5/K4: table block height must be Σ content-sized row heights + \
         table_rule() × (rows + 1) (got {}, expected {} = {} + {} + {}×3)",
        bl.height,
        expected,
        rows[0].height,
        rows[1].height,
        table_rule()
    );
}

#[test]
fn table_row_stacks_and_hit_tests_like_any_block() {
    let (mut doc, table_idx) = doc_with_table(2, 2);
    set_cell(&mut doc, table_idx, 1, 0, tall_cell("big", 40.0));

    let mut idx = DocLayoutIndex::new();
    idx.relayout(&doc, &base_style(), 400.0);

    let entries = idx.entries();
    assert_eq!(
        entries.len(),
        3,
        "seed paragraph + table + trailing paragraph"
    );
    let table = &entries[table_idx];
    assert!(
        matches!(table.kind, BlockLayoutKind::Table(_)),
        "block {table_idx} is the table row"
    );
    assert!(
        table.height > 0.0,
        "the table row has a real content-sized height"
    );

    // total_height accounts for the table row: it is the last block's
    // (y + height), and the table's band sits strictly inside it.
    let last = &entries[entries.len() - 1];
    assert!(
        (idx.total_height() - (last.y + last.height)).abs() < 0.01,
        "total_height is the last block's y + height"
    );
    assert!(
        idx.total_height() >= table.y + table.height,
        "total_height covers the table row's bottom edge"
    );

    // block_at_y in the table's vertical band resolves to the table index.
    assert_eq!(
        idx.block_at_y(table.y + table.height / 2.0),
        Some(table_idx),
        "a y inside the table's band hit-tests to the table block"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// K1 — MULTI-PARAGRAPH CELL LAYOUT. layout_table shapes EVERY paragraph of a
// cell, stacks them vertically with NO intra-cell gap; the cell height is the
// sum of the shaped paragraph heights, and the row is that tall.
// ════════════════════════════════════════════════════════════════════════════

/// A cell whose paragraphs each carry `texts[i]` as plain text.
fn multi_para_cell(texts: &[&str]) -> StyledParagraphCell {
    StyledParagraphCell::default()
        .with_props(Default::default())
        .with_paras(
            texts
                .iter()
                .map(|t| {
                    CellParagraph::default()
                        .with_props(openapp_text::ParagraphProps::default())
                        .with_text(StyledString::with_text(*t, RichStyle::plain()))
                        .unwrap()
                })
                .collect(),
        )
}

#[test]
fn k1_two_paragraph_cell_height_is_sum_of_shaped_paragraph_heights() {
    // (c) 1×1 table, cell (0,0) has TWO paragraphs. Its laid-out cell must carry
    // two `TableCellParaLayout` entries stacked with no intra-cell gap
    // (para0.y == 0, para1.y == para0 shaped height); the cell height (== the
    // row height, single cell) is the SUM of the two shaped heights.
    let (mut doc, table_idx) = doc_with_table(1, 1);
    set_cell(
        &mut doc,
        table_idx,
        0,
        0,
        multi_para_cell(&["first line", "second line"]),
    );

    let mut idx = DocLayoutIndex::new();
    idx.relayout(&doc, &base_style(), 400.0);

    let bl = &idx.entries()[table_idx];
    let rows = match &bl.kind {
        BlockLayoutKind::Table(rows) => rows,
        _ => panic!("a table block must lay out as BlockLayoutKind::Table"),
    };
    let cell = &rows[0].cells[0];
    assert_eq!(
        cell.paras.len(),
        2,
        "K1: both paragraphs are shaped and stacked"
    );

    let h0 = cell.paras[0].shaped.height();
    let h1 = cell.paras[1].shaped.height();
    assert!(
        h0 > 0.0 && h1 > 0.0,
        "both paragraphs measured a real height"
    );

    // Stacked with NO intra-cell gap: para0 at y=0, para1 exactly h0 below.
    assert!(
        cell.paras[0].y.abs() < 0.01,
        "K1: first paragraph sits at the cell top (y=0, got {})",
        cell.paras[0].y
    );
    assert!(
        (cell.paras[1].y - h0).abs() < 0.01,
        "K1: second paragraph stacks directly below the first with no gap \
         (y {}, expected {})",
        cell.paras[1].y,
        h0
    );

    // Row height == the summed shaped stack + one padding above and below (K4).
    assert!(
        (rows[0].height - (h0 + h1 + 2.0 * TABLE_CELL_PADDING)).abs() < 0.01,
        "K1/K4: the row is the summed paragraph heights + 2 × TABLE_CELL_PADDING \
         (row {}, expected {} = {} + {} + 2×{})",
        rows[0].height,
        h0 + h1 + 2.0 * TABLE_CELL_PADDING,
        h0,
        h1,
        TABLE_CELL_PADDING
    );

    // A single-cell table's block height == its one row's height + two outer
    // borders (K4).
    assert!(
        (bl.height - (rows[0].height + 2.0 * table_rule())).abs() < 0.01,
        "K1/K4: single-row block height equals the row height + two outer borders"
    );
}

#[test]
fn k1_two_paragraph_cell_row_taller_than_a_one_paragraph_row() {
    // (c)/(e) A 2×1 table: row 0's cell has ONE paragraph, row 1's cell has TWO
    // (same font). Row 1 must measure strictly taller — the stacked second
    // paragraph adds its height — proving the stack is real, not a fixed
    // constant, while the one-paragraph row keeps the pre-K1 single-para height.
    let (mut doc, table_idx) = doc_with_table(2, 1);
    set_cell(&mut doc, table_idx, 0, 0, multi_para_cell(&["solo"]));
    set_cell(
        &mut doc,
        table_idx,
        1,
        0,
        multi_para_cell(&["top", "bottom"]),
    );

    let mut idx = DocLayoutIndex::new();
    idx.relayout(&doc, &base_style(), 400.0);
    let rows = match &idx.entries()[table_idx].kind {
        BlockLayoutKind::Table(rows) => rows,
        _ => panic!("table block"),
    };
    assert_eq!(
        rows[0].cells[0].paras.len(),
        1,
        "row0 cell is single-paragraph"
    );
    assert_eq!(
        rows[1].cells[0].paras.len(),
        2,
        "row1 cell is two-paragraph"
    );
    assert!(
        rows[1].height > rows[0].height + 1.0,
        "K1: the two-paragraph row is strictly taller (row0 {}, row1 {})",
        rows[0].height,
        rows[1].height
    );
    // (e) The single-paragraph row's height is its single shaped paragraph
    // height PLUS one padding above and below (K4) — no K1 regression for
    // single-para cells (the padding term is uniform across all rows).
    assert!(
        (rows[0].height - (rows[0].cells[0].paras[0].shaped.height() + 2.0 * TABLE_CELL_PADDING))
            .abs()
            < 0.01,
        "K1/(e)/K4: a one-paragraph row height == its single shaped paragraph \
         height + 2 × TABLE_CELL_PADDING (got {})",
        rows[0].height
    );
}
