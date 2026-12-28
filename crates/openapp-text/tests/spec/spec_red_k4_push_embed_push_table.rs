//! **K4 — `RichDocModel::push_embed()` / `push_table()` seeding ops ABSENT
//! (source-presence gate).** AP#15 RED-first witness for two symbols that do not
//! yet exist.
//!
//! Background: atomic blocks (rule/embed/table) are only splicable AFTER a
//! paragraph via the `insert_*_after` editing ops, and `push_rule`
//! (crates/openapp-text/src/rich_doc.rs) appends WITHOUT the pristine-seed
//! handling `push_paragraph` has — so a document whose FIRST block should be an
//! image/table needs a forced leading empty paragraph, and `remove_atomic`
//! refuses paragraphs so that husk can never be removed. K4 adds the two missing
//! seeding-convenience ops so a document can START with an atomic block:
//!   `pub fn push_embed(&mut self, payload: Rc<dyn Any>) -> BlockId`
//!   `pub fn push_table(&mut self, rows: u32, cols: u32) -> BlockId`
//! backed by a private `push_atomic` helper that inserts BEFORE the trailing
//! pristine original seed (so the seed slides to the end and the ≥1-paragraph
//! invariant holds with no leading husk).
//!
//! This file references NO crate symbols — it reads `src/rich_doc.rs`, strips
//! full-line `//` comments (so this file's own rustdoc / the methods' doc-comments
//! can never false-green the scan), collapses whitespace, and asserts the EXACT
//! spec'd op signatures are present in real (non-comment) source. It always
//! COMPILES; it FAILS today because the ops are absent, and GREENS the moment the
//! ops land on `impl RichDocModel`.
//!
//! DO NOT `#[ignore]` or delete this test to green the workspace — it is a
//! TRACKED intentional RED, greened by the K4 production change.

/// Reads a file relative to this crate's manifest dir (crates/openapp-text).
fn read_crate_source(relative_path: &str) -> String {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    std::fs::read_to_string(&abs)
        .unwrap_or_else(|e| panic!("failed to read crate source {abs}: {e}"))
}

/// Collapse all ASCII whitespace runs to a single space so signature matching
/// is robust to formatting / line-wrapping in the source.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Drop full-line `//` comments so a doc-comment that quotes the spec'd
/// signature literal cannot false-green a source-presence scan. Lines whose
/// trimmed start is `//` (covers `///`, `//!`, `//`) are removed entirely.
fn strip_line_comments(s: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(s)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// **K4 — `push_embed` / `push_table` seeding ops ABSENT (greens when both land
/// on `impl RichDocModel` in `src/rich_doc.rs`).**
///
/// GAP: a document cannot START with an atomic block — there is no seeding op
/// that swallows the pristine trailing seed for an embed or a table. This guard
/// reads `src/rich_doc.rs`, strips comments, and asserts the exact normalized op
/// signatures are present in real (non-comment) source. It FAILS today (ops
/// absent) and GREENS when the spec'd ops ship.
#[test]
fn push_embed_and_push_table_ops_present() {
    let src = read_crate_source("src/rich_doc.rs");

    // Precondition: the owning struct + the sibling seeding op must exist (else
    // the scan is meaningless).
    assert!(
        src.contains("struct RichDocModel"),
        "precondition: `RichDocModel` struct should exist in src/rich_doc.rs"
    );
    assert!(
        src.contains("pub fn push_rule(&mut self)"),
        "precondition: the sibling `push_rule` seeding op should exist in src/rich_doc.rs"
    );

    // Strip comments so neither this file's rustdoc nor the ops' doc-comments can
    // false-green the scan — only real source counts.
    let code_only = strip_line_comments(&src);
    let norm = normalize_ws(&code_only);

    // ── push_embed: coarse presence first (clearer message), then FULL sig ──
    assert!(
        norm.contains("pub fn push_embed(&mut self"),
        "K4: `RichDocModel` must expose a `pub fn push_embed(&mut self, ...)` seeding \
         op so a document can start with an embed, but no `push_embed` op is present \
         in non-comment src/rich_doc.rs"
    );
    assert!(
        norm.contains("pub fn push_embed(&mut self, payload: Rc<dyn Any>) -> BlockId"),
        "K4: `RichDocModel::push_embed` must have signature `pub fn push_embed(&mut \
         self, payload: Rc<dyn Any>) -> BlockId` (mirroring `insert_embed_after`'s \
         payload), but the exact signature is absent from non-comment src/rich_doc.rs"
    );

    // ── push_table: coarse presence first, then FULL sig ──
    assert!(
        norm.contains("pub fn push_table(&mut self"),
        "K4: `RichDocModel` must expose a `pub fn push_table(&mut self, ...)` seeding \
         op so a document can start with a table, but no `push_table` op is present \
         in non-comment src/rich_doc.rs"
    );
    assert!(
        norm.contains("pub fn push_table(&mut self, rows: u32, cols: u32) -> BlockId"),
        "K4: `RichDocModel::push_table` must have signature `pub fn push_table(&mut \
         self, rows: u32, cols: u32) -> BlockId` (mirroring `insert_table_block`'s \
         dimensions), but the exact signature is absent from non-comment src/rich_doc.rs"
    );
}
