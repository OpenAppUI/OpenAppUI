//! **container-item-nodes (a11y-airtight) — DEFAULT per-row `TreeItem` nodes
//! for `Tree`, driven through a REAL runtime + a REAL
//! `accesskit_consumer::Tree`.**
//!
//! The flat-collection cluster (`cov_a11y_items_consumer.rs`) pinned
//! `ListView` / `VirtualList` / `TableView`. This file pins the HIERARCHICAL
//! member: a named `Tree` emits its VISIBLE (expanded-path) rows as `TreeItem`
//! children BY DEFAULT — each NAMED from the node's own `label` source, stamped
//! `position_in_set` / `size_of_set`, carrying the live selection, the
//! expandable rows' expanded/collapsed state, and its zero-based AccessKit nesting `level` —
//! all resolved THROUGH the consumer's own node walk (never a raw update,
//! never a source string), with ZERO developer a11y code beyond naming the tree.
//!
//! What it pins (the AP#18 load-bearing behaviours of `Tree`'s
//! `accessibility_items` / `accessibility_item_action` impls):
//!
//! * **Enumeration + parenting + "N of M" + level.** An expanded, named tree
//!   publishes its visible rows as `TreeItem` children of the container, each
//!   labelled from `BasicTreeNodeView::label`, stamped `position_in_set` /
//!   `size_of_set`, carrying its raw `Level` (root = 0, its children = 1).
//! * **Expanded/collapsed carry.** An expandable row carries `is_expanded`;
//!   a leaf carries none. Collapsing the root drops its children from the
//!   window (they are shed — no ghost) AND republishes the root as collapsed.
//! * **Live per-row selection + flip republish.** The selected row's item node
//!   reports `is_selected == true` through the consumer; a selection flip
//!   republishes with the swapped states.
//! * **Inbound Click selects the node.** Dispatch to a row's item node
//!   selects that node through the `selected_id` Signal. Native speech is not tested.
//!
//! AP#18 reverts that re-RED this file live in `tree/widget.rs`: deleting the
//! `accessibility_items` override drops all item nodes; using the node id
//! instead of the visible-preorder index as key/position breaks the inbound
//! resolve; dropping the `expanded`/`level` carry nulls those assertions;
//! deleting the `select` call in `accessibility_item_action` leaves the row
//! inert.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use openapp_widgets::Accessible as _;

use common::consumer_apply::ConsumerHarness;
use common::on_main;

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Arc;

use openapp_geo::Size;
use openapp_paint::{test_support::mock::MockPainter, Painter};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::adapter_handle::{AdapterBackend, AdapterHandle};
use openapp_widget::Runtime;
use openapp_widget::{register_action_handler, ActionRequestRouter};
use openapp_widgets::Tree;

const VIEWPORT: Size = Size {
    width: 320.0,
    height: 400.0,
};

// ─── Minimal model: root(0) with three children [1,2,3]; child 1 (One) is
//     itself expandable with one child 4 (One-A). ─────────────────────────
#[derive(Clone)]
struct MockNode {
    label: String,
    expandable: bool,
}
impl MockNode {
    fn label(&self) -> &str {
        &self.label
    }
    fn is_expandable(&self) -> bool {
        self.expandable
    }
}

impl std::fmt::Display for MockNode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}
struct MockModel {
    notifier: openapp_model::TreeNotifier,
    nodes: Vec<MockNode>,
}
impl MockModel {
    fn new() -> Self {
        Self {
            notifier: Default::default(),
            nodes: vec![
                MockNode {
                    label: "Root".into(),
                    expandable: true,
                }, // 0
                MockNode {
                    label: "One".into(),
                    expandable: true,
                }, // 1
                MockNode {
                    label: "Two".into(),
                    expandable: false,
                }, // 2
                MockNode {
                    label: "Three".into(),
                    expandable: false,
                }, // 3
                MockNode {
                    label: "One-A".into(),
                    expandable: false,
                }, // 4
            ],
        }
    }
}
impl openapp_model::TreeNavigation for MockModel {
    type NodeId = u32;
    fn root_untracked(&self) -> u32 {
        0
    }
    fn child_slots_untracked(&self, id: Self::NodeId) -> openapp_model::TreeChildren<Self::NodeId> {
        openapp_model::TreeChildren::dense(match id {
            0 => vec![1, 2, 3],
            1 => vec![4],
            _ => vec![],
        })
    }
}

