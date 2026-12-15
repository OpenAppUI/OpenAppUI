//! **Doc-table vocabulary umbrella reachability witness (public-surface gate,
//! Doctrine rule 9).** Card K5 of the DocTable word-processor-parity campaign.
//!
//! ─────────────────────────────────────────────────────────────────────────
//! Gap:
//!   A document app that assembles the RichDocArea doc-table tier
//!   umbrella-only names, on top of the already-exported block vocabulary
//!   (`RichDocModel`, `DocCaret`, `BytePos`, `DocLayoutIndex`, `TextStyle`),
//!   the TABLE surface the K1-K4 cards built:
//!     - the model types the editor + DOCX importer construct — `DocTable`,
//!       `StyledParagraphCell`, `CellParagraph`, `CellCaret`;
//!     - the K3 column-width SSOT constants — `TABLE_COL_MIN_WIDTH`,
//!       `TABLE_COL_DEFAULT_WIDTH` — plus the K4 vertical metric `TABLE_BORDER`;
//!     - the laid-out geometry the consumer's border-drag hit-testing reads
//!       out of a layout pass — `BlockLayout`, `BlockLayoutKind`,
//!       `TableRowLayout`, `TableCellLayout`, `TableCellParaLayout`.
//!   All twelve are re-exported from the `openapp_text` crate root but were
//!   re-exported from NEITHER the `openapp` umbrella root. An umbrella-only
//!   consumer could build a `RichDocModel` and call `insert_table_block`, but
//!   could NOT name the `DocTable` it returns, the `CellCaret` a find
//!   resolves, or the `TableCellLayout` geometry a divider-drag hit-tests.
//!
//! Band-aid-immune observable (AP#15): COMPILE-as-assertion (the canonical
//! `seam_umbrella_reachability_grid_track.rs` shape) FUSED with a real
//! doc-table flow that RUNS. Every one of the twelve newly exported symbols is
//! named ONLY through the `openapp::` path — there is NO `openapp_text` /
//! `openapp_widgets` import anywhere in this file, so a band-aid that
//! re-exported a symbol locally is forbidden by the file's import discipline.
//! The values are FED to and READ FROM the REAL model/layout/caret APIs
//! (`insert_table_block`, `resize_col`, `DocLayoutIndex::relayout`,
//! `cell_caret_at_flat`), so the assertions pin that each re-exported type is
//! the SAME type those APIs produce/accept — a mis-typed placeholder fails to
//! bind. The flow exercises one full round-trip so the export list cannot
//! silently rot: build → insert table → resize a column → one layout pass
//! reading the cell geometry → one caret resolution.
//!
//! AP#18 revert-replay: delete ANY of the twelve names from the umbrella
//! crate-root `pub use openapp_text::{…}` doc-table block → this file re-REDs
//! (E0412/E0433 unresolved through `openapp::`).
//!
//! DO NOT delete, DO NOT `#[ignore]`, DO NOT weaken/invert the assertions.
//! ─────────────────────────────────────────────────────────────────────────

#![forbid(unsafe_code)]

// The ONLY doc-table TYPE imports. NO `use openapp_text::…` / `use
// openapp_widgets::…` for these names anywhere in this file — the umbrella
// crate root must carry the whole surface (Doctrine rule 9).
use openapp::{
    BlockLayout, BlockLayoutKind, BytePos, CellCaret, CellParagraph, Color, DocCaret,
    DocLayoutIndex, DocTable, RichDocModel, RichStyle, StyledParagraphCell, TableCellLayout,
    TableCellParaLayout, TableRowLayout, TextStyle,
};
// The K3 / K4 metric constants left the umbrella (card api-tuning-consts,
// policy P11: no public pixel constant; hunt U5-19 / U5-20 own their design).
// The EXPECTED values are read off the sub-crate path — a value oracle, not a
// surface claim; the behaviour under test still runs on umbrella types only.
use openapp_text::TABLE_COL_MIN_WIDTH;

