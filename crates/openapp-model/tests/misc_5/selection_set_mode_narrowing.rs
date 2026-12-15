//! Gap `selection.rs:130-141 set_mode` (0 tests) — the four narrowing arms plus
//! the `clear`/`anchor`-reset/`mode`-write side effects.
//!
//! `set_mode` (`crates/openapp-model/src/selection.rs:130`) decides whether the
//! new mode *narrows* below the live cardinality and, if so, clears the BitSet
//! AND resets the anchor before writing the new mode:
//!
//! ```ignore
//! let narrows = match mode {
//!     None => true,
//!     Single => self.len() > 1,
//!     Multiple | MultipleWithModifier => false,
//! };
//! if narrows { self.selected.clear(); self.anchor = None; }
//! self.mode = mode;
//! ```
//!
//! Band-aid-immune observables (all read off the backing BitSet popcount + the
//! stored anchor + a subsequent mode-gated transition that proves `self.mode`
//! was actually written):
//!
//! - Multiple `{2,5,7}` → `set_mode(None)`: `len()==0`, `anchor()==None`.
//! - Multiple `{2,5,7}` → `set_mode(Single)` (len 3 > 1, narrows):
//!   `len()==0`, `anchor()==None`.
//! - Single single click → `set_mode(Single)` (len 1, does NOT narrow):
//!   selection preserved, `len()==1`, `anchor()` preserved.
//! - Multiple `{2,5}` → `set_mode(Multiple)` / `set_mode(MultipleWithModifier)`
//!   (never narrows): selection preserved.
//!
//! Kills: `len > 1` flipped to `true` (would clear the non-narrowing Single
//! case) or `false` (would NOT clear the narrowing Single case); deletion of the
//! `self.selected.clear()`, the `self.anchor = None`, or the `self.mode = mode`
//! write.

use openapp_model::{Selection, SelectionMode};

/// Narrowing into `None` clears the set AND the anchor.
#[test]
fn set_mode_none_narrows_clears_set_and_anchor() {
    let mut sel = Selection::<usize>::new(SelectionMode::Multiple);
    sel.click(2);
    sel.click(5);
    sel.click(7);
    assert_eq!(sel.len(), 3, "precondition: {{2,5,7}} selected");
    assert_eq!(
        sel.anchor().copied(),
        Some(7),
        "precondition: anchor at last click 7"
    );

    sel.set_mode(SelectionMode::None);

    assert_eq!(sel.len(), 0, "None narrows: BitSet cleared to empty");
    assert!(!sel.contains(&2) && !sel.contains(&5) && !sel.contains(&7));
    assert_eq!(
        sel.anchor().copied(),
        None,
        "None narrows: anchor reset to None"
    );
}

/// Narrowing into `Single` while `len() > 1` clears the set AND the anchor —
/// this is the arm that the `len() > 1` predicate gates.
#[test]
fn set_mode_single_narrows_when_len_gt_one() {
    let mut sel = Selection::<usize>::new(SelectionMode::Multiple);
    sel.click(2);
    sel.click(5);
    sel.click(7);
    assert_eq!(sel.len(), 3);

    sel.set_mode(SelectionMode::Single);

    assert_eq!(
        sel.len(),
        0,
        "Single while len>1 narrows: BitSet cleared (len was 3 > 1)"
    );
    assert_eq!(
        sel.anchor().copied(),
        None,
        "narrowing Single resets anchor"
    );

    // Prove `self.mode` was actually written to Single: a subsequent click must
    // REPLACE (Single semantics), never toggle/extend.
    sel.click(4);
    sel.click(9);
    assert!(
        sel.contains(&9) && !sel.contains(&4),
        "mode is now Single: click replaces"
    );
    assert_eq!(sel.len(), 1, "Single mode active after set_mode");
}

/// Switching to `Single` while `len() <= 1` does NOT narrow — selection and
/// anchor are preserved. This is the `false` side of the `len() > 1` predicate.
#[test]
fn set_mode_single_preserves_when_len_le_one() {
    let mut sel = Selection::<usize>::new(SelectionMode::Single);
    sel.click(4);
    assert_eq!(sel.len(), 1);
    assert_eq!(sel.anchor().copied(), Some(4));

    // Re-asserting Single while exactly one is selected must NOT clear.
    sel.set_mode(SelectionMode::Single);

    assert!(
        sel.contains(&4),
        "len<=1: Single does not narrow, 4 preserved"
    );
    assert_eq!(
        sel.len(),
        1,
        "selection preserved across non-narrowing set_mode"
    );
    assert_eq!(
        sel.anchor().copied(),
        Some(4),
        "anchor preserved (set_mode did not reset it)"
    );
}

/// An empty selection (`len() == 0`) into `Single` does NOT narrow (0 is not
/// > 1): nothing to clear, anchor stays None, and the mode IS written.
#[test]
fn set_mode_single_on_empty_does_not_narrow() {
    let mut sel = Selection::<usize>::new(SelectionMode::Multiple);
    assert_eq!(sel.len(), 0);

    sel.set_mode(SelectionMode::Single);

    // Mode written: a click now replaces (Single), confirming `self.mode = mode`.
    sel.click(3);
    sel.click(8);
    assert!(sel.contains(&8) && !sel.contains(&3));
    assert_eq!(sel.len(), 1, "Single mode active after set_mode on empty");
}

/// Switching to `Multiple` never narrows — even a large multi-item selection is
/// preserved. Kills `len > 1 -> true` (which would wrongly clear here too) and
/// proves the `Multiple => false` arm.
#[test]
fn set_mode_multiple_never_narrows() {
    let mut sel = Selection::<usize>::new(SelectionMode::Multiple);
    sel.click(2);
    sel.click(5);
    assert_eq!(sel.len(), 2);

    sel.set_mode(SelectionMode::Multiple);

    assert!(
        sel.contains(&2) && sel.contains(&5),
        "Multiple preserves the set"
    );
    assert_eq!(
        sel.len(),
        2,
        "Multiple never narrows: cardinality preserved"
    );
    assert_eq!(
        sel.anchor().copied(),
        Some(5),
        "anchor preserved across non-narrowing set_mode"
    );
}

/// Switching to `MultipleWithModifier` never narrows either — the other half of
/// the `Multiple | MultipleWithModifier => false` arm.
#[test]
fn set_mode_multiple_with_modifier_never_narrows() {
    let mut sel = Selection::<usize>::new(SelectionMode::Multiple);
    sel.click(2);
    sel.click(5);
    sel.click(7);
    assert_eq!(sel.len(), 3);

    sel.set_mode(SelectionMode::MultipleWithModifier);

    assert!(
        sel.contains(&2) && sel.contains(&5) && sel.contains(&7),
        "MultipleWithModifier preserves the full set"
    );
    assert_eq!(sel.len(), 3, "MultipleWithModifier never narrows");
    assert_eq!(sel.anchor().copied(), Some(7), "anchor preserved");
}
