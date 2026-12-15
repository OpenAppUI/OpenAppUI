//! **Negative witness — `state.focused` is intentionally NOT a per-`Node`
//! attribute (focus lives at the `TreeUpdate` level).**
//!
//! This file pins the documented invariant in
//! [`openapp_a11y::ax_node_to_accesskit`]'s rustdoc, the
//! `# Focus handling — at the TreeUpdate level, not the Node level`
//! section (`crates/openapp-a11y/src/lib.rs:365-376`):
//!
//! > `state.focused` is **NOT** mapped onto the `accesskit::Node`. Per the
//! > accesskit model (`TreeUpdate.focus: NodeId`), focus is a tree-wide
//! > property carried by `accesskit::TreeUpdate`, not a per-node flag.
//!
//! `state.focused` is the ONLY `AxState` field with no corresponding
//! `accesskit::Node` setter call in the translator body
//! (`lib.rs:415-469`): `selected`/`disabled`/`expanded`/`is_modal`/
//! `live_region`/`checked`/`numeric` each map onto a getter-observable
//! property, but `focused` is deliberately dropped because accesskit 0.23
//! has **no node-level focus getter** — focus is `TreeUpdate.focus:
//! NodeId`, a tree-wide attribute, not a `Node` flag. There is therefore
//! no positive getter to assert against; the band-aid-immune proxy is
//! **whole-`Node` equality** (`accesskit::Node`'s `PartialEq`): two
//! nodes that differ ONLY in `state.focused` must translate to two
//! `accesskit::Node`s that are `==`. If `focused` ever silently grew a
//! setter call, the two nodes would diverge and the equality would red.
//!
//! # accesskit 0.23 fact — compare with `==`, never `{:?}`
//!
//! `accesskit::Node` derives only `(Clone, Default, PartialEq)` — it has
//! **no `Debug`** derive. These tests compare two `Node`s via `==`
//! (`PartialEq`), never via `{:?}` formatting (which would not compile).
//!
//! # Load-bearing MUTATION ARM (the lib.rs revert that reds this file)
//!
//! Inserting a flag-setting block keyed on `node.state.focused` into the
//! translator body — e.g. after the `is_modal` block at `lib.rs:434`:
//!
//! ```ignore
//! if node.state.focused {
//!     ak.set_busy(); // (or set_selected(true) / any node property)
//! }
//! ```
//!
//! would make `ax_node_to_accesskit(&focused) != ax_node_to_accesskit(
//! &unfocused)` (the focused node would carry an extra property the
//! unfocused one lacks), turning the `==` assertions in this file RED.
//! That mutation is exactly the regression the witness exists to catch:
//! re-promoting `focused` from a tree-level attribute to a per-node one.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::neutral_node;
use openapp_a11y::__private::ax_node_to_accesskit;
use openapp_a11y::{AccessibilityNode, AxRole, AxState};

/// Hand-build a `Paragraph` node (a non-state-bearing role — no
/// checkable/numeric/live machinery to confound the comparison) with an
/// explicit `state.focused` bit; everything else neutral.
///
/// `Paragraph` is chosen deliberately: it carries no `set_toggled` /
/// `set_numeric_*` / `set_live` / `set_selected` etc., so the ONLY thing
/// that could possibly differ between the focused and unfocused
/// translations is a (non-existent, by invariant) focus mapping.
fn paragraph_with_focused(focused: bool) -> AccessibilityNode {
    AccessibilityNode::new(AxRole::Paragraph).with_state(AxState::default().with_focused(focused))
}

// SEAM-TEST-TAXONOMY: cell=focus-not-mapped×translator-unit; kind=ship-gate; mechanism=ax_node_to_accesskit drops state.focused entirely — two Paragraph nodes identical except focused (true vs false) translate to == accesskit::Nodes (Node-equality is the band-aid-immune proxy because accesskit 0.23 has no node-level focus getter; focus is TreeUpdate.focus: NodeId, lib.rs:365-376); load-bearing mutation = inserting `if node.state.focused { ak.set_<flag>(); }` after lib.rs:434 diverges the two Nodes → the == assertion reds
#[test]
fn focused_vs_unfocused_translate_to_equal_nodes() {
    let focused = ax_node_to_accesskit(&paragraph_with_focused(true));
    let unfocused = ax_node_to_accesskit(&paragraph_with_focused(false));

    // accesskit::Node has NO Debug derive — compare via PartialEq (==), not
    // {:?}. Whole-Node equality is the proxy for "focus is not a per-node
    // attribute": if `focused` ever grew a setter call, these two would
    // diverge.
    assert!(
        focused == unfocused,
        "focus-not-mapped: a node with state.focused == true must translate \
         to an accesskit::Node EQUAL to the same node with focused == false \
         — state.focused is NOT a per-Node attribute (focus is \
         TreeUpdate.focus: NodeId, lib.rs:365-376). Inserting a \
         focused-keyed set_<flag>() call into the translator (lib.rs:434) \
         diverges them and reds this assertion."
    );
}

// SEAM-TEST-TAXONOMY: cell=focus-not-mapped×translator-unit; kind=ship-gate; mechanism=the focused-true node equals the canonical neutral_node(Paragraph) translation (focused == false default) — anchors the invariant against the shared-oracle neutral node so a focus mapping that ONLY fires when focused == true is also caught; same mutation arm (inserting a focused-keyed setter after lib.rs:434) reds this via Node-inequality
#[test]
fn focused_node_equals_neutral_paragraph_translation() {
    // neutral_node defaults state.focused to false (AxState::default()).
    let neutral = ax_node_to_accesskit(&neutral_node(AxRole::Paragraph));
    let focused = ax_node_to_accesskit(&paragraph_with_focused(true));

    assert!(
        focused == neutral,
        "focus-not-mapped: the focused-true translation must equal the \
         canonical neutral (focused == false) translation — focus adds \
         NOTHING to the Node. A mapping that fires only on focused == true \
         would make focused != neutral and red this."
    );
}
