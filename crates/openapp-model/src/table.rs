//! [`TableModel`] — the rows × columns model contract — with its change enum
//! [`TableChange`], the type-erased column id [`ColumnIdAny`] it carries, and
//! the column vocabulary ([`ColumnSpec`],
//! [`ColumnWidth`], [`ColumnSort`]).
//!
//! [`ColumnIdAny`] appears only in change notifications, so a listener's type
//! does not depend on the model's `ColumnId`; a view downcasts it back to its
//! concrete column id.

use std::hash::Hash;

use crate::any::AnyEq;

/// A type-erased column id, used **only** in [`TableChange::CellUpdated`] so
/// a table listener's type is not generic over the model's `ColumnId`
/// (`docs/MODEL_VIEW.md:189`).
///
/// Internally a `Box<dyn AnyEq>` — a `Box<dyn Any>` **plus an equality
/// witness** (DD4), because a bare `Box<dyn Any>` has no `Eq` and the
/// "repaint just that cell" path (`docs/MODEL_VIEW.md:166`) must compare
/// erased ids. Construct with [`ColumnIdAny::new`] from any typed column id;
/// recover the concrete id with [`ColumnIdAny::downcast_ref`].
///
/// Cross-type ids compare **unequal** (never panic): a `ColumnIdAny` built
/// from one enum is `!=` one built from a different type (DD4, gate item 5).
#[derive(Clone)]
pub struct ColumnIdAny {
    inner: Box<dyn AnyEq>,
}

impl ColumnIdAny {
    /// Erase a typed column id.
    ///
    /// The `Copy + Eq + Hash + 'static` bound mirrors the trait-side
    /// `type ColumnId` bound (`docs/MODEL_VIEW.md:135`), so any valid typed id
    /// erases cleanly.
    pub fn new<T: Copy + Eq + Hash + 'static>(id: T) -> Self {
        ColumnIdAny {
            inner: Box::new(id),
        }
    }

    /// Recover the concrete column id, if the erased id is of type `T`.
    ///
    /// Returns `None` when the stored id is a different concrete type
    /// (delegates to `<dyn Any>::downcast_ref`).
    pub fn downcast_ref<T: 'static>(&self) -> Option<&T> {
        self.inner.as_any().downcast_ref::<T>()
    }
}

impl PartialEq for ColumnIdAny {
    fn eq(&self, other: &Self) -> bool {
        self.inner.dyn_eq(other.inner.as_ref())
    }
}

impl std::fmt::Debug for ColumnIdAny {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The concrete id type is erased; report the erased shape rather than
        // requiring `T: Debug` at the erasure boundary.
        f.debug_struct("ColumnIdAny").finish_non_exhaustive()
    }
}

/// A change to a rows × columns ([`TableModel`]) model.
///
/// Emitted synchronously inside the mutation call to every registered
/// listener in registration order. Exhaustive: a `match` over it names every variant.
#[derive(Debug, Clone, PartialEq)]
pub enum TableChange {
    /// `len` rows inserted starting at row `start`.
    RowsInserted {
        /// First row index of the inserted run.
        start: usize,
        /// Number of rows inserted.
        len: usize,
    },

    /// `len` rows removed starting at row `start`.
    RowsRemoved {
        /// First row index of the removed run.
        start: usize,
        /// Number of rows removed.
        len: usize,
    },

    /// Rows in `[start, start + len)` changed in place.
    RowsUpdated {
        /// First row index of the updated run.
        start: usize,
        /// Number of rows updated.
        len: usize,
    },

    /// A specific cell changed; views may repaint just that cell. The column
    /// is carried as a type-erased [`ColumnIdAny`] the view downcasts.
    CellUpdated {
        /// The row whose cell changed.
        row: usize,
        /// The (type-erased) column whose cell changed.
        col: ColumnIdAny,
    },

    /// Column added, removed, or reordered. Views rebuild the header.
    ColumnsChanged,

    /// The model changed in a way that cannot be described as a composition of
    /// the above. Views must reconcile against current model data; a view with
    /// explicit stable keys may preserve surviving mounted editors.
    Reset,
}

