//! [`RowsModel<R>`] — the zero-boilerplate `Vec<R>`-backed [`TableModel`].
//!
//! `RowsModel<R: ModelRow>` is the table analogue of [`VecModel`](crate::VecModel):
//! a `RefCell<Vec<R>>` wrapped in a reactive shell that implements
//! [`TableModel`] by **delegating** `cell(row, col)` to the per-row
//! [`ModelRow::cell`]. Paired with
//! `#[derive(ModelRow)]`, it is the zero-boilerplate way an app turns a `Vec` of
//! structs into a table: `RowsModel::from(vec![Person { … }, …])` exposes each
//! field as a column and reads cells through the derive-emitted typed column id.
//!
//! This module **consumes** the model substrate — the
//! [`TableModel`]/[`ColumnSpec`]/[`Subscription`] surface plus the crate-private
//! `Notifier<TableChange>` (the listener registry + the DD5 re-entrant
//! guard). It re-implements none of it: `RowsModel` owns a
//! `Notifier<TableChange>`, delegates `subscribe` straight to it, **and drives
//! `notify` from each mutator** — the exact wiring [`VecModel`](crate::VecModel)
//! performs on the list channel.
//!
//! # Mutators
//!
//! The reactive mutators ([`push`](RowsModel::push) /
//! [`insert`](RowsModel::insert) / [`remove`](RowsModel::remove) /
//! [`update`](RowsModel::update) / [`clear`](RowsModel::clear) /
//! [`move_row`](RowsModel::move_row)) validate coordinates against **live state**,
//! mutate the backing `Vec`, then
//! **synchronously emit** the documented [`TableChange`] for that one mutation —
//! inside the call, before returning (`docs/MODEL_VIEW.md:282`). One mutation →
//! one change, with **no** coalescing/flush/tick (DD-03a), matching `VecModel`:
//!
//! | mutator  | change emitted                        |
//! |----------|---------------------------------------|
//! | `push`   | `RowsInserted { start: old_len, len: 1 }` |
//! | `insert` | `RowsInserted { start: index, len: 1 }`   |
//! | `remove` | `RowsRemoved  { start: index, len: 1 }`   |
//! | `update` | `RowsUpdated  { start: index, len: 1 }`   |
//! | `move_row` | `Reset` (unless unchanged) |
//! | `clear`  | `RowsRemoved  { start: 0, len: old_len }` (non-empty only) |
//!
//! Every borrow of the backing `Vec` is released **before** `notify`, because a
//! listener may read the model (`row_count`/`cell`) from inside its callback —
//! the same scoping discipline `VecModel` keeps.
//!
//! An index past the end is **refused**, not a panic: `insert` / `remove` /
//! `update` / `move_row` return [`RowIndexError::PastEnd`] naming the index and the length,
//! leave the model unchanged and emit nothing (one policy with the
//! tree model's typed refusals). `clear` on an **already-empty** model is a
//! **no-op**: nothing is emitted (no observable change occurred — `VecModel`'s
//! DD-03b rule).
//!
//! [`RowsModel::move_row`] reorders atomically and publishes one `Reset`, since
//! the existing table change protocol has no moved-row delta. Keyed editor
//! retention preserves surviving editors through that reset.
//!
//! The cell value type is whatever `R::Cell` is. For a `#[derive(ModelRow)]` struct
//! that is [`CellValue`](crate::CellValue) (the derive fixes it), so
//! `RowsModel<Person>::Item = CellValue` — one uniform, typed cell value across
//! all columns.
//!
//! ```
//! use openapp_model::{ModelRow, RowIndexError, RowsModel, TableModel, CellValue};
//!
//! #[derive(ModelRow)]
//! struct Person { name: String, age: u32 }
//!
//! let m = RowsModel::from(vec![
//!     Person { name: "alice".into(), age: 30 },
//!     Person { name: "bob".into(), age: 25 },
//! ]);
//! assert_eq!(m.row_count(), 2);
//! assert_eq!(m.columns().len(), 2);
//! assert_eq!(m.columns()[0].label, "name");
//! assert_eq!(m.cell(1, PersonColumn::Age), Some(CellValue::Int(25)));
//!
//! m.push(Person { name: "carol".into(), age: 41 }); // emits RowsInserted { start: 2, len: 1 }
//! assert_eq!(m.row_count(), 3);
//! assert_eq!(
//!     m.update(7, Person { name: "dave".into(), age: 52 }),
//!     Err(RowIndexError::PastEnd { index: 7, len: 3 })
//! );
//! ```
//!
//! [`VecModel`]: crate::VecModel
//! [`Subscription`]: crate::Subscription

