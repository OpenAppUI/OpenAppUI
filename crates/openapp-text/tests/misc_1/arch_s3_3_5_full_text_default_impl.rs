//! INTENTIONAL RED — `TextModel::full_text()` default impl is DOCUMENTED
//! (ARCHITECTURE.md §3.5, lines 766-771) but ABSENT from the shipped trait
//! (`crates/openapp-text/src/model.rs` — the trait surface ends at
//! `version()` on line 274 and never declares `full_text`).
//!
//! GAP NAMED: §3.5 (the per-crate "Lego Catalog" summary of the TextModel
//! trait) ships this exact default impl in the doc:
//!
//! ```text
//!     /// Convenience: full document text. Default impl delegates to `text_slice`.
//!     /// Implementations only override for performance ...
//!     fn full_text(&self) -> Cow<'_, str> {
//!         self.text_slice(BytePos(0)..self.len())
//!     }
//! ```
//!
//! The contract is unambiguous: `full_text()` MUST equal
//! `text_slice(BytePos(0)..self.len())` for every conforming model. It is a
//! pure convenience over already-public methods (zero new capability, zero
//! rope-hostility — it returns `Cow`, never a contiguous `&str`), so there
//! is no design reason to omit it. The omission is pure doc/code drift.
//!
//! WHY RED: the trait method does not exist, so a direct `model.full_text()`
//! call would be a COMPILE error (referencing a non-existent symbol), which
//! is NOT a legitimate RED-for-the-right-reason. Instead this file:
//!   (a) pins the *documented behavior* against a local oracle that
//!       replicates the doc's default-impl body — this COMPILES and the
//!       behavioral assertions GREEN (they prove the contract is satisfiable
//!       today via the existing public surface);
//!   (b) the LOCKSTEP source-presence guard `full_text_method_present_in_*`
//!       reads `model.rs` and asserts the documented `fn full_text` signature
//!       is present — this FAILS (RED) at HEAD because the method is absent,
//!       pinning the drift as a fixable defect rather than a compile gap.
//!
//! Greened later by adding the §3.5 default impl to the `TextModel` trait
//! (and reconciling the §9.1 canonical, which ALSO omits it — see the
//! companion lockstep file `arch_s3_3_5_caret_conversion_lockstep.rs`).

use openapp_text::{BytePos, EditHistory, TextModel};
use std::borrow::Cow;
use std::fs;

/// Oracle replicating the EXACT documented §3.5 default-impl body. Any
/// conforming `full_text()` must be observationally equal to this.
fn doc_full_text<M: TextModel>(m: &M) -> Cow<'_, str> {
    m.text_slice(BytePos(0)..m.len())
}

// ─────────────────────────────────────────────────────────────────────────
// BEHAVIORAL: the documented contract is satisfiable on the live surface.
// These GREEN today — they prove `full_text` is a pure convenience with no
// missing capability, so the omission is drift (not a deferred feature).
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn full_text_oracle_equals_whole_document_slice_string() {
    let s = openapp_text::GapBuffer::from("café 漢字 👨‍👩‍👧 mixed");
    // The documented contract: full_text() == text_slice(0..len). Use the
    // trait `len` explicitly — String's inherent `len()` (-> usize) shadows
    // the trait `TextModel::len` (-> BytePos) on a concrete receiver.
    assert_eq!(
        doc_full_text(&s),
        s.text_slice(BytePos(0)..TextModel::len(&s)),
        "§3.5 full_text() must equal text_slice(0..len)"
    );
    // And it must reproduce the raw content byte-for-byte.
    assert_eq!(doc_full_text(&s).as_ref(), s.to_string());
}

#[test]
fn full_text_oracle_empty_model_returns_empty() {
    let s = openapp_text::GapBuffer::new();
    assert_eq!(doc_full_text(&s).as_ref(), "");
    assert_eq!(
        doc_full_text(&s),
        s.text_slice(BytePos(0)..TextModel::len(&s))
    );
}

#[test]
fn full_text_oracle_equals_whole_document_slice_edit_history() {
    // The delegating wrapper must honor the same contract (it would inherit
    // the default impl once added, since EditHistory does not override it).
    let mut eh: EditHistory<openapp_text::GapBuffer> =
        EditHistory::new(openapp_text::GapBuffer::from("hello"));
    eh.replace(BytePos(5)..BytePos(5), " world").unwrap();
    assert_eq!(
        doc_full_text(&eh),
        eh.text_slice(BytePos(0)..eh.len()),
        "§3.5 full_text() must equal text_slice(0..len) for EditHistory too"
    );
    assert_eq!(doc_full_text(&eh).as_ref(), "hello world");
}

// ─────────────────────────────────────────────────────────────────────────
// LOCKSTEP source-presence guard — RED at HEAD (the method is absent).
//
// Mirrors the mechanism in spec_red_arch-s9-text-model-caret-ime.rs: the
// distinction (method present vs absent on the trait) cannot be made by a
// compiling behavioral call when the symbol does not exist, so we assert the
// documented signature is present in the owning source file. Greens when the
// §3.5 default impl is added to the trait in model.rs.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn full_text_method_present_in_model_rs_per_arch_3_5() {
    let src = read_model_rs();
    assert!(
        src.contains("fn full_text(&self) -> Cow<'_, str>"),
        "ARCH §3.5 (lines 766-771) documents a `fn full_text(&self) -> \
         Cow<'_, str>` default impl on TextModel, but it is ABSENT from \
         crates/openapp-text/src/model.rs. This is doc-vs-code drift: §3.5 \
         ships the method (with default body `text_slice(BytePos(0)..\
         self.len())`) yet the trait stops at `version()`. Either add the \
         default impl or delete it from §3.5 (and reconcile §9.1, which \
         also omits it)."
    );
}

#[test]
fn full_text_default_body_delegates_to_text_slice_per_arch_3_5() {
    // Pins the documented BODY, not just the signature: when the method is
    // added it MUST delegate to text_slice over the whole range (so rope
    // impls stay honest — Cow, never contiguous &str). RED today: the body
    // string is absent because the whole method is absent.
    let src = read_model_rs();
    let has_method = src.contains("fn full_text(&self) -> Cow<'_, str>");
    let delegates = src.contains("self.text_slice(BytePos(0)..self.len())");
    assert!(
        has_method && delegates,
        "ARCH §3.5 binds the `full_text` default body to \
         `self.text_slice(BytePos(0)..self.len())`. Found method={has_method}, \
         found-delegation={delegates}. The documented convenience accessor \
         is missing from model.rs."
    );
}

fn read_model_rs() -> String {
    fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/model.rs"))
        .expect("openapp-text/src/model.rs must be readable")
}
