//! **Set-membership / hierarchy translation witnesses (a11y-airtight compliance
//! wave) — `AxState::{position_in_set, size_of_set, level}` → accesskit
//! `PositionInSet` / `SizeOfSet` / `Level`.**
//!
//! These deterministic witnesses exercise [`openapp_a11y::ax_node_to_accesskit`]
//! in isolation on hand-built [`AccessibilityNode`]s and assert through the REAL
//! `accesskit::Node` boundary getters — `position_in_set()`, `size_of_set()`,
//! `level()` (the `usize_property_methods!` family,
//! `accesskit-0.24.1/src/lib.rs:1990-2006`, default `None`) — never a
//! source-string grep and never by mirroring the production `if let` inline
//! (TEST DOCTRINE (3), band-aid-immune).
//!
//! # Why these carriers exist
//!
//! A set member (a `RadioButton` in a group, a `Tab`, a materialized list row)
//! needs explicit `PositionInSet` / `SizeOfSet` metadata to expose its ordinal.
//! These raw property witnesses do not prove native AT speech. The synthetic per-item
//! publish path (`Widget::accessibility_items`) DERIVES + stamps these on each
//! materialized item, but the vocabulary itself lives on [`AxState`] so any
//! widget publishing a set member directly may carry them.
//!
//! # Load-bearing MUTATION ARMs (the lib.rs reverts that turn these RED)
//!
//! - Deleting the `if let Some(pos) = node.state.position_in_set.and_then(…) { … }` arm in
//!   `ax_node_to_accesskit` collapses `position_in_set()` to `None` → the
//!   position witness RED. Same for the `size_of_set` / `level` arms.
//! - Rewriting a setter to `set_position_in_set(pos + 1)` (double-stamp) REDs
//!   the exact zero-based encoding assertion.
//! - The `None`-default witnesses go RED if an arm is broadened to always emit
//!   (e.g. `set_size_of_set(node.state.size_of_set.unwrap_or(0))`), which would
//!   announce every widget as a 0-sized set member.
//!
//! Every witness lands GREEN on disk against the CURRENT production code.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::neutral_node;
use openapp_a11y::__private::ax_node_to_accesskit;
use openapp_a11y::AxRole;

// SEAM-TEST-TAXONOMY: cell=position_in_set×translator-unit; kind=diagnostic; mechanism=ax_node_to_accesskit maps AxState.position_in_set == Some(3) → set_position_in_set(2) so node.position_in_set() == Some(2); load-bearing mutation = deleting the position_in_set arm collapses it to None → re-RED; an off-by-one rewrite (pos+1) REDs the exact value
#[test]
fn position_in_set_some_maps_exactly() {
    let mut node = neutral_node(AxRole::RadioButton);
    node.state.position_in_set = Some(3);
    let ak = ax_node_to_accesskit(&node);
    assert_eq!(
        ak.position_in_set(),
        Some(2),
        "AxState.position_in_set == Some(3) must publish set_position_in_set(2) \
         so raw position_in_set() == Some(2) (public ordinal 3). \
         Deleting the translator's position_in_set arm re-REDs this."
    );
}

// SEAM-TEST-TAXONOMY: cell=size_of_set×translator-unit; kind=diagnostic; mechanism=ax_node_to_accesskit maps AxState.size_of_set == Some(30) → set_size_of_set(30) so node.size_of_set() == Some(30) — the cardinality announced even for a virtualized window; load-bearing mutation = deleting the size_of_set arm → None → re-RED
#[test]
fn size_of_set_some_maps_exactly() {
    let mut node = neutral_node(AxRole::ListItem);
    node.state.size_of_set = Some(30);
    let ak = ax_node_to_accesskit(&node);
    assert_eq!(
        ak.size_of_set(),
        Some(30),
        "AxState.size_of_set == Some(30) must publish set_size_of_set(30) so \
         size_of_set() == Some(30). Deleting the translator's size_of_set arm \
         re-REDs this."
    );
}

// SEAM-TEST-TAXONOMY: cell=level×translator-unit; kind=diagnostic; mechanism=ax_node_to_accesskit maps AxState.level == Some(2) → set_level(1) so node.level() == Some(1) — a TreeItem's nesting depth; load-bearing mutation = deleting the level arm → None → re-RED
#[test]
fn level_some_maps_exactly() {
    let mut node = neutral_node(AxRole::TreeItem);
    node.state.level = Some(2);
    let ak = ax_node_to_accesskit(&node);
    assert_eq!(
        ak.level(),
        Some(1),
        "AxState.level == Some(2) must publish set_level(1) so level() == \
         Some(1) (public nesting depth 2). Deleting the translator's level \
         arm re-REDs this."
    );
}

// SEAM-TEST-TAXONOMY: cell=set-membership×translator-unit; kind=ship-gate; mechanism=ax_node_to_accesskit emits NO PositionInSet/SizeOfSet/Level property when the AxState carriers are None (the default) so the getters are None — a plain control is not a phantom 0-of-0 set member; load-bearing mutation = broadening any arm to always emit (unwrap_or(0)) → Some(0) → re-RED
#[test]
fn set_membership_none_default_omits_all_three() {
    let node = neutral_node(AxRole::Button);
    assert_eq!(node.state.position_in_set, None, "precondition");
    assert_eq!(node.state.size_of_set, None, "precondition");
    assert_eq!(node.state.level, None, "precondition");
    let ak = ax_node_to_accesskit(&node);
    assert_eq!(
        ak.position_in_set(),
        None,
        "None default must emit NO position_in_set (not Some(0))."
    );
    assert_eq!(
        ak.size_of_set(),
        None,
        "None default must emit NO size_of_set (not Some(0))."
    );
    assert_eq!(
        ak.level(),
        None,
        "None default must emit NO level (not Some(0))."
    );
}
