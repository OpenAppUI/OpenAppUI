//! # openapp-grid — The Grid Substrate
//!
//! Sparse 2D `SparseGridModel` (GR1) + a painting-free grid **engine** (GR2: 2D
//! virtualization, selection algebra, frozen panes, span-aware layout) sitting
//! BELOW `openapp-widgets` and ABOVE the model-content tier, so both the
//! blessed consumers (GR5 DocTable / GR6 SheetView) and third-party grid
//! surfaces ride one substrate. Mirrors the text stack's `model -> engine ->
//! widgets` tiering.
//!
//! **State:** the [`engine`] module is present. [`AxisMetrics`](engine::AxisMetrics)
//! — the variable-extent prefix-sum axis (one per axis: rows, cols) with an
//! O(1) default-extent baseline — and
//! [`GridWindow`](engine::GridWindow) — genuine 2D virtualization yielding a
//! [`VisibleGrid`](engine::VisibleGrid) of independent row×col ranges plus
//! content-space `cell_rect` geometry — are its first primitives,
//! joined by [`FrozenLayout`](engine::FrozenLayout) /
//! [`Frozen`](engine::Frozen) — the frozen-panes 4-quadrant split with
//! pinned-axis offset zeroing — and
//! [`Selection2D`](engine::Selection2D) — the pure, widget-independent,
//! model-independent rect-union selection algebra (click / anchor-extend /
//! ctrl-multi / whole-axis / select-all + the keyboard cursor —
//! [`CellDirection`](engine::CellDirection) + `move_active` collapse-vs-extend +
//! Home/End/Ctrl-jump — + contains/rects/bounding + TSV-order iter; O(1)
//! whole-axis, PULL, no Signal) over [`CellAddr`](openapp_model::CellAddr) /
//! [`CellRect`](openapp_model::CellRect), and the span-aware
//! layout surface — [`GridWindow::resolve_span`](engine::GridWindow::resolve_span)
//! (any covered cell of a GR1 merge → its top-left anchor, the hit-resolution /
//! focus-routing observable) + [`GridWindow::span_rect`](engine::GridWindow::span_rect)
//! (the merged UNION rectangle, the paint / selection-fill geometry) consulting
//! GR1's merge records. The [`model`] tier is now present:
//! [`ReactiveCells`] — the GR4
//! signal-backed cell observation registry (lazy `Signal<CellValue>`
//! materialization over per-row [`openapp_signals::SignalScope`]s,
//! observed through a read-only
//! [`CellObservation`] so a FORMULA cell
//! cannot be written behind its computation's back) — wires the GR1
//! `SparseGridModel` to openapp-signals' EXISTING reactive
//! graph and adds no recompute/disposal/cycle algorithm of its own. The
//! formula-engine seam
//! [`set_derived_cell`](model::reactive_cells::ReactiveCells::set_derived_cell)
//! (a cell whose value is COMPUTED from precedents via a genuine
//! [`derived()`](openapp_signals::derived); GR6's `=A1+B2` maps onto its
//! closure) is proven at DEPTH by its tests: a chain `A→B→C` recomputes B once
//! then C once, EXACTLY when a precedent changes and producer-before-consumer —
//! all of it (minimal recompute + Kahn-ranked ordering + cycle handling)
//! openapp-signals' job, GR4 adds no algorithm. GR4's structure-op LEAK-SAFETY is
//! implemented through [`ReactiveSheetModel`]'s single structural owner:
//! removing rows releases their observations; moving rows carries their stable
//! handles and provenance. Formula dependencies retain those handles. Signal
//! reclamation remains the existing deferred graveyard's responsibility.
//! The
//! edit-lifecycle surface is now present:
//! `GridEditController` (GR3-a) — the
//! painting-free single-live-editor edit machine holding
//! `editing_cell: Signal<Option<CellAddr>>` as the structural exactly-one SSOT,
//! with `begin_edit` / `cancel_edit` routing exclusively
//! through that single `Option` slot and
//! `commit_edit` writing the model (via `CellWriter`) BEFORE advancing the
//! cursor one [`CellDirection`](engine::CellDirection) step — the commit-before-navigate ordering GR4's recalc
//! rides. It owns ONLY the which-cell-is-live state; the caret transform
//! is the widget tier's job, deliberately excluded here. The reactive
//! in-cell editor MOUNT driver is now present:
//! `CellEditorMount` (GR3-b) — subscribes to
//! `GridEditController::editing_cell` and keeps EXACTLY ONE editor mounted, evicting the prior cell's editor
//! STRUCTURALLY when the single-`Option` slot changes (the mount half of WT3,
//! observed by a real teardown spy). It is the painting-free keying the
//! `openapp-widgets` host drives its concrete TextField-tier editor + focus +
//! `cell_rect` overlay anchor off. The
//! source-presence witnesses under `tests/` read this crate's source and
//! assert the specified signatures are present.
#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod engine;
mod memo_eq_impls;
pub mod model;

/// Workspace-only plumbing — **OUTSIDE semver**. The grid's edit tier
/// (`GridEditController` and the `CellEditorMount` driver) has one consumer,
/// `openapp-widgets`, and no app path; it is reached here, not from the crate
/// root, and the umbrella does not re-export it. The `CellWriter` sink is also
/// public as `engine::CellWriter`: the umbrella's sheet models implement it, so
/// an app names it as `openapp::CellWriter`.
#[doc(hidden)]
pub mod __private {
    pub use crate::engine::edit::{CellWriter, GridEditController};
    pub use crate::engine::editor_mount::CellEditorMount;
}
pub use model::reactive_cells::{
    CellObservation, ReactiveCells, ReactiveSheetError, ReactiveSheetModel,
};
