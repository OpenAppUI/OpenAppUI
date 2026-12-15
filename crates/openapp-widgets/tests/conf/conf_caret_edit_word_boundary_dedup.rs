//! CONF gate — `caret_edit` must NOT carry a private copy of the UAX-29
//! word-boundary walks; it re-uses the `pub` `openapp_text` ones.
//!
//! # The A4-13 defect this pins (2026-09 audit)
//!
//! `caret_edit.rs` defined `fn next_word_boundary` / `fn prev_word_boundary`
//! whose bodies were BYTE-IDENTICAL to `openapp_text::{next_word_boundary,
//! prev_word_boundary}` (`pub`, re-exported at `openapp_text` crate root).
//! Two copies of one UAX-29 walk drift independently; the audit also flagged
//! the stale doc-comment that called the `openapp_text` version "(private)"
//! when it is `pub`. The fix imports the canonical functions and deletes the
//! duplicates.
//!
//! # Why a source gate (not a behavioral test)
//!
//! The private copies were byte-identical, so no INPUT distinguishes the two
//! implementations — a behavioral equivalence test is green both before and
//! after the fix and cannot witness the removal. The observable that flips is
//! structural: the duplicate `fn` definitions are gone from the source. This
//! is the house AP#15 source-presence idiom (cf.
//! `behav_a11y_compliance_matrix_gate` deriving its census from
//! `include_str!` of the crate source).
//!
//! # Mutation-resistance
//!
//! Re-introducing either private `fn <dir>_word_boundary(` in `caret_edit.rs`
//! (i.e. reverting the dedup) turns the matching sub-assertion RED. The
//! `still-used` assertion guards against a spurious green from deleting the
//! call sites instead of the definitions.

#![forbid(unsafe_code)]

/// The live `caret_edit.rs` source, embedded at compile time.
const CARET_EDIT_SRC: &str = include_str!("../../src/editor/caret_edit.rs");

/// A `fn <name>(` definition token, tolerant of the run of spaces `rustfmt`
/// may leave between `fn` and the identifier but NOT matching a doc-comment
/// mention (which never contains the `fn ` keyword before the backticked
/// name).
fn defines_fn(src: &str, name: &str) -> bool {
    src.lines().any(|line| {
        let t = line.trim_start();
        t.starts_with("fn ") && t[3..].trim_start().starts_with(&format!("{name}("))
    })
}

#[test]
fn caret_edit_has_no_private_next_word_boundary_copy() {
    assert!(
        !defines_fn(CARET_EDIT_SRC, "next_word_boundary"),
        "A4-13 BINDING: caret_edit.rs must NOT define a private \
         `fn next_word_boundary` — it duplicates the byte-identical \
         `pub openapp_text::next_word_boundary`. Import + delete the copy. \
         Re-adding the private definition turns this RED."
    );
}

#[test]
fn caret_edit_has_no_private_prev_word_boundary_copy() {
    assert!(
        !defines_fn(CARET_EDIT_SRC, "prev_word_boundary"),
        "A4-13 BINDING: caret_edit.rs must NOT define a private \
         `fn prev_word_boundary` — it duplicates the byte-identical \
         `pub openapp_text::prev_word_boundary`. Import + delete the copy. \
         Re-adding the private definition turns this RED."
    );
}

#[test]
fn caret_edit_still_uses_the_canonical_word_boundary_walks() {
    // Guard against a spurious green: the fix must keep USING the walks
    // (routed through the `openapp_text` import), not delete the call sites.
    // With the private definitions gone, an unqualified `next_word_boundary(`
    // / `prev_word_boundary(` call can only resolve to the imported symbol —
    // the crate would not compile otherwise — so this pins the wiring.
    let uses_next = CARET_EDIT_SRC.contains("next_word_boundary(");
    let uses_prev = CARET_EDIT_SRC.contains("prev_word_boundary(");
    assert!(
        uses_next && uses_prev,
        "A4-13 BINDING: caret_edit.rs must still call \
         next_word_boundary(..) and prev_word_boundary(..) (now the imported \
         openapp_text symbols). uses_next={uses_next}, uses_prev={uses_prev}"
    );
}
