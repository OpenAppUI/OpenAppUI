//! Phase 3.1 P3.1.5 / SA64 closure — [`EditHistory`] caret-snapshot
//! invariants (D4 hard-binding witness).
//!
//! The card's "Test names verbatim" section (P3.1.5 spec) lists 4
//! tests in this file. Each pins one corner of the D4 checkpoint
//! model:
//!
//! - `edit_history_replace_records_caret_before_and_after` — every
//!   transaction recorded via [`EditHistory::replace_with_caret`]
//!   carries the canonical caret_before + caret_after pair.
//! - `edit_history_undo_returns_caret_before_of_popped_transaction` —
//!   `undo()` returns the popped transaction's `caret_before`.
//! - `edit_history_redo_returns_caret_after_of_popped_transaction` —
//!   `redo()` returns the popped redo-stack transaction's `caret_after`.
//! - `edit_history_property_typing_undo_redo_restores_caret_to_checkpointed_position`
//!   — random typing + undo + redo sequences maintain the
//!   (model, caret) invariant at every step (proptest, 256 cases).
//!
//! **Cross-references:**
//! - `docs/build/questions.md` SA89 (P3.1.5 SA-ledger entry)
//! - `docs/build/phase3.1/INDEX.md` D4 hard-binding
//! - `docs/build/phase3.1/p3-1-5-edit-history-caret-ownership.md`
//!   §"Test names verbatim" (this file's binding source)

#![forbid(unsafe_code)]

use openapp_text::{BytePos, CaretPos, EditHistory, TextModel, UndoableTextModel};
use proptest::prelude::*;

// ───────────────────────────────────────────────────────────────────────
// Unit invariants
// ───────────────────────────────────────────────────────────────────────

/// **Unit 1.** Every `replace_with_caret` records both the caller's
/// `caret_before` AND the canonical `caret_after` derived from the
/// post-edit model state. The witness: drive two replaces with
/// different caret-befores, then undo each one and verify the
/// returned [`CaretPos`] matches what the caller passed in.
#[test]
fn edit_history_replace_records_caret_before_and_after() {
    let mut h = EditHistory::new(openapp_text::GapBuffer::from("hello"));

    // First replace: caret_before = 1 (pre-edit position immediately
    // before the 'h' that becomes 'H'). Post-edit caret = 1 (USV
    // count at byte offset 1 of "Hello").
    let (end1, caret_after1) = h
        .replace_with_caret(BytePos(0)..BytePos(1), "H", CaretPos(1))
        .expect("replace_with_caret #1");
    assert_eq!(end1, BytePos(1));
    assert_eq!(caret_after1, CaretPos(1));
    assert_eq!(h.inner(), "Hello");

    // Second replace: caret_before = 3 (pre-edit position before
    // double-replacing 'l' with 'L'). Post-edit caret = 4 (USV count
    // at byte offset 4 of "HeLLo").
    let (end2, caret_after2) = h
        .replace_with_caret(BytePos(2)..BytePos(4), "LL", CaretPos(3))
        .expect("replace_with_caret #2");
    assert_eq!(end2, BytePos(4));
    assert_eq!(caret_after2, CaretPos(4));
    assert_eq!(h.inner(), "HeLLo");

    // Undo #2 — caret_before for the popped transaction was 3.
    let popped_caret = h.undo().expect("undo #2");
    assert_eq!(
        popped_caret,
        CaretPos(3),
        "undo MUST return the popped transaction's caret_before"
    );
    assert_eq!(h.inner(), "Hello");

    // Undo #1 — caret_before for that transaction was 1.
    let popped_caret = h.undo().expect("undo #1");
    assert_eq!(popped_caret, CaretPos(1));
    assert_eq!(h.inner(), "hello");
}

