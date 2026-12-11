//! BEHAVIORAL ACCEPTANCE — Phase 7.7 GR5 DocTable doc-tier model (p7-7-25).
//!
//! This file is the executable acceptance gate for GR5's `DocTable` MODEL
//! surface: a TABLE BLOCK in `RichDocModel` hosting a GR1 `SparseGridModel` of
//! styled-paragraph cells, with the doc-tier per-block damage discipline
//! extended to 2D. It began life (planning time) as an **AP#15 SOURCE-PRESENCE**
//! witness — RED against the phase8-unlanded, symbol-less tree — because a
//! behavioral form could not COMPILE (`DocTable` / `DocBlock::Table` /
//! `insert_table_block` did not exist, and `rich_doc.rs` was a phase8-owned
//! blast file). Phase 8 has since landed and p7-7-25 wired the surface, so per
//! the D11 deferred-authoring posture this file was UPGRADED IN-FILE from
//! source-presence to the real behavioral observables (RED-by-stub →
//! GREEN-by-impl). The three band-aid-immune claims it drives:
//!
//!   (A) CLOSED-ENUM WIDENING — `DocBlock::Table` is a real match arm:
//!       after `insert_table_block`, `matches!(m.block(idx), DocBlock::Table(_))`
//!       is `true` AND `m.block(idx).as_table().is_some()` is `true` (the
//!       `as_table` accessor cannot compile without the `DocBlock::Table(t) =>
//!       Some(t)` arm — immune to a return-value band-aid). A styled paragraph
//!       written into a cell round-trips (cells host GR1's styled-paragraph
//!       fast path).
//!
//!   (B) 2D PER-BLOCK DAMAGE DISCIPLINE — a structure op bumps ONLY the table
//!       block's `version`; SIBLING blocks are untouched. Given `[para0,
//!       table1, para2]`, `insert_row(table_idx, at)` STRICTLY increases
//!       `block(1).version()` while `block(0)`/`block(2)` are UNCHANGED. A stub
//!       that bumps the document-global counter but not the block's `version`,
//!       or that dirties every block, FAILS this.
//!
//!   (C) delete_col / resize_col obey the SAME per-block isolation as (B): each
//!       strictly bumps only the table block's `version`, leaving sibling block
//!       versions equal.
//!
//! ── AP#18 revert-replay ─────────────────────────────────────────────────────
//! Reverting the wiring re-REDs this file: removing the `Table(DocTable)`
//! variant / `DocTable` type / any structure op fails compilation; and — the
//! band-aid-immune legs — reverting `insert_row`/`delete_col`/`resize_col`'s
//! `self.touch(table_idx)` to a document-global-only bump (or an all-blocks
//! dirty) re-REDs (B)/(C) because `block(1).version()` would be unchanged
//! (global-only) or `block(0)`/`block(2)` would change (all-dirty). Verified at
//! land: reverting `insert_row`'s `touch(table_idx)` to `self.version += 1` (no
//! block stamp) re-REDs `insert_row_bumps_only_the_table_block_version`.
//!
//! ── DO NOT weaken ───────────────────────────────────────────────────────────
//! DO NOT delete this file, DO NOT add `#[ignore]`, DO NOT comment it out, and
//! DO NOT weaken/invert its assertions. Its status is the executable acceptance
//! gate for GR5's DocTable model surface on the phase7.7 branch.
//! (See docs/build/WORKFLOW_PLANNING_GUIDE.md §"RED tests are the point".)
//!
//! ── Registry ────────────────────────────────────────────────────────────────
//! docs/build/phase7.7/INDEX.md — RED-test registry, entry GR5 (p7-7-25).

use openapp_model::CellAddr;
use openapp_text::{CellCaret, DocBlock, DocCaret, RichDocModel, RichStyle, StyledParagraphCell};

/// Build the canonical `[para0, table1, para2]` document GR5 target (B)/(C)
/// snapshot against, returning the model and the table block's index.
///
/// `new()` seeds `[para0]`; `insert_table_block` at the start caret splices the
/// table at index 1 and (the atomic-insert convention) guarantees a trailing
/// paragraph, yielding `[para0, table1, para2]`. The table's index is the
/// returned caret's block minus one (the caret lands on the following
/// paragraph).
fn doc_with_table(rows: u32, cols: u32) -> (RichDocModel, usize) {
    let mut m = RichDocModel::new();
    let after = m.insert_table_block(DocCaret::start(), rows, cols);
    let table_idx = after.block - 1;
    assert_eq!(m.block_count(), 3, "expected [para0, table1, para2]");
    assert_eq!(table_idx, 1, "table is the middle block");
    (m, table_idx)
}