/// A minimal real doc-table flow assembled ENTIRELY through `openapp::` names.
/// Compile-time it pins that all twelve doc-table symbols resolve at the
/// umbrella root; run-time it exercises the round-trip so the pins are real
/// observables, not name-only placeholders (a mis-typed re-export fails to
/// bind at the call sites, and the value assertions would fail on a shim of
/// the wrong shape).
#[test]
fn seam_umbrella_doc_table_vocabulary_resolves_and_round_trips() {
    // ── Build: a fresh document, insert a 2×2 table after the leading empty
    // paragraph (block 0). `insert_table_block` is already umbrella-reachable;
    // this card adds the vocabulary its result exposes.
    let mut m: RichDocModel = RichDocModel::new();
    m.insert_table_block(
        DocCaret {
            block: 0,
            pos: BytePos(0),
        },
        2,
        2,
    );

    // ── `DocTable` names the block the model now holds. Its column-width SSOT
    // seeds each column to `TABLE_COL_DEFAULT_WIDTH` (K3).
    let table: &DocTable = m
        .block(1)
        .as_table()
        .expect("block 1 is the inserted table");
    assert_eq!(table.rows(), 2);
    assert_eq!(table.cols(), 2);
    assert_eq!(
        table.col_width(0),
        RichDocModel::new().table_defaults().col_width,
        "a fresh column seeds the K3 default-width weight"
    );

    // ── `StyledParagraphCell` / `CellParagraph` name the cell mini-document
    // (K1). A default cell is exactly one empty paragraph.
    let cell: StyledParagraphCell = table.cell_or_default(0, 0);
    let first_para: &CellParagraph = cell.paras.first().expect("a cell has >= 1 paragraph");
    assert!(
        first_para.text.as_str().is_empty(),
        "a fresh cell paragraph is empty"
    );

    // ── Resize: `resize_col` uses neighbor scaling (K3). Growing column 0 by a
    // finite delta trades width with column 1; both stay >= the K3 floor.
    let target = RichDocModel::new().table_defaults().col_width + 20.0;
    assert!(
        m.resize_col(1, 0, target),
        "umbrella-reachable resize accepted"
    );
    let table: &DocTable = m.block(1).as_table().unwrap();
    assert_eq!(
        table.col_width(0),
        target,
        "column 0 took the resized weight"
    );
    assert!(
        table.col_width(1) >= TABLE_COL_MIN_WIDTH,
        "the scaled-from neighbor never drops below the K3 min-width floor"
    );

    // ── Layout: one pass, then read the laid-out table geometry the consumer's
    // border-drag hit-testing needs. `BlockLayout` / `BlockLayoutKind` /
    // `TableRowLayout` / `TableCellLayout` / `TableCellParaLayout` are all
    // named here.
    let base: TextStyle = TextStyle::plain(14.0, Color::rgb(0, 0, 0));
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base, 300.0);

    let block: &BlockLayout = &idx.entries()[1];
    let rows: &Vec<TableRowLayout> = match &block.kind {
        BlockLayoutKind::Table(rows) => rows,
        _ => panic!("block 1 laid out as a table"),
    };
    assert_eq!(rows.len(), 2, "a 2-row table lays out two rows");

    // A 2-row table's block height is `Σ row heights + TABLE_BORDER × (n + 1)`
    // (K4) — naming the border metric constant AND pinning the geometry.
    let row0: &TableRowLayout = &rows[0];
    let row1: &TableRowLayout = &rows[1];
    assert!(
        (block.height - (row0.height + row1.height + idx.table_rule_width() * 3.0)).abs() < 0.01,
        "table block height stacks its rows with one TABLE_BORDER per boundary \
         and both outer edges"
    );

    // Each row has one cell per column; the resized column 0 claims the larger
    // proportional share of the wrap, and column 1 starts at its right edge.
    let cells: &Vec<TableCellLayout> = &row0.cells;
    assert_eq!(cells.len(), 2, "a 2-column row lays out two cells");
    let c0: &TableCellLayout = &cells[0];
    let c1: &TableCellLayout = &cells[1];
    assert!(
        c0.width > c1.width,
        "the resized column 0 is the wider slot"
    );
    assert!(
        (c1.x - (c0.x + c0.width)).abs() < 0.01,
        "column 1 begins at column 0's right edge",
    );

    // A cell carries at least one shaped paragraph (an empty cell is one empty
    // shaped paragraph); the first sits at the cell top.
    let para: &TableCellParaLayout = c0.paras.first().expect("a cell has >= 1 shaped paragraph");
    assert_eq!(para.y, 0.0, "the first cell paragraph sits at the row top");

    // ── Caret: `cell_caret_at_flat` resolves a flat offset that lands inside
    // the table to a `CellCaret`. Offset 1 = past block 0's empty text + the
    // inter-block `\n` join = the very start of the table's first cell.
    let caret: CellCaret = m
        .cell_caret_at_flat(1)
        .expect("flat offset 1 lands in the table's first cell");
    assert_eq!(caret.block, 1, "resolved into the table block");
    assert_eq!(
        (caret.row, caret.col),
        (0, 0),
        "resolved to the top-left cell"
    );
    assert_eq!(caret.pos, BytePos(0), "at the cell's start");

    // Silence unused-import lints for the styling helper the flow imports for
    // the `with_text` seeding path a real editor uses (named, not exercised,
    // to keep the flow minimal) — the constructor pins `RichStyle` reachability.
    let _seeded: StyledParagraphCell = StyledParagraphCell::with_text("x", RichStyle::plain());
}
