//! Sparse reactive cells with stable address observations.
//!
//! Each observed address owns one producer signal. A [`CellObservation`] reads that
//! signal and then the current literal or formula output, tracking both when
//! used in a reactive computation. Replacing a producer therefore reconnects
//! existing consumers on their next recompute. Literal reads are immediately
//! current; formula recomputation uses the ordinary signal-runtime flush.
//!
//! Unobserved literal writes allocate no signals. Formula outputs and their
//! computations are handle-owned and reclaimed after replacement at the next
//! graveyard drain. Row scopes record provenance; application closures always
//! execute after releasing the scope-map borrow.
//!
//! Structural edits go through the single [`ReactiveSheetModel`] owner and its
//! backing model, which remap storage, sources, observations and mirrors together.
//! Share that owner across views; a cell engine cannot have two live owners.
//! Formula references are not rewritten. Registry-only lifetime operations exist
//! solely behind `__test-support`, for observation-reclamation fixtures.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use openapp_model::{CellAddr, CellValue, SparseGridModel};
use openapp_signals::{derived, ReadSignal, Signal, SignalScope, SignalSetFallback};

/// The seed value for a materialized-but-never-written cell — an empty text
/// cell. `CellValue` has no `Default`; this is the canonical "blank cell".
fn empty_seed() -> CellValue {
    CellValue::from("")
}

#[derive(Clone)]
enum CellProducer {
    Plain(CellValue),
    Derived(ReadSignal<CellValue>),
}

/// A read-only observation that follows an address's current producer.
///
/// Clone this handle to retain the same observation across literal writes and
/// formula replacement. Reads inside a computation subscribe to producer changes
/// as well as the current formula's dependencies. No write handle is exposed.
#[derive(Clone)]
pub struct CellObservation {
    producer: Signal<CellProducer>,
}

impl CellObservation {
    /// Stable identity of this observation's producer signal.
    pub fn id(&self) -> openapp_signals::SignalId {
        self.producer.id()
    }

    /// Read the current value and track producer changes and formula output.
    pub fn get(&self) -> CellValue {
        match self.producer.get() {
            CellProducer::Plain(value) => value,
            CellProducer::Derived(signal) => signal.get(),
        }
    }

    /// Read the current value without establishing reactive dependencies.
    pub fn peek(&self) -> CellValue {
        match self.producer.peek() {
            CellProducer::Plain(value) => value,
            CellProducer::Derived(signal) => signal.peek(),
        }
    }
}

/// Sparse cell observations over a stored [`SparseGridModel`].
/// Each observed address has a stable [`CellObservation`]; row scopes supply
/// provenance for signal registration. The registry owns its observations and
/// removing an entry releases that ownership at the next graveyard drain.
pub struct ReactiveCells {
    /// GR1 stored-state + version substrate (framework-default cells stored as
    /// [`CellValue`]). Committed BEFORE the graph push (commit-first ordering) so a derived
    /// cell reading through `observe_cell` sees the committed value on recompute.
    model: SparseGridModel<CellValue>,
    /// The SPARSE materialized-cell registry — one entry per OBSERVED/derived
    /// address. `RefCell` because the observation/materialization API is `&self`.
    cells: RefCell<HashMap<CellAddr, CellObservation>>,
    /// The per-ROW [`openapp_signals::SignalScope`]. A row's scope
    /// is the PROVENANCE owner of that row's registrations (+ the orphan
    /// backstop); the cells and formulas themselves are owned by the handles in
    /// `cells`.
    row_scopes: RefCell<HashMap<u32, Rc<SignalScope>>>,
    sheet_owner: RefCell<std::rc::Weak<()>>,
}

impl ReactiveCells {
    /// Wrap a GR1 `SparseGridModel<CellValue>` as the reactive substrate. The
    /// model supplies the stored state + version counters; observation lazily
    /// materializes signals on top of it.
    pub fn from_model(model: SparseGridModel<CellValue>) -> Self {
        ReactiveCells {
            model,
            cells: RefCell::new(HashMap::new()),
            row_scopes: RefCell::new(HashMap::new()),
            sheet_owner: RefCell::new(std::rc::Weak::new()),
        }
    }

