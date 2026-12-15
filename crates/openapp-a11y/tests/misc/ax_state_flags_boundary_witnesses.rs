//! **State-flag boundary witnesses — the proptest-exercised-but-unasserted
//! arms (`expanded`, `is_modal`) + the deterministic tri-state negatives.**
//!
//! These tests exercise [`openapp_a11y::ax_node_to_accesskit`] in ISOLATION
//! on hand-built [`AccessibilityNode`]s (via the shared `common` oracle's
//! `neutral_node` / `node_with_checked` constructors) and assert through the
//! REAL `accesskit::Node` boundary getters — `is_expanded()`, `is_modal()`,
//! `is_selected()`, `is_disabled()` — never a source-string grep and never by
//! mirroring the production `match` inline (TEST DOCTRINE (3),
//! band-aid-immune). accesskit 0.23 fact: `is_expanded()`/`is_selected()`
//! return `Option<bool>` (the `bool_property_methods!` family —
//! `accesskit-0.23.0/src/lib.rs:1577`, default `None`), while `is_modal()`
//! returns a plain `bool` (the `flag_methods!` family,
//! `accesskit-0.23.0/src/lib.rs:1012`, default `false`).
//!
//! # The coverage gap these close
//!
//! `ax_node_translation_proptest.rs` GENERATES `expanded` and `is_modal` in
//! its `ax_state_strategy()` (`expanded: any::<Option<bool>>()`,
//! `is_modal: any::<bool>()`) but asserts NOTHING about `is_expanded()` /
//! `is_modal()` on the resulting node — those two translator arms are
//! exercised yet unwitnessed. These deterministic, exhaustive witnesses pin
//! them per-arm so a revert turns RED reproducibly (no RNG / no proptest).
//!
//! # What this file pins + the load-bearing MUTATION ARMs
//!
//! - **expanded tri-state (lib.rs:429-431,
//!   `if let Some(expanded) = node.state.expanded { ak.set_expanded(expanded); }`):**
//!   `Some(true) → is_expanded() == Some(true)`, `Some(false) → Some(false)`,
//!   `None → None`. Deleting lib.rs:429-431 REDs all three (`is_expanded()`
//!   collapses to `None`); flipping the setter to `set_expanded(!expanded)`
//!   REDs the `Some(true)` / `Some(false)` halves.
//! - **is_modal flag (lib.rs:432-434,
//!   `if node.state.is_modal { ak.set_modal(); }`):** `is_modal == true →
//!   is_modal() == true`; default `false → is_modal() == false`. Deleting
//!   lib.rs:432-434 REDs the `true` half; inverting the guard to
//!   `if !node.state.is_modal` REDs the `false` half.
//! - **selected tri-state-as-Option (lib.rs:423-425,
//!   `if node.state.selected { ak.set_selected(true); }`):** the framework's
//!   `selected: bool` is published as `Option<bool>` — `selected == true →
//!   is_selected() == Some(true)`, but `selected == false` (default) →
//!   `is_selected() == None` (NOT `Some(false)`) outside Tab/ListBoxOption/TreeItem.
//!   Those item roles publish both verdicts for their native SelectionItem pattern.
//!   Rewriting the arm for every role to the
//!   naive `ak.set_selected(node.state.selected)` REDs the `false → None`
//!   witness (it would publish `Some(false)`, which a screen reader announces
//!   as "not selected" for every unselected widget — the exact regression).
//! - **disabled flag (lib.rs:426-428,
//!   `if node.state.disabled { ak.set_disabled(); }`):** both halves —
//!   `disabled == true → is_disabled() == true`; default `false →
//!   is_disabled() == false`.
//!
//! Every witness lands GREEN on disk against the CURRENT (correct) production
//! code — additive boundary coverage over existing-correct arms, ZERO
//! production logic changes in this pass.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::{neutral_node, node_with_checked};
use openapp_a11y::__private::ax_node_to_accesskit;
use openapp_a11y::{AccessibilityNode, AxRole, AxState};

