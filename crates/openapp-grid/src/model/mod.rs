//! The grid **model** tier — the reactive substrate that wires the GR1
//! `SparseGridModel` to openapp-signals' existing reactive graph.
//!
//! Sits at the bottom of the crate's `model -> engine -> widgets` tiering. Its
//! first member is [`reactive_cells`], the home of
//! [`ReactiveCells`](reactive_cells::ReactiveCells) (GR4): the signal-backed
//! cell observation registry.
//!
//! # `reactive_cells` — lazy signal materialization over per-row scopes
//!
//! [`ReactiveCells`](reactive_cells::ReactiveCells) makes Pillar 2 ("the signal
//! graph IS the recalc engine") real by wiring GR1 + openapp-signals and adding
//! no algorithm of its own. A cell's `Signal<CellValue>` materializes LAZILY on
//! first observation, minted inside its row's
//! [`openapp_signals::SignalScope`] — so a million unobserved cells
//! cost zero signals ([`signal_count`](openapp_signals::SignalRuntime) stays at
//! baseline) and observing `K` distinct cells materializes exactly `K`.
//! Observation yields a read-only
//! [`CellObservation`](reactive_cells::CellObservation): writes go through
//! `set_cell`, which is where a data cell and a FORMULA cell part company — a
//! formula cell has no write surface to push into, so a literal written at its
//! address REPLACES the formula (spreadsheet semantics).
//! Cell LIFETIME belongs to the handles — the registry's entry is the owner and
//! removing it is the disposal, deferred to the next graveyard drain — while the
//! row scope is the backstop sweep for derived COMPUTATIONS. Invalidation /
//! ordering / minimal recompute / cycle handling are delegated WHOLESALE to
//! openapp-signals' [`derived()`](openapp_signals::derived) /
//! [`openapp_signals::SignalScope`].
//!
//! [`reactive_cells::ReactiveSheetModel`] owns structural edits across storage,
//! sources, observations and mirrors. Multiple views share that owner. Partial
//! registry retirement/replacement is available only to lifetime tests through
//! hidden `__test-support` seams, not as an application mutation API.

pub mod reactive_cells;
