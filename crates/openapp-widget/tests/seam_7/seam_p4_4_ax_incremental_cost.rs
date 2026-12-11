//! P4.4-fix1 AP#15 diagnostic 1 (REWRITE) — INCREMENTAL publish
//! **cost** contract, pinned as work.
//!
//! # What this pins (post-P4.4-fix1)
//!
//! Pre-P4.4-fix1 this diagnostic asserted ONLY `update.nodes.len() == 1`
//! given an `ax_dirty_set` with one widget — a STRUCTURAL pin on the
//! incremental shape (N-emitted-equals-N-dirty) but NOT a cost pin. The
//! forensic audit (`a32133fb5c25227d7` 2026-05-19) flagged this as a
//! load-bearing-diagnostic violation: AP#15 mandates the diagnostic
//! observe the COST it claims, not a structural proxy.
//!
//! Post-P4.4-fix1 this diagnostic pins the COST as WORK (card `w5-67`
//! replaced a `< 1ms` wall-clock ceiling with it):
//! 1. **Incremental cardinality** — `update.nodes.len() == 1` given a
//!    10000-widget conceptual tree with exactly 1 dirty widget.
//! 2. **O(dirty) callbacks** — `lookup` exactly once, and `children_of` /
//!    `bounds_of` / `labelled_of` at most their per-node counts (1 / 2 / 2)
//!    per dirty node. A full-tree walk over 10000 widgets reads ~10000 in
//!    whichever callback it walks (ARCH §12.6:4795-4801).
//!
//! # Mechanism witness (AP#18 load-bearing)
//!
//! Replace `publish_ax_incremental_with_lookup`'s loop body with a
//! full-arena walk (`state.ax_published_nodes.keys().chain(state.ax_dirty_set.iter())`)
//! — the lookup count reads 10000 instead of 1.
//!
//! # Why allocate 10000 conceptual widgets
//!
//! The diagnostic does NOT allocate a real arena — it seeds
//! `ax_published_nodes` directly with 10000 `WidgetId → NodeId` map
//! entries to simulate the post-warmup-tree state (every widget
//! published last frame). The dirty-set has exactly 1 entry. The
//! lookup closure returns a real `AccessibilityNode` for the dirty
//! widget + `None` for everything else. This pins the diagnostic to
//! the publish-step body's `ax_dirty_set` walk — NOT to the test's
//! arena-construction cost (which would dwarf the publish-step cost).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::WidgetId;
use openapp_widget::{publish_ax_incremental_with_lookup, WindowAxState};

/// Construct a `WidgetId` from a non-zero `u64`.
fn synth_widget_id(raw: u64) -> WidgetId {
    let nz = NonZeroU64::new(raw).expect("raw must be non-zero");
    WidgetId::from_raw(nz)
}