    /// Observe an address, materializing its stable producer signal on first use.
    /// Unobserved cells cost no signals; repeated observations share one producer.
    /// The returned handle follows literal/formula/redefinition transitions.
    pub fn observe_cell(&self, addr: CellAddr) -> CellObservation {
        if let Some(slot) = self.cells.borrow().get(&addr) {
            return slot.clone();
        }
        let seed = self.model.cell(addr).unwrap_or_else(empty_seed);
        let scope = self.row_scope(addr.row);
        let signal = scope.run(|| CellObservation {
            producer: Signal::new_shared_payload(CellProducer::Plain(seed)),
        });
        self.cells.borrow_mut().insert(addr, signal.clone());
        signal
    }

    fn row_scope(&self, row: u32) -> Rc<SignalScope> {
        Rc::clone(self.row_scopes.borrow_mut().entry(row).or_default())
    }

    /// Commit a literal and replace any current formula without severing readers.
    /// Stored model state is committed before publication. An unobserved address
    /// remains unmaterialized. The old formula is reclaimed at the next drain.
    pub fn set_cell(&self, addr: CellAddr, value: CellValue) {
        self.model.set_cell(addr, value);
        let signal = self.cells.borrow().get(&addr).cloned();
        if let Some(signal) = signal {
            let value = self.model.cell(addr).unwrap_or_else(empty_seed);
            signal.producer.set(CellProducer::Plain(value));
        }
    }

    /// Register or replace an address's formula while retaining its observation.
    /// The formula runs in the row's scope with no registry borrow held, so it
    /// may observe fresh precedents. Invalidation, ordering and recomputation
    /// are delegated to [`derived`]. Existing consumers reconnect on flush.
    pub fn set_derived_cell(&self, addr: CellAddr, f: impl Fn() -> CellValue + 'static) {
        let signal = self.observe_cell(addr);
        let scope = self.row_scope(addr.row);
        let out = scope.run(|| derived(f));
        signal.producer.set(CellProducer::Derived(out));
    }

    // Used only by the attached sheet owner; unlike the legacy registry-only
    // row helpers this applies the admitted operation to every ownership tier.
    fn remap_structure(&self, change: &openapp_model::GridStructure) {
        let previous = std::mem::take(&mut *self.cells.borrow_mut());
        *self.cells.borrow_mut() = previous
            .into_iter()
            .filter_map(|(addr, cell)| change.address(addr).map(|addr| (addr, cell)))
            .collect();
        if change.rows() {
            let previous = std::mem::take(&mut *self.row_scopes.borrow_mut());
            let (kept, removed): (Vec<_>, Vec<_>) = previous
                .into_iter()
                .partition(|(row, _)| change.index(*row).is_some());
            *self.row_scopes.borrow_mut() = kept
                .into_iter()
                .map(|(row, scope)| (change.index(row).unwrap(), scope))
                .collect();
            drop(removed);
        }
        change.apply(&self.model);
    }

