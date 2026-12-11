//! Kills the one mutation-spotcheck survivor: the `set_composition`
//! fresh-guard `&&` at `edit_history.rs:415`
//! (`pre_composition.is_none() && inner.composition_range().is_none()`).
//!
//! The `&&` means "snapshot only when BOTH the wrapper and the inner model
//! agree no composition is active". The `||` mutant ("snapshot if EITHER is
//! fresh") is observably wrong only in the mixed state
//! `pre_composition == None` while `composition_range == Some`, which is
//! reachable via a MALFORMED first composition range: the wrapper's bounds
//! check skips the snapshot, but it still delegates to the inner `String`
//! model, which clamps the range and marks a composition. A second
//! `set_composition` must then NOT take a late/wrong snapshot — so commit
//! pushes no undo record. The `||` mutant would push one.

use openapp_text::{BytePos, EditHistory, TextModel};

#[test]
fn malformed_first_composition_range_pushes_no_undo_record() {
    let mut h = EditHistory::new(openapp_text::GapBuffer::from("hi"));

    // Malformed first range (end 200 > len 2): the EditHistory wrapper's
    // bounds check fails so it captures NO pre-composition snapshot, but it
    // still delegates to the inner model, which clamps to an empty range at
    // the end and marks a composition. State is now the mixed
    // pre=None / composition_range=Some.
    h.set_composition(100..200, "X");

    // Second composition call in the mixed state. Under the correct `&&`
    // guard this does NOT snapshot (a composition is already in flight);
    // under the `||` mutant it would.
    h.set_composition(0..1, "Y");

    h.commit_composition();

    // Content is identical under both arms — the discriminating invariant is
    // the undo-record count, asserted below. (Sanity-check the content too.)
    let len = h.len().0;
    let content = h.text_slice(BytePos(0)..BytePos(len)).into_owned();
    assert_eq!(
        content, "hiY",
        "the composition must still commit correctly"
    );

    assert_eq!(
        h.undo_depth(),
        0,
        "a malformed-first-range composition session must push NO undo record \
         (the fresh-guard is `&&`, not `||`); got depth {}",
        h.undo_depth()
    );
}
