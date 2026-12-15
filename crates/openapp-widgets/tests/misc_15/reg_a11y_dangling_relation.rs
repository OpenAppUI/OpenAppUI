//! **a11y-airtight — AX relation edges NEVER dangle (process-crash regression).**
//!
//! Promoted from `_a11yhunt_dangling_labelledby_9f2k.rs`. The publish builders
//! attach three AccessKit NODE RELATIONS — `labelled_by` (name association),
//! `described_by` (hint), `error_message` (validation target). Pre-fix, all
//! three were gated on `lookup(target).is_some()` — the target merely
//! *resolving* to an AX node — NOT on the target actually being PRESENT in the
//! tree the consumer holds. A relation could therefore point at a NodeId that
//! no update provides:
//!
//!   * FULL-TREE activation snapshot: a label reachable by id but pruned from
//!     the visible `children_of` walk (a closed popup's label) — resolves, but
//!     is never emitted into the self-contained snapshot.
//!   * INCREMENTAL publish: a target that resolves but was never published
//!     (not in `ax_published_nodes`).
//!
//! Such a dangling `labelled_by` id is the SAME crash class as the fixed
//! overlay-orphan P0: `accesskit_consumer`'s `LabelledBy::Explicit` iterator
//! does `node_by_id(target).unwrap()` (`iterators.rs`) the moment VoiceOver
//! reads the control's name via `Node::label()` — a process crash. (The apply
//! itself does NOT panic: the edge is followed lazily on name read, which is
//! why these tests resolve the name through the live consumer, not just apply.)
//!
//! # What this pins (the FIXED behavior — see `attach_relations`)
//!
//! * (1) FULL-TREE, UNREACHABLE targets ⇒ every relation OMITTED; the update is
//!       self-contained; the live consumer resolves the field's name without
//!       crashing (`Ok(None)`).
//! * (2) FULL-TREE, REACHABLE targets ⇒ all three relations EMITTED; the
//!       `labelled_by` edge resolves through a REAL consumer to the label's
//!       text (band-aid-immune against a degenerate "never emit" fix).
//! * (3) INCREMENTAL, UNPUBLISHED targets ⇒ every relation OMITTED; apply +
//!       name-resolve through the consumer are crash-free.
//! * (4) INCREMENTAL, target BECOMES published a later frame ⇒ the relation
//!       APPEARS and resolves live (proves omission is per-frame liveness, not
//!       a permanent drop).
//!
//! Every arm runs the emitted `TreeUpdate`s through the shared
//! [`ConsumerHarness`] (a real `accesskit_consumer::Tree` under
//! `catch_unwind`) — the crash-freedom assertion is the band-aid-immune core.
//!
//! ## AP#18 revert-replay
//!
//! Neutering the `is_present(..)` gate in `attach_relations` (emit
//! unconditionally, the pre-fix behavior) re-REDs (1) + (3) at their "relation
//! omitted" assertions, and re-REDs the consumer crash-freedom of every arm
//! whose target is absent (`try_label_of` → `Err`).
//!
//! ## DO NOT delete / `#[ignore]` / weaken.
#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::consumer_apply::ConsumerHarness;

use std::collections::HashSet;
use std::num::NonZeroU64;

use openapp_a11y::{AccessibilityNode, AxRole};
use openapp_geo::WidgetId;
use openapp_widget::{
    build_full_ax_tree_with_lookup, publish_ax_incremental_with_lookup, AxRelations, WindowAxState,
};

fn wid(raw: u64) -> WidgetId {
    WidgetId::from_raw(NonZeroU64::new(raw).expect("non-zero"))
}
/// The deterministic WidgetId→NodeId mapping the publish path documents
/// (`node_id_for(w) = NodeId(w.raw())`).
fn nid(raw: u64) -> accesskit::NodeId {
    accesskit::NodeId(raw)
}

const FIELD: u64 = 1;
const LABEL: u64 = 2;
const HINT: u64 = 3;
const ERR: u64 = 4;

/// FIELD is an unnamed TextField (its name is meant to come from the relation);
/// LABEL/HINT/ERR are named Paragraphs — each RESOLVES via `lookup` (they are
/// live, valid AX nodes), so the pre-fix `lookup(..).is_some()` gate let their
/// relations through even when they were unreachable/unpublished.
fn lookup(id: WidgetId) -> Option<AccessibilityNode> {
    let paragraph = |name: &str| {
        Some(AccessibilityNode::new(AxRole::Paragraph).with_name(Some(name.to_string())))
    };
    match id.raw().get() {
        FIELD => Some(AccessibilityNode::new(AxRole::TextField).with_value(Some(String::new()))),
        LABEL => paragraph("Email:"),
        HINT => paragraph("Enter your work email"),
        ERR => paragraph("Required"),
        _ => None,
    }
}

