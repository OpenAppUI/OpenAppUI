//! Shared structural navigation for indexed and bulk-backed tree models.
use std::hash::Hash;

/// An ordered snapshot of a node's child slots. A sparse slot can be unloaded
/// without moving later children to different indices. This contains identifiers,
/// not payloads, and does not load or walk any descendant's children.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TreeChildren<Id> {
    /// Every slot is materialized, in model-defined order.
    Dense(Vec<Id>),
    /// Missing slots retain their positions for indexed views.
    Sparse(Vec<Option<Id>>),
}
impl<Id: Eq> openapp_signals::ReflexiveEq for TreeChildren<Id> {}

impl<Id: Copy> TreeChildren<Id> {
    /// Wrap an existing bulk list without allocating another vector.
    pub fn dense(children: Vec<Id>) -> Self {
        Self::Dense(children)
    }
    /// Wrap a slot list that may contain unloaded children.
    pub fn sparse(children: Vec<Option<Id>>) -> Self {
        Self::Sparse(children)
    }
    /// Number of slots, including any unloaded positions.
    pub fn len(&self) -> usize {
        match self {
            Self::Dense(v) => v.len(),
            Self::Sparse(v) => v.len(),
        }
    }
    /// Whether this node has no child slots.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// Child at an index; None denotes an unloaded or out-of-range slot.
    pub fn get(&self, index: usize) -> Option<Id> {
        match self {
            Self::Dense(v) => v.get(index).copied(),
            Self::Sparse(v) => v.get(index).copied().flatten(),
        }
    }
    /// Materialized children in their original order. Dense snapshots reuse
    /// their vector; sparse snapshots omit holes for outline-style traversal.
    pub fn into_materialized(self) -> Vec<Id> {
        match self {
            Self::Dense(v) => v,
            Self::Sparse(v) => v.into_iter().flatten().collect(),
        }
    }
}

/// Structural navigation shared by tree views independently of payload ownership.
///
/// Implement one ordered child snapshot and a stable model-owned publisher.
/// Indexed stores can override the untracked indexed reads to retain O(1) access.
/// Reads may materialize the requested node's children, but must not walk unrelated
/// or collapsed descendants. Parent/membership and payload capabilities are
/// supplied by the view-facing model traits rather than inferred by a tree scan.
///
/// # One publisher
///
/// The tree contracts' publisher lives HERE, so `TreeModel` (the subtrait)
/// cannot answer its deltas from another one: the contract requires
/// [`ModelPublisher::notifier`](crate::ModelPublisher::notifier) (with
/// `Change = TreeChange`) and PROVIDES `reactivity()` and `subscribe()` from it
/// through [`ModelChannels`](crate::ModelChannels).
///
/// User-implementable: required `NodeId`, `root_untracked`, `child_slots_untracked`; every other item has a default.
pub trait TreeNavigation:
    crate::ModelPublisher<Change = crate::TreeChange> + crate::ModelChannels + 'static
{
    /// Stable model-owned identifier; positional paths are not identities.
    type NodeId: Copy + Eq + Hash + Send + Sync + 'static;
    /// Root identity without attaching a reactive dependency.
    fn root_untracked(&self) -> Self::NodeId;
    /// Ordered direct-child snapshot, preserving any unloaded slots.
    fn child_slots_untracked(&self, node: Self::NodeId) -> TreeChildren<Self::NodeId>;
    /// Tracked root identity.
    fn root(&self) -> Self::NodeId {
        self.reactivity().track_geometry();
        self.root_untracked()
    }
    /// Tracked ordered child slots. Does not traverse descendants.
    fn child_slots(&self, node: Self::NodeId) -> TreeChildren<Self::NodeId> {
        self.reactivity().track_geometry();
        self.child_slots_untracked(node)
    }
    /// Number of slots without tracking. Override for cheap indexed stores.
    fn child_count_untracked(&self, node: Self::NodeId) -> usize {
        self.child_slots_untracked(node).len()
    }
    /// Indexed child without tracking. Override for cheap indexed stores.
    fn child_untracked(&self, node: Self::NodeId, index: usize) -> Option<Self::NodeId> {
        self.child_slots_untracked(node).get(index)
    }
    /// Materialized direct children without tracking or descendant traversal.
    fn children_untracked(&self, node: Self::NodeId) -> Vec<Self::NodeId> {
        self.child_slots_untracked(node).into_materialized()
    }
    /// Tracked slot count, including unloaded slots.
    fn child_count(&self, node: Self::NodeId) -> usize {
        self.reactivity().track_geometry();
        self.child_count_untracked(node)
    }
    /// Tracked indexed child; unloaded slots do not compress later indices.
    fn child(&self, node: Self::NodeId, index: usize) -> Option<Self::NodeId> {
        self.reactivity().track_geometry();
        self.child_untracked(node, index)
    }
    /// Tracked bulk read for outline views, preserving materialized child order.
    fn children(&self, node: Self::NodeId) -> Vec<Self::NodeId> {
        self.reactivity().track_geometry();
        self.children_untracked(node)
    }
}