// ── Group EXP — expanded tri-state (the proptest-exercised-but-unasserted arm) ──

// SEAM-TEST-TAXONOMY: cell=expanded×translator-unit; kind=diagnostic; mechanism=ax_node_to_accesskit maps AxState.expanded == Some(true) → set_expanded(true) so node.is_expanded() == Some(true) — the arm the proptest GENERATES (expanded: any::<Option<bool>>()) but never asserts; load-bearing mutation = deleting lib.rs:429-431 collapses is_expanded() to None → re-RED; flipping to set_expanded(!expanded) flips Some(true)→Some(false) → re-RED
#[test]
fn expanded_some_true_maps_to_is_expanded_some_true() {
    let mut node = neutral_node(AxRole::Tree);
    node.state.expanded = Some(true);
    let ak = ax_node_to_accesskit(&node);
    assert_eq!(
        ak.is_expanded(),
        Some(true),
        "expanded: AxState.expanded == Some(true) must publish \
         set_expanded(true) so is_expanded() == Some(true). Deleting the \
         translator's expanded block (lib.rs:429-431) re-REDs this; flipping \
         the setter to set_expanded(!expanded) flips it to Some(false)."
    );
}

// SEAM-TEST-TAXONOMY: cell=expanded×translator-unit; kind=diagnostic; mechanism=ax_node_to_accesskit maps AxState.expanded == Some(false) → set_expanded(false) so node.is_expanded() == Some(false) (the COLLAPSED state — NOT omitted); load-bearing mutation = set_expanded(!expanded) flips Some(false)→Some(true) → re-RED; deleting lib.rs:429-431 collapses to None → re-RED
#[test]
fn expanded_some_false_maps_to_is_expanded_some_false() {
    let mut node = neutral_node(AxRole::Tree);
    node.state.expanded = Some(false);
    let ak = ax_node_to_accesskit(&node);
    assert_eq!(
        ak.is_expanded(),
        Some(false),
        "expanded: AxState.expanded == Some(false) is the COLLAPSED state \
         and must publish set_expanded(false) so is_expanded() == Some(false) \
         (NOT omitted — collapsed is meaningfully distinct from \
         not-expandable). Flipping the setter to set_expanded(!expanded) \
         re-REDs this."
    );
}

// SEAM-TEST-TAXONOMY: cell=expanded×translator-unit; kind=ship-gate; mechanism=ax_node_to_accesskit emits NO expanded property when AxState.expanded == None (the default) so node.is_expanded() == None (the "not expandable" tri-state — NOT Some(false)); load-bearing mutation = broadening the arm to always call set_expanded(node.state.expanded.unwrap_or(false)) would publish Some(false) → re-RED
#[test]
fn expanded_none_omits_property_is_expanded_none() {
    let node = neutral_node(AxRole::Tree); // state.expanded defaults to None
    assert_eq!(
        node.state.expanded, None,
        "precondition: neutral_node leaves expanded at its None default"
    );
    let ak = ax_node_to_accesskit(&node);
    assert_eq!(
        ak.is_expanded(),
        None,
        "expanded: AxState.expanded == None means 'not expandable' and must \
         emit NO expanded property (is_expanded() == None, NOT Some(false)). \
         Broadening the translator to always set_expanded(...) would publish \
         Some(false), announcing every non-expandable node as 'collapsed' — \
         re-RED."
    );
}

// ── Group MOD — is_modal flag (the proptest-exercised-but-unasserted arm) ──

// SEAM-TEST-TAXONOMY: cell=is_modal×translator-unit; kind=diagnostic; mechanism=ax_node_to_accesskit calls set_modal() when AxState.is_modal == true so node.is_modal() == true — the flag arm the proptest GENERATES (is_modal: any::<bool>()) but never asserts; load-bearing mutation = deleting lib.rs:432-434 drops the modal flag → is_modal() == false → re-RED
#[test]
fn is_modal_true_maps_to_is_modal_getter_true() {
    let mut node = neutral_node(AxRole::Dialog);
    node.state.is_modal = true;
    let ak = ax_node_to_accesskit(&node);
    assert!(
        ak.is_modal(),
        "is_modal: a Dialog node with AxState.is_modal == true must call \
         set_modal() so node.is_modal() == true (AT clients confine focus \
         traversal to the modal subtree). Deleting the translator's modal \
         block (lib.rs:432-434) re-REDs this."
    );
}