impl openapp_model::ModelPublisher for MockModel {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        self.notifier.clone()
    }
}

impl openapp_model::TreeModel for MockModel {
    type Item = MockNode;

    fn parent_untracked(&self, id: u32) -> Option<u32> {
        openapp_widgets_testkit::tree_parent_by_search(self, id)
    }

    fn item_untracked(&self, id: u32) -> Option<MockNode> {
        let node: &MockNode = { &self.nodes[id as usize] };
        Some(node.clone())
    }

    fn is_expandable_untracked(&self, id: u32) -> bool {
        let node: &MockNode = { &self.nodes[id as usize] };
        node.is_expandable()
    }
}

fn expanded_set(ids: &[u32]) -> HashSet<u32> {
    ids.iter().copied().collect()
}

struct RecordingBackend {
    updates: Rc<RefCell<Vec<accesskit::TreeUpdate>>>,
}
impl openapp_widget::AdapterBackendSeal for RecordingBackend {}
impl AdapterBackend for RecordingBackend {
    fn update_if_active(&self, update: openapp_widget::AxTreeUpdate) {
        let update = update.into_accesskit();
        self.updates.borrow_mut().push(update);
    }
}

fn frame(rt: &mut Runtime) {
    let mut painter = MockPainter::new();
    rt.tick(&[], VIEWPORT, &mut painter as &mut dyn Painter);
}

fn install(
    rt: &mut Runtime,
) -> (
    Rc<RefCell<Vec<accesskit::TreeUpdate>>>,
    Arc<ActionRequestRouter>,
) {
    let updates: Rc<RefCell<Vec<accesskit::TreeUpdate>>> = Rc::new(RefCell::new(Vec::new()));
    let recorder = RecordingBackend {
        updates: Rc::clone(&updates),
    };
    let router = Arc::new(register_action_handler(|_req| {}));
    let router_for_test = Arc::clone(&router);
    rt.set_adapter_handle(AdapterHandle::new(Box::new(recorder), router));
    (updates, router_for_test)
}

fn item_id_by_label(update: &accesskit::TreeUpdate, name: &str) -> Option<accesskit::NodeId> {
    update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == accesskit::Role::TreeItem && n.label() == Some(name))
        .map(|(id, _)| *id)
}

fn container_id(update: &accesskit::TreeUpdate) -> accesskit::NodeId {
    update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == accesskit::Role::Tree)
        .map(|(id, _)| *id)
        .expect("a Tree container node must be published")
}

fn is_expanded_in(update: &accesskit::TreeUpdate, id: accesskit::NodeId) -> Option<bool> {
    update
        .nodes
        .iter()
        .find(|(nid, _)| *nid == id)
        .and_then(|(_, n)| n.is_expanded())
}

fn send(router: &ActionRequestRouter, action: accesskit::Action, target: accesskit::NodeId) {
    router.at_thread_send(accesskit::ActionRequest {
        action,
        target_tree: accesskit::TreeId::ROOT,
        target_node: target,
        data: None,
    });
}