/// How a table column sizes itself.
///
/// Model-local and **geo-free**: the model layer is
/// below the widget/geo layer in the DAG, so a column width is described in
/// model-intrinsic terms (a logical pixel count, a flex weight, or
/// content-driven) and a view maps it onto concrete geometry.
///
/// - [`ColumnWidth::Fixed`] — an exact logical-pixel width.
/// - [`ColumnWidth::Flex`] — a flex weight; the view distributes leftover space
///   proportionally across all `Flex` columns.
/// - [`ColumnWidth::Auto`] — size to content (the view measures the widest
///   cell).
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum ColumnWidth {
    /// An exact width in logical pixels.
    Fixed(f32),
    /// A flex weight; leftover space is split proportionally across `Flex`
    /// columns.
    Flex(u16),
    /// Size the column to its content.
    Auto,
}

impl ColumnWidth {
    /// The flex weight of a [`Self::Flex`] column, which shares the leftover
    /// width with the other flex columns; `None` for a column that reserves
    /// its own width.
    pub fn flex_weight(self) -> Option<u16> {
        match self {
            Self::Flex(weight) => Some(weight),
            Self::Fixed(_) | Self::Auto => None,
        }
    }

    /// The column's width: a [`Self::Fixed`] width as written, `auto` for a
    /// content-sized [`Self::Auto`] column (the view supplies its measured or
    /// fallback width), and for a [`Self::Flex`] column what `flex` answers
    /// for its weight (the view's share of the leftover width).
    pub fn resolve(self, auto: f32, flex: impl FnOnce(u16) -> f32) -> f32 {
        match self {
            Self::Fixed(width) => width,
            Self::Auto => auto,
            Self::Flex(weight) => flex(weight),
        }
    }
}

/// The static description of one [`TableModel`] column.
///
/// Carried in [`TableModel::columns`]; the `id` is the model's **typed**
/// `ColumnId` so column
/// references are checked by the compiler rather than passed as opaque
/// integers. Derives `Clone` + `Debug` (gated on `Id: Clone`/`Id: Debug`); not
/// `Copy` because of the `String` label.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct ColumnSpec<Id> {
    /// The model's typed column id.
    pub id: Id,
    /// The default header label (see [`TableModel::header`]).
    pub label: String,
    /// How the column sizes itself.
    pub width: ColumnWidth,
    /// Whether a click on the column's header sorts the table by it (see
    /// [`ColumnSort`]).
    pub sortable: bool,
    /// Whether the column can be resized in the view.
    pub resizable: bool,
}

impl<Id> ColumnSpec<Id> {
    /// The column `id` with header `label` and `width`, neither sortable nor
    /// resizable.
    pub fn new(id: Id, label: impl Into<String>, width: ColumnWidth) -> Self {
        ColumnSpec {
            id,
            label: label.into(),
            width,
            sortable: false,
            resizable: false,
        }
    }

    /// Whether a click on the column's header sorts the table by it (see
    /// [`ColumnSort`]).
    pub fn with_sortable(mut self, sortable: bool) -> Self {
        self.sortable = sortable;
        self
    }

    /// Whether the column can be resized in the view.
    pub fn with_resizable(mut self, resizable: bool) -> Self {
        self.resizable = resizable;
        self
    }
}

/// Which way a sorted column runs: the order half of a [`ColumnSort`]. A
/// header click on the sorted column flips it with [`SortOrder::reversed`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SortOrder {
    /// Smallest first.
    Ascending,
    /// Largest first.
    Descending,
}

impl SortOrder {
    /// The other order.
    pub fn reversed(self) -> Self {
        match self {
            Self::Ascending => Self::Descending,
            Self::Descending => Self::Ascending,
        }
    }
}

/// A table's sort: the column it is sorted by and which way.
///
/// The table view writes it when the user clicks the header of a
/// [`sortable`](ColumnSpec::sortable) column: a click on another column sorts
/// by that column [`Ascending`](SortOrder::Ascending), a click on the sorted
/// column reverses the order. The view marks the sorted column's header; the
/// app applies the sort to its model (for example by rebuilding its rows in
/// that order), so the model stays the one source of the row order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ColumnSort<Id> {
    column: Id,
    order: SortOrder,
}