// SEAM-TEST-TAXONOMY: cell=is_modal×translator-unit; kind=ship-gate; mechanism=ax_node_to_accesskit does NOT call set_modal() when AxState.is_modal == false (the default) so node.is_modal() == false — a non-modal Dialog must not confine focus; load-bearing mutation = inverting the guard to `if !node.state.is_modal` (or always calling set_modal()) makes a non-modal Dialog modal → re-RED
#[test]
fn is_modal_false_default_maps_to_is_modal_getter_false() {
    let node = neutral_node(AxRole::Dialog); // state.is_modal defaults to false
    assert!(
        !node.state.is_modal,
        "precondition: neutral_node leaves is_modal at its false default"
    );
    let ak = ax_node_to_accesskit(&node);
    assert!(
        !ak.is_modal(),
        "is_modal: a Dialog node with AxState.is_modal == false (default) \
         must NOT call set_modal() — is_modal() == false (a non-modal dialog \
         must not trap focus). Inverting the guard to `if !node.state.is_modal` \
         re-REDs this."
    );
}

// ── Group SEL — generic ListItem selected omission (the deterministic negative) ──

// SEAM-TEST-TAXONOMY: cell=selected×translator-unit; kind=ship-gate; mechanism=ax_node_to_accesskit publishes the framework's `selected: bool` as Option<bool> — selected == false (default) emits NO selected property so node.is_selected() == None (NOT Some(false)); load-bearing mutation = rewriting lib.rs:423-425 to `ak.set_selected(node.state.selected)` publishes Some(false) → re-RED (every unselected widget would announce "not selected")
#[test]
fn selected_false_default_omits_property_is_selected_none() {
    let node = neutral_node(AxRole::ListItem); // state.selected defaults to false
    assert!(
        !node.state.selected,
        "precondition: neutral_node leaves selected at its false default"
    );
    let ak = ax_node_to_accesskit(&node);
    assert_eq!(
        ak.is_selected(),
        None,
        "selected (tri-state-as-Option contract): the framework's bool \
         `selected == false` (default) must emit NO selected property so \
         is_selected() == None, NOT Some(false). 'Absence' means the concept \
         doesn't apply; Some(false) means 'not selected' (announced). \
         Rewriting the arm to `ak.set_selected(node.state.selected)` would \
         publish Some(false) for every unselected widget — re-RED."
    );
}

// SEAM-TEST-TAXONOMY: cell=selected×translator-unit; kind=diagnostic; mechanism=ax_node_to_accesskit calls set_selected(true) when AxState.selected == true so node.is_selected() == Some(true) — the positive companion that pins the asymmetry with the false→None negative above; load-bearing mutation = deleting lib.rs:423-425 drops the flag → is_selected() == None → re-RED
#[test]
fn selected_true_maps_to_is_selected_some_true() {
    let mut node = neutral_node(AxRole::ListItem);
    node.state.selected = true;
    let ak = ax_node_to_accesskit(&node);
    assert_eq!(
        ak.is_selected(),
        Some(true),
        "selected: AxState.selected == true must call set_selected(true) so \
         is_selected() == Some(true). Together with the false→None negative, \
         this pins the deliberate tri-state asymmetry (true→Some(true), \
         false→None). Deleting the translator's selected block (lib.rs:423-425) \
         re-REDs this."
    );
}

// ── Group DIS — disabled flag (both halves) ──