// ════════════════════════════════════════════════════════════════════════
// Enumeration + parenting + position/size + level + expanded, THROUGH the
// consumer; then a selection flip + a collapse republish.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn tree_publishes_named_parented_treeitems_with_level_and_expansion() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(9401).unwrap()));
            let expanded = Signal::new(expanded_set(&[0, 1])); // root + One expanded
            let selected = Signal::new(openapp_model::Selection::<u32>::default());
            let tree = Tree::new(MockModel::new(), openapp_widgets::TreeCell::display)
                .expanded(expanded)
                .selection(selected.clone())
                .accessibility_label("Files");
            let root = rt.insert_dyn_scoped(Box::new(tree)).0;
            rt.set_root(root);
            let (updates, _router) = install(&mut rt);

            frame(&mut rt);
            let seed = rt.publish_full_ax_tree().into_accesskit();
            let mut harness = ConsumerHarness::seed(seed.clone());

            // Visible preorder: Root(0) One(1) One-A(4) Two(2) Three(3) → 5 rows.
            let cid = container_id(&seed);
            let id_root = item_id_by_label(&seed, "Root").expect("Root item");
            let id_one = item_id_by_label(&seed, "One").expect("One item");
            let id_onea = item_id_by_label(&seed, "One-A").expect("One-A item");
            let id_two = item_id_by_label(&seed, "Two").expect("Two item");
            let id_three = item_id_by_label(&seed, "Three").expect("Three item");

            let children = harness.child_ids_of(cid);
            for (label, id) in [
                ("Root", id_root),
                ("One", id_one),
                ("One-A", id_onea),
                ("Two", id_two),
                ("Three", id_three),
            ] {
                assert!(
                    children.contains(&id),
                    "{label} is a genuine TreeItem child of the container (consumer walk)"
                );
            }

            // Raw AccessKit preorder positions 0..4; full cardinality 5.
            assert_eq!(harness.position_in_set_of(id_root), Some(0));
            assert_eq!(harness.position_in_set_of(id_one), Some(1));
            assert_eq!(harness.position_in_set_of(id_onea), Some(2));
            assert_eq!(harness.position_in_set_of(id_two), Some(3));
            assert_eq!(harness.position_in_set_of(id_three), Some(4));
            assert_eq!(harness.size_of_set_of(id_onea), Some(5));
            assert_eq!(harness.size_of_set_of(cid), Some(5));

            // Raw AccessKit level: root = 0, direct children = 1, One-A (under One) = 2.
            assert_eq!(
                harness.level_of(id_root),
                Some(0),
                "root has raw AccessKit level 0"
            );
            assert_eq!(
                harness.level_of(id_one),
                Some(1),
                "One has raw AccessKit level 1"
            );
            assert_eq!(
                harness.level_of(id_onea),
                Some(2),
                "One-A has raw AccessKit level 2"
            );
            assert_eq!(harness.level_of(id_two), Some(1));

            // Expanded carry: Root + One are expandable AND expanded; One-A/Two/
            // Three are leaves (no expanded state).
            assert_eq!(is_expanded_in(&seed, id_root), Some(true), "Root expanded");
            assert_eq!(is_expanded_in(&seed, id_one), Some(true), "One expanded");
            assert_eq!(
                is_expanded_in(&seed, id_two),
                None,
                "a leaf carries no expanded state"
            );
            assert_eq!(is_expanded_in(&seed, id_onea), None);

            // Nothing selected yet.
            assert_ne!(harness.is_selected_of(id_two), Some(true));

            // Flip the selection to node 2 (Two) → incremental republish → the
            // consumer sees Two selected.
            updates.borrow_mut().clear();
            selected.set(openapp_model::Selection::single(2));
            frame(&mut rt);
            for u in updates.borrow_mut().drain(..) {
                harness
                    .apply(u)
                    .expect("selection-flip republish must not crash");
            }
            assert_eq!(
                harness.is_selected_of(id_two),
                Some(true),
                "after the flip the Two item node reports selected THROUGH the consumer"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// Collapse sheds the collapsed subtree's item nodes (no ghost) + republishes
// the collapsed row as not-expanded.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn tree_collapse_sheds_hidden_rows_no_ghost() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(9402).unwrap()));
            let expanded = Signal::new(expanded_set(&[0, 1]));
            let tree = Tree::new(MockModel::new(), openapp_widgets::TreeCell::display)
                .expanded(expanded.clone())
                .accessibility_label("Files");
            let root = rt.insert_dyn_scoped(Box::new(tree)).0;
            rt.set_root(root);
            let (updates, _router) = install(&mut rt);

            frame(&mut rt);
            let seed = rt.publish_full_ax_tree().into_accesskit();
            let mut harness = ConsumerHarness::seed(seed.clone());
            let id_onea =
                item_id_by_label(&seed, "One-A").expect("One-A visible while One expanded");
            assert!(
                harness.has_node(id_onea),
                "One-A resolves while One is expanded"
            );

            // Collapse "One" → its child One-A leaves the visible window.
            updates.borrow_mut().clear();
            expanded.set(expanded_set(&[0])); // only root expanded now
            frame(&mut rt);
            for u in updates.borrow_mut().drain(..) {
                harness
                    .apply(u)
                    .expect("collapse republish must not crash the consumer");
            }
            assert!(
                !harness.has_node(id_onea),
                "the collapsed subtree's row is SHED from the consumer tree — no ghost \
                 (the prove_05 class)"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// Inbound Click on a row item node selects THAT node (end-to-end).
// ════════════════════════════════════════════════════════════════════════
#[test]
fn tree_inbound_click_selects_the_node() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(9403).unwrap()));
            let selected = Signal::new(openapp_model::Selection::<u32>::default());
            let tree = Tree::new(MockModel::new(), openapp_widgets::TreeCell::display)
                .expanded(Signal::new(expanded_set(&[0, 1])))
                .selection(selected.clone())
                .accessibility_label("Files");
            let root = rt.insert_dyn_scoped(Box::new(tree)).0;
            rt.set_root(root);
            let (_updates, router) = install(&mut rt);

            frame(&mut rt);
            let seed = rt.publish_full_ax_tree().into_accesskit();
            // "Two" is visible-preorder index 3 (Root,One,One-A,Two,...) → node 2.
            let id_two = item_id_by_label(&seed, "Two").expect("Two item");
            let declares_click = seed
                .nodes
                .iter()
                .find(|(id, _)| *id == id_two)
                .map(|(_, n)| n.supports_action(accesskit::Action::Click))
                .unwrap();
            assert!(declares_click, "a TreeItem must declare Action::Click");

            assert!(selected.get().is_empty(), "seed: nothing selected");
            send(&router, accesskit::Action::Click, id_two);
            frame(&mut rt);
            assert_eq!(
                selected.get().first().copied(),
                Some(2),
                "inbound Click on the 'Two' item node selects node 2 through the \
                 selected_id Signal"
            );
        });
    });
}

