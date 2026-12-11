//! **P3.7.30c-A — Tree × A11y Matrix-1 closure (row 87).**
//!
//! Audit Matrix-1 cell `Tree × A11y` was `✗ [P3.7-PHASE4-FOLD-GAP-I]` pre-
//! P3.7.30c. The card § "2.3 P3.7.30c" lifts it to `✓ 1 [P3.7.30c-A]` via
//! this witness.
//!
//! # Mechanism
//!
//! `Tree<N>` exposes an opt-in `Widget::accessibility()` impl gated by
//! the `.accessibility(role, name)` builder
//! (`crates/openapp-widgets/src/tree/widget.rs:197-205` setter +
//! `:708-716` `Widget::accessibility` arm). When opted-in the impl
//! returns `Some(AccessibilityNode { role, name, value: None, state:
//! default })`. The recommended role per WIDGETS.md §43 is
//! `AxRole::Tree` (the AccessKit-0.18 spelling — see
//! `crates/openapp-a11y/src/lib.rs:147`).
//!
//! Per-node `TreeItem` publishing is documented as a v0.2 follow-on in
//! the Tree::accessibility rustdoc (P4.23-fix1 follow-on tracked
//! alongside row-virtualization). v0.1 publishes only the container
//! `Tree` node; this test pins that v0.1 contract.
//!
//! # AP#18 load-bearing analysis
//!
//! Revert `Tree::accessibility(...)` setter line
//! `self.accessibility_role = Some(role);` → `Widget::accessibility`
//! returns `None` even after the opt-in call → the positive assertion
//! `.expect("opted-in Tree → Some(node)")` flips RED. Revert the
//! `Widget::accessibility` body's `let role = self.accessibility_role?;`
//! to always return `None` → same RED. Revert the `accessibility_name`
//! plumbing on the AccessibilityNode construction → the name assertion
//! flips RED. Each line is individually load-bearing for the Matrix-1
//! Tree × A11y cell per AP#18.
//!
//! # SEAM-TEST-TAXONOMY
//!
//! Per AP#17 + the P3.7.30 spec § "2.3 — Atomic commit shape (per
//! AP#7)" — the per-test annotation lives on each `#[test]` below.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use openapp_widgets::Accessible as _;

use common::on_main;
use openapp_a11y::AxRole;
use openapp_widget::Widget;
use openapp_widgets::Tree;

// ─── Minimal in-test model fixture ──────────────────────────────────────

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
                },
                MockNode {
                    label: "Child".into(),
                    expandable: false,
                },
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
        openapp_model::TreeChildren::dense(if id == 0 { vec![1] } else { vec![] })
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

// SEAM-TEST-TAXONOMY: cell=Matrix-1×A11y-Tree; kind=mechanism-witness; mechanism=Tree::accessibility() publish (Widget::accessibility() opt-in returning Some(AccessibilityNode{role: AxRole::Tree, name}) when .accessibility(role, name) builder was called)
#[test]
fn tree_publishes_tree_role_with_name_when_opted_in() {
    on_main(|| {
        let t = Tree::new(MockModel::new(), openapp_widgets::TreeCell::display)
            .accessibility_role(AxRole::Tree)
            .accessibility_label("Filesystem");
        let node = crate::common::published_root_node(|| t)
            .expect("opted-in Tree → Some(node) per P4.23 contract");
        assert_eq!(
            node.role,
            AxRole::Tree,
            "P3.7.30c-A — Tree must publish AxRole::Tree per WIDGETS.md \
             §43. Got role = {role:?}.",
            role = node.role,
        );
        assert_eq!(
            node.name.as_deref(),
            Some("Filesystem"),
            "P3.7.30c-A — Tree must carry the installed accessibility \
             name. Got name = {name:?}.",
            name = node.name,
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=Matrix-1×A11y-Tree; kind=mechanism-witness; mechanism=Tree::accessibility() publishes AxRole::Tree BY DEFAULT (container-default flip) — a plain tree is enumerable, name None until labeled
#[test]
fn tree_publishes_structural_tree_node_by_default() {
    on_main(|| {
        let t = Tree::new(MockModel::new(), openapp_widgets::TreeCell::display);
        let node = <Tree<MockModel> as Widget>::accessibility(&t)
            .expect("a plain Tree publishes its structural Tree node BY DEFAULT (flip)");
        assert_eq!(
            node.role,
            AxRole::Tree,
            "container-default flip — an unbuilt Tree publishes AxRole::Tree \
             so it is enumerable. Got role = {role:?}.",
            role = node.role,
        );
        assert!(
            node.name.is_none(),
            "no builder → structural node, name None. Got {name:?}.",
            name = node.name,
        );
    });
}
