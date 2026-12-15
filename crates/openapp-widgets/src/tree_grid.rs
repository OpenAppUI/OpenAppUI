//! Hierarchical rows on the existing TableView engine. Tree owns the model and
//! expansion signal; TableView owns columns, mounted cells, selection and scroll.
use crate::{
    table_source::{HierarchyRow, TableHierarchy, TableViewSource},
    table_view::TableView,
    tree::rows::{project, project_untracked, RowCache, VisibleRows},
};
use openapp_model::{ColumnSpec, ModelPublisher, TreeModel};
use openapp_signals::{ReadSignal, Signal};
use openapp_widget::{Accessible, Sizable, Widget};
use std::{cell::RefCell, collections::HashSet, hash::Hash, rc::Rc};

struct Core<M: TreeModel> {
    model: M,
    tree_column: usize,
    expanded: RefCell<openapp_signals::SignalBinding<HashSet<M::NodeId>>>,
    rows: RowCache<M::NodeId>,
}
impl<M: TreeModel> Core<M> {
    fn rows(&self) -> Rc<VisibleRows<M::NodeId>> {
        project(&self.model, self.expanded.borrow().get(), &self.rows).0
    }
    fn set_expanded(&self, id: M::NodeId, expanded: bool) {
        if expanded
            && id != self.model.root_untracked()
            && self.model.parent_untracked(id).is_none()
        {
            return;
        }
        super::tree::rows::set_expanded(&self.expanded.borrow(), id, expanded);
    }
    fn rows_untracked(&self) -> Rc<VisibleRows<M::NodeId>> {
        project_untracked(&self.model, self.expanded.borrow().peek(), &self.rows).0
    }
    fn committed_rows(&self) -> Rc<VisibleRows<M::NodeId>> {
        let rows = self.rows.borrow().clone();
        rows.unwrap_or_else(|| self.rows())
    }
}
impl<M: TreeModel> TableHierarchy for Core<M> {
    fn decorate_cell(
        self: Rc<Self>,
        position: usize,
        column: usize,
        label: String,
        body: Box<dyn Widget>,
    ) -> Box<dyn Widget> {
        let mut row = crate::row().gap(0.);
        if column == self.tree_column {
            let rows = self.committed_rows();
            if let Some(&(id, depth)) = rows.rows.get(position) {
                // TableView's existing content-revision commit refreshes these
                // declarations after model edits. Expansion alone retains the
                // native row and only changes its disclosure label.
                row = row.child(crate::spacer().width(depth as f32 * 20.));
                if self.model.is_expandable(id) {
                    let label = self.clone();
                    let toggle = crate::button(String::new())
                        .disclosure_icon(move || label.expanded.borrow().get().contains(&id))
                        .variant(crate::ButtonVariant::Toolbar)
                        .width(28.)
                        .accessibility_label(
                            crate::bundled_i18n::tr!("tree-grid-toggle").into_owned(),
                        );
                    let state = self.clone();
                    toggle.clicked().listen(move |_| {
                        let expanded = state.expanded.borrow().peek().contains(&id);
                        state.set_expanded(id, !expanded)
                    });
                    row = row.child(toggle);
                } else {
                    row = row.child(crate::spacer().width(28.));
                }
            }
        }

        Box::new(
            crate::container()
                .clip_content()
                .body(row.child(body))
                .accessibility_role(openapp_a11y::AxRole::Cell)
                .accessibility_label(label),
        )
    }
    fn row(&self, position: usize) -> Option<HierarchyRow> {
        let rows = self.committed_rows();
        let &(id, depth) = rows.rows.get(position)?;
        Some(HierarchyRow {
            depth,
            expanded: self
                .model
                .is_expandable(id)
                .then(|| rows.expanded.contains(&id)),
        })
    }
    fn expand(&self, position: usize, expanded: bool) {
        if let Some(&(id, _)) = self.committed_rows().rows.get(position) {
            self.set_expanded(id, expanded)
        }
    }
    fn parent(&self, position: usize) -> Option<usize> {
        let rows = self.committed_rows();
        let id = rows.rows.get(position)?.0;
        rows.index.get(&self.model.parent(id)?).copied()
    }
    fn first_child(&self, position: usize) -> Option<usize> {
        let rows = self.committed_rows();
        let depth = rows.rows.get(position)?.1;
        rows.rows
            .get(position + 1)
            .filter(|(_, d)| *d == depth + 1)
            .map(|_| position + 1)
    }
}
/// Opaque read adapter. It forwards the original tree publisher, with no
/// notification translation, subscription, local revision or second model copy.
/// The row source of a [`TreeGrid`]: named only in that type's signature.
pub struct TreeGridSource<M: TreeModel, C> {
    core: Rc<Core<M>>,
    columns: Rc<Vec<ColumnSpec<C>>>,
}
/// One cell's stable tree identity and optional materialized payload.
///
/// `item` is `None` for a node whose payload has not been loaded, so a template can still draw the row's place in the tree.
#[derive(Clone)]
#[non_exhaustive]
pub struct TreeGridCell<Id, I> {
    /// The node this cell belongs to.
    pub node: Id,
    /// The node's payload, when it is materialized.
    pub item: Option<I>,
}
impl<M: TreeModel, C> ModelPublisher for TreeGridSource<M, C> {
    type Change = openapp_model::TreeChange;
    fn notifier(&self) -> openapp_model::Notifier<Self::Change> {
        self.core.model.notifier()
    }
}
impl<M: TreeModel + 'static, C: Copy + Eq + Hash + 'static>
    crate::table_source::sealed::Source<TreeGridCell<M::NodeId, M::Item>, C>
    for TreeGridSource<M, C>
{
    fn key_projection(&self) -> Option<Rc<dyn std::any::Any>> {
        Some(self.core.rows())
    }
    fn row_count(&self) -> usize {
        self.core.rows().rows.len()
    }
    fn row_count_untracked(&self) -> usize {
        self.core.rows_untracked().rows.len()
    }
    fn cell_untracked(&self, row: usize, _column: C) -> Option<TreeGridCell<M::NodeId, M::Item>> {
        let node = self.core.rows_untracked().rows.get(row)?.0;
        Some(TreeGridCell {
            node,
            item: self.core.model.item_untracked(node),
        })
    }
    fn columns(&self) -> &[ColumnSpec<C>] {
        &self.columns
    }
    fn columns_untracked(&self) -> &[ColumnSpec<C>] {
        &self.columns
    }
    fn header(&self, column: C) -> Option<String> {
        self.columns
            .iter()
            .find(|c| c.id == column)
            .map(|c| c.label.clone())
    }
    fn cell(&self, row: usize, _column: C) -> Option<TreeGridCell<M::NodeId, M::Item>> {
        let node = self.core.rows().rows.get(row)?.0;
        Some(TreeGridCell {
            node,
            item: self.core.model.item(node),
        })
    }
}
impl<M: TreeModel + 'static, C: Copy + Eq + Hash + 'static> TableViewSource
    for TreeGridSource<M, C>
{
    type Item = TreeGridCell<M::NodeId, M::Item>;
    type ColumnId = C;
}
/// A TreeModel presented by TableView with stable node-keyed rows, disclosure,
/// hierarchical keyboard/AX navigation and ordinary native cell widgets. All
/// TableView column sizing/resizing, sort intent, selection, scroll and styling
/// builders remain available. Use `node_selection` for a tree-ID selection.
pub type TreeGrid<M, C> =
    TableView<TreeGridSource<M, C>, <M as openapp_model::TreeNavigation>::NodeId>;