// Actual AccessKit requests traverse the runtime's synthetic-item owner map,
// the arena funnel, and the real Tree before either Signal or consumer asserts.
#[test]
fn tree_inbound_expansion_updates_nested_consumer_and_is_idempotent() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(9410).unwrap()));
            let expanded = Signal::new(expanded_set(&[0]));
            let selected = Signal::new(openapp_model::Selection::single(2));
            let writes = Rc::new(Cell::new(0usize));
            let observed = expanded.clone();
            let sink = Rc::clone(&writes);
            let _watch = openapp_signals::guarded_effect(move || {
                let _ = observed.get();
                sink.set(sink.get() + 1);
            });
            let tree = Tree::new(MockModel::new(), openapp_widgets::TreeCell::display)
                .expanded(expanded.clone())
                .selection(selected.clone())
                .accessibility_label("Files");
            let root = rt.insert_dyn_scoped(Box::new(tree)).0;
            rt.set_root(root);
            let (updates, router) = install(&mut rt);
            frame(&mut rt);
            openapp_signals::SignalRuntime::flush();
            let seed = rt.publish_full_ax_tree();
            let cid = container_id(&seed);
            let one = item_id_by_label(&seed, "One").unwrap();
            let two = item_id_by_label(&seed, "Two").unwrap();
            let mut consumer = ConsumerHarness::seed(seed.clone());
            assert_eq!(is_expanded_in(&seed, one), Some(false));
            assert!(seed
                .nodes
                .iter()
                .find(|(id, _)| *id == one)
                .unwrap()
                .1
                .supports_action(accesskit::Action::Expand));
            updates.borrow_mut().clear();
            let before = writes.get();
            send(&router, accesskit::Action::Expand, one);
            frame(&mut rt);
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                expanded.get(),
                expanded_set(&[0, 1]),
                "Expand reaches the real Tree"
            );
            assert_eq!(
                writes.get(),
                before + 1,
                "exactly one expansion signal write"
            );
            for update in updates.borrow_mut().drain(..) {
                consumer
                    .apply(update)
                    .expect("expanded subtree is consumer-safe");
            }
            let full = rt.publish_full_ax_tree();
            let child = item_id_by_label(&full, "One-A").expect("nested child now visible");
            assert!(consumer.has_node(child));
            assert_eq!(consumer.label_of(child).as_deref(), Some("One-A"));
            assert_eq!(consumer.level_of(child), Some(2));
            assert_eq!(consumer.position_in_set_of(child), Some(2));
            assert_eq!(consumer.size_of_set_of(child), Some(5));
            assert_eq!(consumer.is_selected_of(two), Some(true));
            assert_eq!(is_expanded_in(&full, one), Some(true));
            assert!(full
                .nodes
                .iter()
                .find(|(id, _)| *id == one)
                .unwrap()
                .1
                .supports_action(accesskit::Action::Collapse));
            assert_eq!(
                item_id_by_label(&full, "One"),
                Some(one),
                "stable branch identity"
            );
            assert_eq!(
                full.nodes
                    .iter()
                    .find(|(id, _)| *id == cid)
                    .unwrap()
                    .1
                    .value(),
                Some("Row 4 of 5")
            );

            let before = writes.get();
            send(&router, accesskit::Action::Expand, one);
            frame(&mut rt);
            openapp_signals::SignalRuntime::flush();
            assert_eq!(expanded.get(), expanded_set(&[0, 1]));
            assert_eq!(
                writes.get(),
                before,
                "repeated Expand does not toggle or write"
            );

            updates.borrow_mut().clear();
            send(&router, accesskit::Action::Collapse, one);
            frame(&mut rt);
            openapp_signals::SignalRuntime::flush();
            assert_eq!(expanded.get(), expanded_set(&[0]));
            assert_eq!(writes.get(), before + 1);
            for update in updates.borrow_mut().drain(..) {
                consumer
                    .apply(update)
                    .expect("collapsed subtree is consumer-safe");
            }
            assert!(!consumer.has_node(child), "Collapse sheds nested child");
            assert_eq!(consumer.size_of_set_of(two), Some(4));
            assert_eq!(consumer.position_in_set_of(two), Some(2));
            assert_eq!(
                selected.get().first().copied(),
                Some(2),
                "expansion preserves selection"
            );
            let full = rt.publish_full_ax_tree();
            assert_eq!(is_expanded_in(&full, one), Some(false));
            assert_eq!(
                full.nodes
                    .iter()
                    .find(|(id, _)| *id == cid)
                    .unwrap()
                    .1
                    .value(),
                Some("Row 3 of 4")
            );
            let before = writes.get();
            send(&router, accesskit::Action::Collapse, one);
            frame(&mut rt);
            openapp_signals::SignalRuntime::flush();
            assert_eq!(writes.get(), before, "repeated Collapse does not write");
            assert_eq!(expanded.get(), expanded_set(&[0]));
        });
    });
}

