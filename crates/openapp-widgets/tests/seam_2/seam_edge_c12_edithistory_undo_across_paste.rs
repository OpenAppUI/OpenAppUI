//! **P1.10.4 / SA58 — C12 boundary test:** EditHistory undo across
//! paste (compound-operation atomicity).
//!
//! **Producer:** three sequential
//! [`openapp_text::TextModel::replace`] calls against an
//! [`openapp_text::EditHistory<openapp_text::GapBuffer>`], simulating the canonical
//! "type 'ab' → paste 'cdef' → type 'g'" sequence. Each replace pushes
//! a one-Edit Transaction onto the undo stack (one undoable step per
//! distinct call, including the multi-char paste — atomicity holds
//! because the paste path issues exactly ONE `replace(range, "cdef")`
//! call rather than N per-character calls).
//!
//! **Consumer:** [`openapp_text::UndoableTextModel::undo`] at
//! `edit_history.rs:339-374`.
//!
//! **Post-condition observable (the contract this test PINS).**
//! After the sequence type "ab" / paste "cdef" / type "g":
//!   1. Initial state: text = `"abcdefg"`, undo_depth = 3.
//!   2. First undo: text = `"abcdef"` (the "g" insertion reversed
//!      atomically — one undo step, not three).
//!   3. Second undo: text = `"ab"` (the paste reversed atomically —
//!      one undo step removes all 4 pasted characters).
//!   4. Third undo: text = `""` (the "ab" insertion reversed
//!      atomically — one undo step removes both characters).
//!   5. Fourth undo: returns `false` (stack empty); text stays `""`.
//!
//! # The defect this seam guards against (SA58 / C12 framing)
//!
//! Phase 1.10 INDEX P1.10.4 (lines 463-468) frames the contract:
//! "Type 'ab'; paste 'cdef'; type 'g'; undo; assert current state is
//! 'abcdef' (one atomic undo step removes 'g'); undo; assert current
//! state is 'ab' (one atomic undo step removes the pasted 'cdef');
//! undo; assert current state is '' (one atomic undo step removes
//! typed 'ab')."
//!
//! The load-bearing invariant: **multi-character `replace` calls are
//! ATOMIC undo steps**. A regression that split a paste into
//! per-character undo entries would silently produce 4-step
//! undo-flows for a single paste — surface as user-visible
//! "I pressed Cmd+Z once and only one character disappeared from
//! my paste."
//!
//! The text-field-side paste path at
//! `crates/openapp-widgets/src/text_field.rs:1157-1172` (`do_paste`)
//! is also part of the atomicity contract — it issues a single
//! `model.replace(len..len, &text)` call rather than per-character
//! `replace`s. The TextField-side seam is exercised by SA23 keyboard-
//! shortcut tests; this card extends coverage at the EditHistory
//! seam directly (defense-in-depth).
//!
//! # Note on TextField-side "type 'ab'" semantics
//!
//! When driving from the public TextField surface via
//! `UiEvent::TextInput { text: "ab".into() }`, the text-field handler
//! at `text_field.rs::handle_text_input` issues a single
//! `model.replace(len..len, "ab")` — atomic. When driven by
//! per-character TextInput events from a real keyboard, two distinct
//! `replace` calls fire (one per character) — non-atomic. v0.1 does
//! NOT ship typing-coalescing; the atomicity scope is determined by
//! the call site. C12 exercises the EditHistory seam directly with
//! multi-character `replace` arguments, pinning the seam-level
//! atomicity contract.

#![forbid(unsafe_code)]

use openapp_text::{BytePos, EditHistory, TextModel, UndoableTextModel};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

fn read_text(model: &EditHistory<openapp_text::GapBuffer>) -> String {
    // **Phase 3.1 D2 BINDING.** `text_slice` takes `Range<BytePos>`.
    let len = model.len();
    model.text_slice(BytePos(0)..len).into_owned()
}

