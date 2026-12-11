//! Collection data for list, table, tree and grid views: the model traits,
//! the stock models, the proxy models and change notification.
//! [`EditStore`] adds explicit application transactions over an owned value,
//! with previews, cancellation, bounded undo/redo and exact saved checkpoints.
//!
//! A model holds the data a view displays and tells the view what changed.
//! [`ListModel`], [`TableModel`] and [`TreeModel`] are the contracts a view
//! reads; [`VecModel`], [`RowsModel`], [`RangeModel`] and [`MapTreeModel`] are
//! ready-made models; [`SortedListModel`], [`FilteredListModel`],
//! [`MappedListModel`], [`ChainedListModel`] and [`CoalescingListModel`] wrap
//! a list model into a sorted, filtered, mapped, concatenated or batched view
//! of it. [`SparseGridModel`] addresses cells by `(row, col)` for spreadsheet
//! and document-table views.
//!
//! # Two channels from one publisher
//!
//! Every model carries one [`Notifier`] and offers two channels from it
//! ([`ModelChannels`]):
//!
//! - [`reactivity`](ModelChannels::reactivity) — the signal channel. A model
//!   getter read inside a derived signal, an effect or a widget's paint
//!   subscribes to the model's content or geometry, so the reader re-runs
//!   after the next mutation.
//! - [`subscribe`](ModelChannels::subscribe) — the precise deltas. A
//!   listener receives the exact change of each mutation: a [`ListChange`],
//!   [`TableChange`], [`TreeChange`] or [`GridChange`]. The change enums are
//!   exhaustive, so a `match` over one names every variant.
//!
//! [`ColumnIdAny`] and [`NodeIdAny`] are type-erased ids used in the change
//! payloads, so a listener's type does not depend on the model's column or
//! node id type. Ids of different types compare unequal; they never panic.
//!
//! # Delivery
//!
//! Listeners run synchronously, in registration order, inside the mutation
//! call. A mutation made from inside a listener is queued and delivered after
//! the current pass, again in registration order; unbounded re-entrant
//! mutation hits a depth limit and panics. [`Subscription`] is the handle a
//! registration returns: dropping it unregisters the listener, which is safe
//! from anywhere, including from inside a listener during a pass.

#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![deny(unsafe_op_in_unsafe_fn)]
#![cfg_attr(docsrs, feature(doc_cfg))]
// Coverage carve-out substrate (mtcf/close): `cargo-llvm-cov` sets
// `cfg(coverage_nightly)` ONLY while building under a nightly coverage run, so
// gating `feature(coverage_attribute)` behind it keeps the crate compiling
// cleanly on pinned 1.96 and on a plain nightly `cargo test` (where the cfg is
// off and the attribute is never seen). Each `#[cfg_attr(coverage_nightly,
// coverage(off))]` site below it documents a KEEP+EXCLUDE rationale at the
// source — a structurally-unreachable defensive guard or a release-only safety
// return — mirroring how the equivalent-mutant carve-out is documented in
// `.cargo/mutants.toml`.
#![cfg_attr(coverage_nightly, feature(coverage_attribute))]

mod any;
mod cell_value;
mod grid;
mod keyed_items;
mod list;
mod map_tree_model;
// `MemoEq` / `ReflexiveEq` declarations for this crate's public value types —
// what makes them usable as an `openapp_signals::derived` output. Impl-only
// module; nothing to re-export.
mod memo_eq_impls;
mod paged;
mod pivot;
mod proxy;
pub use paged::{
    Page, PageAdmissionError, PageLimits, PageReceipt, PageRequest, PageRetention, PageSide,
    PageTicket, PagedListModel,
};
pub use pivot::{
    PivotAggregate, PivotCell, PivotColumn, PivotColumnId, PivotError, PivotField, PivotFieldId,
    PivotFieldValue, PivotFields, PivotLimits, PivotMeasure, PivotMeasureId, PivotModel,
    PivotNodeId, PivotRow, PivotSpec, PivotStatus,
};
mod publisher;
mod range_model;
mod reactivity;
mod row;
mod rows_model;
mod selection;
mod subscription;
mod table;
mod tree;
mod vec_model;

pub use cell_value::{CellKind, CellValue};
#[doc(hidden)]
pub use grid::GridStructure;
pub use grid::{
    CellAddr, CellContent, CellRect, ContentId, GridChange, MergeError, Span, SparseGridModel,
};
pub use keyed_items::KeyedItems;
pub use list::{ItemRetention, ListChange, ListModel};
pub use map_tree_model::{InsertChildError, MapTreeModel, RemoveSubtreeError, SetItemError};
pub use proxy::chained::ChainedListModel;
pub use proxy::coalescing::CoalescingListModel;
pub use proxy::filtered::FilteredListModel;
pub use proxy::mapped::MappedListModel;
pub use proxy::sorted::SortedListModel;
pub use publisher::{ModelChannels, ModelPublisher};
pub use range_model::RangeModel;
pub use reactivity::{ModelChange, ModelReactivity};
pub use rows_model::{RowIndexError, RowsModel};
pub use selection::{KeyOrder, OrderSnapshot, Presence, Selection, SelectionMode};

/// **Test support** — the doors through which a test fake
/// implements the sealed [`KeyOrder`] and [`Presence`]. Workspace-only,
/// outside semver; absent from the app world.
#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
pub use selection::sealed::{KeyOrder as KeyOrderSealForTest, Presence as PresenceSealForTest};
pub use subscription::{Notifier, Subscription};
pub use table::{
    ColumnIdAny, ColumnSort, ColumnSpec, ColumnWidth, SortOrder, TableChange, TableModel,
};
pub use tree::{MovableTreeModel, MoveRefused, NodeIdAny, TreeChange, TreeModel, TreeNotifier};
pub use vec_model::VecModel;

// The `ModelRow` name is intentionally re-exported TWICE — once as the trait (type
// namespace) and once as the `#[derive(ModelRow)]` macro (macro namespace). Rust
// keeps these in distinct namespaces, so `use openapp_model::ModelRow;` brings BOTH
// into scope (the standard serde-style trait+derive pairing): the derive emits
// `impl openapp_model::ModelRow for …`, and `RowsModel<R: ModelRow>` bounds on the trait.
pub use openapp_model_derive::ModelRow;
pub use row::ModelRow;

mod tree_navigation;
pub use tree_navigation::{TreeChildren, TreeNavigation};

mod edit_store;
pub use edit_store::{
    EditCheckpoint, EditError, EditStatus, EditStore, EditTransaction, UndoCommand,
};

mod navigation;
mod retained_panes;
pub use navigation::{NavigationRequest, NavigationResolution, NavigationState, Navigator};
pub use retained_panes::{RetainedPane, RetainedPanes, RetentionError};

mod document;
pub use document::{
    DocumentError, DocumentLeave, DocumentModel, DocumentPhase, DocumentSave, DocumentSession,
    DocumentState, LeaveIntent, LeaveResolution,
};
