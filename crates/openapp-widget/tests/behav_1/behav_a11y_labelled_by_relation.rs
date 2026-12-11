//! a11y-default-names Card A — `labelled_by` NODE RELATIONS in the publish path.
//!
//! # What this pins
//!
//! The web's `<label for=…>` equivalent: a widget whose
//! [`Widget::accessibility_labelled_by`] names another widget must have its
//! published AccessKit node carry a `labelled_by` NODE RELATION pointing at
//! the label widget's NodeId — NOT a copied name string. `accesskit_consumer`
//! computes the control's announced name by following the edge
//! (`Node::label()` walks `labelled_by` targets — consumer/node.rs, pinned by
//! its own `label_from_labelled_by` unit test), so a reactive label rename
//! renames the control with zero sync code.
//!
//! Arms:
//!   (a) INCREMENTAL publisher: a field whose `labelled_of` resolves to a
//!       PUBLISHING label ⇒ the field's emitted node carries
//!       `labelled_by == [node_id_for(label)]`;
//!   (b) DANGLING guard: a field whose `labelled_of` resolves to a widget
//!       that does NOT publish (`lookup` ⇒ None) ⇒ NO relation is emitted
//!       (a dangling NodeId reference must never reach the consumer);
//!   (c) FULL-TREE activation snapshot: the same relation is carried by
//!       `build_full_ax_tree_with_lookup` (VoiceOver's initial tree must be
//!       self-consistent — names resolvable from activation frame 1);
//!   (d) unrelated widgets (`labelled_of` ⇒ None) carry NO relation.
//!
//! ## Why RED pre-Card-A
//!
//! The publish builders accept the `labelled_of` resolver but do not emit the
//! relation ⇒ (a)/(c) fail on their `labelled_by` assertion.
//!
//! ## AP#18 revert-replay
//!
//! Reverting the `push_labelled_by` emission (or the dangling gate) re-REDs
//! (a)/(c) (or (b)) at their assertions while the others stay green.
//!
//! ## DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_a11y::AccessibilityNode;
use openapp_geo::WidgetId;
use openapp_widget::{
    build_full_ax_tree_with_lookup, publish_ax_incremental_with_lookup, AxRelations, WindowAxState,
};
use std::num::NonZeroU64;

fn wid(raw: u64) -> WidgetId {
    WidgetId::from_raw(NonZeroU64::new(raw).expect("non-zero"))
}

/// The deterministic WidgetId→NodeId mapping the publish path documents
/// (`node_id_for(w) = NodeId(w.raw())` — pure, order-independent).
fn nid(raw: u64) -> accesskit::NodeId {
    accesskit::NodeId(raw)
}

const FIELD: u64 = 1;
const LABEL: u64 = 2;
const LONER: u64 = 3;

/// Lookup stub: FIELD publishes an UNNAMED TextField (its name is meant to
/// come from the relation), LABEL publishes a named Paragraph (the `Text`
/// shape post-G14j), LONER publishes a named Button, everything else None.
fn lookup(id: WidgetId) -> Option<AccessibilityNode> {
    match id.raw().get() {
        FIELD => Some(
            AccessibilityNode::new(openapp_a11y::AxRole::TextField).with_value(Some(String::new())),
        ),
        LABEL => Some(
            AccessibilityNode::new(openapp_a11y::AxRole::Paragraph)
                .with_name(Some("Email:".to_string())),
        ),
        LONER => Some(
            AccessibilityNode::new(openapp_a11y::AxRole::Button)
                .with_name(Some("Save".to_string())),
        ),
        _ => None,
    }
}

/// The association under test: FIELD is labelled by LABEL; nothing else.
fn labelled_of(id: WidgetId) -> AxRelations {
    if id.raw().get() == FIELD {
        AxRelations::default().with_labelled_by(wid(LABEL))
    } else {
        AxRelations::default()
    }
}

/// (a) + (d) — incremental publish carries the relation on the field node
/// and ONLY the field node.
#[test]
fn incremental_publish_emits_labelled_by_relation() {
    let mut state = WindowAxState::new();
    state.ax_dirty_set_mut().insert(wid(FIELD));
    state.ax_dirty_set_mut().insert(wid(LABEL));
    state.ax_dirty_set_mut().insert(wid(LONER));
    let update = publish_ax_incremental_with_lookup(
        &mut state,
        lookup,
        |_id| Vec::new(),
        |_id| None,
        labelled_of,
        None,
    );
    let field_node = update
        .nodes
        .iter()
        .find(|(id, _)| *id == nid(FIELD))
        .map(|(_, n)| n)
        .expect("field node published");
    assert_eq!(
        field_node.labelled_by(),
        &[nid(LABEL)],
        "the field's node must carry a labelled_by NODE RELATION at the \
         label's NodeId — the consumer computes the announced name by \
         following this edge (web <label for> parity)"
    );
    for (id, n) in update.nodes.iter() {
        if *id != nid(FIELD) {
            assert!(
                n.labelled_by().is_empty(),
                "only the associated field carries the relation — node {id:?} \
                 must not"
            );
        }
    }
}

