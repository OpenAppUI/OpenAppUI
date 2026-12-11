//! **a11y-airtight (coverage) — the item-attach / owner / composition dark arms
//! of `publish_ax_incremental_with_lookup_and_text` the witness union never
//! drove.** Companion to `cov_a11y_incremental_text_geometry_and_reemit`, which
//! closed the TEXT-run legs + the NON-collection re-emit-surviving-parent arm.
//! This file closes the ITEM-owner arms of the same publisher:
//!
//!  * **text-run owner drop on UNPUBLISH** (`accessibility_publish.rs:1392-1396`).
//!    A widget that previously published `TextRun` children whose
//!    `accessibility()` flips to `None` (unmount / suppression) must drop its
//!    `ax_text_run_owner` reverse edges — not just the still-publishing
//!    Some→None text-flip arm (already covered). Otherwise a stale run node
//!    dangles in the owner map and an inbound `SetTextSelection` mis-routes.
//!  * **re-emit-surviving-COLLECTION-parent** (`:1435-1446` + the child push).
//!    The #05 re-emit arm re-publishes a surviving parent when a resident child
//!    stops publishing. When that parent is itself a COLLECTION (its
//!    `accessibility_items()` is `Some`), the re-emit must RE-ATTACH its
//!    synthetic item children — an empty children list would sever every row in
//!    the consumer. The non-collection arm is covered; the collection arm is
//!    the dark one.
//!  * **items + text on ONE widget** (the CodeArea-meets-items composition). A
//!    single widget publishing BOTH `accessibility_text()` runs AND an
//!    `accessibility_items()` collection realizes BOTH sets of synthetic
//!    children under its node in one publish.
//!  * **item key collision across two widgets.** Two independent collections
//!    each publishing an item with the SAME `key` mint DISTINCT synthetic node
//!    ids (the map is keyed on `(widget, key)`, never the bare key) with
//!    independent owner edges.
//!  * **per-window item isolation (machinery tier).** Two `WindowAxState`s each
//!    publishing the same `(widget, key)` collection own SEPARATE node id spaces
//!    and owner maps; shedding one window's items never touches the other's.
//!
//! Band-aid-immune: every assertion reads a published `accesskit` node/id or a
//! post-publish `WindowAxState` map entry — never a source string. Pure
//! functions over synthetic closures ⇒ no signals runtime ⇒ no `on_main`.
#![forbid(unsafe_code)]

use openapp_widget::AxTextRunDirection as _;
use std::num::NonZeroU64;

use openapp_geo::WidgetId;
use openapp_widget::{publish_ax_incremental_with_lookup_and_text, AxRelations, WindowAxState};
use openapp_widget::{
    AccessibilityNode, AxItem, AxItemCollection, AxRole, AxTextContent, AxTextRun,
};

fn wid(n: u64) -> WidgetId {
    WidgetId::from_raw(NonZeroU64::new(n).unwrap())
}
fn node_id(w: WidgetId) -> accesskit::NodeId {
    accesskit::NodeId(w.raw().get())
}

fn listbox(name: &str) -> AccessibilityNode {
    AccessibilityNode::new(AxRole::ListBox).with_name(Some(name.into()))
}
fn editor(value: &str) -> AccessibilityNode {
    AccessibilityNode::new(AxRole::MultilineTextField)
        .with_name(Some("editor".into()))
        .with_value(Some(value.into()))
}

/// A `ListItem` item node for `(key, name)`.
fn item(key: u64, position: usize, name: &str) -> AxItem {
    AxItem::new(
        key,
        position,
        AccessibilityNode::new(AxRole::ListItem).with_name(Some(name.into())),
    )
    // Widget-local band, one row per `position` (22 logical px tall) — the
    // shape a flat collection publishes. These arms drive `bounds_of ==
    // None`, so the composition yields a frameless node (the documented
    // degradation); the GEOMETRY contract itself is pinned by
    // `behav_a11y_collection_item_nodes_consumer` + the item-bounds witness.
    .with_rect(Some([0.0, position as f32 * 22.0, 100.0, 22.0]))
}

fn collection(total: usize, items: Vec<AxItem>) -> AxItemCollection {
    AxItemCollection::new(total, items)
}

fn plain_run(text: &str) -> AxTextRun {
    AxTextRun::new(text, text.chars().map(|c| c.len_utf8() as u8).collect())
        .with_layout_direction(openapp_geo::LayoutDirection::Ltr)
}

fn list_items(update: &accesskit::TreeUpdate) -> Vec<(accesskit::NodeId, &accesskit::Node)> {
    update
        .nodes
        .iter()
        .filter(|(_, n)| n.role() == accesskit::Role::ListItem)
        .map(|(id, n)| (*id, n))
        .collect()
}
fn text_runs(update: &accesskit::TreeUpdate) -> usize {
    update
        .nodes
        .iter()
        .filter(|(_, n)| n.role() == accesskit::Role::TextRun)
        .count()
}

