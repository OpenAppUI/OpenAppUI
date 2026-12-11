//! **P1.10.4 / SA58 — C11 boundary test:** EditHistory undo OF undo
//! (redo path).
//!
//! **Producer:** three sequential
//! [`openapp_text::UndoableTextModel`] / `TextModel::replace` calls
//! against an [`openapp_text::EditHistory<openapp_text::GapBuffer>`] (typing "a", "b",
//! "c" one keystroke at a time — the canonical
//! `replace(len..len, "x")` append pattern from
//! `crates/openapp-widgets/src/text_field.rs::handle_text_input` line
//! 1014-1023). Each implicit replace pushes a one-Edit Transaction
//! onto the undo stack per `EditHistory::push_edit` at
//! `edit_history.rs:151-165`.
//!
//! **Consumer:** [`openapp_text::UndoableTextModel::undo`] +
//! [`openapp_text::UndoableTextModel::redo`] at
//! `edit_history.rs:339-399`.
//!
//! **Post-condition observable (the contract this test PINS).**
//! After typing "abc" + undo + undo:
//!   1. `model.undo_depth() == 1` (one Transaction remains).
//!   2. `model.redo_depth() == 2` (two reverse-transactions queued).
//!   3. `model.text_slice(0..len)` reads `"a"` (only the first
//!      keystroke remains applied).
//!
//! Then `redo; redo`:
//!   4. `model.undo_depth() == 3` (restored).
//!   5. `model.redo_depth() == 0`.
//!   6. `model.text_slice(0..len)` reads `"abc"` (full re-application).
//!
//! # The defect this seam guards against (SA58 / C11 framing)
//!
//! Phase 1.10 INDEX P1.10.4 (lines 460-462) frames the contract:
//! "Type 'abc'; undo; undo; assert `redo_stack.len() == 2`; redo;
//! redo; assert model matches post-'abc'."
//!
//! The card's contract is the redo-path correctness: every undo MUST
//! push exactly one entry onto the redo stack; every redo MUST pop
//! exactly one entry from the redo stack and re-apply the
//! corresponding forward edit. A regression that (a) silently merged
//! multiple undo entries into one redo entry, or (b) failed to
//! preserve the redo stack across a series of undos, would silently
//! break user-visible undo-then-redo flows.
//!
//! Pre-P1.10.4 there were unit tests for `redo_reapplies_undone_replace`
//! at `edit_history.rs:430` (single-undo + single-redo) and
//! `redo_returns_false_when_stack_empty` at line 447 (empty-stack
//! redo). C11 extends coverage to the MULTI-step undo-of-undo
//! (redo path) shape, which the unit tests don't pin.

#![forbid(unsafe_code)]

use std::ops::Range;

use openapp_text::{EditHistory, TextModel, UndoableTextModel};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

fn read_text(model: &EditHistory<openapp_text::GapBuffer>) -> String {
    // **Phase 3.1 D2 BINDING.** `model.len()` returns `BytePos`;
    // `text_slice` takes `Range<BytePos>`.
    let len = model.len();
    model.text_slice(openapp_text::BytePos(0)..len).into_owned()
}

