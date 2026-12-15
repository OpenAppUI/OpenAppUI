//! W-50.3 — `MultipleWithModifier`: bare-replace vs modifier-extend
//! [two paths by cardinality].
//!
//! Band-aid-immune observable: the two click code paths are **distinguished by
//! cardinality** read off the backing BitSet. A bare `click(2); click(5)`
//! REPLACES → `{5}`, `len()==1`; a subsequent `modifier_click(2)` EXTENDS →
//! `{5, 2}`, `len()==2`. A single-path stub (where `click` and `modifier_click`
//! do the same thing) cannot produce both `len()==1` after the second bare click
//! AND `len()==2` after the modifier click.
//!
//! RED against: a single-path stub collapsing `click` and `modifier_click`.
//!
//! Greened by: bare `click` clears + inserts (replace); `modifier_click` toggles
//! `pos` into the set (extend), `docs/MODEL_VIEW.md:246-252` mode-gating table —
//! "Bare clicks replace" (`:250`).

use openapp_model::{Selection, SelectionMode};

#[test]
fn bare_click_replaces_modifier_click_extends() {
    let mut sel = Selection::<usize>::new(SelectionMode::MultipleWithModifier);

    // Bare clicks replace (the ":250" rule).
    sel.click(2);
    sel.click(5);
    assert!(sel.contains(&5), "bare click(5) selects 5");
    assert!(
        !sel.contains(&2),
        "bare click(5) REPLACED the prior bare click(2)"
    );
    assert_eq!(sel.len(), 1, "bare-click path: cardinality 1 (replace)");

    // A modifier-click EXTENDS the set.
    sel.modifier_click(2);
    assert!(sel.contains(&5), "5 stays selected");
    assert!(
        sel.contains(&2),
        "modifier_click(2) extended the set with 2"
    );
    assert_eq!(sel.len(), 2, "modifier-click path: cardinality 2 (extend)");
}
