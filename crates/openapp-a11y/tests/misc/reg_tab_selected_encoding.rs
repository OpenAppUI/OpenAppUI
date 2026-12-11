//! plat-02: selectable collection items retain the native SelectionItem state contract.
//! Encoding witnesses through real AccessKit getters; native UIA is separate.
#![forbid(unsafe_code)]

use crate::common::{all_ax_roles, neutral_node};
use accesskit::Role;
use openapp_a11y::__private::ax_node_to_accesskit;
use openapp_a11y::{AxRole, AxToggle};

/// Heat 1 / U6-2: the `checked` carry alone decides `toggled`, on every role.
fn toggled_of(checked: Option<AxToggle>) -> Option<accesskit::Toggled> {
    checked.map(|t| match t {
        AxToggle::Off => accesskit::Toggled::False,
        AxToggle::On => accesskit::Toggled::True,
        AxToggle::Mixed => accesskit::Toggled::Mixed,
    })
}

#[test]
fn tab_selected_verdict_is_present_for_both_states_and_ignores_checked() {
    for (selected, expected) in [(false, Some(false)), (true, Some(true))] {
        for checked in [None, Some(AxToggle::Off), Some(AxToggle::On)] {
            let mut tab = neutral_node(AxRole::Tab);
            tab.state.selected = selected;
            tab.state.checked = checked;
            let encoded = ax_node_to_accesskit(&tab);
            assert_eq!(encoded.role(), Role::Tab);
            assert_eq!(
                encoded.is_selected(),
                expected,
                "unselected Tabs must remain selectable, checked={checked:?}"
            );
            assert_eq!(
                encoded.toggled(),
                toggled_of(checked),
                "the checked carry alone decides toggled; the selection is independent (U6-2)"
            );
            assert_eq!(tab.state.selected, selected);
            assert_eq!(tab.state.checked, checked);
        }
    }
}

#[test]
fn moving_tab_selection_publishes_explicit_false_for_the_previous_item() {
    let mut tabs = [neutral_node(AxRole::Tab), neutral_node(AxRole::Tab)];
    tabs[0].state.selected = true;
    assert_eq!(
        tabs.each_ref()
            .map(|tab| ax_node_to_accesskit(tab).is_selected()),
        [Some(true), Some(false)]
    );
    tabs[0].state.selected = false;
    tabs[1].state.selected = true;
    assert_eq!(
        tabs.each_ref()
            .map(|tab| ax_node_to_accesskit(tab).is_selected()),
        [Some(false), Some(true)],
        "the old Tab stays selectable after moving selection"
    );
}

#[test]
fn unrelated_unselected_roles_still_omit_the_selected_property() {
    let mut rows = 0;
    for role in all_ax_roles() {
        if matches!(role, AxRole::Tab | AxRole::ListBoxOption | AxRole::TreeItem) {
            continue;
        }
        let node = neutral_node(role);
        assert!(!node.state.selected);
        assert_eq!(ax_node_to_accesskit(&node).is_selected(), None,
            "only intrinsic selectable item roles receive an explicit false selected property: {role:?}");
        rows += 1;
    }
    assert_eq!(rows, 37, "all unrelated known roles preserve omission"); // +3 launch-widgets roles (SearchField, AlertDialog, Link)
}

// These are native provider capability regressions: Some(false) keeps the
// initially unselected item selectable. None hides SelectionItem on Windows.
fn assert_collection_selection_contract(role: AxRole, expected_role: Role) {
    for selected in [false, true] {
        for checked in [None, Some(AxToggle::Off), Some(AxToggle::On)] {
            for disabled in [false, true] {
                for read_only in [false, true] {
                    let mut node = neutral_node(role);
                    node.state.selected = selected;
                    node.state.checked = checked;
                    node.state.disabled = disabled;
                    node.state.read_only = read_only;
                    let encoded = ax_node_to_accesskit(&node);
                    assert_eq!(encoded.role(), expected_role);
                    assert_eq!(encoded.is_selected(), Some(selected),
                    "selectability must survive the initial unselected state: {role:?}, checked={checked:?}, disabled={disabled}");
                    assert_eq!(encoded.toggled(), toggled_of(checked),
                    "collection selection never becomes a toggle verdict; only the checked carry does (U6-2)");
                    assert!(
                        !encoded.supports_action(accesskit::Action::Click),
                        "semantic state does not manufacture a widget action binding"
                    );
                    assert_eq!(
                        encoded.is_read_only(),
                        read_only,
                        "selected presence must preserve the upstream read-only flag"
                    );
                    assert_eq!(encoded.is_disabled(), disabled);
                    assert_eq!(node.state.selected, selected);
                    assert_eq!(node.state.checked, checked);
                    assert_eq!(node.state.read_only, read_only);
                }
            }
        }
    }
}

#[test]
fn unselected_listbox_option_keeps_native_selection_contract() {
    assert_collection_selection_contract(AxRole::ListBoxOption, Role::ListBoxOption);
}

#[test]
fn unselected_tree_item_keeps_native_selection_contract() {
    assert_collection_selection_contract(AxRole::TreeItem, Role::TreeItem);
}

#[test]
fn moving_collection_selection_keeps_previous_and_next_items_selectable() {
    for role in [AxRole::ListBoxOption, AxRole::TreeItem] {
        let mut items = [neutral_node(role), neutral_node(role)];
        items[0].state.selected = true;
        assert_eq!(
            items
                .each_ref()
                .map(|item| ax_node_to_accesskit(item).is_selected()),
            [Some(true), Some(false)],
            "initial target remains selectable: {role:?}"
        );
        items[0].state.selected = false;
        items[1].state.selected = true;
        assert_eq!(
            items
                .each_ref()
                .map(|item| ax_node_to_accesskit(item).is_selected()),
            [Some(false), Some(true)],
            "previous item remains selectable after moving: {role:?}"
        );
    }
}

#[test]
fn tree_grid_rows_retain_selectability_after_selection_moves() {
    let mut row = neutral_node(AxRole::Row);
    assert_eq!(
        ax_node_to_accesskit(&row).is_selected(),
        None,
        "ordinary grid rows remain structural"
    );
    row.state.level = Some(1);
    for selected in [false, true, false] {
        row.state.selected = selected;
        assert_eq!(ax_node_to_accesskit(&row).is_selected(), Some(selected));
    }
}