// ════════════════════════════════════════════════════════════════════════
// text-run owner drop on UNPUBLISH: an editor that published TextRun children
// then flips accessibility() → None drops its ax_text_run_owner edges.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn unpublishing_text_widget_drops_its_text_run_owner_edges() {
    let ed = wid(60);
    let content = AxTextContent::new(vec![plain_run("a"), plain_run("b")]);
    let mut state = WindowAxState::new();

    // Frame 1: the editor publishes + owns two synthetic run ids.
    state.ax_dirty_set_mut().insert(ed);
    let c1 = content.clone();
    let _ = publish_ax_incremental_with_lookup_and_text(
        &mut state,
        |id: WidgetId| (id == ed).then(|| editor("ab")),
        |_: WidgetId| Vec::<WidgetId>::new(),
        |_: WidgetId| None,
        |_: WidgetId| AxRelations::default(),
        move |id: WidgetId| (id == ed).then(|| c1.clone()),
        |_: WidgetId| None::<AxItemCollection>,
        1.0,
        Some(ed),
    );
    assert_eq!(state.ax_text_run_owner().len(), 2, "two owner edges seeded");
    let run_ids = state.ax_text_run_nodes()[&ed].clone();

    // Frame 2: the editor UNPUBLISHES (accessibility() → None). This is the
    // removal path (not the still-publishing text-flip arm) — its stale run ids
    // and owner edges must go with it.
    state.ax_dirty_set_mut().insert(ed);
    let update = publish_ax_incremental_with_lookup_and_text(
        &mut state,
        |_: WidgetId| None, // editor no longer publishes at all
        |_: WidgetId| Vec::<WidgetId>::new(),
        |_: WidgetId| None,
        |_: WidgetId| AxRelations::default(),
        |_: WidgetId| None,
        |_: WidgetId| None::<AxItemCollection>,
        1.0,
        Some(ed),
    );

    assert!(
        !state.ax_text_run_nodes().contains_key(&ed),
        "the unpublishing widget's run-id record is removed"
    );
    for rid in &run_ids {
        assert!(
            !state.ax_text_run_owner().contains_key(rid),
            "each stale run's owner edge is dropped so no inbound selection \
             mis-routes to a dead widget"
        );
    }
    assert!(
        state.ax_text_run_owner().is_empty(),
        "owner map fully drained"
    );
    assert_eq!(
        text_runs(&update),
        0,
        "no TextRun node survives the unpublish"
    );
    assert!(
        !update.nodes.iter().any(|(id, _)| *id == node_id(ed)),
        "the editor node itself is gone"
    );
}

