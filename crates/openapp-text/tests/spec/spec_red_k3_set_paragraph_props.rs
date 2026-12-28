//! **K3 — `RichDocModel::set_paragraph_props()` one-call paragraph-props op
//! ABSENT (source-presence gate).** AP#15 RED-first witness for a symbol that
//! does not yet exist.
//!
//! Background: `ParagraphProps` (align, font_size, list, list_level —
//! crates/openapp-text/src/rich_doc.rs) is only reachable through
//! toggle-semantics ops: `toggle_list` flips, `indent_list` is +1 per call
//! clamped to `MAX_LIST_LEVEL`. Importing a paragraph with `list_level` 5 costs
//! FIVE `indent_list` calls. The document-import consumer wants ONE call per
//! paragraph. K3 adds `pub fn set_paragraph_props(&mut self, block: usize, props:
//! ParagraphProps)` with out-of-range / atomic tolerance, list normalization,
//! and the version-silence contract.
//!
//! This file references NO crate symbols — it reads `src/rich_doc.rs`, strips
//! full-line `//` comments (so this file's own rustdoc / the method's doc-comment
//! can never false-green the scan), collapses whitespace, and asserts the EXACT
//! spec'd op signature is present in real (non-comment) source. It always
//! COMPILES; it FAILS today because the op is absent, and GREENS the moment the
//! op lands on `impl RichDocModel`.
//!
//! DO NOT `#[ignore]` or delete this test to green the workspace — it is a
//! TRACKED intentional RED, greened by the K3 production change.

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

/// **K3 — `RichDocModel::set_paragraph_props()` op ABSENT (greens when the op
/// lands on `impl RichDocModel` in `src/rich_doc.rs`).**
///
/// GAP: paragraph props are only reachable through toggle/incremental ops, so a
/// document importer cannot set a paragraph's full props in one call. This guard
/// reads `src/rich_doc.rs`, strips comments, and asserts the exact normalized op
/// signature is present in real (non-comment) source. It FAILS today (op absent)
/// and GREENS when the spec'd op ships.
#[test]
fn set_paragraph_props_op_present() {
    let src = read_crate_source("src/rich_doc.rs");

    // Precondition: the owning struct + props type must exist (else the scan is
    // meaningless).
    assert!(
        src.contains("struct RichDocModel"),
        "precondition: `RichDocModel` struct should exist in src/rich_doc.rs"
    );
    assert!(
        src.contains("struct ParagraphProps"),
        "precondition: `ParagraphProps` struct should exist in src/rich_doc.rs"
    );

    // Strip comments so neither this file's rustdoc nor the op's doc-comment can
    // false-green the scan — only real source counts.
    let code_only = strip_line_comments(&src);
    let norm = normalize_ws(&code_only);

    // Coarse presence first (clearer message), then the FULL signature.
    assert!(
        norm.contains("pub fn set_paragraph_props(&mut self"),
        "K3: `RichDocModel` must expose a `pub fn set_paragraph_props(&mut self, \
         ...)` op for one-call paragraph-props import, but no `set_paragraph_props` \
         op is present in non-comment src/rich_doc.rs"
    );
    assert!(
        norm.contains("pub fn set_paragraph_props(&mut self, block: usize, props: ParagraphProps)"),
        "K3: `RichDocModel::set_paragraph_props` must have signature `pub fn \
         set_paragraph_props(&mut self, block: usize, props: ParagraphProps)` (the \
         one-call import op mirroring the house paragraph ops), but the exact \
         signature is absent from non-comment src/rich_doc.rs"
    );
}
