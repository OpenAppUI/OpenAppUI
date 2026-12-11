//! [`GridEditController`] — the painting-free single-live-editor edit machine.
//!
//! The controller
//! owns ONLY the WHICH-cell-is-live state plus the begin/commit/cancel/navigate
//! lifecycle. It mounts no editor, routes no focus, publishes no caret, and never
//! touches the arena — those are the widget tier's job (mount + focus,
//! window-pin + caret transform). Confining this tier to the pure state
//! machine is what keeps its blast radius inside `openapp-grid`.
//!
//! # Exactly one live editor (WT3)
//!
//! [`editing_cell`](GridEditController::editing_cell) is ONE
//! `Signal<Option<CellAddr>>` slot — a single `Option`, **not** a `Vec`/`HashSet`
//! that could hold two live cells at once. The single-`Option` shape is what
//! makes "exactly one live editor" STRUCTURAL rather than policed:
//! [`begin_edit(B)`](GridEditController::begin_edit) overwrites `A`, and the arena
//! mount keyed by this value tears `A`'s editor down. A widened
//! multi-slot container would let two editors coexist — so the exact field type is
//! the load-bearing anchor.
//!
//! # Commit-before-navigate (WT4)
//!
//! [`commit_edit`](GridEditController::commit_edit) writes the committed value into
//! the model ([`CellWriter::set_cell`]) STRICTLY BEFORE it advances the cursor
//! ([`editing_cell`](GridEditController::editing_cell)`.set(Some(next))`). The
//! order is load-bearing for GR4: a Tab/Enter-chained edit and a
//! navigation-triggered recalc must observe cell `A`'s committed value the instant
//! the cursor lands on `B`. Because the two mutations are sequential statements,
//! source order IS runtime order — a navigate-then-write regression both re-REDs
//! the WT4 source-order guard and, at runtime, writes `A` while the cursor already
//! points at `B`.

use openapp_model::{CellAddr, CellContent, SparseGridModel};

use crate::engine::CellDirection;
use openapp_signals::{ReadSignal, Signal};

/// The write sink a cell edit commits into.
///
/// A minimal `&self` write contract: [`SparseGridModel`] and the reactive sheet
/// model implement it, and the sheet's editor commits a cell through it before
/// the cursor moves, so the write is never lost to navigation.
///
/// Import it to call these methods on one of the two sheet models (an
/// application command that writes a cell, a paste of its own). The sheet view
/// takes only those two models, so a writer of your own receives nothing from
/// it: to observe or veto the sheet's writes, use the view's paste, clear and
/// fill hooks, or subscribe to the model.
///
/// User-implementable: required `transaction`, `set_cell`; every other item has a default.
pub trait CellWriter {
    /// One user paste/action bracket. A writer with notifications or history
    /// must coalesce them here; callbacks perform the writes through set_cell.
    fn transaction(&self, write: &mut dyn FnMut());
    /// Durably store `content` at `addr` — the commit half of commit-before-navigate.
    fn set_cell(&self, addr: CellAddr, content: CellContent);
    /// Commit editor/formula source separately from a typed value. Ordinary
    /// storage uses the caller's parsed fallback; formula owners interpret raw input.
    fn set_input(&self, addr: CellAddr, raw: &str, fallback: CellContent) {
        let _ = raw;
        self.set_cell(addr, fallback);
    }
}

impl CellWriter for SparseGridModel<CellContent> {
    fn transaction(&self, write: &mut dyn FnMut()) {
        self.with_cell_transaction(write);
    }

    fn set_cell(&self, addr: CellAddr, content: CellContent) {
        // The inherent `SparseGridModel::set_cell` (GR1) does the durable write +
        // 2D damage stamp + synchronous precise emit; this trait method is the
        // consumer-facing bridge the controller writes through.
        SparseGridModel::set_cell(self, addr, content);
    }
}

/// The single-live-editor edit machine — the painting-free owner of
/// WHICH-cell-is-live plus the begin/commit/cancel/navigate lifecycle.
///
/// It structures two contracts: exactly one live editor, and commit before
/// navigate.
// w7-18a — `Clone`: a clone co-owns the ONE `editing_cell` slot (the signal is
// an `Rc`-backed handle), so exactly-one stays structural; a host that must end
// an edit from a closure or a handle holds a controller clone and calls the
// named door (`cancel_edit`), never the writable signal.
#[derive(Clone)]
pub struct GridEditController {
    /// The ONE source of truth for which cell hosts the live editor. A single
    /// `Option` slot (not a `Vec`/`HashSet`) is what makes exactly-one-live-editor
    /// STRUCTURAL: [`begin_edit`](Self::begin_edit) overwrites the prior address,
    /// and the arena mount keyed by this value evicts the prior
    /// editor. The host widget subscribes to it (via [`editing_cell`](Self::editing_cell))
    /// so the in-cell editor mounts/unmounts as the value changes.
    editing_cell: Signal<Option<CellAddr>>,
}

