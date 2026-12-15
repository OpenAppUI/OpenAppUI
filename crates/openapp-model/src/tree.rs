//! [`TreeModel`] — the hierarchical model contract — with its change enum
//! [`TreeChange`] and the type-erased node id [`NodeIdAny`] it carries.
//!
//! [`NodeIdAny`] is the node counterpart of [`ColumnIdAny`]: it appears only in
//! change notifications, so a listener's type does not depend on the model's
//! `NodeId`; a view downcasts it back to its concrete node id.
//!
//! [`ColumnIdAny`]: crate::ColumnIdAny

use std::hash::Hash;

use crate::any::AnyEq;

/// A type-erased node id, used **only** in [`TreeChange`] payloads so the
/// tree listener's type is not generic over the model's `NodeId`.
///
/// Structural twin of [`ColumnIdAny`]: a `Box<dyn AnyEq>` — a `Box<dyn Any>`
/// **plus an equality witness** (DD4) — because the "repaint just that
/// subtree" path ([`TreeChange::SubtreeReset`]) must compare erased ids.
/// Construct with [`NodeIdAny::new`]; recover with [`NodeIdAny::downcast_ref`].
///
/// Cross-type ids compare **unequal** (never panic) (DD4, gate item 5).
///
/// [`ColumnIdAny`]: crate::ColumnIdAny
#[derive(Clone)]
pub struct NodeIdAny {
    inner: Box<dyn AnyEq>,
}

impl NodeIdAny {
    /// Erase a typed node id.
    ///
    /// The `Copy + Eq + Hash + 'static` bound mirrors the trait-side
    /// `type NodeId` bound (`docs/MODEL_VIEW.md:198`).
    pub fn new<T: Copy + Eq + Hash + 'static>(id: T) -> Self {
        NodeIdAny {
            inner: Box::new(id),
        }
    }

    /// Recover the concrete node id, if the erased id is of type `T`.
    ///
    /// Returns `None` when the stored id is a different concrete type.
    pub fn downcast_ref<T: 'static>(&self) -> Option<&T> {
        self.inner.as_any().downcast_ref::<T>()
    }
}

impl PartialEq for NodeIdAny {
    fn eq(&self, other: &Self) -> bool {
        self.inner.dyn_eq(other.inner.as_ref())
    }
}

impl std::fmt::Debug for NodeIdAny {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NodeIdAny").finish_non_exhaustive()
    }
}

/// A change to a hierarchical ([`TreeModel`]) model.
///
/// Emitted synchronously inside the mutation call to every registered
/// listener in registration order. Exhaustive: a `match` over it names every variant.
#[derive(Debug, Clone, PartialEq)]
pub enum TreeChange {
    /// Children inserted under `parent` starting at `start`.
    Inserted {
        /// The (type-erased) parent node.
        parent: NodeIdAny,
        /// First child index of the inserted run.
        start: usize,
        /// Number of children inserted.
        len: usize,
    },

    /// Children removed under `parent` starting at `start`.
    Removed {
        /// The (type-erased) parent node.
        parent: NodeIdAny,
        /// First child index of the removed run.
        start: usize,
        /// Number of children removed.
        len: usize,
    },

    /// A single node's item changed in place.
    Updated {
        /// The (type-erased) node whose item changed.
        node: NodeIdAny,
    },

    /// The subtree under `node` is fully invalidated. Common for lazy trees on
    /// expansion.
    SubtreeReset {
        /// The (type-erased) root of the invalidated subtree.
        node: NodeIdAny,
    },

    /// The model changed in a way that cannot be described as a composition of
    /// the above. Views must rebuild from scratch.
    Reset,
}

