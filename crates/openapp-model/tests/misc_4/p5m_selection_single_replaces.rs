//! W-50.1 — `Single` replaces [BitSet membership + cardinality].
//!
//! Band-aid-immune observable: after `click(2); click(5)` in
//! [`SelectionMode::Single`], **three coupled facts** read off the backing
//! BitSet — `is_selected(5)` (the new position is in), `!is_selected(2)` (the
//! prior position is out), AND `len() == 1` (true popcount cardinality, exactly
//! one). No bool the code sets; the membership *delta* and the *count* are
//! observed together.
//!
//! RED against: a last-write-wins stub that inserts without clearing (would give
//! `len() == 2`); a hardcoded `is_selected → true` / constant-len (cannot give
//! `!is_selected(2)` AND `len() == 1` simultaneously).
//!
//! Greened by: `click` in `Single` clears `selected` then inserts the one `pos`
//! (`docs/MODEL_VIEW.md:246-252` mode-gating table) → the set is exactly `{5}`.

use openapp_model::{Selection, SelectionMode};

#[test]
fn single_click_replaces_prior_selection() {
    let mut sel = Selection::<usize>::new(SelectionMode::Single);

    sel.click(2);
    // After the first click, exactly {2}.
    assert!(sel.contains(&2), "first click selects 2");
    assert_eq!(sel.len(), 1, "first click yields cardinality 1");

    sel.click(5);
    // The second click REPLACES — {5}, not {2, 5}.
    assert!(sel.contains(&5), "second click selects 5");
    assert!(
        !sel.contains(&2),
        "Single mode replaces: 2 is no longer selected"
    );
    assert_eq!(
        sel.len(),
        1,
        "Single mode cardinality stays 1 after replace (not 2)"
    );
}