/// **Unit 1b — multibyte units witness (D2/D4 boundary).**
///
/// The ASCII case above cannot observe the BytePos-vs-CaretPos units
/// distinction: for pure ASCII, USV count == byte count, so the
/// canonical `byte_to_caret_pos(new_end)` and a units-conflating
/// `CaretPos(new_end.0)` produce identical values. This witness drives
/// content where the byte offset strictly exceeds the USV count, so
/// the conflation at `edit_history.rs:333` becomes observable.
///
/// `"héllo"` is 6 bytes / 5 USVs (`é` = U+00E9 = 2 UTF-8 bytes). An
/// append at `BytePos(6)..BytePos(6)` of `"!"` lands `new_end` at
/// `BytePos(7)`, but the post-edit `"héllo!"` is 7 bytes / 6 USVs. The
/// recorded `caret_after` MUST be the USV count `CaretPos(6)` — NOT the
/// byte offset `CaretPos(7)`. Under the units-conflation perturbation
/// (`CaretPos(new_end.0)`), `caret_after` would be `CaretPos(7)` and
/// this assertion FAILS.
#[test]
fn edit_history_replace_records_caret_after_in_usv_units_not_bytes() {
    let mut h = EditHistory::new(openapp_text::GapBuffer::from("héllo"));
    // Sanity: byte length 6, USV count 5. Use fully-qualified
    // `TextModel::len` — the inherent `String::len` (→ usize) shadows
    // the trait method (→ BytePos).
    assert_eq!(TextModel::len(h.inner()), BytePos(6));
    assert_eq!(h.inner().byte_to_caret_pos(BytePos(6)), CaretPos(5));

    // Append "!" at the end (byte 6). `caret_before` is the USV count
    // at the pre-edit end (5).
    let (end, caret_after) = h
        .replace_with_caret(BytePos(6)..BytePos(6), "!", CaretPos(5))
        .expect("replace_with_caret append");

    // The returned byte end is the post-edit byte offset (7).
    assert_eq!(end, BytePos(7), "byte end is the post-edit byte offset");
    assert_eq!(h.inner(), "héllo!");

    // The recorded `caret_after` is the USV COUNT at that byte offset
    // (6), computed via `byte_to_caret_pos(new_end)` — NOT the raw byte
    // offset `7` reinterpreted as a USV count.
    assert_eq!(
        caret_after,
        CaretPos(6),
        "caret_after MUST be the USV count (6) at the post-edit byte \
         offset, NOT the byte offset (7) masquerading as a USV count \
         (D2/D4 units boundary)"
    );
    assert_ne!(
        caret_after,
        CaretPos(end.0),
        "for multibyte content the byte offset and USV count diverge; \
         caret_after must be the USV count, not BytePos.0 reinterpreted"
    );
}

/// **Unit 2.** `undo()` returns `Some(caret_before)` of the popped
/// transaction; `None` when the undo stack is empty.
#[test]
fn edit_history_undo_returns_caret_before_of_popped_transaction() {
    let mut h = EditHistory::new(openapp_text::GapBuffer::new());

    // Empty stack — undo returns None.
    assert!(h.undo().is_none(), "undo on empty stack must return None");

    // Push a single transaction with a known caret_before.
    let _ = h
        .replace_with_caret(BytePos(0)..BytePos(0), "x", CaretPos(0))
        .expect("replace");
    assert_eq!(h.inner(), "x");

    // Undo pops the transaction; return value is the recorded
    // caret_before (0).
    let popped = h.undo();
    assert_eq!(
        popped,
        Some(CaretPos(0)),
        "undo MUST return Some(caret_before) for the popped transaction"
    );
    assert_eq!(h.inner(), "");

    // Stack now empty — second undo returns None.
    assert!(h.undo().is_none());
}

/// **Unit 3.** `redo()` returns `Some(caret_after)` of the popped
/// redo-stack transaction; `None` when the redo stack is empty.
#[test]
fn edit_history_redo_returns_caret_after_of_popped_transaction() {
    let mut h = EditHistory::new(openapp_text::GapBuffer::new());

    // Empty stack — redo returns None.
    assert!(h.redo().is_none());

    // Push + undo to populate the redo stack.
    let (_end, caret_after) = h
        .replace_with_caret(BytePos(0)..BytePos(0), "ab", CaretPos(0))
        .expect("replace");
    assert_eq!(caret_after, CaretPos(2)); // post-edit USV count
    assert_eq!(h.inner(), "ab");

    let popped_undo = h.undo();
    assert_eq!(popped_undo, Some(CaretPos(0))); // caret_before
    assert_eq!(h.inner(), "");
    assert_eq!(h.redo_depth(), 1);

    // Redo restores the transaction; return value is the
    // recorded caret_after (2).
    let popped_redo = h.redo();
    assert_eq!(
        popped_redo,
        Some(CaretPos(2)),
        "redo MUST return Some(caret_after) for the popped \
         redo-stack transaction"
    );
    assert_eq!(h.inner(), "ab");
    assert_eq!(h.undo_depth(), 1);
    assert_eq!(h.redo_depth(), 0);
}

// ───────────────────────────────────────────────────────────────────────
// Property invariant
// ───────────────────────────────────────────────────────────────────────

/// Action grammar driving the property test below. Each random
/// sequence interleaves typing keystrokes with undo / redo events;
/// the property assertion verifies the (model_state, caret_position)
/// pair tracks the manually-maintained snapshot stack at every step.
#[derive(Clone, Debug)]
enum Action {
    /// Type a single char at the current caret position (insert +
    /// advance caret to post-insert position). The char range includes
    /// multibyte USVs so byte advance != USV advance — this is what
    /// makes the BytePos/CaretPos units boundary observable.
    Type(char),
    Undo,
    Redo,
}

fn action_strategy() -> impl Strategy<Value = Action> {
    // Mix ASCII with multibyte USVs of varying UTF-8 widths so the
    // recorded caret_after (a USV count) diverges from the byte offset:
    //   'é' = U+00E9  → 2 bytes
    //   '中' = U+4E2D → 3 bytes
    //   '🦀' = U+1F980 → 4 bytes
    let typed_char = prop_oneof![
        proptest::char::range('a', 'z'),
        Just('é'),
        Just('中'),
        Just('🦀'),
    ];
    prop_oneof![
        // Bias toward typing (most realistic load mix) — 5:1:1.
        5 => typed_char.prop_map(Action::Type),
        1 => Just(Action::Undo),
        1 => Just(Action::Redo),
    ]
}

