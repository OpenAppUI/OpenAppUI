//! Orthogonal original-table selection captured by the same native Undo stack.
use crate::{BlockId, RichDocModel};
/// A native grid selection and the stable original table whose cells it addresses.
/// Text selection remains in DocEditState; this is its orthogonal grid mode.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct DocGridSelection {
    /// Original native table identity, never an index inferred after restore.
    pub table: BlockId,
    /// The existing disjoint grid union, anchor, active corner and axis mode.
    pub selection: openapp_grid::engine::Selection2D,
}

impl DocGridSelection {
    /// A grid `selection` inside the native table `table`.
    pub fn new(table: BlockId, selection: openapp_grid::engine::Selection2D) -> Self {
        Self { table, selection }
    }
}
impl DocGridSelection {
    /// Whether the original table and actual selection endpoints still exist.
    /// Whole-row/column unions may extend to the grid algebra's infinite edge.
    pub fn is_valid_in(&self, model: &RichDocModel) -> bool {
        let Some(table) = model
            .blocks()
            .find(|block| block.id() == self.table)
            .and_then(|block| block.as_table())
        else {
            return false;
        };
        !self.selection.rects().is_empty()
            && [self.selection.anchor(), self.selection.active()]
                .iter()
                .all(|cell| cell.row < table.rows() && cell.col < table.cols())
    }
}