impl<Id> ColumnSort<Id> {
    /// The table sorted by `column` in `order`.
    pub fn new(column: Id, order: SortOrder) -> Self {
        Self { column, order }
    }

    /// The column the table is sorted by.
    pub fn column(&self) -> &Id {
        &self.column
    }

    /// Which way the column runs.
    pub fn order(&self) -> SortOrder {
        self.order
    }
}

/// A rows × columns data source: the contract a table view reads.
///
/// The defining feature is the **typed associated `ColumnId`**: a model
/// declares its columns as a user-defined enum, so reordering visual columns
/// is a view concern and a renamed column is caught by the compiler instead
/// of shifting an integer index. `cell` returns `Option<Self::Item>` so an
/// async-backed model can answer `None` while a cell is still loading.
///
/// Mutations notify synchronously through
/// [`ModelChannels::subscribe`](crate::ModelChannels::subscribe) — the listener
/// fires inside the mutation call, on the main thread, in registration order;
/// the returned [`Subscription`](crate::Subscription) unregisters the listener
/// on drop. Getters read under dependency tracking subscribe to the model's
/// [`reactivity`](crate::ModelChannels::reactivity) channel.
///
/// # One publisher
///
/// The contract requires [`ModelPublisher::notifier`](crate::ModelPublisher::notifier)
/// (with `Change = TableChange`) and provides both channels from it through
/// [`ModelChannels`](crate::ModelChannels).
///
/// User-implementable: required `Item`, `ColumnId`, `row_count_untracked`, `columns_untracked`, `cell_untracked`; every other item has a default.
pub trait TableModel:
    crate::ModelPublisher<Change = TableChange> + crate::ModelChannels + 'static
{
    /// The per-cell value type. Owned, not borrowed; an async-backed model may
    /// answer `None` until the cell is materialized.
    type Item;

    /// The model's **typed** column id. `Copy + Eq +
    /// Hash + 'static` so it can be compared, used as a map key, and erased into
    /// a [`ColumnIdAny`] for [`TableChange::CellUpdated`].
    type ColumnId: Copy + Eq + Hash + 'static;

    /// The number of rows.
    fn row_count(&self) -> usize {
        self.reactivity().track_geometry();
        self.row_count_untracked()
    }

    /// Read the row count without registering a dependency.
    fn row_count_untracked(&self) -> usize;

    /// The column descriptions, in display order.
    fn columns(&self) -> &[ColumnSpec<Self::ColumnId>] {
        self.reactivity().track_geometry();
        self.columns_untracked()
    }

    /// Read column geometry without registering a dependency.
    fn columns_untracked(&self) -> &[ColumnSpec<Self::ColumnId>];

    /// The value at `(row, col)`, or `None` if the row is out of range or the
    /// cell has not been materialized yet.
    fn cell(&self, row: usize, col: Self::ColumnId) -> Option<Self::Item> {
        self.reactivity().track_content();
        self.cell_untracked(row, col)
    }

    /// Read cell contents without registering a dependency.
    fn cell_untracked(&self, row: usize, col: Self::ColumnId) -> Option<Self::Item>;

    /// The header label for `col`.
    ///
    /// Defaults to the column's [`ColumnSpec::label`] — found by id in
    /// [`TableModel::columns`] — and `None` for an id that is not a column of
    /// this model. Override to compute a header dynamically.
    fn header(&self, col: Self::ColumnId) -> Option<String> {
        self.reactivity().track_content();
        self.header_untracked(col)
    }

    /// Read a header label without registering a dependency.
    fn header_untracked(&self, col: Self::ColumnId) -> Option<String> {
        self.columns_untracked()
            .iter()
            .find(|c| c.id == col)
            .map(|c| c.label.clone())
    }
}

