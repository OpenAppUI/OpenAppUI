//! The [`ModelRow`] trait — the runtime cell-access contract `#[derive(ModelRow)]`
//! implements and [`RowsModel`](crate::RowsModel) delegates to.
//!
//! `ModelRow` is the per-row half of the zero-boilerplate table path:
//! a struct's named fields become columns, and
//! [`ModelRow::cell`] reaches one field by the **typed**, derive-emitted column id.
//! The derive (the `openapp-model-derive` sub-crate, re-exported as
//! `openapp_model::ModelRow`) emits both the per-row `{Name}Column` id enum and the
//! `impl ModelRow` body; a [`RowsModel<R>`](crate::RowsModel) wraps a `Vec<R>` and
//! implements [`TableModel`](crate::TableModel) by delegating
//! `cell(row, col)` to `R::cell`.
//!
//! # Why an associated `Cell` (not a hard-coded type)
//!
//! The trait keeps `type Cell` associated so a hand-written `impl ModelRow` could
//! pick any cell value type, but the **derive** fixes it to [`CellValue`] — the
//! one unified, typed cell value every generated `cell()` returns
//! (`RowsModel<R>::Item = CellValue`). That keeps
//! [`RowsModel<R>`](crate::RowsModel)'s `TableModel::Item = R::Cell` uniform
//! across columns (one `Item` per model — `docs/MODEL_VIEW.md:139`) while the
//! per-field `From<…> for CellValue` conversion the derive emits stays
//! compile-checked: an unsupported field type is a build error, not a stringly
//! fallback (the typed-not-stringly proof).
//!
//! [`CellValue`]: crate::CellValue

use std::hash::Hash;

use crate::ColumnSpec;

/// The runtime cell-access contract for one row type — what `#[derive(ModelRow)]`
/// implements and [`RowsModel<R>`](crate::RowsModel) delegates to.
///
/// A `ModelRow` declares its columns ([`columns`](ModelRow::columns)) and how to read one
/// cell of a given row instance by typed column id ([`cell`](ModelRow::cell)). The
/// `#[derive(ModelRow)]` macro emits both from a struct's named fields: each field
/// becomes one column (id = a fieldwise enum variant, label = the field name),
/// and `cell` matches the variant to that field's value converted into the
/// uniform [`Cell`](ModelRow::Cell) type.
///
/// ```
/// use openapp_model::{ModelRow, RowsModel, TableModel, CellValue};
///
/// #[derive(ModelRow)]
/// struct Person {
///     name: String,
///     age: u32,
/// }
///
/// let m = RowsModel::from(vec![Person { name: "alice".into(), age: 30 }]);
/// assert_eq!(m.row_count(), 1);
/// assert_eq!(m.cell(0, PersonColumn::Name), Some(CellValue::Text("alice".into())));
/// assert_eq!(m.cell(0, PersonColumn::Age), Some(CellValue::Int(30)));
/// ```
/// User-implementable: required `ColumnId`, `Cell`, `columns`, `cell`; every other item has a default.
pub trait ModelRow: 'static {
    /// The typed column id for this row type.
    ///
    /// The derive emits a fieldwise `{StructName}Column` enum (one variant per
    /// named field) for this — so the typed-`ColumnId` requirement
    /// is satisfied with zero hand-written enum
    /// boilerplate. The `Copy + Eq + Hash + 'static` bound mirrors
    /// [`TableModel::ColumnId`](crate::TableModel::ColumnId) so a
    /// [`RowsModel<R>`](crate::RowsModel) can use it directly.
    type ColumnId: Copy + Eq + Hash + 'static;

    /// The per-cell value type — uniform across all columns of this row
    /// (`docs/MODEL_VIEW.md:139`).
    ///
    /// The derive fixes this to [`CellValue`](crate::CellValue); a hand-written
    /// `impl ModelRow` may choose another type. [`RowsModel<R>`](crate::RowsModel)
    /// surfaces it as its `TableModel::Item`.
    type Cell;

    /// One [`ColumnSpec`] per field, in declaration order.
    ///
    /// The derive emits this from the struct's fields: `id` = the fieldwise enum
    /// variant, `label` = the field name, with the default `width = Auto`,
    /// `sortable = false`, `resizable = true`. Called once by
    /// [`RowsModel::from`](crate::RowsModel) at construction to snapshot the
    /// column list.
    fn columns() -> Vec<ColumnSpec<Self::ColumnId>>;

    /// The value of one cell of **this** row instance, by typed column id.
    ///
    /// Returns `None` only if a column id does not belong to this row type
    /// (the derive's generated `match` is total over its own enum, so a derived
    /// row always returns `Some`). The derive's body is
    /// `Some(CellValue::from(self.field.clone()))` per matched variant.
    fn cell(&self, col: Self::ColumnId) -> Option<Self::Cell>;
}