    /// Delete a row: release the row's registry handles (which disposes its
    /// cells + derived computations under V2 handle ownership), then drop the
    /// row's [`openapp_signals::SignalScope`].
    ///
    /// The registry entries are the cells' OWNERS, so `cells.retain(…)` is the
    /// disposal: dropping a `CellObservation` queues its producer and any current
    /// formula output. `row_scopes.remove(&row)` then drops the row's scope, which
    /// retires the row's provenance owner and sweeps anything genuinely
    /// scope-owned (an effect, or a derived that is already an orphan). The
    /// release reads FIRST because it is the act that matters; the two lines are
    /// order-INDEPENDENT in fact, since the scope's derived arm disposes only a
    /// computation whose output cell is already gone and the deferred graveyard
    /// means no cell is gone until the next drain.
    ///
    /// Reclamation is DEFERRED: both counts shrink at the next
    /// [`flush`](openapp_signals::SignalRuntime::flush) /
    /// [`drain_graveyard`](openapp_signals::SignalRuntime::drain_graveyard), and
    /// a handle a CONSUMER still holds keeps its cell readable (severed from the
    /// registry) until that consumer drops it — memory tracks reachability. The
    /// disposal-to-baseline BEHAVIORAL proof (`signal_count()` AND
    /// `derived_count()` both back to baseline, drained) is pinned by a dedicated test.
    ///
    /// REGISTRY-LEVEL ONLY (see the [module docs](self) coherence contract):
    /// this does NOT run the wrapped model's structure op and does NOT remap
    /// subsequent-row registry keys — a real grid row deletion drives both
    /// tiers.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn retire_registry_row_for_test(&self, row: u32) {
        // 1. Release the row's OWNING handles — this is the disposal.
        self.cells.borrow_mut().retain(|addr, _| addr.row != row);
        // 2. Retire the row's scope. Taken out of the map first so
        //    `SignalScope::Drop` — which drops the user closures of whatever it
        //    sweeps (an effect, an orphaned derived), arbitrary code that may
        //    reach back into this registry — runs with no `RefCell` borrow held.
        let scope = self.row_scopes.borrow_mut().remove(&row);
        drop(scope);
    }

    /// Move a row: RE-KEY the row's scope + registry handles to the new index
    /// WITHOUT disposal, so cross-row derived dependencies survive the move (the
    /// deliberate contrast with the registry retirement test seam, which
    /// disposes).
    ///
    /// The no-sever / cross-row-recompute BEHAVIORAL proof (the move alone
    /// recomputes nothing; a write at the moved address still drives the
    /// surviving cross-row chain once each) is pinned by a dedicated test.
    ///
    /// REGISTRY-LEVEL ONLY (see the [module docs](self) coherence contract):
    /// this does NOT run the wrapped model's structure op and does NOT remap
    /// subsequent-row registry keys. Moving onto an OCCUPIED destination
    /// REPLACES the destination row's scope — it is not a swap.
    ///
    /// # What an occupied destination costs (V2)
    ///
    /// Nothing DIES. After the move, row `to`'s registry identity is row
    /// `from`'s, and the destination's prior entries are PURGED — they are the
    /// owners, so any cell nobody else holds is disposed at the next drain, and
    /// a cell a CONSUMER still holds stays alive and readable but is SEVERED
    /// from the registry: a later [`observe_cell`](Self::observe_cell) at that
    /// address re-materializes a FRESH, DISTINCT cell seeded from the committed
    /// model value, and registry writes reach the fresh cell only. That
    /// registry/held-handle DIVERGENCE is the observable — under V1 the same
    /// situation produced a torn-down-scope panic on `.get()`, and it does not
    /// any more.
    ///
    /// The purge covers columns the moved source does NOT cover, not just the
    /// ones it does, and the sharp case is a formula observation: it stays fully
    /// LIVE across the move (the scope's derived sweep is orphan-only), so an
    /// un-purged formula from the REPLACED row would go on answering for an
    /// address that now belongs to the moved row — recomputing off the replaced
    /// row's precedents, and correctable only by a [`set_cell`](Self::set_cell)
    /// nobody knows to issue. See the [module docs](self) purge semantics and
    /// `gr4_move_row_purges_disposed_dest_handles.rs`.
    ///
    /// The scope re-key itself is BOOKKEEPING under V2 — it retires the
    /// destination's scope and carries the row's provenance to its new index.
    /// The cross-row dependency survival it used to be credited with is
    /// delivered by HANDLE ownership now; replacing the re-key with a plain
    /// `drop(scope)` re-REDs nothing in this crate's suite (verified at the
    /// migration commit), which is recorded rather than papered over.
    ///
    /// SUB-CASE — a NEVER-MATERIALIZED source moving onto an occupied
    /// destination: `row_scopes.remove(&from)` yields `None`, so the re-key
    /// `insert(to, scope)` does NOT run and the destination's scope survives.
    /// The destination's registry handles are still PURGED (the `retain` drops
    /// row `to` unconditionally) and no moved handle is re-inserted (the source
    /// covered no columns), so the address simply re-materializes on next
    /// observation.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn replace_registry_row_for_test(&self, from: u32, to: u32) {
        if from == to {
            return;
        }
        // ── 1. Detach the registry entries for BOTH rows ─────────────────────
        // The source row's slots are carried over (re-keyed); the destination
        // row's are DROPPED here — under V2 that release is what disposes them,
        // and it is what stops a later `observe_cell` serving the REPLACED row's
        // still-live formula at an address that now belongs to the moved row
        // (see the rustdoc above). Handle `Drop` is a thread-local graveyard push
        // and runs no user code, so it is safe under the borrow.
        let moved: Vec<(CellAddr, CellObservation)> = {
            let mut cells = self.cells.borrow_mut();
            let moved: Vec<(CellAddr, CellObservation)> = cells
                .iter()
                .filter(|(a, _)| a.row == from)
                .map(|(a, s)| (CellAddr::new(to, a.col), s.clone()))
                .collect();
            // Retaining only rows that are NEITHER `from` NOR `to` drops both.
            // When `to` is unoccupied it holds no cells, so the `a.row != to`
            // clause is a harmless no-op.
            cells.retain(|a, _| a.row != from && a.row != to);
            moved
        };

        // ── 2. Re-key the row's scope WITHOUT dropping it (no sweep) ─────────
        let taken = self.row_scopes.borrow_mut().remove(&from);
        let displaced = match taken {
            Some(scope) => {
                let mut scopes = self.row_scopes.borrow_mut();
                scopes.insert(to, scope)
            }
            None => None,
        };
        // The displaced destination scope drops HERE, with no borrow held:
        // `SignalScope::Drop` drops the user closures of whatever it does sweep
        // (an effect, an orphaned derived) — arbitrary code that may reach back
        // into this registry.
        drop(displaced);

        // ── 3. Re-install the moved handles at their new addresses ───────────
        let mut cells = self.cells.borrow_mut();
        for (a, s) in moved {
            cells.insert(a, s);
        }
    }
}