/// FIELD carries all three relation edges; nothing else does.
fn all_three_relations(id: WidgetId) -> AxRelations {
    if id.raw().get() == FIELD {
        AxRelations::default()
            .with_labelled_by(wid(LABEL))
            .with_described_by(wid(HINT))
            .with_error_message(wid(ERR))
    } else {
        AxRelations::default()
    }
}

/// Every NodeId this update actually PROVIDES.
fn provided(update: &accesskit::TreeUpdate) -> HashSet<accesskit::NodeId> {
    update.nodes.iter().map(|(id, _)| *id).collect()
}

/// Band-aid-immune structural invariant covering ALL THREE relation kinds: no
/// `labelled_by` / `described_by` / `error_message` NodeId emitted by ANY node
/// may be absent from the update's provided set (a full tree is self-contained,
/// so "provided" is the whole tree). This is the exact predicate whose
/// violation crashes `accesskit_consumer`.
fn assert_no_dangling_relation(update: &accesskit::TreeUpdate) {
    let have = provided(update);
    for (id, node) in &update.nodes {
        for t in node.labelled_by() {
            assert!(
                have.contains(t),
                "DANGLING labelled_by {t:?} on node {id:?} (provided: {have:?})"
            );
        }
        for t in node.described_by() {
            assert!(
                have.contains(t),
                "DANGLING described_by {t:?} on node {id:?} (provided: {have:?})"
            );
        }
        if let Some(t) = node.error_message() {
            assert!(
                have.contains(&t),
                "DANGLING error_message {t:?} on node {id:?} (provided: {have:?})"
            );
        }
    }
}

fn field_node(update: &accesskit::TreeUpdate) -> &accesskit::Node {
    update
        .nodes
        .iter()
        .find(|(id, _)| *id == nid(FIELD))
        .map(|(_, n)| n)
        .expect("field node present")
}

/// (1) FULL-TREE — the relation targets RESOLVE but are NOT reachable in the
/// snapshot (FIELD has no children). Every relation is omitted; the snapshot is
/// self-contained; a live consumer resolves the field's name without crashing.
#[test]
fn full_tree_unreachable_relation_targets_are_omitted_and_consumer_safe() {
    let update = build_full_ax_tree_with_lookup(
        &[wid(FIELD)],
        lookup,
        |_id| Vec::new(), // FIELD has NO children — LABEL/HINT/ERR unreachable
        |_id| None,
        all_three_relations,
        None,
    );

    let field = field_node(&update);
    assert!(
        field.labelled_by().is_empty(),
        "labelled_by at an unreachable target must be OMITTED, not dangled"
    );
    assert!(
        field.described_by().is_empty(),
        "described_by at an unreachable target must be OMITTED"
    );
    assert!(
        field.error_message().is_none(),
        "error_message at an unreachable target must be OMITTED"
    );
    assert_no_dangling_relation(&update);

    // End-to-end: a real accesskit_consumer resolving the field's name must NOT
    // crash (pre-fix, the dangling labelled_by panics here).
    let harness = ConsumerHarness::seed(update);
    assert_eq!(
        harness.try_label_of(nid(FIELD)),
        Ok(None),
        "with the relation omitted the field simply has no name — and reading \
         it must not panic the consumer"
    );
}

/// (2) FULL-TREE — the relation targets ARE reachable (FIELD's children). All
/// three relations are emitted; the `labelled_by` edge resolves through a REAL
/// consumer to the label's text. This POSITIVE arm makes a "never emit
/// relations" pseudo-fix RED.
#[test]
fn full_tree_reachable_relation_targets_are_emitted_and_resolve() {
    let update = build_full_ax_tree_with_lookup(
        &[wid(FIELD)],
        lookup,
        |id| {
            if id.raw().get() == FIELD {
                vec![wid(LABEL), wid(HINT), wid(ERR)]
            } else {
                Vec::new()
            }
        },
        |_id| None,
        all_three_relations,
        None,
    );

    let field = field_node(&update);
    assert_eq!(
        field.labelled_by(),
        &[nid(LABEL)],
        "a reachable label target must carry the labelled_by edge"
    );
    assert_eq!(
        field.described_by(),
        &[nid(HINT)],
        "described_by must reach the wire"
    );
    assert_eq!(
        field.error_message(),
        Some(nid(ERR)),
        "error_message must reach the wire"
    );
    assert_no_dangling_relation(&update);

    let harness = ConsumerHarness::seed(update);
    assert_eq!(
        harness.try_label_of(nid(FIELD)),
        Ok(Some("Email:".to_string())),
        "the consumer must resolve the field's NAME by following the \
         labelled_by edge to the live label node"
    );
}