#[test]
fn tree_inbound_expansion_collapses_an_initially_open_branch() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let expanded = Signal::new(expanded_set(&[0, 1]));
            let tree = Tree::new(MockModel::new(), openapp_widgets::TreeCell::display)
                .expanded(expanded.clone())
                .accessibility_label("Files");
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(9414).unwrap()));
            let root = rt.insert_dyn_scoped(Box::new(tree)).0;
            rt.set_root(root);
            let (updates, router) = install(&mut rt);
            frame(&mut rt);
            let seed = rt.publish_full_ax_tree();
            let one = item_id_by_label(&seed, "One").unwrap();
            let child = item_id_by_label(&seed, "One-A").unwrap();
            let mut consumer = ConsumerHarness::seed(seed);
            updates.borrow_mut().clear();
            send(&router, accesskit::Action::Collapse, one);
            frame(&mut rt);
            assert_eq!(
                expanded.get(),
                expanded_set(&[0]),
                "Collapse reaches the real Tree"
            );
            for update in updates.borrow_mut().drain(..) {
                consumer.apply(update).expect("collapse consumer update");
            }
            assert!(!consumer.has_node(child));
            assert_eq!(is_expanded_in(&rt.publish_full_ax_tree(), one), Some(false));
        });
    });
}

#[test]
fn tree_inbound_expansion_ignores_disabled_rows_leaves_and_stale_keys() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            for initially_open in [false, true] {
                let initial = if initially_open {
                    expanded_set(&[0, 1])
                } else {
                    expanded_set(&[0])
                };
                let expanded = Signal::new(initial.clone());
                let tree = Tree::new(MockModel::new(), openapp_widgets::TreeCell::display)
                    .expanded(expanded.clone())
                    .row_enabled(|node| node.label != "One")
                    .accessibility_label("Files");
                let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(9411).unwrap()));
                let root = rt.insert_dyn_scoped(Box::new(tree)).0;
                rt.set_root(root);
                let (_updates, router) = install(&mut rt);
                frame(&mut rt);
                let seed = rt.publish_full_ax_tree();
                let one = item_id_by_label(&seed, "One").unwrap();
                let two = item_id_by_label(&seed, "Two").unwrap();
                for target in [one, two] {
                    for action in [accesskit::Action::Expand, accesskit::Action::Collapse] {
                        assert!(!seed
                            .nodes
                            .iter()
                            .find(|(id, _)| *id == target)
                            .unwrap()
                            .1
                            .supports_action(action));
                        send(&router, action, target);
                        frame(&mut rt);
                        assert_eq!(
                            expanded.get(),
                            initial,
                            "disabled branch and leaf must ignore forged expansion actions"
                        );
                    }
                }
            }

            // Keep the old reverse owner mapping while a model Signal hides
            // One. This reaches Tree's current-visibility guard, not just the
            // runtime's unknown-id drop after a new AX snapshot.
            let expanded = Signal::new(expanded_set(&[0]));
            let tree = Tree::new(MockModel::new(), openapp_widgets::TreeCell::display)
                .expanded(expanded.clone())
                .accessibility_label("Files");
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(9412).unwrap()));
            let root = rt.insert_dyn_scoped(Box::new(tree)).0;
            rt.set_root(root);
            let (_updates, router) = install(&mut rt);
            frame(&mut rt);
            let seed = rt.publish_full_ax_tree();
            let old_one = item_id_by_label(&seed, "One").unwrap();
            expanded.set(HashSet::new());
            send(&router, accesskit::Action::Expand, old_one);
            send(&router, accesskit::Action::Collapse, old_one);
            frame(&mut rt);
            assert!(
                expanded.get().is_empty(),
                "queued stale branch cannot reopen hidden rows"
            );
            let full = rt.publish_full_ax_tree();
            assert!(item_id_by_label(&full, "One").is_none());
        });
    });
}

