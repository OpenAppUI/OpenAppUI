//! **K2 — `DocClipSlice::runs()` per-run-style accessor ABSENT (source-presence
//! gate).** AP#15 RED-first witness for a symbol that does not yet exist.
//!
//! Background: `DocClipSlice` (crates/openapp-text/src/rich_doc.rs) captures the
//! copied selection's per-run styling in its PRIVATE `runs: Vec<(usize, usize,
//! RichStyle)>` field, but v1 exposes only `has_styling()` — a boolean. A
//! `Document` exporter that wants the actual `(byte_range, RichStyle)` partition
//! of a copied slice (the same runs `insert_slice` restores) has no direct read.
//! K2 adds `pub fn runs(&self) -> impl Iterator<Item = (Range<usize>,
//! &RichStyle)>` alongside `text()` / `has_styling()` (same slice-text offset
//! space as the object positions).
//!
//! This file references NO crate symbols — it reads `src/rich_doc.rs`, strips
//! full-line `//` comments (so this file's own rustdoc / the field doc-comment
//! can never false-green the scan), collapses whitespace, and asserts the EXACT
//! spec'd accessor signature is present in real (non-comment) source. It always
//! COMPILES; it FAILS today because the accessor is absent, and GREENS the
//! moment the accessor lands on `impl DocClipSlice`.
//!
//! DO NOT `#[ignore]` or delete this test to green the workspace — it is a
//! TRACKED intentional RED, greened by the K2 production change.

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

/// **K2 — `DocClipSlice::runs()` accessor ABSENT (greens when the accessor
/// lands on `impl DocClipSlice` in `src/rich_doc.rs`).**
///
/// GAP: the slice carries per-run styling in its private `runs` field but
/// exposes only `has_styling()`. This guard reads `src/rich_doc.rs`, strips
/// comments, and asserts the exact normalized accessor signature is present in
/// real (non-comment) source. It FAILS today (accessor absent) and GREENS when
/// the spec'd accessor ships.
#[test]
fn doc_clip_slice_runs_accessor_present() {
    let src = read_crate_source("src/rich_doc.rs");

    // Precondition: the owning struct must exist (else the scan is meaningless).
    assert!(
        src.contains("struct DocClipSlice"),
        "precondition: `DocClipSlice` struct should exist in src/rich_doc.rs"
    );

    // Strip comments so neither this file's rustdoc nor the `runs` field
    // doc-comment can false-green the scan — only real source counts.
    let code_only = strip_line_comments(&src);
    let norm = normalize_ws(&code_only);

    // Coarse presence first (clearer message), then the FULL signature.
    assert!(
        norm.contains("pub fn runs(&self)"),
        "K2: `DocClipSlice` must expose a `pub fn runs(&self)` accessor for its \
         captured per-run styling, but no `runs` accessor is present in \
         non-comment src/rich_doc.rs"
    );
    assert!(
        norm.contains(
            "pub fn runs(&self) -> impl Iterator<Item = (std::ops::Range<usize>, \
             &RichStyle)> + '_"
        ),
        "K2: `DocClipSlice::runs` must have signature `pub fn runs(&self) -> impl \
         Iterator<Item = (std::ops::Range<usize>, &RichStyle)> + '_` (exposing the \
         captured `(byte_range, style)` partition in slice-text offset space), but \
         the exact signature is absent from non-comment src/rich_doc.rs"
    );
}
