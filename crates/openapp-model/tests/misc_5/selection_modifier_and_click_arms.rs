//! Gaps `selection.rs:173 modifier_click Single`, `:177 MultipleWithModifier
//! toggle-off`, `:160 click toggle-off anchor` — the modifier/click arms the
//! existing witnesses leave untested.
//!
//! Covered:
//!
//! - **`modifier_click` in `Single` (`:176`)** delegates to `click` → REPLACE.
//!   `click(2); modifier_click(5)` → `{5}`, `len()==1`, NOT a toggle that would
//!   accumulate to `{2,5}`. Kills `Single -> toggle` (which would leave len 2).
//! - **`MultipleWithModifier` modifier toggle-OFF (`:177-180`)**: a
//!   `modifier_click` removes a present bit. `click(5)` (bare replace → `{5}`),
//!   then `modifier_click(2)` (extend → `{5,2}`), then `modifier_click(2)` again
//!   (toggle 2 OFF → `{5}`). Kills deletion of the `remove` (`:226`) — the
//!   second modifier_click would leave 2 present, `len()==2` — and proves the
//!   anchor write (`:179`).
//! - **`click` toggle-off in `Multiple` still records the anchor (`:162`)**:
//!   `click(2); click(5)` → `{2,5}`, then `click(2)` toggles 2 OFF → `{5}` AND
//!   sets `anchor == 2` (the anchor is written on the toggle-OFF branch too).
//!   Kills deletion of the `self.anchor = Some(..)` after the toggle (`:162`):
//!   a subsequent `shift_click` extends from the just-clicked 2, proving it.

use openapp_model::{Selection, SelectionMode};

/// `modifier_click` in `Single` is a bare-click REPLACE, never a toggle.
#[test]
fn modifier_click_in_single_replaces() {
    let mut sel = Selection::<usize>::new(SelectionMode::Single);
    sel.click(2);
    assert!(sel.contains(&2) && sel.len() == 1);

    sel.modifier_click(5);

    assert!(sel.contains(&5), "modifier_click(5) in Single selects 5");
    assert!(
        !sel.contains(&2),
        "Single modifier_click REPLACES (not a toggle): 2 dropped"
    );
    assert_eq!(sel.len(), 1, "Single modifier_click keeps cardinality 1");
    assert_eq!(
        sel.anchor().copied(),
        Some(5),
        "Single modifier_click (via click) anchors at 5"
    );
}

/// `modifier_click` in `MultipleWithModifier` toggles a PRESENT bit OFF (extend
/// then un-extend), exercising the `remove` side of the toggle.
#[test]
fn modifier_click_in_mwm_toggles_present_bit_off() {
    let mut sel = Selection::<usize>::new(SelectionMode::MultipleWithModifier);

    sel.click(5); // bare replace → {5}
    assert!(sel.contains(&5) && sel.len() == 1);

    sel.modifier_click(2); // extend → {5, 2}
    assert!(sel.contains(&2) && sel.contains(&5));
    assert_eq!(sel.len(), 2, "first modifier_click extends to {{5,2}}");
    assert_eq!(
        sel.anchor().copied(),
        Some(2),
        "modifier_click anchors at 2"
    );

    sel.modifier_click(2); // toggle 2 OFF → {5}
    assert!(!sel.contains(&2), "second modifier_click(2) toggled 2 OFF");
    assert!(sel.contains(&5), "5 stays selected");
    assert_eq!(
        sel.len(),
        1,
        "modifier toggle-off decrements to {{5}} (remove path hit)"
    );
    assert_eq!(
        sel.anchor().copied(),
        Some(2),
        "the toggle-off modifier_click still anchors at 2"
    );
}

/// `modifier_click` in plain `Multiple` also extends/toggles (shares the
/// `Multiple | MultipleWithModifier` arm) — covers the Multiple half of `:177`.
#[test]
fn modifier_click_in_multiple_toggles() {
    let mut sel = Selection::<usize>::new(SelectionMode::Multiple);
    sel.modifier_click(3); // toggle on
    sel.modifier_click(8); // toggle on
    assert_eq!(sel.len(), 2, "{{3,8}}");

    sel.modifier_click(3); // toggle off
    assert!(!sel.contains(&3) && sel.contains(&8));
    assert_eq!(
        sel.len(),
        1,
        "Multiple modifier_click toggles 3 off → {{8}}"
    );
}

/// A `Multiple` `click` that toggles a bit OFF still RECORDS the anchor at that
/// position (`:162`). Proven band-aid-immune by a follow-up `shift_click` that
/// extends from the just-toggled position.
#[test]
fn click_toggle_off_still_records_anchor() {
    let mut sel = Selection::<usize>::new(SelectionMode::Multiple);
    sel.click(2); // {2}, anchor 2
    sel.click(5); // {2,5}, anchor 5
    assert_eq!(sel.len(), 2);
    assert_eq!(sel.anchor().copied(), Some(5));

    sel.click(2); // toggle 2 OFF → {5}; per :162 the anchor becomes 2
    assert!(!sel.contains(&2), "2 toggled off");
    assert!(sel.contains(&5), "5 still selected");
    assert_eq!(sel.len(), 1, "{{5}} after toggling 2 off");
    assert_eq!(
        sel.anchor().copied(),
        Some(2),
        "the toggle-OFF click still writes anchor := 2 (:162)"
    );

    // Band-aid-immune corroboration: a shift_click now extends from anchor 2,
    // not from the older 5. If the anchor write were deleted, the range would
    // start at 5 instead of 2.
    sel.shift_click(4, 0..usize::MAX); // fill [2..=4]
    assert!(
        sel.contains(&2),
        "shift extended down to 2 — anchor really was 2"
    );
    assert!(sel.contains(&3) && sel.contains(&4));
    assert_eq!(
        sel.len(),
        4,
        "{{2,3,4,5}} — range filled from the toggle-off anchor 2"
    );
}
