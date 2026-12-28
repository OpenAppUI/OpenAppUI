//! **§3.5 SPEC-CONFORMANCE — `TextModel::full_text` convenience default is
//! ABSENT.** SOURCE-PRESENCE RED guard (AP#15 canonical form).
//!
//! DOC FEATURE: `fn full_text(&self) -> Cow<'_, str>` — a provided
//! convenience default on the `TextModel` trait that returns the WHOLE
//! document by delegating to `text_slice`.
//!
//! ARCHITECTURE.md REF: §3.5, `docs/ARCHITECTURE.md:766-771` —
//!     /// Convenience: full document text. Default impl delegates to
//!     /// `text_slice`. Implementations only override for performance ...
//!     fn full_text(&self) -> Cow<'_, str> {
//!         self.text_slice(BytePos(0)..self.len())
//!     }
//!
//! CODE GAP: the method is NOT defined anywhere in the trait or its impls.
//!   - trait def `crates/openapp-text/src/model.rs` `pub trait TextModel` —
//!     declares `text_slice` but NO `full_text`.
//!   - `impl TextModel for String` (the then-plain model; retired by w5-90) — none.
//!   - `impl TextModel for EditHistory<M>` `crates/openapp-text/src/edit_history.rs` — none.
//!
//! (`grep -rn full_text crates/openapp-text/src` => no hits; the only
//! workspace occurrence is the §3.5 doc block at ARCHITECTURE.md:769.)
//!
//! GREENS WHEN: a `fn full_text(&self) -> Cow<'_, str>` default method with
//! the body `self.text_slice(BytePos(0)..self.len())` is added to the
//! `TextModel` trait in `crates/openapp-text/src/model.rs` (so every
//! impl — String, EditHistory<M>, future ropes — inherits it).
//!
//! Overlaps task_09470177.
//!
//! ───────────────────────────────────────────────────────────────────
//! WHY SOURCE-PRESENCE (not behavioral / not trybuild):
//!
//! `full_text` does not exist, so no compiling `#[test]` can CALL it — a
//! direct call would break the whole test-binary build (a false red that
//! masks siblings). The AP#15 canonical form for an ABSENT symbol is
//! SOURCE-PRESENCE (precedent:
//! `crates/openapp-widget/tests/spec_2/spec_red_arch-s3-interaction-primitives.rs`):
//! read the owning crate source via `std::fs`, normalize whitespace, strip
//! line-comments (so the §3.5 doc-comment literal can't false-green it), and
//! assert the EXACT spec'd signature substring is present. This file
//! references NO crate symbols, so it always COMPILES; it FAILS today
//! because the signature is absent from non-comment source, and GREENS the
//! moment the default method lands on the trait. (This REPLACES the earlier
//! `trybuild` compile-pass harness, which depended on a `tests/ui/*` case
//! file and is a FORBIDDEN red form per AP#15.)
//!
//! DO NOT `#[ignore]` or delete this test to green the workspace — it is a
//! TRACKED intentional RED.

/// Reads a file relative to this crate's manifest dir (crates/openapp-text).
fn read_crate_source(relative_path: &str) -> String {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    std::fs::read_to_string(&abs)
        .unwrap_or_else(|e| panic!("failed to read crate source {abs}: {e}"))
}

/// Collapse all ASCII whitespace runs to a single space so signature matching
/// is robust to formatting/line-wrapping in the source.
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

/// **§3.5 — `TextModel::full_text` convenience default ABSENT (greens when
/// the doc-asserted default method lands on the trait in `src/model.rs`).**
///
/// ARCH §3.5 (`docs/ARCHITECTURE.md:766-771`) specifies the `TextModel` trait
/// declares `fn full_text(&self) -> Cow<'_, str>` as a provided default.
/// GAP: it is absent from `src/model.rs` (only `text_slice` is declared).
/// This guard reads `src/model.rs`, strips comments, and asserts the exact
/// normalized signature is present in real (non-comment) source. It FAILS
/// today (signature absent) and GREENS when the spec'd default method ships.
#[test]
fn full_text_convenience_default_present_on_textmodel() {
    let src = read_crate_source("src/model.rs");

    // Precondition: the owning trait must exist (else the scan is meaningless).
    assert!(
        src.contains("trait TextModel"),
        "precondition: `TextModel` trait should exist in src/model.rs (ARCH §3.5)"
    );

    // Strip comments so the §3.5 DOC block (which literally contains the
    // signature at ARCHITECTURE.md:769, mirrored in this crate's rustdoc) can
    // never false-green the scan — only real source counts.
    let code_only = strip_line_comments(&src);
    let norm = normalize_ws(&code_only);

    // Coarse presence first (clearer message), then the FULL signature.
    assert!(
        norm.contains("fn full_text"),
        "ARCH §3.5 (docs/ARCHITECTURE.md:766-771): TextModel must declare a \
         provided `fn full_text(&self) -> Cow<'_, str>` default, but no \
         `full_text` method is present in non-comment src/model.rs"
    );
    assert!(
        norm.contains("fn full_text(&self) -> Cow<'_, str>"),
        "ARCH §3.5 (docs/ARCHITECTURE.md:769-771): TextModel::full_text must have \
         signature `fn full_text(&self) -> Cow<'_, str>` (provided default \
         delegating to `text_slice`), but the exact signature is absent from \
         non-comment src/model.rs"
    );
}
