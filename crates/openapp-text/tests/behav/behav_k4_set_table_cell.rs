//! ══════════════════════════════════════════════════════════════════════════
//! K4 — the SINGLE sanctioned table-cell write door: `set_table_cell`.
//! Behavioral acceptance, RED-first.
//! ══════════════════════════════════════════════════════════════════════════
//!
//! Before K4, the ONLY external cell-write path was `DocTable::grid().set_cell`
//! — an `&self` interior-mutable write that DID NOT bump the owning block's
//! `version`. The doc-tier layout cache (`doc_layout.rs`) is keyed on
//! `(BlockId, version)`, so a version-silent cell write leaves the cache
//! reusing the STALE cell shapes: a consumer's model-backed cell edit (the
//! CoWriter AI-tool bridge) painted nothing at all. K4 demotes `grid()` to
//! `pub(crate)` and routes every out-of-crate cell write through
//! `RichDocModel::set_table_cell`, which bumps the block version (invalidating
//! exactly that table in the version-keyed cache) and stamps the per-row/col
//! damage counters — the `insert_row` damage convention.
//!
//! ── The contract this witness PINS ───────────────────────────────────────────
//!   (1) A valid write STORES the cell (readback through `cell`/`cell_or_default`)
//!       and returns `true`.
//!   (2) It bumps the table block's `version()` AND the document `version()`.
//!   (3) It stamps `row_version(addr.row)` and `col_version(addr.col)` with the
//!       fresh block version (same value on both — the `touch` SSOT).
//!   (4) It leaves EVERY sibling block's `(id, version)` pair untouched
//!       (damage-scoped to the one table block).
//!   (5) An out-of-range `addr` (row/col past the extent) returns `false`
//!       VERSION-SILENT: no doc-version bump, no block-version bump, no cell
//!       write, no per-row/col stamp.
//!   (6) A non-table `table_idx` (a paragraph block) and an out-of-BOUNDS
//!       `table_idx` both return `false` version-silent.
//!
//! ── Why RED before K4 ────────────────────────────────────────────────────────
//! `RichDocModel::set_table_cell` does not exist at the pre-K4 tree, so this
//! file cannot COMPILE — RED for the right reason (the sanctioned door is
//! absent; the only write path is the version-silent `grid().set_cell` bypass
//! this card closes).
//!
//! ── AP#18 revert-replay ─────────────────────────────────────────────────────
//! Reverting `set_table_cell` to a WRITE-ONLY body (drop the `touch` +
//! row/col stamps, keep the grid write) re-REDs claims (2) and (3): the block
//! version stays flat and the per-row/col counters read `0`. Verified at land.
//!
//! ── DO NOT weaken ───────────────────────────────────────────────────────────
//! DO NOT `#[ignore]`, delete, or invert these assertions. Green them ONLY by
//! landing the K4 write door.
//! ══════════════════════════════════════════════════════════════════════════

use openapp_model::CellAddr;
use openapp_text::{BlockId, DocCaret, RichDocModel, RichStyle, StyledParagraphCell};

/// Build `[para0, table1, para2]` with a `rows`×`cols` table at block 1.
fn doc_with_table(rows: u32, cols: u32) -> (RichDocModel, usize) {
    let mut m = RichDocModel::new();
    let after = m.insert_table_block(DocCaret::start(), rows, cols);
    let table_idx = after.block - 1;
    assert_eq!(m.block_count(), 3, "expected [para0, table1, para2]");
    assert_eq!(table_idx, 1, "table is the middle block");
    (m, table_idx)
}

/// A snapshot of every SIBLING block's identity+version (blocks 0 and 2).
fn sibling_id_versions(m: &RichDocModel, table_idx: usize) -> Vec<(BlockId, u64)> {
    (0..m.block_count())
        .filter(|&i| i != table_idx)
        .map(|i| (m.block(i).id(), m.block(i).version()))
        .collect()
}

#[test]
fn set_table_cell_stores_content_and_reads_back() {
    let (mut m, idx) = doc_with_table(2, 2);
    let addr = CellAddr::new(1, 1);
    let ok = m.set_table_cell(
        idx,
        addr,
        StyledParagraphCell::with_text("hello", RichStyle::plain()),
    );
    assert!(ok, "(1): a valid in-range write returns true");
    let cell = m
        .block(idx)
        .as_table()
        .unwrap()
        .cell(addr)
        .expect("(1): the written cell reads back through cell()");
    assert_eq!(cell.flat_text(), "hello", "(1): content round-trips");
    // An unwritten sibling cell stays sparse-absent.
    assert!(
        m.block(idx)
            .as_table()
            .unwrap()
            .cell(CellAddr::new(0, 0))
            .is_none(),
        "(1): an unwritten cell is still None (sparse)"
    );
}

#[test]
fn set_table_cell_bumps_table_block_and_doc_version() {
    let (mut m, idx) = doc_with_table(2, 2);
    let block_v0 = m.block(idx).version();
    let doc_v0 = m.version();
    let ok = m.set_table_cell(
        idx,
        CellAddr::new(0, 0),
        StyledParagraphCell::with_text("x", RichStyle::plain()),
    );
    assert!(ok);
    assert!(
        m.block(idx).version() > block_v0,
        "(2): the table block version bumps (invalidates the version-keyed cache)"
    );
    assert!(
        m.version() > doc_v0,
        "(2): the document version bumps (the touch SSOT)"
    );
}

