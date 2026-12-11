//! §3.5 TextModel / UndoableTextModel — EditHistory MODEL-state identity
//! under undo/redo + transaction nesting + default-method breadth.
//!
//! STAGE-2 robustness/breadth coverage. Complements the existing
//! `edit_history_caret_snapshot_invariants.rs` (which focuses on CARET
//! checkpoint semantics) by pinning the MODEL-state restoration contract:
//!
//! - Undoing every committed edit, one at a time, restores the model
//!   to its exact initial content (full undo == initial state).
//! - Redoing all undone edits restores the post-edit content (full redo).
//! - `undo()` on an empty stack returns `None` and does not mutate.
//! - `redo()` on an empty stack returns `None` and does not mutate.
//! - A fresh edit AFTER an undo clears the redo stack.
//! - Transaction nesting: edits between begin/commit collapse into one
//!   undo step (the innermost commit is a no-op until the outermost).
//! - `is_empty()` default method agrees with `len() == 0` for both impls.
//!
//! Each edit is its OWN transaction by default (the trait `replace`
//! pushes a transaction per call when no explicit transaction is open).

use openapp_text::{BytePos, EditHistory, TextModel, UndoableTextModel};
use proptest::prelude::*;

fn full<M: TextModel>(m: &M) -> String {
    m.text_slice(BytePos(0)..m.len()).into_owned()
}

fn snap_range(text: &str, start: usize, span: usize) -> (usize, usize) {
    let len = text.len();
    let mut start_b = start.min(len);
    while start_b < len && !text.is_char_boundary(start_b) {
        start_b += 1;
    }
    let mut end_b = start_b.saturating_add(span).min(len);
    if end_b < start_b {
        end_b = start_b;
    }
    while end_b < len && !text.is_char_boundary(end_b) {
        end_b += 1;
    }
    (start_b, end_b)
}

fn unicode_seed() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![
            "[a-z]".prop_map(String::from),
            Just("\u{4F60}".to_string()),
            Just("\u{00E9}".to_string()),
            Just("\u{1F600}".to_string()),
        ],
        0..14,
    )
    .prop_map(|cs| cs.concat())
}

#[derive(Debug, Clone)]
struct Edit {
    start: usize,
    span: usize,
    with: String,
}

fn edit_strategy() -> impl Strategy<Value = Edit> {
    (0usize..40, 0usize..20, "[a-z]{0,4}").prop_map(|(start, span, with)| Edit {
        start,
        span,
        with,
    })
}

// =====================================================================
// Full-undo restores the exact initial content; full-redo restores the
// post-edit content.
// =====================================================================

proptest! {
    #![proptest_config(ProptestConfig::with_cases(384))]

    #[test]
    fn prop_full_undo_then_full_redo_round_trips_model(
        seed in unicode_seed(),
        edits in prop::collection::vec(edit_strategy(), 0..20),
    ) {
        let mut m = EditHistory::new(openapp_text::GapBuffer::from(seed.clone()));
        let initial = full(&m);

        // Apply each edit as its own (default) transaction.
        let mut applied = 0usize;
        for e in &edits {
            let cur = full(&m);
            let (s, en) = snap_range(&cur, e.start, e.span);
            // All snapped ranges are valid → replace succeeds + records.
            m.replace(BytePos(s)..BytePos(en), &e.with).unwrap();
            applied += 1;
        }
        let post_edits = full(&m);

        // Undo every transaction → back to initial content.
        let mut undone = 0usize;
        while m.undo().is_some() {
            undone += 1;
            prop_assert!(undone <= applied + 1, "more undos than edits applied");
        }
        prop_assert_eq!(
            full(&m),
            initial.clone(),
            "full undo must restore the exact initial content"
        );
        // Undone count equals applied count (each edit = one transaction).
        prop_assert_eq!(undone, applied, "one undo per default-transaction edit");

        // Redo every transaction → back to post-edits content.
        let mut redone = 0usize;
        while m.redo().is_some() {
            redone += 1;
            prop_assert!(redone <= applied + 1, "more redos than undos");
        }
        prop_assert_eq!(
            full(&m),
            post_edits,
            "full redo must restore the post-edit content"
        );
        prop_assert_eq!(redone, applied, "one redo per undone transaction");
    }
}

// =====================================================================
// Undo/redo on empty stacks are no-ops returning None.
// =====================================================================

#[test]
fn undo_on_empty_stack_is_none_and_noop() {
    let mut m = EditHistory::new(openapp_text::GapBuffer::from("hello"));
    let before = full(&m);
    assert_eq!(m.undo(), None);
    assert_eq!(full(&m), before, "undo on empty stack must not mutate");
}