// ════════════════════════════════════════════════════════════════════════
// re-emit-surviving-COLLECTION-parent: a collection parent (its
// accessibility_items() is Some) re-attaches its item children when a resident
// NON-item child stops publishing and forces the parent's re-emission.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn reemitted_collection_parent_reattaches_its_item_children() {
    let parent = wid(70); // a ListBox that ALSO owns synthetic item rows
    let child = wid(71); // a plain (non-item) resident child that will unpublish
    let sibling = wid(72); // a second resident child that SURVIVES the frame

    let coll = collection(2, vec![item(100, 0, "alpha"), item(101, 1, "beta")]);

    let button =
        |name: &'static str| AccessibilityNode::new(AxRole::Button).with_name(Some(name.into()));

    // Frame 1: parent (collection) + both children publish; parent lists both.
    let mut state = WindowAxState::new();
    state.ax_dirty_set_mut().insert(parent);
    state.ax_dirty_set_mut().insert(child);
    state.ax_dirty_set_mut().insert(sibling);
    let coll1 = coll.clone();
    let _ = publish_ax_incremental_with_lookup_and_text(
        &mut state,
        move |id: WidgetId| {
            if id == parent {
                Some(listbox("Notes"))
            } else if id == child {
                Some(button("header"))
            } else if id == sibling {
                Some(button("footer"))
            } else {
                None
            }
        },
        move |id: WidgetId| {
            if id == parent {
                vec![child, sibling]
            } else {
                Vec::new()
            }
        },
        |_: WidgetId| None,
        |_: WidgetId| AxRelations::default(),
        |_: WidgetId| None,
        move |id: WidgetId| (id == parent).then(|| coll1.clone()),
        1.0,
        None,
    );
    assert_eq!(state.ax_parent_of().get(&child), Some(&parent));
    let item_alpha = state.ax_item_nodes()[&(parent, 100)];
    let item_beta = state.ax_item_nodes()[&(parent, 101)];

    // Frame 2: ONLY the child is dirty and it STOPS publishing; the parent is
    // not dirty but the SIBLING keeps publishing. The #05 arm re-emits the
    // parent — and because the parent is a COLLECTION, it MUST re-attach its
    // item children (an empty children list would sever the rows) AND re-push
    // its surviving arena child (the sibling).
    state.ax_dirty_set_mut().insert(child);
    let coll2 = coll.clone();
    let update = publish_ax_incremental_with_lookup_and_text(
        &mut state,
        move |id: WidgetId| {
            if id == parent {
                Some(listbox("Notes"))
            } else if id == sibling {
                Some(button("footer"))
            } else {
                None // child gone
            }
        },
        move |id: WidgetId| {
            // child filtered out; the surviving sibling remains an AX child.
            if id == parent {
                vec![sibling]
            } else {
                Vec::new()
            }
        },
        |_: WidgetId| None,
        |_: WidgetId| AxRelations::default(),
        |_: WidgetId| None,
        move |id: WidgetId| (id == parent).then(|| coll2.clone()),
        1.0,
        None,
    );

    // The re-emitted parent still lists its two item children (NOT an empty
    // list — the rows survive), and both ListItem nodes are re-published.
    let (_, parent_node) = update
        .nodes
        .iter()
        .find(|(id, _)| *id == node_id(parent))
        .expect("the surviving collection parent is re-emitted");
    let kids: Vec<accesskit::NodeId> = parent_node.children().to_vec();
    assert!(
        kids.contains(&item_alpha) && kids.contains(&item_beta),
        "the re-emitted collection parent RE-ATTACHES its synthetic item \
         children (reusing the stable keyed ids), not an empty list"
    );
    assert!(
        kids.contains(&node_id(sibling)),
        "the re-emitted parent also re-pushes its surviving arena child (the \
         sibling) — the child-push loop runs during re-emission"
    );
    assert_eq!(
        state.ax_parent_of().get(&sibling),
        Some(&parent),
        "the surviving sibling's reverse edge is re-stamped by the re-emit loop"
    );
    let published_items: Vec<accesskit::NodeId> =
        list_items(&update).into_iter().map(|(id, _)| id).collect();
    assert!(
        published_items.contains(&item_alpha) && published_items.contains(&item_beta),
        "both item rows are re-published in the re-emit update"
    );
    // The item owner edges survive (a subsequent inbound press still resolves).
    assert_eq!(state.ax_item_owner().get(&item_alpha), Some(&(parent, 100)));
    assert_eq!(state.ax_item_owner().get(&item_beta), Some(&(parent, 101)));
    // The unpublishing child is gone.
    assert!(!update.nodes.iter().any(|(id, _)| *id == node_id(child)));
    assert!(!state.ax_parent_of().contains_key(&child));
}

// ════════════════════════════════════════════════════════════════════════
// items + text on ONE widget (the CodeArea-meets-items composition): a single
// node realizes BOTH its TextRun children AND its item children in one publish.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn one_widget_publishes_both_text_runs_and_item_children() {
    let w = wid(80);
    let content = AxTextContent::new(vec![plain_run("x"), plain_run("y")]);
    let coll = collection(2, vec![item(1, 0, "row-a"), item(2, 1, "row-b")]);

    let mut state = WindowAxState::new();
    state.ax_dirty_set_mut().insert(w);
    let c = content.clone();
    let k = coll.clone();
    let update = publish_ax_incremental_with_lookup_and_text(
        &mut state,
        |id: WidgetId| (id == w).then(|| editor("xy")),
        |_: WidgetId| Vec::<WidgetId>::new(),
        |_: WidgetId| None,
        |_: WidgetId| AxRelations::default(),
        move |id: WidgetId| (id == w).then(|| c.clone()),
        move |id: WidgetId| (id == w).then(|| k.clone()),
        1.0,
        Some(w),
    );

    // Both synthetic child sets attach under the same widget in one publish.
    assert_eq!(text_runs(&update), 2, "both TextRun children publish");
    assert_eq!(list_items(&update).len(), 2, "both item children publish");
    assert_eq!(
        state.ax_text_run_nodes().get(&w).map(|v| v.len()),
        Some(2),
        "the widget owns two run ids"
    );
    assert!(
        state.ax_item_nodes().contains_key(&(w, 1)) && state.ax_item_nodes().contains_key(&(w, 2)),
        "the same widget owns two item ids keyed on (widget, key)"
    );
    // The node lists BOTH run children and item children.
    let (_, node) = update
        .nodes
        .iter()
        .find(|(id, _)| *id == node_id(w))
        .expect("the composed widget publishes");
    let run_ids: Vec<accesskit::NodeId> = state.ax_text_run_nodes()[&w].clone();
    let item_ids = [
        state.ax_item_nodes()[&(w, 1)],
        state.ax_item_nodes()[&(w, 2)],
    ];
    let kids = node.children();
    assert!(
        run_ids.iter().all(|r| kids.contains(r)),
        "the node parents its TextRun children"
    );
    assert!(
        item_ids.iter().all(|i| kids.contains(i)),
        "the node ALSO parents its item children"
    );
}

