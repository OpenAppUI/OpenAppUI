//! P4.25 #LIFE-1 wiring-witness seam — Tree<N> Drop impl.
//!
//! Per `docs/build/phase4/p4-25-v23-ship-gate-behavioral-upgrade.md`
//! § 3 #LIFE-1, the pre-P4.25 `Tree<N>` had NO `Drop` impl. The
//! P4.25 redesign adds an explicit `impl<N> Drop for Tree<N>` that
//! clears the active_drag bookkeeping + resets the last_layout_size
//! sentinel on widget drop.
//!
//! # SEAM-TEST-TAXONOMY
//!
//! cell=D8 × L8; kind=wiring-witness; mechanism=Tree<N> Drop impl
//! exists + runs on widget drop without panic. The compile-time
//! witness via std::mem::needs_drop pins the Drop impl's presence
//! against a future maker who silently removes it.

use openapp_widgets_testkit::TreeProbe as _;
use std::collections::HashMap;

use openapp_widgets::Tree;

use openapp_widgets_testkit::on_main;

/// Minimal in-test BasicTreeModel for the Drop seam — a flat node
/// list with a single root + no children. The model is not consulted
/// by the Drop body; we just need a concrete `N` so `Tree<N>` is a
/// concrete type the test can instantiate.
#[derive(Clone)]
struct StubNode {
    label: String,
}

impl StubNode {
    fn label(&self) -> &str {
        &self.label
    }
    fn is_expandable(&self) -> bool {
        false
    }
}

impl std::fmt::Display for StubNode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

struct StubModel {
    notifier: openapp_model::TreeNotifier,
    by_id: HashMap<u32, StubNode>,
    root: u32,
}

impl StubModel {
    fn new() -> Self {
        let mut by_id = HashMap::new();
        by_id.insert(
            1,
            StubNode {
                label: String::from("n1"),
            },
        );
        Self {
            notifier: Default::default(),
            by_id,
            root: 1,
        }
    }
}

impl openapp_model::TreeNavigation for StubModel {
    type NodeId = u32;
    fn root_untracked(&self) -> Self::NodeId {
        self.root
    }
    fn child_slots_untracked(
        &self,
        _id: Self::NodeId,
    ) -> openapp_model::TreeChildren<Self::NodeId> {
        openapp_model::TreeChildren::dense(Vec::new())
    }
}

impl openapp_model::ModelPublisher for StubModel {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        self.notifier.clone()
    }
}

impl openapp_model::TreeModel for StubModel {
    type Item = StubNode;

    fn parent_untracked(&self, id: Self::NodeId) -> Option<Self::NodeId> {
        openapp_widgets_testkit::tree_parent_by_search(self, id)
    }

    fn item_untracked(&self, id: Self::NodeId) -> Option<StubNode> {
        let node: &StubNode = {
            self.by_id
                .get(&id)
                .expect("StubModel: node lookup must hit (test seeds only id=1)")
        };
        Some(node.clone())
    }

    fn is_expandable_untracked(&self, id: Self::NodeId) -> bool {
        let node: &StubNode = {
            self.by_id
                .get(&id)
                .expect("StubModel: node lookup must hit (test seeds only id=1)")
        };
        node.is_expandable()
    }
}

#[test]
fn p4_25_tree_drop_runs_on_widget_drop_without_panic() {
    on_main(|| {
        let tree: Tree<StubModel> = Tree::new(StubModel::new(), openapp_widgets::TreeCell::display);
        // Arm the drag so the Drop body's "clear active_drag" branch
        // is exercised. The arm_drag __test-support hook is the same
        // hook the production drag-initiation arm calls via
        // Widget::handle.
        tree.probe_arm_drag(1u32);
        // Capture a handle to the active_drag cell BEFORE drop; the
        // cloned Rc outlives the widget so we can observe whether the
        // Drop body actually cleared the cell (rather than merely
        // asserting "no panic", which an emptied Drop body also
        // satisfies).
        let handle = tree.__active_drag_handle();
        // Drop the tree — the explicit Drop impl runs on this line.
        drop(tree);
        // P4.25 #LIFE-1: Drop must clear the active_drag bookkeeping.
        assert!(
            handle.borrow().is_none(),
            "Drop must clear active_drag bookkeeping"
        );
    });
}

#[test]
fn p4_25_tree_needs_drop_witness() {
    on_main(|| {
        // Behavioral witness. We
        // instead observe the cleared `active_drag` cell AFTER drop
        // via a handle that outlives the widget.
        let tree: Tree<StubModel> = Tree::new(StubModel::new(), openapp_widgets::TreeCell::display);
        tree.probe_arm_drag(1u32);
        let handle = tree.__active_drag_handle();
        // The cell carries the armed drag source before drop.
        assert_eq!(
            *handle.borrow(),
            Some(1u32),
            "arm_drag must populate active_drag before drop"
        );
        // Dropping the Tree runs its explicit Drop body, which must
        // clear active_drag (P4.25 #LIFE-1).
        drop(tree);
        assert_eq!(
            *handle.borrow(),
            None,
            "P4.25 #LIFE-1: Drop must clear active_drag bookkeeping"
        );
    });
}
