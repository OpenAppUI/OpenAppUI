//! Behavioral witness for the `EditHistory::redo()` multi-edit corruption
//! bug (card "edit-redo").
//!
//! # The bug
//!
//! `undo()` stores the redo-stack transaction FORWARD-ordered
//! (`edits: reverse_edits.into_iter().rev().collect()` at
//! `edit_history.rs` ~631), but `redo()` re-applies those edits with
//! `for edit in txn.edits.iter().rev()` — back-to-front. Re-applying a
//! forward-ordered, position-DEPENDENT edit list requires FORWARD
//! iteration; iterating in reverse replays the later edits at stale byte
//! offsets, so when the replacements differ in length from the matched
//! spans the buffer is corrupted.
//!
//! This is reachable in production via FindBar "Replace All", which wraps
//! N `replace()` calls in one transaction
//! (`crates/openapp-widget/.../findable_impls.rs` 177/248/321). A
//! Replace-All with replacement length != match length, followed by undo
//! then redo, corrupts the document.
//!
//! # The witnesses
//!
//! - `redo_multi_edit_transaction_restores_post_edit_buffer` — the
//!   headline RED arm. Two DIFFERENT-LENGTH replaces (both "a" -> "ZZ")
//!   in one transaction over `"a_b_a"`, then undo, then redo. The buffer
//!   after redo MUST equal the post-edit `"ZZ_b_ZZ"`.
//! - `undo_only_multi_edit_transaction_reverts_buffer` — undo-direction
//!   control arm (must stay GREEN; proves the fix doesn't break undo).
//! - `redo_single_edit_transaction_restores_post_edit_buffer` —
//!   single-edit redo control arm (must stay GREEN; the reverse-iteration
//!   bug is invisible for a one-element list).

use openapp_text::{BytePos, EditHistory, TextModel, UndoableTextModel};

/// Read the entire model buffer as an owned `String`.
fn full<M: TextModel>(m: &M) -> String {
    m.text_slice(BytePos(0)..m.len()).into_owned()
}

/// HEADLINE RED ARM.
///
/// One transaction containing two replacements whose replacement text is a
/// DIFFERENT length than the matched span (each "a" (1 byte) -> "ZZ"
/// (2 bytes)). After undo + redo the buffer MUST be byte-identical to the
/// post-edit state. With the `redo()` reverse-iteration bug the second
/// replacement lands at a stale offset and the buffer is mangled.
#[test]
fn redo_multi_edit_transaction_restores_post_edit_buffer() {
    let mut h = EditHistory::new(openapp_text::GapBuffer::from("a_b_a"));

    // One transaction = one undo/redo step (the "Replace All" shape).
    h.begin_transaction();
    // Forward-ordered, position-dependent edits, applied front-to-back:
    //   "a_b_a"  -> replace 0..1 ("a") with "ZZ" -> "ZZ_b_a"
    //   "ZZ_b_a" -> replace 5..6 ("a") with "ZZ" -> "ZZ_b_ZZ"
    h.replace(BytePos(0)..BytePos(1), "ZZ").unwrap();
    h.replace(BytePos(5)..BytePos(6), "ZZ").unwrap();
    h.commit_transaction();

    let post_edit = full(h.inner());
    assert_eq!(
        post_edit, "ZZ_b_ZZ",
        "sanity: post-edit buffer should have both 'a's replaced by 'ZZ'",
    );

    // Undo collapses the whole transaction back to the seed.
    assert!(h.undo().is_some(), "undo should pop the transaction");
    assert_eq!(
        full(h.inner()),
        "a_b_a",
        "undo should restore the original buffer",
    );

    // Redo MUST faithfully re-apply the transaction, reproducing the
    // post-edit buffer exactly. The reverse-iteration bug replays the two
    // length-changing edits back-to-front at stale offsets -> corruption.
    assert!(
        h.redo().is_some(),
        "redo should pop the redo-stack transaction"
    );
    assert_eq!(
        full(h.inner()),
        post_edit,
        "redo MUST reproduce the post-edit buffer 'ZZ_b_ZZ' exactly; \
         a corrupted result means redo replayed the forward-ordered edits \
         in the wrong order",
    );
}

/// CONTROL ARM (must stay GREEN): undo direction over a multi-edit,
/// length-changing transaction is correct today and must remain so. This
/// fences the fix against regressing the undo path.
#[test]
fn undo_only_multi_edit_transaction_reverts_buffer() {
    let mut h = EditHistory::new(openapp_text::GapBuffer::from("a_b_a"));

    h.begin_transaction();
    h.replace(BytePos(0)..BytePos(1), "ZZ").unwrap();
    h.replace(BytePos(5)..BytePos(6), "ZZ").unwrap();
    h.commit_transaction();
    assert_eq!(full(h.inner()), "ZZ_b_ZZ");

    assert!(h.undo().is_some());
    assert_eq!(
        full(h.inner()),
        "a_b_a",
        "undo of a length-changing multi-edit transaction must restore \
         the seed buffer exactly",
    );
}

/// CONTROL ARM (must stay GREEN): single-edit redo. The reverse-iteration
/// bug is invisible for a one-element list, so this passes both before and
/// after the fix — it proves the fix did not break the common case.
#[test]
fn redo_single_edit_transaction_restores_post_edit_buffer() {
    let mut h = EditHistory::new(openapp_text::GapBuffer::from("a_b_a"));

    // Implicit single-edit transaction, length-changing replacement.
    h.replace(BytePos(0)..BytePos(1), "ZZ").unwrap();
    let post_edit = full(h.inner());
    assert_eq!(post_edit, "ZZ_b_a");

    assert!(h.undo().is_some());
    assert_eq!(full(h.inner()), "a_b_a");

    assert!(h.redo().is_some());
    assert_eq!(
        full(h.inner()),
        post_edit,
        "single-edit redo must reproduce the post-edit buffer",
    );
}