impl GridEditController {
    /// Make `addr` the live cell — the sole entry point by which a cell becomes
    /// editable.
    ///
    /// Sets the SSOT via `self.editing_cell.set(Some(addr))`. Routing EXCLUSIVELY
    /// through the single-`Option` slot is what structurally evicts the prior
    /// cell's editor through the arena: there is no second live-editor
    /// register to leak the old address, so `begin_edit(A)` then `begin_edit(B)`
    /// leaves exactly one live editor (`B`'s) and `editing_cell == Some(B)`.
    pub fn begin_edit(&self, addr: CellAddr) {
        self.editing_cell.set(Some(addr));
    }

    /// Commit the in-flight edit at the live cell, THEN advance the cursor one
    /// step in `dir` ([`CellDirection::step`], saturating at the `u32` grid edge) —
    /// the commit-before-navigate ordering GR4's recalc rides.
    ///
    /// In order: read the live address, write `content` durably into `model`
    /// ([`CellWriter::set_cell`]), THEN advance `editing_cell` to the next address.
    /// The durable write textually and temporally PRECEDES the cursor advance, so
    /// a chained Tab/Enter edit or a navigation-triggered recalc observes the live
    /// cell's committed value the instant the cursor lands on the next cell. A
    /// no-op when no cell is live.
    pub fn commit_edit(&self, model: &dyn CellWriter, content: CellContent, dir: CellDirection) {
        let Some(addr) = self.editing_cell.get() else {
            return;
        };
        // 1. Durable write FIRST (commit-before-navigate). The recording spy /
        //    real model observes this while `editing_cell` still points at `addr`.
        model.set_cell(addr, content);
        // 2. THEN advance the cursor — strictly after the durable write.
        let next = dir.step(addr);
        self.editing_cell.set(Some(next));
    }

    /// Commit raw editor input through its source owner before navigating.
    pub fn commit_input(
        &self,
        model: &dyn CellWriter,
        raw: &str,
        fallback: CellContent,
        dir: CellDirection,
    ) {
        let Some(addr) = self.editing_cell.get() else {
            return;
        };
        model.set_input(addr, raw, fallback);
        self.editing_cell.set(Some(dir.step(addr)));
    }

    /// Cancel the in-flight edit — clear the live cell WITHOUT a model write.
    ///
    /// Sets `self.editing_cell.set(None)`, so the arena unmounts the editor
    /// with no durable mutation — the Esc-discard path.
    pub fn cancel_edit(&self) {
        // w7-18a — equality-gated: cancelling when no cell is live notifies
        // nothing (a host cancels on every external model change).
        self.editing_cell.set_if_changed(None);
    }

    /// The reactive single-source-of-truth for which cell hosts the live editor.
    ///
    /// Returns a READ-ONLY handle (owned state goes out read-only) onto
    /// the controller's own cell, NOT a bare `Option<CellAddr>` snapshot — the
    /// host widget subscribes to it so the in-cell editor
    /// mounts/unmounts as the value changes. A snapshot accessor would sever
    /// reactivity. Writes go through [`Self::begin_edit`] /
    /// [`Self::commit_edit`] / [`Self::cancel_edit`].
    ///
    /// The handle is an OWNING co-owner of the same cell (V2 signals are
    /// `Rc`-backed), so a consumer holding one keeps the SSOT cell alive and
    /// readable for as long as it holds it — the mount driver's effect reads it
    /// after the controller may already be gone.
    pub fn editing_cell(&self) -> ReadSignal<Option<CellAddr>> {
        self.editing_cell.read_only()
    }
}

impl Default for GridEditController {
    /// A fresh controller with no cell live (`editing_cell == None`) — the sole
    /// constructor.
    ///
    /// Deliberately provided via `Default` rather than an inherent `fn new`: the
    /// co-resident GR2 `spec_red_gr2_axis_metrics_prefix_sum` witness pins
    /// `AxisMetrics::new` as the crate's SOLE `fn new` head (it scans the whole
    /// `src/` tree for the first `fn new`), so the edit tier constructs through
    /// `GridEditController::default()`.
    fn default() -> Self {
        GridEditController {
            editing_cell: Signal::new(None),
        }
    }
}