// SEAM-TEST-TAXONOMY: cell=disabled×translator-unit; kind=diagnostic; mechanism=ax_node_to_accesskit calls set_disabled() when AxState.disabled == true so node.is_disabled() == true (a Button-role flag node); load-bearing mutation = deleting lib.rs:426-428 drops the flag → is_disabled() == false → re-RED
#[test]
fn disabled_true_maps_to_is_disabled_getter_true() {
    let mut node = neutral_node(AxRole::Button);
    node.state.disabled = true;
    let ak = ax_node_to_accesskit(&node);
    assert!(
        ak.is_disabled(),
        "disabled: a Button node with AxState.disabled == true must call \
         set_disabled() so node.is_disabled() == true (AT clients announce \
         the control as unavailable). Deleting the translator's disabled \
         block (lib.rs:426-428) re-REDs this."
    );
}

// SEAM-TEST-TAXONOMY: cell=disabled×translator-unit; kind=ship-gate; mechanism=ax_node_to_accesskit does NOT call set_disabled() when AxState.disabled == false (the default) so node.is_disabled() == false — an enabled control must not be announced unavailable; load-bearing mutation = always calling set_disabled() (dropping the guard) makes every node disabled → re-RED
#[test]
fn disabled_false_default_maps_to_is_disabled_getter_false() {
    let node = neutral_node(AxRole::Button); // state.disabled defaults to false
    assert!(
        !node.state.disabled,
        "precondition: neutral_node leaves disabled at its false default"
    );
    let ak = ax_node_to_accesskit(&node);
    assert!(
        !ak.is_disabled(),
        "disabled: a Button node with AxState.disabled == false (default) \
         must NOT call set_disabled() — is_disabled() == false (the control \
         is available). Dropping the `if node.state.disabled` guard so \
         set_disabled() always fires re-REDs this."
    );
}

// ── Cross-cutting compile-anchors: these `use`s are load-bearing for the
// file's API contract even though some helpers carry their own asserts. ──

// SEAM-TEST-TAXONOMY: cell=boundary-flags×oracle-contract; kind=mechanism-witness; mechanism=the shared `common` oracle's node_with_checked + AccessibilityNode/AxState re-exports are part of this file's compile surface — a tiny default-shape probe pins that node_with_checked(role, None) leaves the boundary flags at their neutral defaults (expanded None / is_modal false / selected None / disabled false) so the per-arm witnesses above are not silently confounded by a non-neutral constructor
#[test]
fn node_with_checked_none_leaves_boundary_flags_neutral() {
    // Build via the OTHER oracle constructor to pin its neutrality on the
    // four boundary flags this file witnesses (none of which it should touch).
    let node: AccessibilityNode = node_with_checked(AxRole::Checkbox, None);
    let neutral: AxState = AxState::default();
    assert_eq!(
        node.state.expanded, neutral.expanded,
        "expanded must stay None"
    );
    assert_eq!(
        node.state.is_modal, neutral.is_modal,
        "is_modal must stay false"
    );
    assert_eq!(
        node.state.selected, neutral.selected,
        "selected must stay false"
    );
    assert_eq!(
        node.state.disabled, neutral.disabled,
        "disabled must stay false"
    );

    let ak = ax_node_to_accesskit(&node);
    assert_eq!(
        ak.is_expanded(),
        None,
        "neutral node: is_expanded() == None"
    );
    assert!(!ak.is_modal(), "neutral node: is_modal() == false");
    assert_eq!(
        ak.is_selected(),
        None,
        "neutral node: is_selected() == None"
    );
    assert!(!ak.is_disabled(), "neutral node: is_disabled() == false");
}

// U4-4: the common published permission maps to AccessKit on every host.
#[test]
fn u4_4_reactive_editor_read_only_flag_maps_both_values() {
    for read_only in [false, true] {
        let mut node = neutral_node(AxRole::TextField);
        node.state.read_only = read_only;
        let ak = ax_node_to_accesskit(&node);
        assert_eq!(ak.is_read_only(), read_only);
        assert!(
            !ak.is_disabled(),
            "read-only remains a selectable, focusable editor"
        );
    }
}