/// Seed a live consumer that already knows FIELD (published as the window
/// root's child), so an incremental re-publish of FIELD is not an orphan.
fn seed_with_field_only() -> ConsumerHarness {
    let seed = build_full_ax_tree_with_lookup(
        &[wid(FIELD)],
        |id| {
            if id.raw().get() == FIELD {
                lookup(id)
            } else {
                None
            }
        },
        |_id| Vec::new(),
        |_id| None,
        |_id| AxRelations::default(),
        None,
    );
    ConsumerHarness::seed(seed)
}

/// (3) INCREMENTAL — FIELD is dirty; its relation targets RESOLVE but were
/// never published (absent from `ax_published_nodes`). Every relation is
/// omitted; apply + name-resolve through the live consumer are crash-free.
#[test]
fn incremental_unpublished_relation_targets_are_omitted_and_consumer_safe() {
    let mut harness = seed_with_field_only();
    let mut state = WindowAxState::new();
    state.ax_dirty_set_mut().insert(wid(FIELD));

    let update = publish_ax_incremental_with_lookup(
        &mut state,
        lookup, // LABEL/HINT/ERR RESOLVE here — but are NOT published
        |_id| Vec::new(),
        |_id| None,
        all_three_relations,
        None,
    );

    let field = field_node(&update);
    assert!(
        field.labelled_by().is_empty(),
        "labelled_by at an unpublished target must be OMITTED"
    );
    assert!(
        field.described_by().is_empty(),
        "described_by at an unpublished target must be OMITTED"
    );
    assert!(
        field.error_message().is_none(),
        "error_message at an unpublished target must be OMITTED"
    );

    harness
        .apply(update)
        .expect("incremental update with omitted relations applies cleanly");
    assert_eq!(
        harness.try_label_of(nid(FIELD)),
        Ok(None),
        "reading the field's name must not crash the consumer (no dangling edge)"
    );
}

/// (4) INCREMENTAL — the label target is UNPUBLISHED in frame A (relation
/// omitted) then PUBLISHED in frame B (as FIELD's AX child, so it is reachable
/// in the update). The relation must APPEAR in frame B and resolve live — the
/// omission is per-frame liveness gating, not a permanent drop.
#[test]
fn incremental_relation_appears_once_target_publishes() {
    let mut harness = seed_with_field_only();
    let mut state = WindowAxState::new();

    // Frame A: only FIELD dirty; LABEL not yet published ⇒ relation omitted.
    state.ax_dirty_set_mut().insert(wid(FIELD));
    let frame_a = publish_ax_incremental_with_lookup(
        &mut state,
        lookup,
        |_id| Vec::new(),
        |_id| None,
        |id| {
            if id.raw().get() == FIELD {
                AxRelations::default().with_labelled_by(wid(LABEL))
            } else {
                AxRelations::default()
            }
        },
        None,
    );
    assert!(
        field_node(&frame_a).labelled_by().is_empty(),
        "frame A: LABEL is not yet live ⇒ the labelled_by edge is omitted"
    );
    harness.apply(frame_a).expect("frame A applies cleanly");
    assert_eq!(
        harness.try_label_of(nid(FIELD)),
        Ok(None),
        "frame A: field has no name yet"
    );

    // Frame B: FIELD + LABEL both dirty; LABEL is FIELD's AX child (reachable),
    // so it publishes ⇒ the labelled_by edge now attaches.
    state.ax_dirty_set_mut().insert(wid(FIELD));
    state.ax_dirty_set_mut().insert(wid(LABEL));
    let frame_b = publish_ax_incremental_with_lookup(
        &mut state,
        lookup,
        |id| {
            if id.raw().get() == FIELD {
                vec![wid(LABEL)]
            } else {
                Vec::new()
            }
        },
        |_id| None,
        |id| {
            if id.raw().get() == FIELD {
                AxRelations::default().with_labelled_by(wid(LABEL))
            } else {
                AxRelations::default()
            }
        },
        None,
    );
    assert_eq!(
        field_node(&frame_b).labelled_by(),
        &[nid(LABEL)],
        "frame B: LABEL is now live ⇒ the labelled_by edge appears"
    );
    assert_no_dangling_relation(&frame_b);

    harness.apply(frame_b).expect("frame B applies cleanly");
    assert_eq!(
        harness.try_label_of(nid(FIELD)),
        Ok(Some("Email:".to_string())),
        "frame B: the consumer resolves the field's name via the now-live edge"
    );
}