/// A hierarchical data source: the contract a tree or column view reads.
///
/// `TreeModel` is what every tree-side model ([`MapTreeModel`]) and any
/// custom backing (a file-system enumerator, a database adjacency table)
/// implements. Views depend on `M: TreeModel`, never on a concrete tree shape,
/// so the same `TreeView` drives a slotmap-backed tree, a filesystem tree, or a
/// lazy paginated one through the same trait.
///
/// # Stable `NodeId`, not a positional path
///
/// The associated `NodeId` is the model's **stable identifier** for a node —
/// typically a `u64` for slotmap-backed trees, an `Arc<Path>` for filesystem
/// trees, or a database row id. A positional `Vec<usize>` path (e.g. `[2, 7,
/// 1]`) would break the instant an unrelated sibling is inserted. The
/// `Copy + Eq + Hash + 'static` bound is load-bearing — `Copy` keeps the
/// navigation arguments cheap (no clone per call), `Eq + Hash` let a concrete
/// impl ([`MapTreeModel`]) key its children/parent maps by `NodeId`, and
/// `'static` lets [`NodeIdAny::new`] box it for the change-notification
/// payload. The model's contract is to **keep `NodeId` stable across mutations
/// of unrelated subtrees**.
///
/// # Two channels
///
/// The tracked getters ([`parent`], [`item`], [`is_expandable`] and the
/// navigation of [`TreeNavigation`](crate::TreeNavigation)) subscribe a reader
/// running under dependency tracking — a derived signal, an effect, a widget's
/// paint — to the model's [`reactivity`](crate::ModelChannels::reactivity)
/// channel; the `*_untracked` twins read without subscribing. Mutating the
/// model publishes that channel and emits a [`TreeChange`] **synchronously,
/// inside the mutation call**, to every listener registered via
/// [`subscribe`](crate::ModelChannels::subscribe), in registration order. A
/// listener that mutates the model from inside the callback has its re-entrant
/// change queued and delivered after the current pass; on
/// [`MapTreeModel`](crate::MapTreeModel), re-entry is unreachable by
/// construction (the structural mutators take `&mut self`).
///
/// # Always non-empty
///
/// A tree always has a [`root`](crate::TreeNavigation::root); an empty tree is modeled as a
/// root with zero children. [`item`] returns
/// `Option` because an async-backed model may not have a node's payload
/// materialized yet; [`parent`] returns `None` for
/// the root.
///
/// [`item`]: TreeModel::item
/// [`parent`]: TreeModel::parent
/// [`is_expandable`]: TreeModel::is_expandable
/// [`MapTreeModel`]: crate::MapTreeModel
///
/// User-implementable: required `Item`, `parent_untracked`, `item_untracked`; every other item has a default.
pub trait TreeModel: crate::TreeNavigation {
    /// The owned item type a node yields. No `Clone`/`'static` bound here — as
    /// with [`ListModel`], that is a view-side consumer constraint (DD-D), not a
    /// trait obligation.
    ///
    /// [`ListModel`]: crate::ListModel
    type Item;

    /// The parent of `node`, or `None` if `node` is the `root`
    /// or not in the model.
    ///
    /// Required for upward navigation. The model keeps this back-edge consistent
    /// with `child` (`parent(child(n, i)) == Some(n)`).
    ///
    /// Views derive MEMBERSHIP from it (`node == root || parent(node).is_some()`
    /// — a Tree's `expand` / `select` / `toggle` and its drop resolver gate on
    /// it), so [`parent_untracked`](Self::parent_untracked) must answer in O(1)
    /// from the model's own index and load nothing: no child fetch, no walk.
    fn parent(&self, node: Self::NodeId) -> Option<Self::NodeId> {
        self.reactivity().track_geometry();
        self.parent_untracked(node)
    }

    /// Read storage without attaching a signal dependency. O(1), loads nothing
    /// (membership rests on it — see [`parent`](Self::parent)).
    fn parent_untracked(&self, node: Self::NodeId) -> Option<Self::NodeId>;

    /// The item payload of `node`, or `None` if the node is unknown (or its
    /// payload is not yet materialized for an async-backed model).
    ///
    /// The returned `Self::Item` is **owned**.
    fn item(&self, node: Self::NodeId) -> Option<Self::Item> {
        self.reactivity().track_content();
        self.item_untracked(node)
    }

    /// Read storage without attaching a signal dependency.
    fn item_untracked(&self, node: Self::NodeId) -> Option<Self::Item>;

    /// Whether `node` is expandable. Defaults to `child_count(node) > 0`.
    ///
    /// Override for lazy trees where expansion triggers a fetch, so a node can
    /// report itself expandable before its children are materialized
    /// (`docs/MODEL_VIEW.md:209-213`).
    fn is_expandable(&self, node: Self::NodeId) -> bool {
        self.reactivity().track_geometry();
        self.is_expandable_untracked(node)
    }

    /// Read lazy expandability without attaching a signal dependency.
    fn is_expandable_untracked(&self, node: Self::NodeId) -> bool {
        self.child_count_untracked(node) > 0
    }
}

/// A shared tree: the app keeps an `Rc` clone of the model it hands to a
/// view and mutates it there through the model's `&self` mutators; both
/// clones read and publish through the one inner model. The twin of
/// `ListModel for Rc<M>`.
impl<M: TreeModel> TreeModel for std::rc::Rc<M> {
    type Item = M::Item;