impl Default for ReactiveCells {
    /// A registry over a fresh (empty) `SparseGridModel`.
    fn default() -> Self {
        ReactiveCells::from_model(SparseGridModel::new())
    }
}

/// Formula-backed sheet storage. Edits route into the app's formula language;
/// the existing signal graph recomputes and owned effects publish changed cells.
/// The render model and formula owner stay together after the app builder returns.
#[must_use = "retain this model; dropping it cancels formula-to-view publication"]
pub struct ReactiveSheetModel {
    model: Rc<SparseGridModel<openapp_model::CellContent>>,
    cells: Rc<ReactiveCells>,
    route: Rc<SheetInput>,
    mirrors: Rc<RefCell<HashMap<CellAddr, SheetMirror>>>,
    sources: Rc<RefCell<HashMap<CellAddr, String>>>,
    _structure: Rc<dyn Fn(&openapp_model::GridStructure)>,
    _ownership: Rc<()>,
}
struct SheetMirror {
    address: Signal<Option<CellAddr>>,
    _effect: openapp_signals::EffectHandle,
}

type SheetInput = dyn Fn(&Rc<ReactiveCells>, CellAddr, &str);

/// A reactive sheet could not attach to its cell engine.
///
/// `ReactiveSheetModel::new` returns this when the given `ReactiveCells`
/// already has a live owner. A cell engine admits one sheet model at a time,
/// so views that show the same cells share the one model (an
/// `Rc<ReactiveSheetModel>`) instead of constructing a second one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReactiveSheetError {
    /// The cell engine already has a live sheet owner; share that
    /// `Rc<ReactiveSheetModel>` between views.
    OwnerLive,
}
impl std::fmt::Display for ReactiveSheetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::OwnerLive => f.write_str("the reactive cells already have a live sheet owner"),
        }
    }
}
impl std::error::Error for ReactiveSheetError {}
impl ReactiveSheetModel {
    /// Attach an app-owned parser to the framework's one reactive cell engine.
    /// The parser registers derived cells or writes literals; it owns no tick loop.
    /// Share this owner with `Rc<ReactiveSheetModel>` across views.
    ///
    /// # Errors
    /// [`ReactiveSheetError::OwnerLive`] while this cell engine already has a live
    /// sheet owner; share that `Rc<ReactiveSheetModel>` between views instead.
    pub fn new(
        cells: Rc<ReactiveCells>,
        route: impl Fn(&Rc<ReactiveCells>, CellAddr, &str) + 'static,
    ) -> Result<Self, ReactiveSheetError> {
        if cells.sheet_owner.borrow().upgrade().is_some() {
            return Err(ReactiveSheetError::OwnerLive);
        }
        let ownership = Rc::new(());
        *cells.sheet_owner.borrow_mut() = Rc::downgrade(&ownership);
        let model = Rc::new(SparseGridModel::new());
        let mirrors = Rc::new(RefCell::new(HashMap::<CellAddr, SheetMirror>::new()));
        let sources = Rc::new(RefCell::new(HashMap::<CellAddr, String>::new()));
        let mirror_state = Rc::clone(&mirrors);
        let source_state = Rc::clone(&sources);
        let cell_state = Rc::clone(&cells);
        let structure: Rc<dyn Fn(&openapp_model::GridStructure)> = Rc::new(move |change| {
            // Re-key all ownership before public model subscribers can observe it.
            cell_state.remap_structure(change);
            let previous = std::mem::take(&mut *source_state.borrow_mut());
            *source_state.borrow_mut() = previous
                .into_iter()
                .filter_map(|(addr, text)| change.address(addr).map(|addr| (addr, text)))
                .collect();
            let previous = std::mem::take(&mut *mirror_state.borrow_mut());
            let mut next = HashMap::new();
            for (addr, mirror) in previous {
                let target = change.address(addr);
                mirror.address.set(target);
                if let Some(target) = target {
                    next.insert(target, mirror);
                }
            }
            *mirror_state.borrow_mut() = next;
        });
        model.__subscribe_structure(Rc::clone(&structure));
        Ok(Self {
            model,
            cells,
            route: Rc::new(route),
            mirrors,
            sources,
            _structure: structure,
            _ownership: ownership,
        })
    }
    /// The shared render model. Structural edits synchronously remap sources,
    /// observations and mirrors through the attached owner before public delivery.
    /// Formula closures retain their captured dependencies; source text is not rewritten.
    pub fn model(&self) -> Rc<SparseGridModel<openapp_model::CellContent>> {
        Rc::clone(&self.model)
    }
    /// Commit raw app input, preserving it for formula-bar editing and fill semantics.
    pub fn set_input(&self, addr: CellAddr, input: &str) {
        self.sources.borrow_mut().insert(addr, input.to_owned());
        (self.route)(&self.cells, addr, input);
        self.observe(addr);
    }
    /// Ensure the display observes this address through its stable cell observation.
    pub fn observe(&self, addr: CellAddr) {
        if self.mirrors.borrow().contains_key(&addr) {
            return;
        }
        let value = self.cells.observe_cell(addr);
        let address = Signal::new(Some(addr));
        let target = address.clone();
        let model = Rc::downgrade(&self.model);
        let mirror = openapp_signals::guarded_root_effect(move || {
            use openapp_signals::MemoEq;
            let Some(addr) = target.get() else {
                return;
            };
            let value = value.get();
            if let Some(model) = model.upgrade() {
                let same = matches!(model.peek_cell(addr), Some(openapp_model::CellContent::Value(ref old)) if old.memo_eq(&value));
                if !same {
                    model.set_cell(addr, openapp_model::CellContent::Value(value));
                }
            }
        });
        self.mirrors.borrow_mut().insert(
            addr,
            SheetMirror {
                address,
                _effect: mirror,
            },
        );
    }

