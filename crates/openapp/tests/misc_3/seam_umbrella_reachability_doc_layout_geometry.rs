//! **R1 — doc-layout GEOMETRY umbrella reachability witness (public-surface
//! gate, Doctrine rule 9 — reachability is BOTH crates).**
//!
//! ─────────────────────────────────────────────────────────────────────────
//! INTENTIONAL RED (at HEAD before R1's umbrella wiring) — EXPECTED TO FAIL
//! until the R1 card folds the doc-layout query-surface types + geometry
//! constants into the crate-root RichDocArea re-export block of
//! `crates/openapp/src/lib.rs`.
//!
//! # Why RED before R1
//!
//! `openapp-text` exports the whole doc-layout GEOMETRY surface at its crate
//! root — `BlockLayout` / `BlockLayoutKind` (the [`DocLayoutIndex::entries`]
//! ROW type + its four-arm content enum), the table row/cell shapes
//! `TableRowLayout` / `TableCellLayout`, and the structural-height constants
//! `EMBED_FALLBACK_HEIGHT` / `RULE_BLOCK_HEIGHT` / `TABLE_BORDER` /
//! `LIST_INDENT` / `INLINE_OBJECT_AX_LABEL`. But the UMBRELLA (`crates/openapp`)
//! re-export block ships only the model/query HANDLE (`DocLayoutIndex`,
//! `RichDocModel`, `DocBlock`, …) — NOT the row type its `entries()` returns
//! nor the enum whose variants a consumer must `match`. So through the v0.1
//! stable boundary (the umbrella alone, ARCH §3 + Doctrine rule 9) an
//! umbrella-only document app can CALL `DocLayoutIndex::relayout` /
//! `entries()` but can neither NAME the `&[BlockLayout]` it gets back nor
//! MATCH `entry.kind` against `BlockLayoutKind::{Paragraph, Rule, Embed,
//! Table}` — the query surface is unusable. This witness pins that gap and
//! greens when the geometry symbols join the re-export block.
//!
//! # COMPILE-IS-THE-ASSERTION + behavioral geometry check
//!
//! The single test builds — through `openapp::` crate-root paths ONLY — a
//! document holding all four block kinds (a paragraph, a rule, a no-renderer
//! embed, and a table), relayouts a [`DocLayoutIndex`], then MATCHES every
//! `entries()` row's [`BlockLayoutKind`] variant EXPLICITLY (all four arms —
//! a non-exhaustive match cannot compile, so the enum being nameable through
//! `openapp::` is load-bearing) and asserts the structural rows' heights equal
//! the exported constants (`Rule` == `RULE_BLOCK_HEIGHT`, no-renderer `Embed`
//! == `EMBED_FALLBACK_HEIGHT`). A crate-root add that forgot the row type or
//! the enum leaves this file RED (it cannot even parse the `match`).

use openapp::{
    BlockLayoutKind, BytePos, Color, DocCaret, DocLayoutIndex, RichDocModel, RichStyle, TextStyle,
};
// The row-height constants left the umbrella (card api-tuning-consts, policy
// P11); the expected heights are read off the sub-crate path as a value
// oracle. The umbrella types under test are unchanged.
use openapp_text::{EMBED_FALLBACK_HEIGHT, RULE_BLOCK_HEIGHT};
use std::any::Any;
use std::rc::Rc;

#[test]
fn doc_layout_geometry_surface_names_and_matches_through_umbrella() {
    // Build a doc with all four block kinds — umbrella `openapp::` paths only.
    let mut m = RichDocModel::new(); // block 0 = empty seed paragraph
    let c = DocCaret {
        block: 0,
        pos: BytePos(0),
    };
    // A Paragraph row (caret-addressable styled text).
    m.push_paragraph("hello world", RichStyle::plain());
    // A Rule row (fixed-height, shape-free).
    let c = m.insert_rule_after(c);
    // A no-renderer Embed row (falls back to EMBED_FALLBACK_HEIGHT).
    let c = m.insert_embed_after(c, Rc::new(()) as Rc<dyn Any>);
    // A 2×2 Table row (content-sized grid of styled cells).
    let _ = m.insert_table_block(c, 2, 2);

    let base = TextStyle::plain(14.0, Color::rgb(0, 0, 0));
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base, 400.0);

    // The row type `BlockLayout` must be nameable through the umbrella for the
    // `&[BlockLayout]` slice `entries()` returns to be usable at all.
    let entries: &[openapp::BlockLayout] = idx.entries();

    let mut saw_paragraph = false;
    let mut saw_rule = false;
    let mut saw_embed = false;
    let mut saw_table = false;

    for entry in entries {
        // EXPLICIT exhaustive match — a consumer that cannot name every
        // variant through `openapp::` cannot write this, and the compiler
        // rejects a non-exhaustive match, so every arm is load-bearing.
        // (The P1 break kinds are exercised for real by the sibling
        // `seam_umbrella_reachability_p1_pagination.rs`; this document
        // contains none, so their arms are unreachable here.)
        match &entry.kind {
            BlockLayoutKind::PageBreak | BlockLayoutKind::ColumnBreak => {
                unreachable!("this document contains no break blocks")
            }
            BlockLayoutKind::Paragraph(_) => {
                saw_paragraph = true;
                assert!(
                    entry.shaped().is_some(),
                    "a paragraph row carries its shaped paragraph"
                );
            }
            BlockLayoutKind::Rule => {
                saw_rule = true;
                assert_eq!(
                    entry.height, RULE_BLOCK_HEIGHT,
                    "the rule row's height IS the exported RULE_BLOCK_HEIGHT constant"
                );
            }
            BlockLayoutKind::Embed => {
                saw_embed = true;
                assert_eq!(
                    entry.height, EMBED_FALLBACK_HEIGHT,
                    "a no-renderer embed row's height IS the exported \
                     EMBED_FALLBACK_HEIGHT fallback constant"
                );
            }
            BlockLayoutKind::Table(rows) => {
                saw_table = true;
                // The table row/cell shapes are also umbrella-nameable: bind
                // them so a missing re-export of either would fail to compile.
                let first: &openapp::TableRowLayout = &rows[0];
                let _cell: &openapp::TableCellLayout = &first.cells[0];
                assert_eq!(rows.len(), 2, "a 2×2 table lays out two grid rows");
            }
        }
    }

    assert!(saw_paragraph, "the document contained a paragraph row");
    assert!(saw_rule, "the document contained a rule row");
    assert!(saw_embed, "the document contained an embed row");
    assert!(saw_table, "the document contained a table row");
}