/// **C12 — undo across paste preserves single-step atomicity.**
#[test]
fn seam_edge_c12_edithistory_undo_across_paste_atomicity() {
    on_main(|| {
        // **Phase 3.1 D2 BINDING.** `replace` takes `Range<BytePos>`.
        let mut model = EditHistory::new(openapp_text::GapBuffer::new());
        // (1) Type "ab" — single replace, one Transaction.
        model
            .replace(BytePos(0)..BytePos(0), "ab")
            .expect("replace 'ab'");
        assert_eq!(read_text(&model), "ab");
        assert_eq!(model.undo_depth(), 1);

        // (2) Paste "cdef" — single replace, one Transaction. The
        // production-path paste in text_field.rs::do_paste issues
        // exactly this shape: `model.replace(len..len, &text)`.
        model
            .replace(BytePos(2)..BytePos(2), "cdef")
            .expect("paste 'cdef'");
        assert_eq!(read_text(&model), "abcdef");
        assert_eq!(model.undo_depth(), 2);

        // (3) Type "g" — single replace, one Transaction.
        model
            .replace(BytePos(6)..BytePos(6), "g")
            .expect("replace 'g'");
        assert_eq!(read_text(&model), "abcdefg");
        assert_eq!(model.undo_depth(), 3);

        // (4) First undo — removes "g" atomically. Per the card's
        // contract, ONE undo step removes the "g" insertion.
        assert!(model.undo().is_some(), "first undo must succeed");
        assert_eq!(
            read_text(&model),
            "abcdef",
            "C12 contract step 1: first undo MUST atomically remove \
             the 'g' insertion. Got {:?}.",
            read_text(&model)
        );

        // (5) Second undo — removes "cdef" atomically (the paste is
        // ONE undo step, NOT 4 per-character steps).
        assert!(model.undo().is_some(), "second undo must succeed");
        assert_eq!(
            read_text(&model),
            "ab",
            "C12 contract step 2 (load-bearing atomicity pin): \
             second undo MUST atomically remove the entire 'cdef' \
             paste in one step. A regression that split the paste \
             into per-character undo entries would surface as text \
             {:?} (some characters remaining).",
            read_text(&model)
        );

        // (6) Third undo — removes "ab" atomically.
        assert!(model.undo().is_some(), "third undo must succeed");
        assert_eq!(
            read_text(&model),
            "",
            "C12 contract step 3: third undo MUST atomically remove \
             the 'ab' insertion. Got {:?}.",
            read_text(&model)
        );

        // (7) Fourth undo — stack now empty.
        assert!(
            model.undo().is_none(),
            "C12 contract step 4: undo on an empty stack must return \
             false."
        );
        assert_eq!(read_text(&model), "");
    });
}

/// **C12 sub-test 2 — explicit-transaction atomicity across nested
/// edits.** A user-side `begin_transaction` / commit pair MUST
/// collapse N inner edits into ONE undo step (the
/// [`openapp_text::UndoableTextModel`] contract per
/// `crates/openapp-text/src/model.rs:133-142`). This sub-test pins
/// the explicit-transaction shape, complementing the implicit
/// per-replace shape exercised by sub-test 1.
#[test]
fn seam_edge_c12_explicit_transaction_collapses_multi_edit_atomicity() {
    on_main(|| {
        // **Phase 3.1 D2 BINDING.** `replace` takes `Range<BytePos>`.
        let mut model = EditHistory::new(openapp_text::GapBuffer::new());
        // Explicit transaction wrapping 3 edits.
        model.begin_transaction();
        model
            .replace(BytePos(0)..BytePos(0), "x")
            .expect("inner replace 1");
        model
            .replace(BytePos(1)..BytePos(1), "y")
            .expect("inner replace 2");
        model
            .replace(BytePos(2)..BytePos(2), "z")
            .expect("inner replace 3");
        model.commit_transaction();

        assert_eq!(read_text(&model), "xyz");
        assert_eq!(
            model.undo_depth(),
            1,
            "C12 sub-test 2: explicit transaction wrapping 3 edits \
             MUST produce 1 undo step. Got undo_depth = {}.",
            model.undo_depth()
        );

        // One undo removes all 3 edits atomically.
        assert!(model.undo().is_some(), "undo must succeed");
        assert_eq!(
            read_text(&model),
            "",
            "C12 sub-test 2: single undo MUST atomically revert all \
             3 explicit-transaction edits. Got {:?}.",
            read_text(&model)
        );
    });
}