    /// The editable source, distinct from its computed display.
    pub fn source(&self, addr: CellAddr) -> Option<String> {
        self.sources.borrow().get(&addr).cloned()
    }
}
impl crate::__private::CellWriter for ReactiveSheetModel {
    fn transaction(&self, write: &mut dyn FnMut()) {
        self.model.with_cell_transaction(write);
    }
    fn set_input(&self, addr: CellAddr, raw: &str, _: openapp_model::CellContent) {
        ReactiveSheetModel::set_input(self, addr, raw);
    }
    fn set_cell(&self, addr: CellAddr, content: openapp_model::CellContent) {
        match content {
            openapp_model::CellContent::Value(value) => {
                self.sources.borrow_mut().insert(addr, value.to_string());
                self.cells.set_cell(addr, value);
                self.observe(addr);
            }
            openapp_model::CellContent::Empty => self.set_input(addr, ""),
            content => {
                self.sources.borrow_mut().remove(&addr);
                self.mirrors.borrow_mut().remove(&addr);
                self.model.set_cell(addr, content);
            }
        }
    }
}

impl openapp_model::ModelPublisher for ReactiveSheetModel {
    type Change = openapp_model::GridChange;
    fn notifier(&self) -> openapp_model::Notifier<Self::Change> {
        openapp_model::ModelPublisher::notifier(&*self.model)
    }
}

#[cfg(test)]
mod sheet_attachment_lifetime_controls {
    use super::*;
    #[test]
    fn a_retained_render_model_does_not_retain_the_retired_sheet_engine() {
        openapp_test_worker::on_main(|| {
            let cells = Rc::new(ReactiveCells::from_model(SparseGridModel::new()));
            let weak = Rc::downgrade(&cells);
            let sheet = ReactiveSheetModel::new(cells.clone(), |_, _, _| {}).unwrap();
            let model = sheet.model();
            drop(sheet);
            drop(cells);
            assert!(
                weak.upgrade().is_none(),
                "render storage must not retain the retired cell owner"
            );
            model.insert_rows(0, 1);
        });
    }
}
