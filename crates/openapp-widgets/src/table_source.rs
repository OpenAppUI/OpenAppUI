//! Internal read adapter for the shared TableView implementation. Applications
//! continue to implement TableModel; TreeGrid delegates to its TreeModel's one
//! publisher without translating notifications or maintaining another revision.
//! Both reach the table view through the one sealed `Source` trait, which is
//! private to this crate: outside it, a bound on `TableViewSource` brings no
//! read method into scope.
use openapp_model::{ColumnSpec, ModelChannels, TableModel};

pub(crate) mod sealed {
    use openapp_model::ColumnSpec;
    /// The reads a table view makes of its source, in the model's own
    /// vocabulary. Crate-private, and so are its methods: outside this crate
    /// they are neither callable nor candidates of a method call, so generic
    /// code bounded by `TableViewSource` and `TableModel` together calls
    /// `model.row_count()` and means the model's.
    pub(crate) trait Source<Item, ColumnId> {
        /// A source-owned projection identity, when expansion/filtering can
        /// change row order without a model publication. The existing key cache
        /// compares this owner; it never invents a second model revision.
        fn key_projection(&self) -> Option<std::rc::Rc<dyn std::any::Any>> {
            None
        }
        /// The number of rows, read reactively.
        fn row_count(&self) -> usize;
        /// The columns, read reactively.
        fn columns(&self) -> &[ColumnSpec<ColumnId>];
        /// One cell, read reactively; `None` outside the table.
        fn cell(&self, row: usize, column: ColumnId) -> Option<Item>;
        /// A column's header text, if it has one.
        fn header(&self, column: ColumnId) -> Option<String>;
        /// The number of rows, without subscribing the caller.
        fn row_count_untracked(&self) -> usize;
        /// The columns, without subscribing the caller.
        fn columns_untracked(&self) -> &[ColumnSpec<ColumnId>];
        /// One cell, without subscribing the caller.
        fn cell_untracked(&self, row: usize, column: ColumnId) -> Option<Item>;
    }
}
impl<M: TableModel> sealed::Source<M::Item, M::ColumnId> for M {
    fn row_count(&self) -> usize {
        TableModel::row_count(self)
    }
    fn columns(&self) -> &[ColumnSpec<M::ColumnId>] {
        TableModel::columns(self)
    }
    fn cell(&self, row: usize, column: M::ColumnId) -> Option<M::Item> {
        TableModel::cell(self, row, column)
    }
    fn header(&self, column: M::ColumnId) -> Option<String> {
        TableModel::header(self, column)
    }
    fn row_count_untracked(&self) -> usize {
        TableModel::row_count_untracked(self)
    }
    fn columns_untracked(&self) -> &[ColumnSpec<M::ColumnId>] {
        TableModel::columns_untracked(self)
    }
    fn cell_untracked(&self, row: usize, column: M::ColumnId) -> Option<M::Item> {
        TableModel::cell_untracked(self, row, column)
    }
}
/// What a [`TableView`](crate::TableView) reads its rows from: every
/// [`TableModel`], and the [`TreeGridSource`](crate::TreeGridSource) a
/// [`TreeGrid`](crate::TreeGrid) builds over its tree. Sealed: applications
/// implement `TableModel` (whose methods are the reads a table view makes) and
/// name this trait only as the bound of generic code over a table view, for its
/// [`Item`](Self::Item) and [`ColumnId`](Self::ColumnId). It adds no methods an
/// application can call: beside `TableModel`, as an import or as a second bound
/// of generic code, it leaves `model.row_count()` the model's.
// The sealing supertrait is private on purpose: that is what keeps its methods
// out of application code.
#[allow(private_bounds)]
pub trait TableViewSource:
    ModelChannels + sealed::Source<Self::Item, Self::ColumnId> + 'static
{
    /// One cell's payload.
    type Item;
    /// The column identity the cells are addressed by.
    type ColumnId: Copy + Eq + std::hash::Hash + 'static;
}
impl<M: TableModel> TableViewSource for M {
    type Item = M::Item;
    type ColumnId = M::ColumnId;
}

pub(crate) struct HierarchyRow {
    pub depth: usize,
    pub expanded: Option<bool>,
}
pub(crate) trait TableHierarchy {
    fn decorate_cell(
        self: std::rc::Rc<Self>,
        row: usize,
        column: usize,
        label: String,
        body: Box<dyn openapp_widget::Widget>,
    ) -> Box<dyn openapp_widget::Widget>;
    fn row(&self, position: usize) -> Option<HierarchyRow>;
    fn expand(&self, position: usize, expanded: bool);
    fn parent(&self, position: usize) -> Option<usize>;
    fn first_child(&self, position: usize) -> Option<usize>;
}
