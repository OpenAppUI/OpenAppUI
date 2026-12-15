//! **a11y-airtight Wave 3 (coverage)** — close the two fully-dark arms the
//! coverage measurer flagged in `accessibility_publish.rs`:
//!
//!  * `publish_ax_incremental` — the DIAGNOSTIC, non-lookup step-10 form
//!    (`accessibility_publish.rs:929-991`, 29 lines fully dark: production
//!    drives only the `_with_lookup*` forms). Its three mechanisms — the
//!    `ax_dirty_set` drain (one placeholder node per dirty widget), the
//!    `ax_dropped_this_frame` eviction, and the first-node focus placeholder —
//!    are exercised here against the REAL observable: the emitted `TreeUpdate`
//!    and the post-publish `WindowAxState`.
//!  * `AxRelations::with_labelled_by` / `with_described_by` / `with_error_message`
//!    (`accessibility_publish.rs:734-752`) — the out-of-crate builder path that
//!    production never uses (it builds `AxRelations` via struct literals in
//!    `runtime.rs`), asserted field-by-field + against a struct-literal oracle.
//!
//! Band-aid-immune: every assertion reads a real published value (a
//! `TreeUpdate` node/id/focus, a `WindowAxState` map entry, an `AxRelations`
//! field) — never a source string. No signals runtime is touched (pure
//! functions over synthetic state), so no `on_main` serializer is needed.
#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::WidgetId;
use openapp_widget::{publish_ax_incremental, AxRelations, WindowAxState};

fn wid(n: u64) -> WidgetId {
    WidgetId::from_raw(NonZeroU64::new(n).unwrap())
}

/// The deterministic AccessKit id the publisher mints for a widget — a pure
/// function of the `WidgetId` (`node_id_for` is crate-private; this mirrors it).
fn node_id(w: WidgetId) -> accesskit::NodeId {
    accesskit::NodeId(w.raw().get())
}

// ── publish_ax_incremental (diagnostic, non-lookup form) ────────────────────

#[test]
fn diagnostic_publish_drains_dirty_set_into_one_placeholder_node_each() {
    let (a, b) = (wid(11), wid(12));
    let mut state = WindowAxState::new();
    state.ax_dirty_set_mut().insert(a);
    state.ax_dirty_set_mut().insert(b);

    let update = publish_ax_incremental(&mut state);

    // One node per dirty widget, all placeholder GenericContainers, keyed by the
    // deterministic `node_id_for`.
    assert_eq!(update.nodes.len(), 2, "one node per dirty widget");
    for (_, node) in &update.nodes {
        assert_eq!(
            node.role(),
            accesskit::Role::GenericContainer,
            "diagnostic form emits placeholder GenericContainer nodes"
        );
    }
    let ids: std::collections::HashSet<accesskit::NodeId> =
        update.nodes.iter().map(|(id, _)| *id).collect();
    assert!(ids.contains(&node_id(a)) && ids.contains(&node_id(b)));

    // The dirty set is drained (empty) and each widget is now recorded in
    // ax_published_nodes at its minted id (the per-window accumulation contract).
    assert!(
        state.ax_dirty_set().is_empty(),
        "dirty set drained at end of publish"
    );
    assert_eq!(state.ax_published_nodes().get(&a), Some(&node_id(a)));
    assert_eq!(state.ax_published_nodes().get(&b), Some(&node_id(b)));

    // Focus placeholder is the FIRST emitted node's id (diagnostic form has no
    // real focus target), and the update is an incremental (tree: None) at ROOT.
    assert_eq!(
        update.focus, update.nodes[0].0,
        "diagnostic focus points at the first published node"
    );
    assert!(
        update.tree.is_none(),
        "incremental publish carries no full tree"
    );
    assert_eq!(update.tree_id, accesskit::TreeId::ROOT);
}

#[test]
fn diagnostic_publish_reuses_the_same_node_id_across_republishes() {
    let a = wid(21);
    let mut state = WindowAxState::new();

    state.ax_dirty_set_mut().insert(a);
    let first = publish_ax_incremental(&mut state);
    let id1 = first.nodes[0].0;

    // Re-dirty + re-publish: the id is looked-up-or-minted from
    // ax_published_nodes, so it is STABLE (AT clients never observe id reuse).
    state.ax_dirty_set_mut().insert(a);
    let second = publish_ax_incremental(&mut state);
    let id2 = second.nodes[0].0;

    assert_eq!(id1, id2, "republishing a widget reuses its minted NodeId");
    assert_eq!(id1, node_id(a));
}