    fn parent(&self, node: Self::NodeId) -> Option<Self::NodeId> {
        (**self).parent(node)
    }
    fn parent_untracked(&self, node: Self::NodeId) -> Option<Self::NodeId> {
        (**self).parent_untracked(node)
    }
    fn item(&self, node: Self::NodeId) -> Option<Self::Item> {
        (**self).item(node)
    }
    fn item_untracked(&self, node: Self::NodeId) -> Option<Self::Item> {
        (**self).item_untracked(node)
    }
    fn is_expandable(&self, node: Self::NodeId) -> bool {
        (**self).is_expandable(node)
    }
    fn is_expandable_untracked(&self, node: Self::NodeId) -> bool {
        (**self).is_expandable_untracked(node)
    }
}

/// The [`crate::Notifier`] a [`TreeModel`] owns — the one publisher behind
/// both its channels (`reactivity()` and `subscribe`). See
/// [`crate::Notifier`] for the implementor's pattern.
pub type TreeNotifier = crate::Notifier<TreeChange>;

/// Why a [`MovableTreeModel::move_node`] moved **nothing** (a refused
/// move is reported, never a silent no-op).
///
/// The five structural rules name a caller mistake against the tree's shape;
/// [`Model`](MoveRefused::Model) carries the model's OWN refusal — e.g. a file
/// system rename that failed — typed, so a caller can downcast it through
/// [`std::error::Error::source`]. `Clone` (one `Arc`) so a view can publish it
/// with the drop it belongs to.
#[derive(Debug, Clone)]
pub enum MoveRefused {
    /// `node` is the root: it has no parent to leave.
    Root,
    /// `node` is not in the tree (never inserted, or removed).
    UnknownNode,
    /// `parent` is not in the tree.
    UnknownParent,
    /// `parent` is `node` or lies in `node`'s subtree — the move would close a
    /// cycle.
    Cycle,
    /// `index` is past the end of `parent`'s children once `node` has left them.
    IndexPastEnd,
    /// The model refused for its own reason (an I/O error, a locked section).
    Model(std::sync::Arc<dyn std::error::Error + Send + Sync>),
}

/// Structural refusals compare by rule; two [`Model`](MoveRefused::Model)
/// refusals are equal only when they are the SAME error (`Arc::ptr_eq`).
impl PartialEq for MoveRefused {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Model(a), Self::Model(b)) => std::sync::Arc::ptr_eq(a, b),
            (Self::Model(_), _) | (_, Self::Model(_)) => false,
            _ => std::mem::discriminant(self) == std::mem::discriminant(other),
        }
    }
}

impl std::fmt::Display for MoveRefused {
    /// Names WHICH rule refused the move.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Root => f.write_str("move refused: the root cannot be moved"),
            Self::UnknownNode => f.write_str("move refused: the node is not in the tree"),
            Self::UnknownParent => f.write_str("move refused: the new parent is not in the tree"),
            Self::Cycle => f.write_str(
                "move refused: the new parent is the node or lies in its subtree (a cycle)",
            ),
            Self::IndexPastEnd => {
                f.write_str("move refused: the index is past the end of the new parent's children")
            }
            Self::Model(err) => write!(f, "move refused by the model: {err}"),
        }
    }
}

impl std::error::Error for MoveRefused {
    /// The model's own error for [`Model`](MoveRefused::Model), so a caller can
    /// downcast it; `None` for a structural refusal.
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Model(err) => Some(err.as_ref() as &(dyn std::error::Error + 'static)),
            _ => None,
        }
    }
}

/// A [`TreeModel`] whose nodes can be MOVED — the opt-in extension a view needs
/// for drag-reorder.
///
/// A read-only model does not implement it and writes no move method; a Tree
/// over it offers no row drag. Implementing it does not arm drag by itself
/// either: the app switches it on (`Tree::reorderable`), so a movable model
/// shown in a picker cannot start a drag by accident.
///
/// The view resolves a drop to `(node, parent, index)` and refuses the
/// structurally impossible ones itself (a node onto itself, into its own
/// subtree, beside the root, or no longer in the model). It then asks
/// [`can_move`](Self::can_move) — the answer is what the drag indicator shows
/// — and on release calls [`move_node`](Self::move_node).
///
/// [`move_node`](Self::move_node) takes `&mut self`, so `Rc<M>` does not
/// forward this trait the way it forwards [`TreeModel`]: a shared handle cannot
/// lend the model mutably. A tree that is both shared and reorderable uses
/// `MapTreeModel`, whose clones are handles to one tree, or a model of your own
/// that keeps its nodes behind interior mutability.
///
/// User-implementable: required `move_node`; every other item has a default.
pub trait MovableTreeModel: TreeModel {
    /// Whether moving `node` to `index` among `parent`'s children is allowed
    /// (after the view's structural refusals). The drag shows this verdict, so
    /// what the drag promises equals what the release does. Default: `true`.
    /// Override to refuse a destination the model cannot write (a read-only
    /// directory, a locked section).
    fn can_move(&self, node: Self::NodeId, parent: Self::NodeId, index: usize) -> bool {
        let _ = (node, parent, index);
        true
    }

