//! The tree's public node model — [`TreeNode`] and [`TreeNodeId`].
//!
//! A [`crate::tree::Tree`] is built on the ONE tree model contract,
//! [`openapp_model::TreeModel`] (the same one [`crate::ColumnView`] uses; the
//! stock implementation is [`openapp_model::MapTreeModel`]). Moving nodes is
//! the opt-in extension [`openapp_model::MovableTreeModel`]. A `TreeNode`
//! forest is adapted onto the contract by `crate::tree::widget::TreeNodeModel`
//! (used through `Tree::from_root`).

use std::hash::Hash;
use std::num::NonZeroU64;

// ─────────────────────────────────────────────────────────────────────────
// §43 public node model — `TreeNode` + `TreeNodeId`
// ─────────────────────────────────────────────────────────────────────────
//
// # §43 reconciliation
//
// WIDGETS.md §43 documents the public tree surface as a *per-node* trait —
// `pub trait TreeNode: 'static` where each node owns its child forest
// (`children(&self) -> &[Self]`) — keyed on a framework-level
// [`TreeNodeId`] newtype. That is the shape the file-explorer / outline
// consumers want (PLAN_V0_2 `FileNode: TreeNode`).
//
// The widget is built on the *model-object* contract
// [`openapp_model::TreeModel`] (a single object answering `root` /
// `children(id)` / `parent(id)` / `item(id)`), keyed on a model-supplied
// associated `type NodeId`. The two are reconciled by an ADAPTER:
// `crate::tree::widget::TreeNodeModel<R: TreeNode>` implements `TreeModel`
// (with `NodeId = TreeNodeId`) over a flattened `TreeNode` forest, and
// `Tree::from_root(root: R)` constructs a `Tree<TreeNodeModel<R>>` — its
// `expanded` / `selection` builders take the §43-documented
// `Signal<HashSet<TreeNodeId>>` / `Signal<Selection<TreeNodeId>>`.

/// Stable, framework-level node identity for the
/// [`TreeNode`] model.
///
/// Wraps a private [`NonZeroU64`], so the niche makes
/// `Option<TreeNodeId>` (the selection signal payload) the same size as a
/// bare `u64`. It is the key type for a `Tree`'s `expanded` / `selected`
/// signals when the tree is built from a [`TreeNode`] forest (via
/// `crate::tree::widget::TreeNodeModel` / `Tree::from_root`).
///
/// Construct one from any hashable domain key with [`TreeNodeId::from_hash`]
/// — the idiom a file-tree `FileNode` impl uses
/// (`fn id(&self) -> TreeNodeId { TreeNodeId::from_hash(&self.path) }`) — or
/// from a caller-chosen raw value with [`TreeNodeId::from_raw`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct TreeNodeId(NonZeroU64);

impl TreeNodeId {
    /// Build a `TreeNodeId` from a raw `u64`. `0` maps to `1` so a hash
    /// that happens to be zero still yields a valid non-zero id (the cost
    /// is a single colliding value out of 2^64).
    pub fn from_raw(raw: u64) -> Self {
        Self(NonZeroU64::new(raw).unwrap_or(NonZeroU64::MIN))
    }

    /// Build a `TreeNodeId` by hashing any [`Hash`] domain key — the usual
    /// idiom (`TreeNodeId::from_hash(&self.path)`).
    pub fn from_hash<H: Hash>(value: &H) -> Self {
        use std::hash::Hasher;
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        value.hash(&mut hasher);
        Self::from_raw(hasher.finish())
    }

    /// The underlying non-zero identity value.
    pub fn get(self) -> u64 {
        self.0.get()
    }
}

/// Per-node tree model — the public node trait.
///
/// A `TreeNode` owns its child forest (`children() -> &[Self]`), the shape
/// the file-explorer / outline consumers want (PLAN_V0_2 `FileNode:
/// TreeNode`). A `TreeNode` forest is adapted onto the widget's model-object
/// contract ([`openapp_model::TreeModel`]) by
/// `crate::tree::widget::TreeNodeModel` (used through `Tree::from_root`).
/// See this module's `TreeNode` reconciliation note above.
///
/// The trait is not object-safe — `children` / `is_expandable` carry
/// `where Self: Sized` because the `&[Self]` return needs a sized element —
/// so it is consumed as a generic bound (`Tree<N: TreeNode>`), never as
/// `dyn TreeNode`.
///
/// User-implementable: required `label`, `children`, `id`; every other item has a default.
pub trait TreeNode: 'static {
    /// Display label for this node's row.
    fn label(&self) -> &str;

    /// This node's owned child forest. Empty slice for a leaf.
    fn children(&self) -> &[Self]
    where
        Self: Sized;

    /// Whether the disclosure triangle renders. Default: the node has at
    /// least one child.
    fn is_expandable(&self) -> bool
    where
        Self: Sized,
    {
        !self.children().is_empty()
    }

    /// Stable identity for this node — the key type for the `expanded` /
    /// `selected` signals. Typically a hash of a path or domain key:
    /// `TreeNodeId::from_hash(&self.path)`.
    fn id(&self) -> TreeNodeId;

    /// Optional leading row icon. Borrowed (`Icon` is not `Clone`);
    /// default `None`.
    fn icon(&self) -> Option<&openapp_paint::Icon> {
        None
    }
}