// ════════════════════════════════════════════════════════════════════════════
// (A) CLOSED-ENUM WIDENING — `DocBlock::Table` is a real match arm.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn insert_table_block_widens_block_to_a_real_table_arm() {
    let (m, idx) = doc_with_table(2, 3);
    assert!(
        matches!(m.block(idx), DocBlock::Table(_)),
        "(A): after insert_table_block the block must match DocBlock::Table(_)"
    );
    let table = m
        .block(idx)
        .as_table()
        .expect("(A): as_table() must resolve the widened arm (band-aid-immune)");
    assert_eq!(table.rows(), 2, "table carries its logical row extent");
    assert_eq!(table.cols(), 3, "table carries its logical col extent");
}

#[test]
fn as_table_is_none_for_non_table_blocks() {
    // The negative arm — a stub returning `Some` unconditionally FAILS here,
    // and para0/para2 are genuine paragraph blocks.
    let (m, _idx) = doc_with_table(2, 2);
    assert!(
        m.block(0).as_table().is_none(),
        "a paragraph is not a table"
    );
    assert!(
        m.block(2).as_table().is_none(),
        "a paragraph is not a table"
    );
    assert!(
        m.block(0).as_paragraph().is_some(),
        "block 0 is a real paragraph"
    );
}

#[test]
fn styled_paragraph_cell_round_trips_in_a_cell() {
    // (A) round-trip: a styled paragraph written into a cell reads back as the
    // written styled text — cells host GR1's styled-paragraph fast path.
    let (mut m, idx) = doc_with_table(2, 2);
    assert!(
        m.set_table_cell(
            idx,
            CellAddr::new(0, 0),
            StyledParagraphCell::with_text("hello", RichStyle::plain()),
        ),
        "a valid in-range write returns true"
    );
    let got = m
        .block(idx)
        .as_table()
        .unwrap()
        .cell(CellAddr::new(0, 0))
        .expect("the written cell must read back");
    assert_eq!(
        got.flat_text(),
        "hello",
        "styled text round-trips through the cell"
    );
    assert!(
        m.block(idx)
            .as_table()
            .unwrap()
            .cell(CellAddr::new(1, 1))
            .is_none(),
        "unwritten cells stay sparse (empty)"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// (B) 2D PER-BLOCK DAMAGE — insert_row bumps ONLY the table block's version.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn insert_row_bumps_only_the_table_block_version() {
    let (mut m, idx) = doc_with_table(2, 2);
    let v0 = m.block(0).version();
    let vt = m.block(idx).version();
    let v2 = m.block(2).version();

    assert!(m.insert_row(idx, 0));

    assert!(
        m.block(idx).version() > vt,
        "(B): the table block's version STRICTLY increases (it reflows)"
    );
    assert_eq!(m.block(0).version(), v0, "(B): sibling para0 is UNCHANGED");
    assert_eq!(m.block(2).version(), v2, "(B): sibling para2 is UNCHANGED");

    let table = m.block(idx).as_table().unwrap();
    assert_eq!(table.rows(), 3, "the logical row extent grew");
    assert!(
        table.row_version(0) > 0,
        "(D3): the inserted row's per-row damage counter is stamped"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// (C) delete_col / resize_col — the SAME per-block isolation.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn delete_col_bumps_only_the_table_block_version() {
    let (mut m, idx) = doc_with_table(2, 3);
    let v0 = m.block(0).version();
    let vt = m.block(idx).version();
    let v2 = m.block(2).version();

    assert!(m.delete_col(idx, 1));

    assert!(m.block(idx).version() > vt, "(C): the table block reflows");
    assert_eq!(m.block(0).version(), v0, "(C): sibling para0 is UNCHANGED");
    assert_eq!(m.block(2).version(), v2, "(C): sibling para2 is UNCHANGED");

    let table = m.block(idx).as_table().unwrap();
    assert_eq!(table.cols(), 2, "the logical col extent shrank");
    assert!(
        table.col_version(1) > 0,
        "(D3): the col's damage counter is stamped"
    );
}

#[test]
fn resize_col_bumps_only_the_table_block_version() {
    let (mut m, idx) = doc_with_table(2, 2);
    let v0 = m.block(0).version();
    let vt = m.block(idx).version();
    let v2 = m.block(2).version();

    assert!(m.resize_col(idx, 0, 140.0));

    assert!(m.block(idx).version() > vt, "(C): the table block reflows");
    assert_eq!(m.block(0).version(), v0, "(C): sibling para0 is UNCHANGED");
    assert_eq!(m.block(2).version(), v2, "(C): sibling para2 is UNCHANGED");

    let table = m.block(idx).as_table().unwrap();
    // K3 SSOT: the width WEIGHT is written on the DocTable's own dense vector,
    // NOT the grid's sparse map (which `resize_col` no longer touches).
    assert_eq!(
        table.col_width(0),
        140.0,
        "K3: the resized column's weight is written on the DocTable width SSOT"
    );
    assert!(
        table.col_version(0) > 0,
        "(D3): the col's damage counter is stamped"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// (D) DAMAGE-COUNTER NON-REMAP CONTRACT (Phase 7.7 fix-tail FT-2, council LOW
// finding 3). The structure ops stamp ONLY the literal index they touch; a
// row/col that SHIFTS keeps its OLD key (now stale) — the maps are NOT remapped.
// This pins the v1 semantics documented on `DocTable::row_version` /
// `col_version` so a future per-row/col reflow consumer (which would require
// remapping) is caught. Currently harmless: the doc-tier layout cache reflows a
// table off the BLOCK `version()` alone (doc_layout.rs `layout_table` never
// consults these per-row/col counters).
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn doctable_damage_counter_non_remap_contract() {
    // ── Row half: insert_row stamps only the touched index; a stamped row that
    //    shifts DOWN keeps its OLD key (not carried to the shifted index). ──
    let (mut m, idx) = doc_with_table(3, 3);

    // Stamp the per-row counter for logical row 2.
    assert!(m.insert_row(idx, 2));
    let row_stamped = {
        let t = m.block(idx).as_table().unwrap();
        let v = t.row_version(2);
        assert!(v > 0, "insert_row(2) stamps key 2");
        v
    };

    // Insert ABOVE it: rows at/after index 0 shift DOWN by one, so the content
    // that carried the key-2 stamp now lives at logical index 3.
    assert!(m.insert_row(idx, 0));

    {
        let t = m.block(idx).as_table().unwrap();
        // NON-REMAP: the stamp stayed on the OLD key 2 (which now names
        // different content); it was NOT carried to the shifted index 3.
        assert_eq!(
            t.row_version(2),
            row_stamped,
            "v1 non-remap: the stamp stays on the OLD key 2, not the shifted row"
        );
        assert_eq!(
            t.row_version(3),
            0,
            "v1 non-remap: the shifted row's counter is UNSTAMPED (a remap would carry it here)"
        );
    }

    // ── Col half: delete_col shifts columns LEFT without remapping; the old
    //    key survives even though that logical column no longer exists. ──
    assert!(m.resize_col(idx, 2, 120.0));
    let col_stamped = {
        let t = m.block(idx).as_table().unwrap();
        let v = t.col_version(2);
        assert!(v > 0, "resize_col(2) stamps key 2");
        v
    };

    // Delete the FIRST column: columns after it shift LEFT, shrinking the
    // extent from 3 to 2 (valid cols 0..=1) — col 2 no longer exists.
    assert!(m.delete_col(idx, 0));

    let t = m.block(idx).as_table().unwrap();
    assert_eq!(t.cols(), 2, "the logical col extent shrank to 2");
    assert_eq!(
        t.col_version(2),
        col_stamped,
        "v1 non-remap: delete_col leaves the old key-2 stamp even though col 2 no longer exists"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// K1 — MULTI-PARAGRAPH CELLS. A cell is a mini-document: a `Vec<CellParagraph>`.
// Its flat text is its paragraphs `\n`-joined; the doc-tier flat-text SSOT
// (`block_flat_text`) joins THOSE cell flat texts row-major with inter-cell
// `\n`, and `cell_caret_at_flat` inverts the whole thing to a `CellCaret` whose
// `pos` is the byte offset into the cell's JOINED flat text.
// ════════════════════════════════════════════════════════════════════════════

use openapp_text::{BytePos, CellParagraph, StyledString};

/// A cell of `n` paragraphs, each carrying `texts[i]` as plain text.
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
fn k1_full_text_joins_cell_paragraphs_with_newline_and_cells_with_newline() {
    // (a) A 1×2 table: cell (0,0) has two paragraphs ["alpha", "beta"], cell
    // (0,1) has one paragraph ["gamma"]. The block flat text must be the cell
    // flat texts (each its paragraphs `\n`-joined) joined by the inter-cell
    // `\n` — so exactly "alpha\nbeta\ngamma" (three `\n`-separated pieces: two
    // intra-cell, one inter-cell). Assert the EXACT string.
    let mut m = RichDocModel::new();
    let after = m.insert_table_block(DocCaret::start(), 1, 2);
    let idx = after.block - 1;
    assert!(m.set_table_cell(
        idx,
        CellAddr::new(0, 0),
        multi_para_cell(&["alpha", "beta"]),
    ));
    assert!(m.set_table_cell(idx, CellAddr::new(0, 1), multi_para_cell(&["gamma"])));

    assert_eq!(
        m.block_flat_text(idx),
        "alpha\nbeta\ngamma",
        "K1: a multi-paragraph cell contributes its paragraphs `\\n`-joined, \
         then cells are `\\n`-joined row-major"
    );

    // The cell's OWN flat-text SSOT + its byte length (no-alloc path) must agree.
    let cell = m.block(idx).as_table().unwrap().cell_or_default(0, 0);
    assert_eq!(
        cell.flat_text(),
        "alpha\nbeta",
        "cell flat text joins its paras"
    );
    assert_eq!(
        cell.flat_len(),
        "alpha\nbeta".len(),
        "flat_len == flat_text byte length (paras + intra-cell joins)"
    );

    // full_text lays [para0, table1, para2]; the table's contribution is the
    // multi-paragraph join, contiguous between the surrounding empty paragraphs.
    assert_eq!(
        m.full_text(),
        "\nalpha\nbeta\ngamma\n",
        "K1: full_text splices the table's multi-paragraph cell span contiguously"
    );
}

#[test]
fn k1_cell_caret_at_flat_resolves_around_an_intra_cell_paragraph_boundary() {
    // (b) Cell (0,0) = ["ab", "cd"] → cell flat text "ab\ncd" (bytes:
    // a=0 b=1 \n=2 c=3 d=4, len 5). It is the ONLY cell of a 1×1 table at
    // block 1, so full_text = "\nab\ncd\n" and the cell span starts at flat 1.
    let mut m = RichDocModel::new();
    let after = m.insert_table_block(DocCaret::start(), 1, 1);
    let idx = after.block - 1;
    assert!(m.set_table_cell(idx, CellAddr::new(0, 0), multi_para_cell(&["ab", "cd"])));
    assert_eq!(m.full_text(), "\nab\ncd\n");

    // The cell span is flat [1, 6]. Probe BEFORE / ON / AFTER the intra-cell
    // paragraph boundary (the `\n` at cell-local byte 2, i.e. flat 3):
    //   flat 2 → cell-local 1 (inside para 0, "b")            → pos 1
    //   flat 3 → cell-local 2 (the `\n` join → END of para 0) → pos 2
    //   flat 4 → cell-local 3 (start of para 1, "c")          → pos 3
    let probe = |flat: usize| -> CellCaret {
        m.cell_caret_at_flat(flat)
            .expect("offset lands inside the table cell span")
    };
    assert_eq!(
        probe(2).pos,
        BytePos(1),
        "before the boundary → para0 byte 1"
    );
    assert_eq!(
        probe(3).pos,
        BytePos(2),
        "on the boundary → para0 end (byte 2)"
    );
    assert_eq!(
        probe(4).pos,
        BytePos(3),
        "after the boundary → para1 start (byte 3)"
    );
    for f in [2, 3, 4] {
        let cc = probe(f);
        assert_eq!((cc.row, cc.col), (0, 0), "all resolve to cell (0,0)");
    }

    // The editing-tier resolver splits the cell-flat `pos` into (para, local):
    let cell = m.block(idx).as_table().unwrap().cell_or_default(0, 0);
    assert_eq!(
        cell.resolve_flat(1),
        (0, BytePos(1)),
        "byte 1 → para0 offset 1"
    );
    assert_eq!(
        cell.resolve_flat(2),
        (0, BytePos(2)),
        "byte 2 (join) → para0 END"
    );
    assert_eq!(
        cell.resolve_flat(3),
        (1, BytePos(0)),
        "byte 3 → para1 offset 0"
    );
    assert_eq!(
        cell.resolve_flat(4),
        (1, BytePos(1)),
        "byte 4 → para1 offset 1"
    );
    // Past the flat end clamps to the last paragraph's end.
    assert_eq!(
        cell.resolve_flat(999),
        (1, BytePos(2)),
        "past end → para1 end"
    );
}

#[test]
fn k1_empty_paras_is_tolerated_as_one_empty_paragraph() {
    // A public-field empty `paras` must read as one empty paragraph everywhere.
    let cell = StyledParagraphCell::default()
        .with_props(Default::default())
        .with_paras(Vec::new());
    assert_eq!(cell.flat_text(), "", "empty paras → empty flat text");
    assert_eq!(cell.flat_len(), 0, "empty paras → zero flat length");
    assert_eq!(cell.resolve_flat(5), (0, BytePos(0)), "empty paras → (0,0)");
    // Default is exactly ONE empty paragraph (not an empty vec).
    let d = StyledParagraphCell::default();
    assert_eq!(d.paras.len(), 1, "default cell has exactly one paragraph");
    assert_eq!(d.flat_text(), "", "default cell flat text is empty");
}

// ════════════════════════════════════════════════════════════════════════════
// K3 — COLUMN-WIDTH SSOT + COMPLETED STRUCTURE-OP SURFACE.
//
// DocTable owns the column-width SSOT (dense `col_widths` WEIGHTS) and per-row
// minimum heights (`row_min_heights`); `insert_col`/`delete_row`/`resize_row`
// complete the op surface. Widths are WEIGHTS: K4's proportional layout scales
// them into the wrap width, so equal seeds == today's even split. These
// witnesses assert the real observables: cell-content shift under the new ops,
// width/min-height REMAP under structure ops, neighbor-scaling invariants, and
// the out-of-range / append hardening.
// ════════════════════════════════════════════════════════════════════════════

use openapp_text::TABLE_COL_MIN_WIDTH;

/// The stock new-column width: the document default's `col_width` (hunt
/// U5-20 — no public `TABLE_COL_DEFAULT_WIDTH`).
fn default_col_width() -> f32 {
    openapp_text::RichDocModel::new().table_defaults().col_width
}

/// Read the table block back and hand its `&DocTable` to `f`.
fn with_table<R>(m: &RichDocModel, idx: usize, f: impl FnOnce(&openapp_text::DocTable) -> R) -> R {
    f(m.block(idx).as_table().unwrap())
}

/// Seed `text` into cell `(row, col)` of the table at `idx` through the K4
/// write door.
fn seed_cell(m: &mut RichDocModel, idx: usize, row: u32, col: u32, text: &str) {
    assert!(m.set_table_cell(
        idx,
        CellAddr::new(row, col),
        StyledParagraphCell::with_text(text, RichStyle::plain()),
    ));
}

// ── (a) insert_col / delete_row shift cell content + isolate the block ──────────

#[test]
fn k3_insert_col_shifts_cell_content_and_bumps_only_the_table_block() {
    // 2×3 table, seed the whole first row so a shift is observable.
    let (mut m, idx) = doc_with_table(2, 3);
    seed_cell(&mut m, idx, 0, 0, "A");
    seed_cell(&mut m, idx, 0, 1, "B");
    seed_cell(&mut m, idx, 0, 2, "C");
    let v0 = m.block(0).version();
    let vt = m.block(idx).version();
    let v2 = m.block(2).version();

    // Insert a column at index 1: columns 1,2 shift RIGHT to 2,3.
    assert!(m.insert_col(idx, 1));

    with_table(&m, idx, |t| {
        assert_eq!(t.cols(), 4, "(a): a column was inserted");
        assert_eq!(t.cell_or_default(0, 0).flat_text(), "A", "col 0 unmoved");
        assert_eq!(
            t.cell_or_default(0, 1).flat_text(),
            "",
            "the new column is empty"
        );
        assert_eq!(
            t.cell_or_default(0, 2).flat_text(),
            "B",
            "old col 1 → col 2"
        );
        assert_eq!(
            t.cell_or_default(0, 3).flat_text(),
            "C",
            "old col 2 → col 3"
        );
    });
    // Sibling-invariance (mirrors (B)/(C)).
    assert!(m.block(idx).version() > vt, "(a): table block reflows");
    assert_eq!(m.block(0).version(), v0, "(a): sibling para0 UNCHANGED");
    assert_eq!(m.block(2).version(), v2, "(a): sibling para2 UNCHANGED");
}

#[test]
fn k3_delete_row_shifts_cell_content_and_bumps_only_the_table_block() {
    // 3×2 table, seed the first column of every row so a shift is observable.
    let (mut m, idx) = doc_with_table(3, 2);
    seed_cell(&mut m, idx, 0, 0, "r0");
    seed_cell(&mut m, idx, 1, 0, "r1");
    seed_cell(&mut m, idx, 2, 0, "r2");
    let v0 = m.block(0).version();
    let vt = m.block(idx).version();
    let v2 = m.block(2).version();

    // Delete row 0: rows 1,2 shift UP to 0,1.
    assert!(m.delete_row(idx, 0));

    with_table(&m, idx, |t| {
        assert_eq!(t.rows(), 2, "(a): a row was deleted");
        assert_eq!(
            t.cell_or_default(0, 0).flat_text(),
            "r1",
            "old row 1 → row 0"
        );
        assert_eq!(
            t.cell_or_default(1, 0).flat_text(),
            "r2",
            "old row 2 → row 1"
        );
    });
    assert!(m.block(idx).version() > vt, "(a): table block reflows");
    assert_eq!(m.block(0).version(), v0, "(a): sibling para0 UNCHANGED");
    assert_eq!(m.block(2).version(), v2, "(a): sibling para2 UNCHANGED");
}

// ── (b) col_widths / row_min_heights REMAP under structure ops ─────────────────

#[test]
fn k3_col_widths_remap_under_insert_col_and_delete_col() {
    let (mut m, idx) = doc_with_table(1, 3);
    // Seed distinct, recoverable weights via resize_col neighbor trades so the
    // remap is observable at shifted indices. Start [96,96,96].
    // resize col0→120 pulls 24 from col1: [120,72,96].
    assert!(m.resize_col(idx, 0, 120.0));
    with_table(&m, idx, |t| {
        assert_eq!(t.col_width(0), 120.0);
        assert_eq!(t.col_width(1), 72.0);
        assert_eq!(t.col_width(2), 96.0);
    });

    // insert_col at 1: the new column takes the MEAN of existing weights
    // ((120+72+96)/3 = 96), and old cols 1,2 shift right.
    assert!(m.insert_col(idx, 1));
    with_table(&m, idx, |t| {
        assert_eq!(t.cols(), 4);
        assert_eq!(t.col_width(0), 120.0, "col 0 weight unmoved");
        assert_eq!(t.col_width(1), 96.0, "new column adopts the mean weight");
        assert_eq!(t.col_width(2), 72.0, "old col 1 weight shifted right");
        assert_eq!(t.col_width(3), 96.0, "old col 2 weight shifted right");
    });

    // delete_col at 0: drops the 120 weight, remaining shift left.
    assert!(m.delete_col(idx, 0));
    with_table(&m, idx, |t| {
        assert_eq!(t.cols(), 3);
        assert_eq!(
            t.col_width(0),
            96.0,
            "old col 1 (new-col mean) shifted left"
        );
        assert_eq!(t.col_width(1), 72.0);
        assert_eq!(t.col_width(2), 96.0);
    });
}

#[test]
fn k3_row_min_heights_remap_under_insert_row_and_delete_row() {
    let (mut m, idx) = doc_with_table(3, 1);
    // All rows start at 0.0 (no minimum). Set distinct minimums.
    assert!(m.resize_row(idx, 0, 10.0));
    assert!(m.resize_row(idx, 1, 20.0));
    assert!(m.resize_row(idx, 2, 30.0));
    with_table(&m, idx, |t| {
        assert_eq!(t.row_min_height(0), 10.0);
        assert_eq!(t.row_min_height(1), 20.0);
        assert_eq!(t.row_min_height(2), 30.0);
    });

    // insert_row at 1: a new 0.0-min row appears at 1; old rows 1,2 shift down.
    assert!(m.insert_row(idx, 1));
    with_table(&m, idx, |t| {
        assert_eq!(t.rows(), 4);
        assert_eq!(t.row_min_height(0), 10.0, "row 0 min unmoved");
        assert_eq!(t.row_min_height(1), 0.0, "the inserted row has no minimum");
        assert_eq!(t.row_min_height(2), 20.0, "old row 1 min shifted down");
        assert_eq!(t.row_min_height(3), 30.0, "old row 2 min shifted down");
    });

    // delete_row at 0: drops the 10.0 min, remaining shift up.
    assert!(m.delete_row(idx, 0));
    with_table(&m, idx, |t| {
        assert_eq!(t.rows(), 3);
        assert_eq!(t.row_min_height(0), 0.0, "old row 1 (inserted) shifted up");
        assert_eq!(t.row_min_height(1), 20.0);
        assert_eq!(t.row_min_height(2), 30.0);
    });
}

// ── (c) resize_col neighbor scaling ────────────────────────────────────────────

#[test]
fn k3_resize_col_neighbor_scaling_preserves_pair_sum() {
    let (mut m, idx) = doc_with_table(1, 3); // weights [96,96,96]
                                             // Grow col 0: the delta comes out of the RIGHT neighbor (col 1); col 2 is
                                             // untouched; the (col0,col1) pair sum is preserved.
    assert!(m.resize_col(idx, 0, 130.0));
    with_table(&m, idx, |t| {
        assert_eq!(t.col_width(0), 130.0, "resized to the requested weight");
        assert_eq!(t.col_width(1), 62.0, "the right neighbor gave up the delta");
        assert_eq!(t.col_width(2), 96.0, "the non-adjacent column is untouched");
        assert_eq!(t.col_width(0) + t.col_width(1), 192.0, "pair sum preserved");
    });
}

#[test]
fn k3_resize_col_drag_past_min_caps_the_delta() {
    let (mut m, idx) = doc_with_table(1, 2); // weights [96,96], pair sum 192
                                             // Request a huge width: the neighbor pins at TABLE_COL_MIN_WIDTH and the
                                             // column's growth is capped so the pair sum is still preserved.
    assert!(m.resize_col(idx, 0, 10_000.0));
    with_table(&m, idx, |t| {
        assert_eq!(
            t.col_width(1),
            TABLE_COL_MIN_WIDTH,
            "neighbor pinned at the floor"
        );
        assert_eq!(t.col_width(0), 192.0 - TABLE_COL_MIN_WIDTH, "growth capped");
        assert_eq!(
            t.col_width(0) + t.col_width(1),
            192.0,
            "pair sum still preserved"
        );
    });
    // Requesting a sub-floor width clamps the column itself to the floor.
    assert!(m.resize_col(idx, 0, -50.0));
    with_table(&m, idx, |t| {
        assert_eq!(
            t.col_width(0),
            TABLE_COL_MIN_WIDTH,
            "column clamped to the floor"
        );
        assert_eq!(
            t.col_width(1),
            192.0 - TABLE_COL_MIN_WIDTH,
            "neighbor absorbed the rest"
        );
    });
}

#[test]
fn k3_resize_col_last_column_pulls_from_the_left_neighbor() {
    let (mut m, idx) = doc_with_table(1, 3); // weights [96,96,96]
                                             // Resize the LAST column (index 2): the delta must come from its LEFT
                                             // neighbor (col 1), NOT a non-existent col 3.
    assert!(m.resize_col(idx, 2, 130.0));
    with_table(&m, idx, |t| {
        assert_eq!(t.col_width(2), 130.0, "last column resized");
        assert_eq!(t.col_width(1), 62.0, "the LEFT neighbor gave up the delta");
        assert_eq!(t.col_width(0), 96.0, "col 0 untouched");
        // Both changed columns are damage-stamped.
        assert!(t.col_version(2) > 0, "resized column stamped");
        assert!(t.col_version(1) > 0, "scaled neighbor stamped");
    });
}

#[test]
fn k3_resize_col_single_column_is_a_noop() {
    let (mut m, idx) = doc_with_table(1, 1); // one column, weight [96]
    let vt = m.block(idx).version();
    assert!(
        !m.resize_col(idx, 0, 200.0),
        "no neighbor to trade with: rejected"
    );
    with_table(&m, idx, |t| {
        assert_eq!(t.col_width(0), 96.0, "a lone column's weight is unchanged");
        assert_eq!(t.col_version(0), 0, "no damage stamped");
    });
    assert_eq!(
        m.block(idx).version(),
        vt,
        "single-col resize does NOT touch"
    );
}

#[test]
fn k3_resize_col_non_finite_is_a_noop_without_version_bump() {
    let (mut m, idx) = doc_with_table(1, 2); // [96,96]
    let vt = m.block(idx).version();
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert!(!m.resize_col(idx, 0, bad), "non-finite width is rejected");
    }
    with_table(&m, idx, |t| {
        assert_eq!(
            t.col_width(0),
            96.0,
            "non-finite width leaves the weight untouched"
        );
        assert_eq!(t.col_width(1), 96.0, "and its neighbor");
        assert_eq!(t.col_version(0), 0, "no damage stamped");
    });
    assert_eq!(
        m.block(idx).version(),
        vt,
        "non-finite resize does NOT bump the version"
    );
}

// ── (d) resize_row stores the min, clamps, bumps only the table block ───────────

#[test]
fn k3_resize_row_stores_min_clamps_and_isolates_the_block() {
    let (mut m, idx) = doc_with_table(2, 2);
    let v0 = m.block(0).version();
    let vt = m.block(idx).version();
    let v2 = m.block(2).version();

    assert!(m.resize_row(idx, 1, 44.0));

    with_table(&m, idx, |t| {
        assert_eq!(t.row_min_height(1), 44.0, "(d): the row minimum is stored");
        assert_eq!(t.row_min_height(0), 0.0, "the other row keeps no minimum");
        assert!(
            t.row_version(1) > 0,
            "(D3): the row's damage counter is stamped"
        );
    });
    assert!(m.block(idx).version() > vt, "(d): the table block reflows");
    assert_eq!(m.block(0).version(), v0, "(d): sibling para0 UNCHANGED");
    assert_eq!(m.block(2).version(), v2, "(d): sibling para2 UNCHANGED");

    // A negative minimum clamps to 0.0 (no minimum); a non-finite one is a no-op.
    assert!(m.resize_row(idx, 1, -10.0));
    with_table(&m, idx, |t| {
        assert_eq!(t.row_min_height(1), 0.0, "negative clamps to 0.0")
    });
    let after = m.block(idx).version();
    assert!(!m.resize_row(idx, 1, f32::NAN), "non-finite is rejected");
    with_table(&m, idx, |t| {
        assert_eq!(t.row_min_height(1), 0.0, "non-finite left it at 0.0")
    });
    assert_eq!(
        m.block(idx).version(),
        after,
        "non-finite resize_row does NOT touch"
    );
}

// ── (e) out-of-range ops are no-ops WITHOUT touch ──────────────────────────────

#[test]
fn k3_out_of_range_ops_are_noops_without_touch() {
    let (mut m, idx) = doc_with_table(2, 2);
    let vt = m.block(idx).version();

    assert!(!m.delete_row(idx, 99), "out-of-range row is rejected");
    assert!(!m.delete_col(idx, 99), "out-of-range col is rejected");
    assert!(
        !m.resize_col(idx, 99, 100.0),
        "out-of-range col is rejected"
    );
    assert!(
        !m.resize_row(idx, 99, 100.0),
        "out-of-range row is rejected"
    );

    with_table(&m, idx, |t| {
        assert_eq!(t.rows(), 2, "delete_row out-of-range did not shrink");
        assert_eq!(t.cols(), 2, "delete_col out-of-range did not shrink");
    });
    assert_eq!(
        m.block(idx).version(),
        vt,
        "(e): no out-of-range op bumped the version (no phantom damage)"
    );
}

// ── (f) append variants (insert at count) ──────────────────────────────────────

#[test]
fn k3_append_variants_insert_at_count() {
    let (mut m, idx) = doc_with_table(2, 2);
    seed_cell(&mut m, idx, 0, 0, "keep");

    // insert_col at cols == append a right-hand column.
    assert!(m.insert_col(idx, 2));
    // insert_row at rows == append a bottom row.
    assert!(m.insert_row(idx, 3));

    with_table(&m, idx, |t| {
        assert_eq!(t.cols(), 3, "(f): appended a column");
        assert_eq!(t.rows(), 3, "(f): appended a row");
        // The dense vectors stay len == cols / rows and the appended slots read
        // their defaults (mean weight / 0.0 minimum) without panicking.
        assert_eq!(
            t.col_width(2),
            default_col_width(),
            "appended col = mean (all default)"
        );
        assert_eq!(t.row_min_height(2), 0.0, "appended row has no minimum");
        assert_eq!(
            t.cell_or_default(0, 0).flat_text(),
            "keep",
            "existing content survives"
        );
    });

    // Out-of-range READS are hardened (no panic): past-end col reads the mean,
    // past-end row reads 0.0.
    with_table(&m, idx, |t| {
        assert_eq!(
            t.col_width(999),
            default_col_width(),
            "past-end col read = mean fallback"
        );
        assert_eq!(
            t.row_min_height(999),
            0.0,
            "past-end row read = 0.0 fallback"
        );
    });
}

// ── (g) same-value resizes are no-ops — no phantom damage ───────────────────────

#[test]
fn k3_resize_col_to_current_weight_is_a_noop_without_version_bump() {
    let (mut m, idx) = doc_with_table(1, 2); // [96, 96]
                                             // Establish a non-default split first (a REAL resize bumps + stamps).
    assert!(m.resize_col(idx, 0, 128.0)); // [128, 64]
    let vt = m.block(idx).version();
    let stamp = with_table(&m, idx, |t| (t.col_version(0), t.col_version(1)));

    // A drag that resolves EXACTLY to the current weight is a no-op.
    assert!(m.resize_col(idx, 0, 128.0));
    assert_eq!(
        m.block(idx).version(),
        vt,
        "same-value resize does NOT bump the block version"
    );
    assert_eq!(
        with_table(&m, idx, |t| (t.col_version(0), t.col_version(1))),
        stamp,
        "no per-col damage stamped by a same-value resize"
    );

    // A drag past the neighbor's floor CLAMPS to `pair - MIN`; repeating a
    // past-floor drag resolves to the SAME clamped weight — also a no-op.
    assert!(m.resize_col(idx, 0, 10_000.0)); // real change: clamps to 192 - MIN
    let clamped = with_table(&m, idx, |t| t.col_width(0));
    assert_eq!(clamped, 192.0 - TABLE_COL_MIN_WIDTH);
    let vt2 = m.block(idx).version();
    assert!(vt2 > vt, "the clamped-but-changed resize DID bump");
    assert!(m.resize_col(idx, 0, 99_999.0)); // clamps to the SAME weight → no-op
    assert_eq!(
        m.block(idx).version(),
        vt2,
        "a repeat past-floor drag resolves to the current weight — no bump"
    );
}

#[test]
fn k3_resize_row_to_current_min_is_a_noop_without_version_bump() {
    let (mut m, idx) = doc_with_table(2, 1);
    assert!(m.resize_row(idx, 0, 40.0)); // real change bumps
    let vt = m.block(idx).version();

    assert!(m.resize_row(idx, 0, 40.0)); // same value → no-op
    assert_eq!(
        m.block(idx).version(),
        vt,
        "same-value row minimum does NOT bump the block version"
    );

    // Writing the DEFAULT 0.0 onto an untouched row is also a no-op …
    assert!(m.resize_row(idx, 1, 0.0));
    assert_eq!(
        m.block(idx).version(),
        vt,
        "0.0 onto an already-0.0 row: no bump"
    );
    // … and a negative value CLAMPS to 0.0 == current → still a no-op.
    assert!(m.resize_row(idx, 1, -5.0));
    assert_eq!(
        m.block(idx).version(),
        vt,
        "negative clamps to the current 0.0: no bump"
    );
    with_table(&m, idx, |t| {
        assert_eq!(t.row_min_height(1), 0.0, "row 1 minimum untouched");
        assert_eq!(t.row_min_height(0), 40.0, "row 0 minimum intact");
    });
}
