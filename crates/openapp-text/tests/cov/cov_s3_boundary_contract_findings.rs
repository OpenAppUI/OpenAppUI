//! §3.5 TextModel — boundary-walker contract coverage + a documented
//! doc-vs-code DRIFT finding.
//!
//! STAGE-2 robustness coverage. The GREEN tests here pin the de-facto
//! contract that the boundary walkers actually honor (boundary-aligned
//! input). The single `#[ignore]`d test below preserves a doc-vs-code
//! discrepancy discovered while writing this suite — see its FOUND BUG
//! note. It is NOT a crash of the production caret path (which snaps to a
//! boundary before calling, caret.rs:2026-2027); it is a stale/misleading
//! DOCSTRING on the `grapheme::next_boundary` free function.

use openapp_text::{BytePos, TextModel};

// =====================================================================
// GREEN: de-facto contract — walkers require boundary-aligned input and
// behave correctly when fed one.
// =====================================================================

#[test]
fn next_boundary_on_aligned_input_advances_one_cluster() {
    // "你好" — two 3-byte CJK chars. From boundary 0, next is 3; from 3,
    // next is 6 (== len).
    let s = openapp_text::GapBuffer::from("\u{4F60}\u{597D}");
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::next_boundary(&s, BytePos(0)),
        BytePos(3)
    );
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::next_boundary(&s, BytePos(3)),
        BytePos(6)
    );
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::next_boundary(&s, BytePos(6)),
        BytePos(6),
        "next_boundary(len) == len"
    );
}

#[test]
fn prev_boundary_on_aligned_input_retreats_one_cluster() {
    let s = openapp_text::GapBuffer::from("\u{4F60}\u{597D}");
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::prev_boundary(&s, BytePos(6)),
        BytePos(3)
    );
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::prev_boundary(&s, BytePos(3)),
        BytePos(0)
    );
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::prev_boundary(&s, BytePos(0)),
        BytePos(0),
        "prev_boundary(0) == 0"
    );
}

#[test]
fn next_boundary_at_cluster_start_steps_to_next_cluster_not_same() {
    // The "step by one cluster" semantics: feeding a boundary returns the
    // NEXT boundary, not the same one.
    let s = openapp_text::GapBuffer::from("abc");
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::next_boundary(&s, BytePos(1)),
        BytePos(2)
    );
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::prev_boundary(&s, BytePos(1)),
        BytePos(0)
    );
}

// =====================================================================
// #[ignore]'d FINDING — preserved per task instructions, NOT deleted.
// =====================================================================

/// FOUND BUG (doc-vs-code drift, NON-CRASHING in production):
///
/// The `grapheme::next_boundary` free-function docstring
/// (crates/openapp-text/src/grapheme.rs:62-65) CLAIMS:
///   "- `pos` strictly inside a cluster snaps forward to the cluster end."
/// and the analogous `prev_boundary` rustdoc implies mid-codepoint input
/// is handled. In reality, feeding a MID-CODEPOINT byte offset to
/// `TextModel::next_boundary` / `prev_boundary` (which forward to the
/// free functions) PANICS inside `unicode_segmentation::GraphemeCursor::new`
/// ("byte index N is not a char boundary; it is inside '...'") because the
/// cursor is constructed at the unaligned offset and the free functions
/// only `debug_assert!(pos <= len)` — they do NOT snap or guard against a
/// mid-codepoint `pos`.
///
/// This is a DOC bug, not a production crash: the only in-tree caller
/// (caret.rs:2024-2038) explicitly snaps to a grapheme boundary BEFORE
/// calling, with the comment "rather than calling into `m.prev_boundary`
/// which is undefined for offsets that fall mid-codepoint". So the
/// de-facto contract is "boundary-aligned input required", which
/// CONTRADICTS the `next_boundary` docstring's "snaps forward" claim.
///
/// REPRO (run with `--ignored` to observe the panic):
///   let s = String::from("\u{4F60}");        // 你 — bytes 0..3
///   <openapp_text::GapBuffer as TextModel>::next_boundary(&s, BytePos(1)); // byte 1 mid-char
///   // panics: "byte index 1 is not a char boundary; it is inside '你'"
///
/// SUGGESTED FIX (pick one, do not let the maker silently delete this
/// test): either (a) make the free functions snap `pos` to a char
/// boundary before constructing the cursor (honoring the docstring), or
/// (b) correct the `next_boundary` docstring to state the boundary-aligned
/// input precondition (matching the de-facto contract + the trait method
/// docs, which make no "snaps forward" claim).
#[test]
fn boundary_walker_mid_codepoint_input_doc_vs_code_drift() {
    // "你" (U+4F60) occupies bytes 0..3. Byte 1 is strictly interior.
    let s = openapp_text::GapBuffer::from("\u{4F60}");
    assert!(
        !s.to_string().is_char_boundary(1),
        "setup: byte 1 must be mid-codepoint"
    );

    // The docstring claims this "snaps forward to the cluster end" (3).
    // It actually panics. This call demonstrates the drift.
    let result = <openapp_text::GapBuffer as TextModel>::next_boundary(&s, BytePos(1));

    // If the impl is ever fixed to honor the docstring, the snap-forward
    // result is the cluster end (3). This assertion documents the
    // intended-per-docstring behavior so a fixer can un-#[ignore] it.
    assert_eq!(
        result,
        BytePos(3),
        "per the next_boundary docstring, a mid-cluster pos should snap forward to the cluster end"
    );
}