    /// Move `node` (with its subtree) so it becomes child number `index` of
    /// `parent` — `index` is its FINAL position among `parent`'s children
    /// after the move (the view has already accounted for `node` leaving an
    /// earlier slot of the same parent).
    ///
    /// Publish the committed change through the model's publisher (for a
    /// [`TreeNotifier`]: `Removed` at the old parent, then `Inserted` at the
    /// new one) and return `Ok(())`. A move to the slot `node` already holds is
    /// `Ok(())` and publishes nothing (a no-op, not a refusal). A move that fails
    /// at commit (an I/O error, a vanished node) publishes NOTHING, leaves the
    /// tree unchanged and returns the [`MoveRefused`] naming why — never a silent
    /// no-op. The [`Result`] is `#[must_use]`.
    fn move_node(
        &mut self,
        node: Self::NodeId,
        parent: Self::NodeId,
        index: usize,
    ) -> Result<(), MoveRefused>;
}

#[cfg(test)]
// KEEP+EXCLUDE (mtcf/close, coverage): this in-source test module is
// SCAFFOLDING, not production. `#[coverage(off)]` (cfg-gated to nightly
// coverage runs only, so 1.96 still builds) keeps its test-only branches
// (never-fire subscriber closures, `_ => panic!()`/`if let Variant` capture
// arms) out of the PRODUCTION branch/region count. The production code these
// tests EXERCISE is instrumented elsewhere and still counted.
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;
    use crate::ModelChannels;
    use crate::TreeNavigation;

    #[test]
    fn nodeidany_same_type_and_value_equal() {
        assert_eq!(NodeIdAny::new(7u64), NodeIdAny::new(7u64));
        assert_ne!(NodeIdAny::new(7u64), NodeIdAny::new(8u64));
    }

    #[test]
    fn nodeidany_cross_type_unequal_not_panic() {
        // DD4 / gate item 5: a u64 node id and a u32 node id compare UNEQUAL.
        assert_ne!(NodeIdAny::new(7u64), NodeIdAny::new(7u32));
    }

    #[test]
    fn nodeidany_downcast_roundtrips() {
        let erased = NodeIdAny::new(42u64);
        assert_eq!(erased.downcast_ref::<u64>(), Some(&42u64));
        assert_eq!(erased.downcast_ref::<u32>(), None);
    }

    #[test]
    fn subtree_reset_carries_the_erased_node() {
        let change = TreeChange::SubtreeReset {
            node: NodeIdAny::new(9u64),
        };
        match change {
            TreeChange::SubtreeReset { node } => {
                assert_eq!(node.downcast_ref::<u64>(), Some(&9u64));
            }
            _ => panic!("expected SubtreeReset"),
        }
    }

    #[test]
    fn inserted_names_its_parent() {
        let change = TreeChange::Inserted {
            parent: NodeIdAny::new(1u64),
            start: 0,
            len: 3,
        };
        match change {
            TreeChange::Inserted { parent, start, len } => {
                assert_eq!(parent.downcast_ref::<u64>(), Some(&1u64));
                assert_eq!((start, len), (0, 3));
            }
            _ => panic!("expected Inserted"),
        }
    }

    // --- TreeModel trait surface (p5m-30) -----------------------------------
    //
    // A minimal hand-written `impl TreeModel` confirming the navigation surface
    // compiles against the real trait, the `is_expandable` default reads
    // `child_count`, and `subscribe` wires through the shared p5m-01 substrate
    // (the genuine emit/`Subscription`-drop path the p5m-31 W-31.x witnesses
    // pin). These are source-module compile-and-behave checks, NOT the
    // behavioral witnesses — those are authored at execution under p5m-31.

    use crate::subscription::Notifier;
    use std::cell::RefCell;
    use std::rc::Rc;

    /// A flat fixture tree: a root (id 0) with two leaf children (ids 1, 2).
    /// Stable `u64` `NodeId`s (NOT positional paths); a real `Notifier` so
    /// `subscribe`/emit drive the substrate.
    struct FixtureTree {
        notifier: Notifier<TreeChange>,
    }

    impl FixtureTree {
        fn new() -> Self {
            FixtureTree {
                notifier: Notifier::new(),
            }
        }

        /// Stand-in mutator: synchronously emit an `Inserted` under `parent`,
        /// exactly as a real `TreeModel` mutator would.
        fn emit_inserted_under(&self, parent: u64, start: usize, len: usize) {
            self.notifier.notify(&TreeChange::Inserted {
                parent: NodeIdAny::new(parent),
                start,
                len,
            });
        }
    }

    impl crate::TreeNavigation for FixtureTree {
        type NodeId = u64;
        fn root_untracked(&self) -> u64 {
            0
        }
        fn child_count_untracked(&self, node: u64) -> usize {
            match node {
                0 => 2,     // root has two children
                1 | 2 => 0, // leaves
                _ => 0,
            }
        }
        fn child_untracked(&self, node: u64, index: usize) -> Option<u64> {
            match (node, index) {
                (0, 0) => Some(1),
                (0, 1) => Some(2),
                _ => None,
            }
        }
        fn child_slots_untracked(&self, node: Self::NodeId) -> crate::TreeChildren<Self::NodeId> {
            crate::TreeChildren::sparse(
                (0..self.child_count_untracked(node))
                    .map(|index| self.child_untracked(node, index))
                    .collect(),
            )
        }
    }

    impl crate::ModelPublisher for FixtureTree {
        type Change = crate::TreeChange;

        fn notifier(&self) -> crate::Notifier<crate::TreeChange> {
            self.notifier.clone()
        }
    }

    impl TreeModel for FixtureTree {
        type Item = String;

        fn parent_untracked(&self, node: u64) -> Option<u64> {
            match node {
                0 => None, // root has no parent
                1 | 2 => Some(0),
                _ => None,
            }
        }

        fn item_untracked(&self, node: u64) -> Option<String> {
            match node {
                0 => Some("root".into()),
                1 => Some("a".into()),
                2 => Some("b".into()),
                _ => None,
            }
        }
    }

    #[test]
    fn tree_navigation_surface_and_child_parent_consistency() {
        let tree = FixtureTree::new();
        let root = tree.root();
        assert_eq!(root, 0);
        assert_eq!(tree.parent(root), None, "root has no parent");
        assert_eq!(tree.child_count(root), 2);

        // child <-> parent consistency for every child of root.
        for i in 0..tree.child_count(root) {
            let c = tree.child(root, i).expect("child index in range resolves");
            assert_eq!(
                tree.parent(c),
                Some(root),
                "every child's parent points back to its container"
            );
        }
        // Out-of-range child index is None.
        assert_eq!(tree.child(root, 2), None);
        assert_eq!(tree.item(1), Some("a".into()));
        assert_eq!(tree.item(99), None);
    }

    #[test]
    fn is_expandable_default_reads_child_count() {
        let tree = FixtureTree::new();
        // Default impl: child_count(node) > 0.
        assert!(tree.is_expandable(0), "root with children is expandable");
        assert!(!tree.is_expandable(1), "a leaf is not expandable");
        assert!(!tree.is_expandable(2), "a leaf is not expandable");
    }

    #[test]
    fn subscribe_delivers_emitted_change_then_drop_stops_delivery() {
        // The real `subscribe` -> substrate path: a listener captures emitted
        // `TreeChange`s by recovering the erased parent id, and dropping the
        // `Subscription` stops delivery.
        let tree = FixtureTree::new();
        let parents: Rc<RefCell<Vec<u64>>> = Rc::new(RefCell::new(Vec::new()));

        let captured = parents.clone();
        let sub = tree.subscribe(move |change: &TreeChange| {
            if let TreeChange::Inserted { parent, .. } = change {
                if let Some(p) = parent.downcast_ref::<u64>() {
                    captured.borrow_mut().push(*p);
                }
            }
        });

        tree.emit_inserted_under(0, 0, 2);
        tree.emit_inserted_under(1, 0, 1);
        assert_eq!(
            *parents.borrow(),
            vec![0, 1],
            "synchronous delivery recovers the erased parent ids in order"
        );

        drop(sub);
        tree.emit_inserted_under(0, 0, 5);
        assert_eq!(
            *parents.borrow(),
            vec![0, 1],
            "after Subscription drop, further emits deliver nothing"
        );
    }
}