proptest! {
    /// **Property — the v0.1.0 round-trip invariant.** For any random
    /// sequence of typing / undo / redo events, the
    /// (model_inner, current_caret) pair after each event MUST equal
    /// the corresponding entry in a manually-maintained snapshot
    /// stack. This is the load-bearing pin for the D4 checkpoint
    /// model: `replace_with_caret` records the per-transaction
    /// checkpoint accurately, `undo()` returns the right
    /// caret_before, `redo()` returns the right caret_after.
    ///
    /// Caret semantics in the test: caller maintains
    /// `current_caret: CaretPos` (a USV count) and passes it as
    /// `caret_before` on every type action; the returned `caret_after`
    /// becomes `current_caret` for the next event. Because the grammar
    /// includes multibyte USVs, USV count != byte count, so the insert
    /// BYTE position is derived from the model's own USV→byte map
    /// (`TextModel::caret_pos_to_byte`) — NOT by reinterpreting
    /// `current_caret.0` as a byte offset. This is what makes the
    /// D2/D4 BytePos-vs-CaretPos units boundary observable: if the
    /// recorded `caret_after` were a byte offset masquerading as a USV
    /// count, the post-undo `prop_assert_eq!(current_caret, …)` would
    /// diverge.
    #[test]
    fn edit_history_property_typing_undo_redo_restores_caret_to_checkpointed_position(
        actions in prop::collection::vec(action_strategy(), 1..50)
    ) {
        let mut history = EditHistory::new(openapp_text::GapBuffer::new());
        // Snapshot stack: (post-event model, post-event caret). The
        // first entry is the initial state pre-any-action. Push on
        // type; pop on undo; re-derive on redo via a parallel
        // `redo_snapshots` stack.
        let mut undo_snapshots: Vec<(String, CaretPos)> =
            vec![(String::new(), CaretPos(0))];
        let mut redo_snapshots: Vec<(String, CaretPos)> = Vec::new();
        let mut current_caret = CaretPos(0);

        for action in &actions {
            match action {
                Action::Type(c) => {
                    let mut buf = [0u8; 4];
                    let s: &str = c.encode_utf8(&mut buf);
                    // Derive the insert BYTE position from the model's
                    // own USV→byte map. With multibyte content,
                    // `current_caret.0` (a USV count) is NOT a byte
                    // offset, so reinterpreting it would land mid- or
                    // off-codepoint. `caret_pos_to_byte` is the
                    // documented D3 conversion (TextModel owns it).
                    let pos = history.inner().caret_pos_to_byte(current_caret);
                    let result = history
                        .replace_with_caret(pos..pos, s, current_caret);
                    prop_assert!(
                        result.is_ok(),
                        "replace_with_caret unexpectedly failed: {result:?}"
                    );
                    let (_, new_caret) = result.unwrap();
                    current_caret = new_caret;
                    undo_snapshots.push((history.inner().to_string(), current_caret));
                    // Standard undo semantics: any new edit clears
                    // the redo stack.
                    redo_snapshots.clear();
                }
                Action::Undo => {
                    let restored = history.undo();
                    if undo_snapshots.len() <= 1 {
                        // Nothing to undo — undo stack empty.
                        prop_assert!(
                            restored.is_none(),
                            "undo on empty stack must return None"
                        );
                    } else {
                        // Stash the snapshot popped from undo before
                        // popping our own stack — that becomes the
                        // redo-stack entry.
                        let popped_post = undo_snapshots.pop().unwrap();
                        redo_snapshots.push(popped_post);
                        let prior_state = undo_snapshots.last().unwrap();
                        prop_assert!(
                            restored.is_some(),
                            "undo with non-empty stack must return Some"
                        );
                        current_caret = restored.unwrap();
                        prop_assert_eq!(
                            current_caret,
                            prior_state.1,
                            "undo MUST return the caret_before of the \
                             popped transaction, which equals the \
                             current_caret captured at the snapshot \
                             prior to that transaction's apply"
                        );
                        prop_assert_eq!(
                            history.inner(),
                            &prior_state.0,
                            "post-undo model MUST equal the snapshot \
                             prior to the popped transaction"
                        );
                    }
                }
                Action::Redo => {
                    let restored = history.redo();
                    if redo_snapshots.is_empty() {
                        prop_assert!(
                            restored.is_none(),
                            "redo on empty stack must return None"
                        );
                    } else {
                        let redone = redo_snapshots.pop().unwrap();
                        undo_snapshots.push(redone.clone());
                        prop_assert!(
                            restored.is_some(),
                            "redo with non-empty stack must return Some"
                        );
                        current_caret = restored.unwrap();
                        prop_assert_eq!(
                            current_caret,
                            redone.1,
                            "redo MUST return the caret_after of the \
                             popped redo-stack transaction"
                        );
                        prop_assert_eq!(
                            history.inner(),
                            &redone.0,
                            "post-redo model MUST equal the snapshot \
                             captured at original commit time"
                        );
                    }
                }
            }
        }
    }
}