/// (b) — a relation at a NON-publishing target is never emitted (no
/// dangling NodeId reaches the consumer).
#[test]
fn dangling_label_target_emits_no_relation() {
    let mut state = WindowAxState::new();
    state.ax_dirty_set_mut().insert(wid(FIELD));
    let update = publish_ax_incremental_with_lookup(
        &mut state,
        lookup,
        |_id| Vec::new(),
        |_id| None,
        // The association names a widget that does NOT publish (lookup ⇒
        // None for id 99) — the guard must swallow it (all three relation
        // kinds share the gate).
        |id| {
            if id.raw().get() == FIELD {
                AxRelations::default()
                    .with_labelled_by(wid(99))
                    .with_described_by(wid(99))
                    .with_error_message(wid(99))
            } else {
                AxRelations::default()
            }
        },
        None,
    );
    let field_node = update
        .nodes
        .iter()
        .find(|(id, _)| *id == nid(FIELD))
        .map(|(_, n)| n)
        .expect("field node published");
    assert!(
        field_node.labelled_by().is_empty(),
        "a labelled_by edge at a non-publishing widget must NOT be emitted — \
         a dangling NodeId reference in the tree is a consumer error"
    );
    assert!(
        field_node.described_by().is_empty() && field_node.error_message().is_none(),
        "the described_by / error_message edges share the same dangling gate"
    );
}

/// (e) Card G — described_by + error_message relations are emitted (same
/// mechanics as labelled_by; adapter consumption is upstream-pending).
///
/// The description (`LABEL`) + error (`LONER`) targets are dirtied alongside
/// `FIELD` so they PUBLISH this frame: the dangling gate emits a relation only
/// to a target live in the consumer tree (a11y-airtight — see
/// `attach_relations`), so an association at an unpublished target is correctly
/// omitted, not dangled. This mirrors the real path where a `described_by`/
/// `error_message` partner (hint / validation Text) is itself an AX-publishing
/// node in the same tree.
#[test]
fn described_by_and_error_message_relations_are_emitted() {
    let mut state = WindowAxState::new();
    state.ax_dirty_set_mut().insert(wid(FIELD));
    state.ax_dirty_set_mut().insert(wid(LABEL));
    state.ax_dirty_set_mut().insert(wid(LONER));
    let update = publish_ax_incremental_with_lookup(
        &mut state,
        lookup,
        |_id| Vec::new(),
        |_id| None,
        |id| {
            if id.raw().get() == FIELD {
                AxRelations::default()
                    .with_described_by(wid(LABEL))
                    .with_error_message(wid(LONER))
            } else {
                AxRelations::default()
            }
        },
        None,
    );
    let field_node = update
        .nodes
        .iter()
        .find(|(id, _)| *id == nid(FIELD))
        .map(|(_, n)| n)
        .expect("field node published");
    assert_eq!(
        field_node.described_by(),
        &[nid(LABEL)],
        "the described_by relation must reach the wire"
    );
    assert_eq!(
        field_node.error_message(),
        Some(nid(LONER)),
        "the error_message relation must reach the wire"
    );
}

/// (c) — the full-tree activation snapshot carries the same relation
/// (VoiceOver resolves names from the initial tree).
#[test]
fn full_tree_snapshot_carries_labelled_by_relation() {
    let update = build_full_ax_tree_with_lookup(
        &[wid(FIELD)],
        lookup,
        |id| {
            // FIELD's subtree contains LABEL and LONER (a flat row).
            if id.raw().get() == FIELD {
                vec![wid(LABEL), wid(LONER)]
            } else {
                Vec::new()
            }
        },
        |_id| None,
        labelled_of,
        None,
    );
    let field_node = update
        .nodes
        .iter()
        .find(|(id, _)| *id == nid(FIELD))
        .map(|(_, n)| n)
        .expect("field node present in the activation snapshot");
    assert_eq!(
        field_node.labelled_by(),
        &[nid(LABEL)],
        "the activation snapshot must carry the labelled_by relation — the \
         AT client resolves names from the initial tree"
    );
}
