//! plat-02 / heat 1 U6-2: a radio option's checked state is its `checked`
//! carry (`AxToggle`), emitted as `toggled` — the property the pinned
//! platform providers read for checked / SelectionItem state. `selected` is an
//! independent property and never decides `toggled`.
#![forbid(unsafe_code)]
use crate::common::neutral_node;
use accesskit::{Role, Toggled};
use openapp_a11y::__private::ax_node_to_accesskit;
use openapp_a11y::{AxRole, AxToggle};

#[test]
fn radio_checked_carry_encodes_true_and_false_whatever_selected_says() {
    for (checked, expected) in [
        (AxToggle::Off, Toggled::False),
        (AxToggle::On, Toggled::True),
    ] {
        for selected in [false, true] {
            let mut node = neutral_node(AxRole::RadioButton);
            node.state.checked = Some(checked);
            node.state.selected = selected;
            let encoded = ax_node_to_accesskit(&node);
            assert_eq!(encoded.role(), Role::RadioButton);
            assert_eq!(
                encoded.toggled(),
                Some(expected),
                "radio toggled must come from checked={checked:?}, not selected={selected}"
            );
            assert_eq!(
                encoded.is_selected(),
                selected.then_some(true),
                "the selected property keeps its own omission semantics"
            );
        }
    }
}

#[test]
fn moving_radio_choice_updates_both_old_and_new_verdicts_without_a_mixed_state() {
    let mut options = [
        neutral_node(AxRole::RadioButton),
        neutral_node(AxRole::RadioButton),
        neutral_node(AxRole::RadioButton),
    ];
    for (chosen, expected) in [
        (0, [Toggled::True, Toggled::False, Toggled::False]),
        (2, [Toggled::False, Toggled::False, Toggled::True]),
    ] {
        for (index, node) in options.iter_mut().enumerate() {
            node.state.checked = Some((index == chosen).into());
        }
        let verdicts = options
            .each_ref()
            .map(|node| ax_node_to_accesskit(node).toggled());
        assert_eq!(verdicts, expected.map(Some));
        assert!(verdicts
            .into_iter()
            .all(|value| value != Some(Toggled::Mixed)));
    }
}