// SEAM-TEST-TAXONOMY: cell=D3 × L8; kind=work-count (AP#15); mechanism=publish_ax_incremental_with_lookup over a 10000-widget published map with 1 dirty widget emits exactly 1 node, invokes lookup exactly once, and each per-node callback at most its per-node count (children_of 1, bounds_of 2, labelled_of 2) — a full-tree walk reads ~10000 in any of them (card w5-67 replaced a <1ms wall-clock ceiling)
#[test]
fn p4_4_fix1_incremental_publish_does_o_dirty_work_with_one_dirty_in_10k() {
    // Seed a state representing a 10000-widget tree post-warmup
    // (every widget already published last frame). Insert the
    // baseline-NodeId for each conceptual widget directly into
    // ax_published_nodes so the publish-step body's lookup-or-mint arm
    // hits the existing-entry case (the production hot path for steady-
    // state apps where widget identity is stable across frames).
    let mut state = WindowAxState::new();
    const TREE_SIZE: u64 = 10_000;
    for raw in 1..=TREE_SIZE {
        let wid = synth_widget_id(raw);
        state
            .ax_published_nodes_mut()
            .insert(wid, accesskit::NodeId(raw));
    }

    // Mark exactly ONE widget dirty.
    let dirty_widget = synth_widget_id(1234);
    state.ax_dirty_set_mut().insert(dirty_widget);

    // Lookup closure: return Some(node) for the dirty widget, None
    // for everything else (post-mount widgets without recent
    // accessibility changes return None from `Widget::accessibility()`
    // when their internal AT-publishable state is unchanged this
    // frame). The publish-step body should ONLY invoke this closure
    // for ids in `ax_dirty_set` — calling it for every conceptual
    // widget would defeat the incremental contract.
    let mut lookup_invocations: usize = 0;
    let lookup = |id: WidgetId| -> Option<openapp_widget::AccessibilityNode> {
        lookup_invocations += 1;
        if id == dirty_widget {
            Some(
                openapp_widget::AccessibilityNode::new(openapp_a11y::AxRole::Paragraph)
                    .with_name(Some("Counter value".to_string()))
                    .with_value(Some("1".to_string())),
            )
        } else {
            None
        }
    };

    // Count every per-node callback the publish step makes (Contract 2).
    let (children_calls, bounds_calls, relation_calls) = (
        std::cell::Cell::new(0usize),
        std::cell::Cell::new(0usize),
        std::cell::Cell::new(0usize),
    );
    let update = publish_ax_incremental_with_lookup(
        &mut state,
        lookup,
        |_id| {
            children_calls.set(children_calls.get() + 1);
            Vec::new()
        },
        |_id| {
            bounds_calls.set(bounds_calls.get() + 1);
            None
        },
        |_id| {
            relation_calls.set(relation_calls.get() + 1);
            openapp_widget::AxRelations::default()
        },
        None,
    );

    // ── Contract 1: incremental cardinality (structural carry-over). ──
    //
    // The publish step emits EXACTLY ONE node — the dirty widget.
    // A full-tree walk would emit 10000.
    assert_eq!(
        update.nodes.len(),
        1,
        "publish_ax_incremental_with_lookup must emit exactly 1 node when \
         ax_dirty_set has 1 entry (full-tree-walk anti-shape would emit 10000 — \
         ARCH §12.6:4812-4849)"
    );

    // ── Contract 1b: lookup closure invoked only for dirty widgets. ──
    //
    // The publish step calls `lookup(widget_id)` once per ax_dirty_set
    // entry — NOT once per ax_published_nodes entry. A regression
    // where the publish iterates over the full published map (rather
    // than ax_dirty_set) would invoke lookup 10000 times.
    assert_eq!(
        lookup_invocations, 1,
        "publish_ax_incremental_with_lookup must invoke the lookup closure exactly \
         once (= ax_dirty_set.len()); got {} invocations — full-tree walk would \
         invoke 10000 times. Mechanism witness: revert the
         `for widget_id in dirty_ids` loop bound to `for widget_id in
         state.ax_published_nodes().keys().copied().collect::<Vec<_>>()` and this
         assertion FAILS at 10000 invocations.",
        lookup_invocations
    );

    // ── Contract 2: every per-node callback is O(dirty), not O(tree). ──
    //
    // Card w5-67: this used to be a wall-clock `< 1ms` ceiling. The cost it
    // meant IS the work: the publish step resolves a node's children, box and
    // relations only for the nodes it emits. Per dirty node, from the publish
    // body (`publish_ax_incremental_with_lookup_text_and_grids`):
    // - `children_of` once (its children list);
    // - `bounds_of` twice: the node's own box (`attach_bounds`) and the anchor
    //   its synthetic child families (text runs, collection items) compose
    //   against (`parent_bounds`);
    // - `labelled_of` twice in a debug build: the unnamed-interactive warn
    //   heuristic (`cfg(debug_assertions)`) and the deferred relation pass.
    // A walk over the 10 000 published nodes in any of them reads ~10 000.
    let dirty = state.ax_dirty_set().len().max(1);
    for (callback, calls, per_node) in [
        ("children_of", children_calls.get(), 1),
        ("bounds_of", bounds_calls.get(), 2),
        ("labelled_of", relation_calls.get(), 2),
    ] {
        assert!(
            calls <= per_node * dirty,
            "publish_ax_incremental_with_lookup invoked {callback} {calls} times for {dirty} \
             dirty widget(s) in a 10 000-widget tree (at most {per_node} per dirty node: the \
             incremental publish is O(dirty), not O(tree))"
        );
    }

    // ── Contract 3: TreeUpdate.tree is None (incremental update, ────
    //                not full-tree republish). ─────────────────────
    //
    // A full-tree republish would set `tree: Some(Tree::new(...))`
    // with the entire tree rooted at the publish-step's window-root.
    // An incremental publish sets `tree: None` because the AT client
    // already has the full tree from the previous frame's publish;
    // we only need to communicate the changed nodes.
    assert!(
        update.tree.is_none(),
        "incremental publish must NOT set `update.tree` — that's the full-tree \
         republish anti-shape per ARCH §12.6:4795-4801"
    );
}