use std::cell::RefCell;

use crate::row::ModelRow;
use crate::subscription::Notifier;
use crate::table::{ColumnSpec, TableChange, TableModel};

/// Why a [`RowsModel`] [`insert`](RowsModel::insert) /
/// [`remove`](RowsModel::remove) / [`update`](RowsModel::update) /
/// [`move_row`](RowsModel::move_row) changed
/// **nothing**: the model was left untouched and no [`TableChange`] was
/// emitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowIndexError {
    /// `index` is past the end of the `len` rows the model held: `insert`
    /// accepts `index <= len`, `remove` and `update` accept `index < len`.
    PastEnd {
        /// The refused index.
        index: usize,
        /// The model's row count at the call.
        len: usize,
    },
}

impl std::fmt::Display for RowIndexError {
    /// Names WHICH rule refused the mutation.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PastEnd { index, len } => {
                write!(
                    f,
                    "row mutation refused: index {index} is past the end of {len} rows"
                )
            }
        }
    }
}

impl std::error::Error for RowIndexError {}

/// A reactive, `Vec`-backed [`TableModel`] over rows that implement [`ModelRow`].
///
/// Construct with [`RowsModel::from`]`(vec![…])` (or [`RowsModel::default`] for
/// an empty model), then mutate with the reactive mutators
/// ([`push`](RowsModel::push) / [`insert`](RowsModel::insert) /
/// [`remove`](RowsModel::remove) / [`update`](RowsModel::update) /
/// [`clear`](RowsModel::clear) / [`move_row`](RowsModel::move_row)). The column list is snapshotted once from
/// [`ModelRow::columns`](crate::ModelRow::columns) at construction — mutations change rows,
/// never the column list; `cell(row, col)` delegates to the row's own
/// [`ModelRow::cell`](crate::ModelRow::cell). Subscribers registered via
/// [`subscribe`](crate::ModelChannels::subscribe) receive [`TableChange`] notifications
/// synchronously inside each mutation call (the registry is the same
/// substrate, shared with [`VecModel`](crate::VecModel)).
///
/// # Signal publication and precise changes
///
/// As for [`VecModel`](crate::VecModel): public reads track this model's
/// publication source in the signal graph; precise change listeners remain
/// synchronous for model composition and do not require a graph flush.
/// Notification preserves the reentrant queue and bounded-delivery behavior.
pub struct RowsModel<R: ModelRow> {
    /// The live backing rows. Borrowed mutably by each mutator and immutably by
    /// [`row_count`](TableModel::row_count) / [`cell`](TableModel::cell).
    pub(crate) rows: RefCell<Vec<R>>,
    /// The column list, snapshotted from `R::columns()` at construction. Held so
    /// [`TableModel::columns`] can hand back a `&[ColumnSpec]` (the trait returns
    /// a borrow, so the list must be owned by the model, not rebuilt per call).
    /// Mutations change rows, never columns, so this is never rewritten.
    columns: Vec<ColumnSpec<R::ColumnId>>,
    /// The table-channel listener registry + re-entrant guard
    /// (consumed, not redefined). `subscribe` delegates to it; each mutator
    /// drives its `notify`.
    notifier: Notifier<TableChange>,
}

impl<R: ModelRow> RowsModel<R> {
    /// Snapshot the column list from `R::columns()` — shared by [`From`] and
    /// [`Default`].
    fn build(rows: Vec<R>) -> Self {
        RowsModel {
            rows: RefCell::new(rows),
            columns: R::columns(),
            notifier: Notifier::new(),
        }
    }