#[test]
fn tree_inbound_expansion_refuses_disabled_owner_and_ancestor() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            for inherited in [false, true] {
                for initially_open in [false, true] {
                    let initial = if initially_open {
                        expanded_set(&[0, 1])
                    } else {
                        expanded_set(&[0])
                    };
                    let expanded = Signal::new(initial.clone());
                    let tree = Tree::new(MockModel::new(), openapp_widgets::TreeCell::display)
                        .expanded(expanded.clone())
                        .disabled(!inherited)
                        .accessibility_label("Files");
                    let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(9413).unwrap()));
                    let root_widget: Box<dyn openapp_widget::Widget> = if inherited {
                        Box::new(rt.scope_run(|| {
                            openapp_widgets::Column::new().disabled(true).child(tree)
                        }))
                    } else {
                        Box::new(tree)
                    };
                    let root = rt.insert_dyn_scoped(root_widget).0;
                    rt.set_root(root);
                    let (_updates, router) = install(&mut rt);
                    frame(&mut rt);
                    let seed = rt.publish_full_ax_tree();
                    let one =
                        item_id_by_label(&seed, "One").expect("disabled tree still publishes rows");
                    for action in [accesskit::Action::Expand, accesskit::Action::Collapse] {
                        send(&router, action, one);
                        frame(&mut rt);
                        assert_eq!(
                            expanded.get(),
                            initial,
                            "owner/inherited disable refuses expansion changes"
                        );
                    }
                }
            }
        });
    });
}
