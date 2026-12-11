//! W-50.2 — `Multiple` toggles [running cardinality across four ops].
//!
//! Band-aid-immune observable: the **running cardinality across four
//! operations** read off the backing BitSet popcount — `click(2)` → `len()==1`;
//! `click(5)` → `len()==2`; `click(2)` (toggle off) → `{5}`, `len()==1`;
//! `click(5)` (toggle off) → `len()==0`. A constant or last-write-wins stub
//! cannot trace this trajectory.
//!
//! RED against: a constant-len stub; last-write-wins (never reaches
//! `len() == 2`); insert-only (never decrements on the toggle-off).
//!
//! Greened by: `click` in `Multiple` toggles membership (contains → remove, else
//! insert), `docs/MODEL_VIEW.md:246-252` mode-gating table.

use openapp_model::{Selection, SelectionMode};

#[test]
fn multiple_click_toggles_membership_across_four_ops() {
    let mut sel = Selection::<usize>::new(SelectionMode::Multiple);

    sel.click(2);
    assert!(sel.contains(&2));
    assert_eq!(sel.len(), 1, "after click(2): {{2}}");

    sel.click(5);
    assert!(sel.contains(&2) && sel.contains(&5));
    assert_eq!(sel.len(), 2, "after click(5): {{2, 5}}");

    // Toggle 2 back off.
    sel.click(2);
    assert!(sel.contains(&5), "5 stays selected");
    assert!(!sel.contains(&2), "2 toggled off");
    assert_eq!(sel.len(), 1, "after toggling 2 off: {{5}}");

    // Toggle 5 back off → empty.
    sel.click(5);
    assert!(!sel.contains(&5));
    assert_eq!(sel.len(), 0, "after toggling 5 off: empty");
}