    /// Append `row` at the tail.
    ///
    /// Emits [`TableChange::RowsInserted`]`{ start: old_len, len: 1 }`, where
    /// `old_len` is the length captured **before** the push (the new row's
    /// index) — synchronously, before returning (DD-03a). A push has no index
    /// to refuse, so it returns nothing.
    pub fn push(&self, row: R) {
        // `start` = the pre-push length = the new row's index. The borrow is
        // released before `notify` (a listener may read the model).
        let start = self.rows.borrow().len();
        self.rows.borrow_mut().push(row);
        self.notifier
            .notify(&TableChange::RowsInserted { start, len: 1 });
    }

    /// Insert `row` at `index`, shifting later rows down by one.
    ///
    /// Emits [`TableChange::RowsInserted`]`{ start: index, len: 1 }`
    /// synchronously, before returning (DD-03a). Refuses `index > row_count()`
    /// with [`RowIndexError::PastEnd`]: the model is unchanged, nothing is
    /// emitted, and `row` is dropped.
    pub fn insert(&self, index: usize, row: R) -> Result<(), RowIndexError> {
        {
            let mut rows = self.rows.borrow_mut();
            let len = rows.len();
            if index > len {
                return Err(RowIndexError::PastEnd { index, len });
            }
            rows.insert(index, row);
        }
        self.notifier.notify(&TableChange::RowsInserted {
            start: index,
            len: 1,
        });
        Ok(())
    }

    /// Remove and return the row at `index`, shifting later rows up by one.
    ///
    /// Emits [`TableChange::RowsRemoved`]`{ start: index, len: 1 }`
    /// synchronously, before returning (DD-03a/DD-03f). Refuses
    /// `index >= row_count()` with [`RowIndexError::PastEnd`]: the model is
    /// unchanged and nothing is emitted.
    pub fn remove(&self, index: usize) -> Result<R, RowIndexError> {
        // Remove FIRST (so the borrow is released before notify), capturing the
        // removed value to hand back to the caller.
        let removed = {
            let mut rows = self.rows.borrow_mut();
            let len = rows.len();
            if index >= len {
                return Err(RowIndexError::PastEnd { index, len });
            }
            rows.remove(index)
        };
        self.notifier.notify(&TableChange::RowsRemoved {
            start: index,
            len: 1,
        });
        Ok(removed)
    }

    /// Replace the row at `index` in place; positions are unchanged.
    ///
    /// Replacing a whole row changes that row's contents, so this emits
    /// [`TableChange::RowsUpdated`]`{ start: index, len: 1 }` (the row-level
    /// analogue of `VecModel`'s `Updated`) synchronously, before returning
    /// (DD-03a). Refuses `index >= row_count()` with
    /// [`RowIndexError::PastEnd`]: the model is unchanged, nothing is emitted,
    /// and `row` is dropped.
    pub fn update(&self, index: usize, row: R) -> Result<(), RowIndexError> {
        {
            let mut rows = self.rows.borrow_mut();
            let len = rows.len();
            let Some(slot) = rows.get_mut(index) else {
                return Err(RowIndexError::PastEnd { index, len });
            };
            *slot = row;
        }
        self.notifier.notify(&TableChange::RowsUpdated {
            start: index,
            len: 1,
        });
        Ok(())
    }

    /// Move one row atomically to its final position. Both indices must exist.
    /// Emits one `Reset` (the table protocol has no move delta); a same-position
    /// move emits nothing. Keyed bindings resolve the new position immediately.
    ///
    /// A table view answers it as it answers any content change: a keyed
    /// selection follows its row, and the rows in view are rebuilt unless the
    /// table was bound with `selection_retaining_rows`, which keeps each keyed
    /// row's mounted cells and moves them.
    pub fn move_row(&self, from: usize, to: usize) -> Result<(), RowIndexError> {
        {
            let mut rows = self.rows.borrow_mut();
            let len = rows.len();
            for index in [from, to] {
                if index >= len {
                    return Err(RowIndexError::PastEnd { index, len });
                }
            }
            if from == to {
                return Ok(());
            }
            let row = rows.remove(from);
            rows.insert(to, row);
        }
        self.notifier.notify(&TableChange::Reset);
        Ok(())
    }

