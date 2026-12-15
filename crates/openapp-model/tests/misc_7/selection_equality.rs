//! Logical selection equality is independent of allocation history.
#[test]
fn selection_equality_ignores_bitset_capacity_but_preserves_anchor_and_mode() {
    use openapp_model::{Selection, SelectionMode};
    let mut first = Selection::<usize>::new(SelectionMode::Single);
    first.click(0);
    let mut second = first.clone();
    second.click(500);
    second.click(0);
    assert!(
        first == second,
        "trailing empty allocation words are not selection state"
    );
    second.set_mode(SelectionMode::Multiple);
    assert!(first != second, "selection mode is observable state");
    let mut first = Selection::<usize>::new(SelectionMode::Multiple);
    first.click(0);
    first.click(1);
    let mut second = first.clone();
    second.modifier_click(0);
    second.modifier_click(0);
    assert!(
        first != second,
        "equal membership with a different anchor changes later shift selection"
    );
}