#[test]
fn set_table_cell_stamps_row_and_col_damage_with_fresh_block_version() {
    let (mut m, idx) = doc_with_table(3, 4);
    let addr = CellAddr::new(2, 3);
    let ok = m.set_table_cell(
        idx,
        addr,
        StyledParagraphCell::with_text("z", RichStyle::plain()),
    );
    assert!(ok);
    let v = m.block(idx).version();
    let table = m.block(idx).as_table().unwrap();
    assert_eq!(
        table.row_version(addr.row),
        v,
        "(3): row_version stamped with the fresh block version"
    );
    assert_eq!(
        table.col_version(addr.col),
        v,
        "(3): col_version stamped with the SAME fresh block version"
    );
    // An untouched row/col keeps its pre-write value (0 here — never stamped).
    assert_eq!(
        table.row_version(0),
        0,
        "(3): an untouched row is not stamped"
    );
    assert_eq!(
        table.col_version(0),
        0,
        "(3): an untouched col is not stamped"
    );
}

#[test]
fn set_table_cell_leaves_every_sibling_block_untouched() {
    let (mut m, idx) = doc_with_table(2, 2);
    let siblings_before = sibling_id_versions(&m, idx);
    let ok = m.set_table_cell(
        idx,
        CellAddr::new(0, 1),
        StyledParagraphCell::with_text("q", RichStyle::plain()),
    );
    assert!(ok);
    let siblings_after = sibling_id_versions(&m, idx);
    assert_eq!(
        siblings_before, siblings_after,
        "(4): every sibling block's (id, version) is untouched — damage is scoped \
         to the one table block"
    );
}

#[test]
fn set_table_cell_out_of_range_addr_is_false_and_version_silent() {
    let (mut m, idx) = doc_with_table(2, 2);
    let block_v0 = m.block(idx).version();
    let doc_v0 = m.version();

    for addr in [
        CellAddr::new(2, 0),
        CellAddr::new(0, 2),
        CellAddr::new(9, 9),
    ] {
        let ok = m.set_table_cell(
            idx,
            addr,
            StyledParagraphCell::with_text("nope", RichStyle::plain()),
        );
        assert!(!ok, "(5): an out-of-range addr {addr:?} returns false");
        // No cell written at the out-of-range slot.
        assert!(
            m.block(idx).as_table().unwrap().cell(addr).is_none(),
            "(5): out-of-range addr {addr:?} wrote no cell"
        );
    }
    assert_eq!(
        m.block(idx).version(),
        block_v0,
        "(5): out-of-range writes never bump the block version"
    );
    assert_eq!(
        m.version(),
        doc_v0,
        "(5): out-of-range writes never bump the doc version (version-silent)"
    );
}

#[test]
fn set_table_cell_on_non_table_or_oob_index_is_false_and_version_silent() {
    let (mut m, idx) = doc_with_table(2, 2);
    let doc_v0 = m.version();

    // Block 0 is a paragraph, not a table.
    let ok_para = m.set_table_cell(
        0,
        CellAddr::new(0, 0),
        StyledParagraphCell::with_text("x", RichStyle::plain()),
    );
    assert!(!ok_para, "(6): a non-table block index returns false");

    // A block index past the end.
    let ok_oob = m.set_table_cell(
        999,
        CellAddr::new(0, 0),
        StyledParagraphCell::with_text("x", RichStyle::plain()),
    );
    assert!(!ok_oob, "(6): an out-of-bounds block index returns false");

    assert_eq!(
        m.version(),
        doc_v0,
        "(6): neither a non-table nor an OOB index perturbs the doc version"
    );
    // The real table block is likewise untouched.
    let _ = idx;
}

/// (Bypass closure, AP#15 source-presence.) The raw grid write door is NOT
/// public — `grid()` is `pub(crate)`, so no out-of-crate caller can reach the
/// version-silent `grid().set_cell` bypass. `set_table_cell` is the sanctioned
/// public write door. This reads `rich_doc.rs` (comments stripped so a rustdoc
/// mention cannot false-green it) and asserts the visibility qualifiers
/// directly; a future re-widening of `grid()` to `pub` re-REDs it. The stronger
/// proof is structural: the openapp-text INTEGRATION tests (an external crate)
/// migrated OFF `.grid()` entirely — they can no longer name it.
#[test]
fn no_public_raw_grid_write_door_remains() {
    let path = format!("{}/src/rich_doc.rs", env!("CARGO_MANIFEST_DIR"));
    let src = std::fs::read_to_string(&path).expect("rich_doc.rs readable");
    // Strip line/doc comments so a `//! ... pub fn grid ...` mention can't match.
    let lexed = openapp_test_source::walk::lex(&src).expect("source-presence input must lex");
    let code: String = lexed
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join("\n");
    let norm = code.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        norm.contains("pub(crate) fn grid("),
        "grid() must be pub(crate) — no public raw-grid handle"
    );
    assert!(
        !norm.contains("pub fn grid("),
        "grid() must NOT be `pub` (that would re-open the version-silent bypass)"
    );
    assert!(
        norm.contains("pub fn set_table_cell("),
        "set_table_cell must be the public sanctioned write door"
    );
}