    /// Remove every row.
    ///
    /// Emits [`TableChange::RowsRemoved`]`{ start: 0, len: old_len }` when the
    /// model is **non-empty** (`old_len` = the length captured **before**
    /// clearing) — the *composable* removal a proxy can translate precisely, NOT
    /// a `Reset` (mirroring `VecModel`'s DD-03b). When the model is **already
    /// empty** this is a **no-op**: nothing is emitted (no observable change
    /// occurred).
    pub fn clear(&self) {
        // Capture the live length BEFORE clearing — this is the `len` of the
        // emitted `RowsRemoved`. An empty model emits nothing (no-op).
        let old_len = self.rows.borrow().len();
        if old_len == 0 {
            return;
        }
        self.rows.borrow_mut().clear();
        self.notifier.notify(&TableChange::RowsRemoved {
            start: 0,
            len: old_len,
        });
    }
}

impl<R: ModelRow + Clone> RowsModel<R> {
    /// Read the typed row and track this model's content publication.
    pub fn row(&self, index: usize) -> Option<R> {
        self.notifier.reactivity().track_content();
        self.row_untracked(index)
    }
    /// Read the latest typed row without registering a reactive dependency.
    pub fn row_untracked(&self, index: usize) -> Option<R> {
        self.rows.borrow().get(index).cloned()
    }
}
impl<R: ModelRow + Clone + PartialEq> RowsModel<R> {
    /// Share one identity index across typed row editors. Uses the same binding,
    /// index, lifecycle and publication contract as [`crate::VecModel::keyed`]. Retain
    /// this handle and project fields from its `item(key)` bindings.
    pub fn keyed<K: Clone + Eq + std::hash::Hash + 'static>(
        self: &std::rc::Rc<Self>,
        key_of: impl Fn(&R) -> K + 'static,
    ) -> crate::KeyedItems<R, K> {
        crate::KeyedItems::new(self.clone(), key_of)
    }
}

/// Seed a [`RowsModel`] from an existing `Vec<R>` — the
/// `RowsModel::from(vec![Person { … }, …])` one-liner. The column list is
/// snapshotted from [`ModelRow::columns`](crate::ModelRow::columns); the model starts with
/// no registered listeners, and the seed rows are installed without emitting a
/// change (there is no subscriber to observe construction).
impl<R: ModelRow> From<Vec<R>> for RowsModel<R> {
    fn from(rows: Vec<R>) -> Self {
        RowsModel::build(rows)
    }
}

/// An empty [`RowsModel`] — `RowsModel::<Person>::default()`. Empty rows, the
/// `R::columns()` snapshot, and an empty listener registry.
impl<R: ModelRow> Default for RowsModel<R> {
    fn default() -> Self {
        RowsModel::build(Vec::new())
    }
}

impl<R: ModelRow> TableModel for RowsModel<R> {
    type Item = R::Cell;
    type ColumnId = R::ColumnId;

    fn row_count_untracked(&self) -> usize {
        self.rows.borrow().len()
    }

    fn columns_untracked(&self) -> &[ColumnSpec<R::ColumnId>] {
        &self.columns
    }

    fn cell_untracked(&self, row: usize, col: R::ColumnId) -> Option<R::Cell> {
        // `Vec::get` returns `None` for any out-of-range row (the load-not-ready
        // / out-of-bounds signal, `docs/MODEL_VIEW.md:316`); the row's own
        // `ModelRow::cell` selects the field BY the typed column id — the
        // band-aid-immune thread from row+column to the stored value.
        self.rows.borrow().get(row)?.cell(col)
    }
}

impl<R: ModelRow> crate::ModelPublisher for RowsModel<R> {
    type Change = crate::TableChange;

    fn notifier(&self) -> crate::Notifier<crate::TableChange> {
        self.notifier.clone()
    }
}