// ════════════════════════════════════════════════════════════════════════
// item key collision across two widgets: the same bare key from two different
// collections mints DISTINCT synthetic ids (keyed on (widget, key)).
// ════════════════════════════════════════════════════════════════════════
#[test]
fn same_item_key_in_two_widgets_mints_distinct_nodes() {
    let a = wid(90);
    let b = wid(91);
    // BOTH collections publish an item with the identical key 0.
    let ca = collection(1, vec![item(0, 0, "a-zero")]);
    let cb = collection(1, vec![item(0, 0, "b-zero")]);

    let mut state = WindowAxState::new();
    state.ax_dirty_set_mut().insert(a);
    state.ax_dirty_set_mut().insert(b);
    let update = publish_ax_incremental_with_lookup_and_text(
        &mut state,
        |id: WidgetId| {
            if id == a {
                Some(listbox("A"))
            } else if id == b {
                Some(listbox("B"))
            } else {
                None
            }
        },
        |_: WidgetId| Vec::<WidgetId>::new(),
        |_: WidgetId| None,
        |_: WidgetId| AxRelations::default(),
        |_: WidgetId| None,
        move |id: WidgetId| {
            if id == a {
                Some(ca.clone())
            } else if id == b {
                Some(cb.clone())
            } else {
                None
            }
        },
        1.0,
        None,
    );

    let id_a0 = state.ax_item_nodes()[&(a, 0)];
    let id_b0 = state.ax_item_nodes()[&(b, 0)];
    assert_ne!(
        id_a0, id_b0,
        "the same bare key 0 in two widgets mints DISTINCT node ids — the map \
         is keyed on (widget, key), never the bare key"
    );
    // Each owner edge points back at its OWN widget.
    assert_eq!(state.ax_item_owner().get(&id_a0), Some(&(a, 0)));
    assert_eq!(state.ax_item_owner().get(&id_b0), Some(&(b, 0)));
    // Both distinct rows are published.
    let published: Vec<accesskit::NodeId> =
        list_items(&update).into_iter().map(|(id, _)| id).collect();
    assert!(published.contains(&id_a0) && published.contains(&id_b0));
}

// ════════════════════════════════════════════════════════════════════════
// per-window item isolation (machinery tier): two WindowAxStates each publish
// the SAME (widget, key) collection — independent node id spaces + owner maps.
// Shedding one window's items never disturbs the other.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn two_windows_own_independent_item_id_spaces() {
    let w = wid(95);
    let coll = collection(1, vec![item(7, 0, "row")]);

    let publish = |state: &mut WindowAxState, items: Option<AxItemCollection>| {
        state.ax_dirty_set_mut().insert(w);
        publish_ax_incremental_with_lookup_and_text(
            state,
            |id: WidgetId| (id == w).then(|| listbox("W")),
            |_: WidgetId| Vec::<WidgetId>::new(),
            |_: WidgetId| None,
            |_: WidgetId| AxRelations::default(),
            |_: WidgetId| None,
            move |id: WidgetId| if id == w { items.clone() } else { None },
            1.0,
            None,
        )
    };

    let mut win1 = WindowAxState::new();
    let mut win2 = WindowAxState::new();
    let _ = publish(&mut win1, Some(coll.clone()));
    let _ = publish(&mut win2, Some(coll.clone()));

    let id1 = win1.ax_item_nodes()[&(w, 7)];
    let id2 = win2.ax_item_nodes()[&(w, 7)];
    // Each window minted from its OWN reserved allocator base ⇒ the same
    // (widget, key) resolves to the same id per window; the owner maps are
    // independent HashMaps.
    assert_eq!(id1, id2, "each window mints from its own base ⇒ parity");
    assert_eq!(win1.ax_item_owner().get(&id1), Some(&(w, 7)));
    assert_eq!(win2.ax_item_owner().get(&id2), Some(&(w, 7)));

    // Window 1's collection flips to None (it sheds its items); window 2 is
    // untouched — its owner edge and node record survive.
    let _ = publish(&mut win1, None);
    assert!(
        !win1.ax_item_owner().contains_key(&id1),
        "window 1 sheds its item owner edge"
    );
    assert!(
        !win1.ax_item_nodes().contains_key(&(w, 7)),
        "window 1 sheds its item node record"
    );
    assert_eq!(
        win2.ax_item_owner().get(&id2),
        Some(&(w, 7)),
        "window 2's item is UNTOUCHED by window 1's shed — per-window isolation"
    );
    assert!(win2.ax_item_nodes().contains_key(&(w, 7)));
}