/// A shared table: the app keeps an `Rc` clone of the model it hands to a
/// view (`table_view(rows.clone())`) and mutates it there (`rows.push(..)` on
/// a [`RowsModel`](crate::RowsModel)); both clones read and publish through
/// the one inner model. The twin of `ListModel for Rc<M>`.
impl<M: TableModel> TableModel for std::rc::Rc<M> {
    type Item = M::Item;
    type ColumnId = M::ColumnId;

    fn row_count(&self) -> usize {
        (**self).row_count()
    }

    fn row_count_untracked(&self) -> usize {
        (**self).row_count_untracked()
    }

    fn columns(&self) -> &[ColumnSpec<Self::ColumnId>] {
        (**self).columns()
    }

    fn columns_untracked(&self) -> &[ColumnSpec<Self::ColumnId>] {
        (**self).columns_untracked()
    }

    fn cell(&self, row: usize, col: Self::ColumnId) -> Option<Self::Item> {
        (**self).cell(row, col)
    }

    fn cell_untracked(&self, row: usize, col: Self::ColumnId) -> Option<Self::Item> {
        (**self).cell_untracked(row, col)
    }

    fn header(&self, col: Self::ColumnId) -> Option<String> {
        (**self).header(col)
    }

    fn header_untracked(&self, col: Self::ColumnId) -> Option<String> {
        (**self).header_untracked(col)
    }
}

/// The `ColumnWidth` totality witness (moved here from the conformance test
/// `misc_2::conf_s3_3_6_table_model_and_change`, api-h2 lane E2):
/// `ColumnWidth` is `#[non_exhaustive]` (P1, a growable INPUT enum), so only
/// this crate can still match it without a `_` arm.
#[cfg(test)]
mod column_width_totality {
    use super::ColumnWidth;

    /// DOC: `ColumnWidth` is `Fixed(f32) | Flex(u16) | Auto`.
    /// This match has no `_` arm, so a fourth variant fails to
    /// compile HERE until the doc and this witness are updated with it.
    #[test]
    fn column_width_has_exactly_three_variants() {
        for w in [
            ColumnWidth::Fixed(48.0),
            ColumnWidth::Flex(2),
            ColumnWidth::Auto,
        ] {
            let tag = match w {
                ColumnWidth::Fixed(px) => {
                    assert_eq!(px, 48.0);
                    "fixed"
                }
                ColumnWidth::Flex(weight) => {
                    assert_eq!(weight, 2);
                    "flex"
                }
                ColumnWidth::Auto => "auto",
            };
            assert!(["fixed", "flex", "auto"].contains(&tag));
        }
    }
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

    #[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
    enum Col {
        A,
        B,
    }

    #[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
    enum Other {
        X,
    }

    #[test]
    fn same_type_same_value_compares_equal() {
        // DD4: erased ids of the same concrete type + value are equal.
        assert_eq!(ColumnIdAny::new(Col::B), ColumnIdAny::new(Col::B));
    }

    #[test]
    fn same_type_different_value_compares_unequal() {
        assert_ne!(ColumnIdAny::new(Col::A), ColumnIdAny::new(Col::B));
    }

    #[test]
    fn cross_type_compares_unequal_not_panic() {
        // DD4 / gate item 5: different concrete types compare UNEQUAL — they
        // must NOT panic.
        assert_ne!(ColumnIdAny::new(Col::A), ColumnIdAny::new(Other::X));
    }

    #[test]
    fn downcast_roundtrips_to_the_concrete_id() {
        let erased = ColumnIdAny::new(Col::B);
        assert_eq!(erased.downcast_ref::<Col>(), Some(&Col::B));
        // A wrong target type recovers None (no panic).
        assert_eq!(erased.downcast_ref::<Other>(), None);
    }

    #[test]
    fn cell_updated_carries_the_erased_column() {
        // The load-bearing change-notification use: CellUpdated holds a
        // ColumnIdAny a view downcasts back.
        let change = TableChange::CellUpdated {
            row: 3,
            col: ColumnIdAny::new(Col::A),
        };
        match change {
            TableChange::CellUpdated { row, col } => {
                assert_eq!(row, 3);
                assert_eq!(col.downcast_ref::<Col>(), Some(&Col::A));
            }
            _ => panic!("expected CellUpdated"),
        }
    }
}