/// Present the root and expanded descendants in the model's sibling order.
/// Only expanded branches fetch children. `tree_column` must name a declared
/// column; duplicates are rejected. `cell` receives None for an unloaded payload
/// and still gets a disclosure control. Lazy loading observes `expanded_signal`;
/// sibling sorting is applied by the model in response to `sort_signal`.
pub fn tree_grid<M, C, W>(
    model: M,
    columns: Vec<ColumnSpec<C>>,
    tree_column: C,
    cell: impl Fn(M::NodeId, C, Option<&M::Item>) -> W + 'static,
) -> Result<TreeGrid<M, C>, TreeGridError>
where
    M: TreeModel + 'static,
    M::Item: Clone + 'static,
    C: Copy + Eq + Hash + Send + 'static,
    W: Widget + 'static,
{
    let mut ids = HashSet::new();
    if !columns.iter().all(|c| ids.insert(c.id)) {
        return Err(TreeGridError::DuplicateColumn);
    }
    let Some(tree_column) = columns.iter().position(|c| c.id == tree_column) else {
        return Err(TreeGridError::UndeclaredTreeColumn);
    };
    let core = Rc::new(Core {
        model,
        tree_column,
        expanded: RefCell::new(Signal::new(HashSet::new()).into()),
        rows: RefCell::new(None),
    });
    let columns = Rc::new(columns);
    let table = TableView::new(TreeGridSource {
        core: core.clone(),
        columns,
    })
    .cell_template(move |_, column, value| cell(value.node, column, value.item.as_ref()));
    let mut table = table
        .selection(Signal::new(openapp_model::Selection::default()), |row| {
            row.model().core.rows().rows[row.index()].0
        })
        .source_keys(Rc::new(|source| source.core.rows()));
    table.hierarchy = Some(core);
    Ok(table)
}
/// Why [`tree_grid`] refused its columns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeGridError {
    /// `tree_column` names no declared column.
    UndeclaredTreeColumn,
    /// Two declared columns share an ID.
    DuplicateColumn,
}
impl std::fmt::Display for TreeGridError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use crate::bundled_i18n::tr;
        f.write_str(&match self {
            Self::UndeclaredTreeColumn => tr!("tree-grid-error-tree-column"),
            Self::DuplicateColumn => tr!("tree-grid-error-duplicate-column"),
        })
    }
}
impl std::error::Error for TreeGridError {}
impl<M, C> TableView<TreeGridSource<M, C>, M::NodeId>
where
    M: TreeModel + 'static,
    M::Item: Clone + 'static,
    C: Copy + Eq + Hash + Send + 'static,
{
    /// Share the same expansion signal Tree consumes. No widget-local revision.
    pub fn expanded(
        self,
        expanded: impl Into<openapp_signals::SignalBinding<HashSet<M::NodeId>>>,
    ) -> Self {
        let expanded = expanded.into();

        *self.tree_source().core.expanded.borrow_mut() = expanded;
        self
    }
    /// Bind the existing TableView selection to stable tree node IDs.
    pub fn node_selection(
        self,
        selection: impl Into<openapp_signals::SignalBinding<openapp_model::Selection<M::NodeId>>>,
    ) -> Self {
        let selection = selection.into();

        self.selection(selection, |row| row.model().core.rows().rows[row.index()].0)
            .source_keys(Rc::new(|source| source.core.rows()))
    }
    /// Observe the authoritative expansion set for lazy loading.
    pub fn expanded_signal(&self) -> ReadSignal<HashSet<M::NodeId>> {
        self.tree_source().core.expanded.borrow().read_only()
    }
    /// Expand a model member; unknown IDs and repeated requests are quiet.
    pub fn expand(&self, id: M::NodeId) {
        self.tree_source().core.set_expanded(id, true)
    }
    /// Collapse a row without changing the model or descendant expansion.
    pub fn collapse(&self, id: M::NodeId) {
        self.tree_source().core.set_expanded(id, false)
    }
}