/// A shared tree: an `Rc` clone handed to a view navigates the one inner
/// model, so the app keeps a clone and mutates the tree there.
impl<M: TreeNavigation> TreeNavigation for std::rc::Rc<M> {
    type NodeId = M::NodeId;

    fn root_untracked(&self) -> Self::NodeId {
        (**self).root_untracked()
    }
    fn child_slots_untracked(&self, node: Self::NodeId) -> TreeChildren<Self::NodeId> {
        (**self).child_slots_untracked(node)
    }
    fn root(&self) -> Self::NodeId {
        (**self).root()
    }
    fn child_slots(&self, node: Self::NodeId) -> TreeChildren<Self::NodeId> {
        (**self).child_slots(node)
    }
    fn child_count_untracked(&self, node: Self::NodeId) -> usize {
        (**self).child_count_untracked(node)
    }
    fn child_untracked(&self, node: Self::NodeId, index: usize) -> Option<Self::NodeId> {
        (**self).child_untracked(node, index)
    }
    fn children_untracked(&self, node: Self::NodeId) -> Vec<Self::NodeId> {
        (**self).children_untracked(node)
    }
    fn child_count(&self, node: Self::NodeId) -> usize {
        (**self).child_count(node)
    }
    fn child(&self, node: Self::NodeId, index: usize) -> Option<Self::NodeId> {
        (**self).child(node, index)
    }
    fn children(&self, node: Self::NodeId) -> Vec<Self::NodeId> {
        (**self).children(node)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ModelChannels, ModelPublisher, Notifier, TreeChange};
    use openapp_signals::{derived, SignalRuntime};
    use std::{cell::Cell, rc::Rc};

    /// Moved in-source from model misc_7 `tree_navigation_contract`:
    /// every `TreeChange` publishes both categories, so a CONTENT-only
    /// publication on a tree's publisher is reachable only through the
    /// crate-private `ModelReactivity::publish_content`.
    #[derive(Clone)]
    struct Lazy {
        notifier: Notifier<TreeChange>,
        queries: Rc<Cell<usize>>,
    }

    impl ModelPublisher for Lazy {
        type Change = TreeChange;
        fn notifier(&self) -> Notifier<TreeChange> {
            self.notifier.clone()
        }
    }

    impl TreeNavigation for Lazy {
        type NodeId = u64;
        fn root_untracked(&self) -> u64 {
            0
        }
        fn child_slots_untracked(&self, _node: u64) -> TreeChildren<u64> {
            self.queries.set(self.queries.get() + 1);
            TreeChildren::sparse(vec![None, Some(7), None, Some(9)])
        }
    }

    #[test]
    fn content_only_publication_does_not_requery_children() {
        let m = Lazy {
            notifier: Notifier::new(),
            queries: Rc::new(Cell::new(0)),
        };
        let read = m.clone();
        let observed = derived(move || read.children(0));
        assert_eq!(observed.get(), vec![7, 9]);
        let calls = m.queries.get();
        m.reactivity().publish_content();
        SignalRuntime::settle_derived();
        assert_eq!(observed.get(), vec![7, 9]);
        assert_eq!(
            m.queries.get(),
            calls,
            "a content-only publication re-queried the children"
        );
    }
}