#[test]
fn diagnostic_publish_evicts_dropped_nodes_and_drains_the_dropped_vec() {
    let (survivor, dropped) = (wid(31), wid(32));
    let mut state = WindowAxState::new();
    // Two widgets already published last frame; `dropped` was removed from the
    // arena mid-frame (its NodeId is queued in ax_dropped_this_frame).
    state
        .ax_published_nodes_mut()
        .insert(survivor, node_id(survivor));
    state
        .ax_published_nodes_mut()
        .insert(dropped, node_id(dropped));
    state.ax_dropped_this_frame_mut().push(node_id(dropped));

    // No dirty widgets this frame — a pure eviction frame.
    let update = publish_ax_incremental(&mut state);

    assert!(
        update.nodes.is_empty(),
        "no dirty widgets ⇒ no emitted nodes"
    );
    assert!(
        state.ax_published_nodes().contains_key(&survivor),
        "the surviving widget stays published"
    );
    assert!(
        !state.ax_published_nodes().contains_key(&dropped),
        "the dropped widget is evicted from ax_published_nodes"
    );
    assert!(
        state.ax_dropped_this_frame().is_empty(),
        "the dropped vec is drained to empty for next frame"
    );
    // No node emitted ⇒ focus falls back to the neutral window-root sentinel.
    assert_eq!(update.focus, accesskit::NodeId(0));
}

#[test]
fn diagnostic_publish_empty_state_is_a_neutral_noop_update() {
    let mut state = WindowAxState::new();
    let update = publish_ax_incremental(&mut state);
    assert!(update.nodes.is_empty());
    assert_eq!(
        update.focus,
        accesskit::NodeId(0),
        "no published node ⇒ focus is the neutral NodeId(0) sentinel"
    );
    assert!(update.tree.is_none());
    assert_eq!(update.tree_id, accesskit::TreeId::ROOT);
}

/// `WindowAxState::default()` DELEGATES to `::new()` (the footgun-avoidance
/// note on the impl: the node-id allocators seed at their reserved bases, never
/// `NodeId(0)`). Every other test constructs via `::new()`, leaving the
/// `Default` path dark; this pins the delegation so an empty publish over a
/// `default()`-seeded state produces the SAME neutral no-op update as a
/// `new()`-seeded one. A future edit that made `Default` diverge from `new`
/// (e.g. a `#[derive(Default)]` seeding the allocators at `NodeId(0)`) REDs
/// here.
#[test]
fn window_ax_state_default_delegates_to_new() {
    let mut via_default = WindowAxState::default();
    let update = publish_ax_incremental(&mut via_default);
    // Same neutral no-op shape as `diagnostic_publish_empty_state_is_a_neutral_noop_update`.
    assert!(update.nodes.is_empty());
    assert_eq!(update.focus, accesskit::NodeId(0));
    assert!(update.tree.is_none());
    assert_eq!(update.tree_id, accesskit::TreeId::ROOT);
}

// ── AxRelations builders (out-of-crate construction path) ────────────────────

#[test]
fn axrelations_builders_set_each_field_independently() {
    let (label, hint, err) = (wid(41), wid(42), wid(43));

    // Each builder sets exactly its own field, leaving the others untouched.
    let only_label = AxRelations::default().with_labelled_by(label);
    assert_eq!(only_label.labelled_by, Some(label));
    assert_eq!(only_label.described_by, None);
    assert_eq!(only_label.error_message, None);

    let only_hint = AxRelations::default().with_described_by(hint);
    assert_eq!(only_hint.described_by, Some(hint));
    assert_eq!(only_hint.labelled_by, None);
    assert_eq!(only_hint.error_message, None);

    let only_err = AxRelations::default().with_error_message(err);
    assert_eq!(only_err.error_message, Some(err));
    assert_eq!(only_err.labelled_by, None);
    assert_eq!(only_err.described_by, None);
}

#[test]
fn axrelations_builder_chain_equals_the_struct_literal_oracle() {
    let (label, hint, err) = (wid(51), wid(52), wid(53));
    let built = AxRelations::default()
        .with_labelled_by(label)
        .with_described_by(hint)
        .with_error_message(err);

    // All three edges resolve on the same value (order-independent — builders
    // compose). `AxRelations` is `#[non_exhaustive]` so the out-of-crate oracle
    // is field-by-field, not a struct literal.
    assert_eq!(built.labelled_by, Some(label));
    assert_eq!(built.described_by, Some(hint));
    assert_eq!(built.error_message, Some(err));

    // Builder order does not matter — a differently-ordered chain is EQUAL
    // (derived PartialEq over all fields).
    let reordered = AxRelations::default()
        .with_error_message(err)
        .with_labelled_by(label)
        .with_described_by(hint);
    assert_eq!(built, reordered, "builder composition is order-independent");

    // A later builder call OVERWRITES (consuming setter, latest-wins).
    let overwritten = built.with_labelled_by(wid(99));
    assert_eq!(overwritten.labelled_by, Some(wid(99)));
    assert_eq!(
        overwritten.described_by,
        Some(hint),
        "unrelated fields survive"
    );
}
