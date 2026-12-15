//! `tree` — the `Tree<N>` widget over the one tree model contract,
//! [`openapp_model::TreeModel`].
//!
//! See [`widget`] for the [`Tree`] widget surface and the [`TreeCell`] row
//! descriptor shared with [`crate::ColumnView`], and [`model`]
//! for the public node model ([`TreeNode`] / [`TreeNodeId`],
//! bridged onto the widget by [`widget::TreeNodeModel`] / `Tree::from_root`).

pub mod model;
pub(crate) mod rows;
pub mod widget;

pub use model::{TreeNode, TreeNodeId};
pub use widget::{tree, Tree, TreeCell, TreeDrop, TreeMove, TreeNodeModel, TreeNodeRow};
