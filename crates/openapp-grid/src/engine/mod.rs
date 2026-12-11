//! The painting-free grid **engine** tier (GR2+): pure geometry and state that
//! both the blessed consumers (GR5 `DocTable` / GR6 `SheetView`) and any
//! third-party grid surface ride, without a paint dependency.
//!
//! The engine sits BELOW `openapp-widgets` (no painting — third-party surfaces
//! consume it) and ABOVE the model-content tier, mirroring the text stack's
//! `model -> engine -> widgets` shape.
//!
//! # Members
//!
//! - [`axis`] — [`AxisMetrics`], the variable-extent prefix-sum axis (one per
//!   axis: rows, cols) with a mandatory O(1) default-extent baseline. It is the
//!   shared 1D primitive both 2D-window axes descend, and the generalization of
//!   the uniform 1D pieces (`VirtualList` fixed-height division, `TableView`
//!   per-paint column-extent rebuild) into a single prefix-sum index.
//! - [`window`] — 2D virtualization: [`GridWindow::compute`] windows visible
//!   row×col ranges ([`VisibleGrid`]) off two [`AxisMetrics`] independently, plus
//!   [`GridWindow::cell_rect`] content-space per-cell geometry, and the
//!   span-aware layout surface ([`GridWindow::resolve_span`] maps any covered
//!   cell of a GR1 merge to its anchor; [`GridWindow::span_rect`] returns the
//!   merged union rectangle). [`GridWindow::compute_with_edit_pin`] (GR3-c)
//!   force-pins the editing cell into the mounted set so an in-flight edit
//!   survives scroll-out ([`VisibleGrid::pinned`] + the pin-aware
//!   [`VisibleGrid::contains`] membership).
//! - [`frozen`] — frozen panes: [`GridWindow::compute_with_frozen`] runs the 2D
//!   window FOUR times ([`FrozenLayout`]'s corner / frozen-row / frozen-col /
//!   body quadrants) with each frozen band's pinned-axis scroll offset forced to
//!   `0`, so pinned rows/cols stay put while the body scrolls.
//! - [`selection`] — [`Selection2D`], the pure Excel-grammar rect-union selection
//!   algebra: a model-independent state machine over
//!   [`CellAddr`](openapp_model::CellAddr) coordinates
//!   ([`Vec<CellRect>`](openapp_model::CellRect) unions + anchor/active/mode) with click /
//!   anchor-extend / ctrl-multi / whole-axis / select-all + the keyboard cursor
//!   ([`CellDirection`] + [`Selection2D::move_active`] collapse-vs-extend +
//!   Home/End/Ctrl-jump via [`Selection2D::move_active_to`]) + `contains`/
//!   `rects`/`bounding` + a row-major TSV iterator. Whole-axis selections are
//!   O(1) single rects (the divergence from the 1D `BitSet`-backed
//!   `Selection<I>`).
//!
//! - `edit` — `GridEditController`, the painting-free single-live-editor edit
//!   machine (GR3-a): `editing_cell: Signal<Option<CellAddr>>` as the structural
//!   exactly-one SSOT plus the begin/commit/cancel/navigate lifecycle, with
//!   `commit_edit` writing the model (via `CellWriter`) BEFORE advancing the
//!   cursor one [`CellDirection`] step. It owns ONLY the
//!   which-cell-is-live state — the editor mount/focus and caret
//!   transform are the widget tier's job.
//! - `editor_mount` — `CellEditorMount`, the reactive, single-slot in-cell
//!   editor mount driver (GR3-b): subscribes to `edit`'s `editing_cell` `Signal`
//!   and keeps EXACTLY ONE editor mounted, evicting the prior cell's editor
//!   structurally when the single-`Option` slot changes (the mount half of WT3).
//!   The painting-free keying that the widget-tier host (`openapp-widgets`) drives
//!   its concrete TextField-tier editor + focus routing + `cell_rect` anchor off.
//!
//! The edit tier (`edit`, `editor_mount`) has one consumer, `openapp-widgets`,
//! and no app path: it is reached through the crate's `#[doc(hidden)]`
//! [`__private`](crate::__private) seam, outside semver. The one exception is
//! the [`CellWriter`] sink, which the public sheet models implement.

pub mod axis;
pub(crate) mod edit;
pub(crate) mod editor_mount;
pub mod frozen;
pub mod paging;
pub mod selection;
pub mod traversal;
pub mod window;

pub use axis::AxisMetrics;
pub use edit::CellWriter;
pub use frozen::{Frozen, FrozenLayout};
pub use openapp_model::CellRect;
pub use paging::page_target;
pub use selection::{CellDirection, Selection2D, SelectionAxis};
pub use window::{GridWindow, VisibleGrid};

pub use traversal::{is_range, selection_target, selection_target_excluding};