#[test]
fn redo_on_empty_stack_is_none_and_noop() {
    let mut m = EditHistory::new(openapp_text::GapBuffer::from("hello"));
    let before = full(&m);
    assert_eq!(m.redo(), None);
    assert_eq!(full(&m), before, "redo on empty stack must not mutate");
}

// =====================================================================
// A fresh edit after undo clears the redo stack.
// =====================================================================

#[test]
fn fresh_edit_after_undo_clears_redo_stack() {
    let mut m = EditHistory::new(openapp_text::GapBuffer::from("abc"));
    m.replace(BytePos(3)..BytePos(3), "X").unwrap(); // "abcX"
    m.replace(BytePos(4)..BytePos(4), "Y").unwrap(); // "abcXY"
    assert_eq!(full(&m), "abcXY");
    m.undo(); // back to "abcX"
    assert_eq!(full(&m), "abcX");
    // A NEW edit must invalidate the redo of "Y".
    m.replace(BytePos(4)..BytePos(4), "Z").unwrap(); // "abcXZ"
    assert_eq!(full(&m), "abcXZ");
    // Redo must now be empty (the "Y" redo branch was dropped).
    assert_eq!(m.redo(), None, "a fresh edit must clear the redo stack");
    assert_eq!(full(&m), "abcXZ");
}

// =====================================================================
// Transaction nesting: edits collapse into one undo step.
// =====================================================================

#[test]
fn explicit_transaction_collapses_edits_into_one_undo() {
    let mut m = EditHistory::new(openapp_text::GapBuffer::from("base"));
    m.begin_transaction();
    m.replace(BytePos(4)..BytePos(4), "-1").unwrap(); // "base-1"
    m.replace(BytePos(6)..BytePos(6), "-2").unwrap(); // "base-1-2"
    m.replace(BytePos(8)..BytePos(8), "-3").unwrap(); // "base-1-2-3"
    m.commit_transaction();
    assert_eq!(full(&m), "base-1-2-3");
    // One undo reverts ALL three edits (they collapsed into one step).
    assert!(m.undo().is_some());
    assert_eq!(full(&m), "base", "one undo reverts the whole transaction");
    // No further undo (only one transaction existed).
    assert_eq!(m.undo(), None);
}

#[test]
fn nested_transaction_inner_commit_is_noop_until_outer() {
    let mut m = EditHistory::new(openapp_text::GapBuffer::from("x"));
    m.begin_transaction();
    m.replace(BytePos(1)..BytePos(1), "a").unwrap(); // "xa"
    m.begin_transaction(); // nested
    m.replace(BytePos(2)..BytePos(2), "b").unwrap(); // "xab"
    m.commit_transaction(); // inner — no-op for undo grouping
    m.replace(BytePos(3)..BytePos(3), "c").unwrap(); // "xabc"
    m.commit_transaction(); // outer — promotes all to ONE step
    assert_eq!(full(&m), "xabc");
    // A single undo reverts the entire nested group.
    assert!(m.undo().is_some());
    assert_eq!(
        full(&m),
        "x",
        "nested transaction collapses to one undo step"
    );
    assert_eq!(m.undo(), None);
}

// =====================================================================
// is_empty() default method agrees with len()==0.
// =====================================================================

proptest! {
    #[test]
    fn prop_is_empty_agrees_with_len_string(seed in unicode_seed()) {
        let m = openapp_text::GapBuffer::from(seed.clone());
        prop_assert_eq!(
            <openapp_text::GapBuffer as TextModel>::is_empty(&m),
            seed.is_empty(),
            "is_empty must agree with the inherent String emptiness"
        );
        prop_assert_eq!(
            <openapp_text::GapBuffer as TextModel>::is_empty(&m),
            <openapp_text::GapBuffer as TextModel>::len(&m) == BytePos(0)
        );
    }

    #[test]
    fn prop_is_empty_agrees_with_len_edithistory(seed in unicode_seed()) {
        let m = EditHistory::new(openapp_text::GapBuffer::from(seed.clone()));
        prop_assert_eq!(m.is_empty(), seed.is_empty());
        prop_assert_eq!(m.is_empty(), m.len() == BytePos(0));
    }
}

#[test]
fn is_empty_transitions_with_edits() {
    let mut m = EditHistory::new(openapp_text::GapBuffer::new());
    assert!(m.is_empty());
    m.replace(BytePos(0)..BytePos(0), "x").unwrap();
    assert!(!m.is_empty());
    m.replace(BytePos(0)..BytePos(1), "").unwrap(); // clear
    assert!(m.is_empty());
}