/// **C11 — type "abc"; undo; undo; assert redo_stack.len() == 2;
/// redo; redo; assert model = "abc".** Pins the redo-path
/// correctness across multi-step undo-of-undo.
#[test]
fn seam_edge_c11_edithistory_undo_of_undo_redo_path() {
    on_main(|| {
        let mut model = EditHistory::new(openapp_text::GapBuffer::new());

        // Type "a", "b", "c" one keystroke at a time.
        // **Phase 3.1 D2 BINDING.** `TextModel::replace` takes
        // `Range<BytePos>` post-Phase-3.1.
        use openapp_text::BytePos;
        let _: Range<usize> = 0..0;
        model
            .replace(BytePos(0)..BytePos(0), "a")
            .expect("replace a");
        model
            .replace(BytePos(1)..BytePos(1), "b")
            .expect("replace b");
        model
            .replace(BytePos(2)..BytePos(2), "c")
            .expect("replace c");
        assert_eq!(read_text(&model), "abc");
        assert_eq!(
            model.undo_depth(),
            3,
            "C11 pre-undo: three replace() calls produce three \
             implicit one-Edit Transactions on the undo stack. Got \
             undo_depth = {}.",
            model.undo_depth()
        );
        assert_eq!(
            model.redo_depth(),
            0,
            "C11 pre-undo: redo stack starts empty. Got redo_depth = {}.",
            model.redo_depth()
        );

        // Undo twice.
        assert!(model.undo().is_some(), "first undo must succeed");
        assert!(model.undo().is_some(), "second undo must succeed");
        // Post-state: undo_stack has 1 Transaction; redo_stack has 2.
        assert_eq!(
            model.undo_depth(),
            1,
            "C11 post-undo×2: one undoable Transaction remains. Got \
             undo_depth = {}.",
            model.undo_depth()
        );
        assert_eq!(
            model.redo_depth(),
            2,
            "C11 contract: post-undo×2, redo_depth MUST == 2 (one \
             redo entry per undo). Got redo_depth = {}. Per P1.10.4 \
             INDEX lines 460-462.",
            model.redo_depth()
        );
        assert_eq!(
            read_text(&model),
            "a",
            "C11 post-undo×2: only the first replace remains applied. \
             Got {:?}.",
            read_text(&model)
        );

        // Redo twice. Each redo pops one entry from redo_stack and
        // pushes one onto undo_stack.
        assert!(model.redo().is_some(), "first redo must succeed");
        assert!(model.redo().is_some(), "second redo must succeed");
        assert_eq!(
            model.undo_depth(),
            3,
            "C11 post-redo×2: undo_depth restored to 3. Got {}.",
            model.undo_depth()
        );
        assert_eq!(
            model.redo_depth(),
            0,
            "C11 post-redo×2: redo_depth drained to 0. Got {}.",
            model.redo_depth()
        );
        assert_eq!(
            read_text(&model),
            "abc",
            "C11 post-redo×2: model reads \"abc\" (full \
             re-application). Got {:?}.",
            read_text(&model)
        );
    });
}

/// **C11 sub-test 2 — redo on empty redo stack returns false.** Pins
/// the no-op shape per `edit_history.rs:376-380` (`pop()` returns
/// `None` → `redo()` returns `false`).
#[test]
fn seam_edge_c11_redo_on_empty_stack_returns_false() {
    on_main(|| {
        let mut model = EditHistory::new(openapp_text::GapBuffer::new());
        // No edits, no undos — redo stack is empty.
        assert!(
            model.redo().is_none(),
            "C11 sub-test 2: redo() on empty redo stack must return \
             false (no-op)."
        );
        // After a single edit + undo: redo stack has 1; one redo
        // succeeds; second redo returns false.
        // **Phase 3.1 D2 BINDING.** `replace` takes `Range<BytePos>`.
        model
            .replace(openapp_text::BytePos(0)..openapp_text::BytePos(0), "x")
            .expect("replace x");
        assert!(model.undo().is_some(), "undo must succeed");
        assert_eq!(model.redo_depth(), 1);
        assert!(model.redo().is_some(), "first redo must succeed");
        assert_eq!(model.redo_depth(), 0);
        assert!(
            model.redo().is_none(),
            "C11 sub-test 2: second redo (stack now empty) must \
             return false."
        );
    });
}

/// **C11 sub-test 3 — a fresh edit after undo clears the redo
/// stack.** Pins the standard undo semantics: branching past an
/// undo abandons the redo lineage. Per `edit_history.rs:163-164`
/// `push_edit` calls `redo_stack.clear()` on every implicit edit.
#[test]
fn seam_edge_c11_fresh_edit_after_undo_clears_redo_stack() {
    on_main(|| {
        // **Phase 3.1 D2 BINDING.** `replace` takes `Range<BytePos>`.
        use openapp_text::BytePos;
        let mut model = EditHistory::new(openapp_text::GapBuffer::new());
        model
            .replace(BytePos(0)..BytePos(0), "x")
            .expect("replace x");
        assert!(model.undo().is_some(), "undo must succeed");
        assert_eq!(model.redo_depth(), 1);
        // Fresh edit branches the lineage; redo stack drops.
        model
            .replace(BytePos(0)..BytePos(0), "y")
            .expect("replace y");
        assert_eq!(
            model.redo_depth(),
            0,
            "C11 sub-test 3: a new edit after undo MUST clear the \
             redo stack (standard undo-redo semantics). Got \
             redo_depth = {}.",
            model.redo_depth()
        );
    });
}
