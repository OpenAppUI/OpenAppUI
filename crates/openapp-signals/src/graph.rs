//! Internal dependency graph + slotmap arena.
//!
//! All types in this module are `pub(crate)` only — `Signal<T>` and
//! `SignalScope` are the public handles, and the module hides the slotmap
//! keys, the typed-storage cells, and the round-based, dependency-ordered
//! (Kahn) flush bookkeeping (see [`flush_graph`]).
//!
//! See `runtime.rs` for the public façade ([`crate::SignalRuntime`]) and the
//! thread-affinity sentinel; see `signal.rs`, `derived.rs`, `effect.rs`,
//! `scope.rs` for the public-handle wiring.

use std::any::{Any, TypeId};
use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::WidgetId;
use slotmap::{new_key_type, Key, SlotMap};

use crate::field_tag::FieldTag;

/// The subscription-owner token a widget-side edge was recorded under —
/// the opaque `u64` the upper layer (`openapp_widget::Runtime`) pushes with
/// [`crate::SignalRuntime::push_subscription_owner`] for the window whose
/// arena minted the `WidgetId`. `None` means the edge was registered while
/// NO owner scope was active ("unowned").
///
/// The signals layer stays window-agnostic: the token is just a `u64`.
pub(crate) type OwnerToken = Option<u64>;

/// **The widget-side index key.** A bare [`WidgetId`] is NOT a
/// process-unique identity: ids are minted per-arena from
/// `NonZeroU64::MIN` upward, so every window's arena hands out
/// `WidgetId(1)`, `WidgetId(2)`, … and the ids COLLIDE across windows by
/// construction (the crate documents this on `SUBSCRIBER_OWNERS`,
/// `runtime.rs`). The graph, by contrast, is ONE thread-local shared by
/// every per-window `Runtime`.
///
/// Keying the widget-side subscription index on the bare `WidgetId`
/// therefore merged two different windows' widgets into one row, and a
/// removal in window A evicted window B's live widget from its own
/// signals — a permanent, silent loss of reactivity for B. The owner token
/// is the dimension that separates them, and it is the SAME token
/// `SUBSCRIBER_OWNERS` is keyed on, so the two indices now agree on what a
/// "widget" is.
///
/// **Shape rationale (flat pair, not per-owner sub-maps).** The two hot
/// paths are per-read registration ([`Graph::subscribe_widget`], once per
/// `Signal::get` inside a widget body) and the per-write fan-out
/// (`SignalRuntime::propagate_signal_write_to_widget_dirty`, once per
/// subscriber per write). A flat `HashMap<WidgetKey, _>` costs ONE hash
/// lookup on both; nested `HashMap<OwnerToken, HashMap<WidgetId, _>>`
/// costs two. The only operation nesting would speed up — "evict an entire
/// owner in one step" — has no caller: teardown is per-widget (the arena's
/// slotmap drop-handler), and window teardown walks its widgets anyway.
pub(crate) type WidgetKey = (OwnerToken, WidgetId);

/// Revisions of real writes affecting one owner-qualified widget.
#[derive(Default)]
pub(crate) struct WidgetInvalidationRevisions {
    pub(crate) any: u64,
    pub(crate) layout: u64,
}

new_key_type! {
    /// Slotmap key for a [`SignalCell`] living in [`Graph::signals`].
    pub(crate) struct SignalKey;
}

new_key_type! {
    /// Slotmap key for a [`ScopeCell`] living in [`Graph::scopes`].
    pub(crate) struct ScopeKey;
}

new_key_type! {
    /// Slotmap key for a [`ComputationCell`] living in
    /// [`Graph::computations`]. A computation is either a derived-signal
    /// recomputation (writes back to its [`ComputationCell::output`]
    /// signal) or an effect (no output signal — dropping the
    /// [`crate::EffectHandle`] removes the entry).
    pub(crate) struct ComputationKey;
}

/// Storage cell for a single signal.
///
/// `value` is type-erased; `type_id` guards against punning at `get`/`set`
/// time. `subscribers` is the *signal-side* index used at write time to
/// mark dependent computations dirty. `widget_subscribers` is the
/// widget-side index used by the widget
/// runtime's slotmap drop-handler.
///
/// # Why `Rc<dyn Any>` and not `Box<dyn Any>` (C-1 / P2 — user hooks run
/// OUTSIDE the graph borrow)
///
/// The payload is stored behind a **shared, non-atomic refcount** so every
/// user-controlled trait hook the crate invokes on a payload —
/// `Clone::clone` (`Signal::peek` / `Signal::get`), `PartialEq::eq` (the
/// `derived` memo in `signal::write_derived_memoized`), `Debug::fmt` (the
/// `signal::set` trace `prev` capture) — can be run with the graph borrow
/// **released**. The read sites take an `Rc::clone` of the payload under a
/// short borrow (one non-atomic increment: no allocation, no payload clone),
/// drop the borrow, and only then call into user code. That extends the
/// crate's existing C-1 "payload DROPS happen outside the borrow" discipline
/// to the other three hooks, which used to run inside `borrow()` /
/// `borrow_mut()` and blew up with a bare `RefCell already borrowed` the
/// moment they touched a signal.
///
/// The payload is never mutated in place (no `downcast_mut` anywhere in the
/// crate — every write is a wholesale `mem::replace` of the `Rc`), so shared
/// ownership costs nothing in expressiveness. A snapshot `Rc` held across a
/// user hook also keeps the value alive if that hook concurrently overwrites
/// or reclaims the cell, which is why the read paths can no longer observe a
/// freed payload.
pub(crate) struct SignalCell {
    pub(crate) value: Rc<dyn Any>,
    pub(crate) type_id: TypeId,
    pub(crate) subscribers: crate::subscribers::Subscribers,
    /// Producing derived computation, or None for an ordinary source signal.
    /// The inverse of ComputationCell::output; installed/cleared with that cell.
    pub(crate) producer: Option<ComputationKey>,
    /// Widgets that have subscribed to this signal (kept on the
    /// signal-side index so [`crate::SignalRuntime::unregister_widget`]
    /// can find every signal a widget depends on by walking the
    /// widget-side index in [`Graph::widget_to_signals`]).
    ///
    /// Entries are [`WidgetKey`]s — `(owner, WidgetId)` — NOT bare
    /// `WidgetId`s: a bare id collides across per-window arenas, so a list
    /// of bare ids could not tell window A's widget 1 from window B's, and
    /// A's teardown retained B's live subscriber out of this very list.
    pub(crate) widget_subscribers: Vec<WidgetKey>,
    /// Set when the signal has been written and not yet flushed.
    pub(crate) dirty: bool,
    /// **Where in the DEVELOPER'S source this cell was minted** — the
    /// [`ComputationCell::site`] precedent applied to plain signal cells
    /// (the support-desk B1 "name WHICH signal and WHERE it was minted"
    /// breadcrumb).
    ///
    /// Captured through the `#[track_caller]` constructor chain
    /// ([`crate::Signal::new`] / [`crate::Signal::new_shared_payload`] /
    /// `allocate_signal_cell`), so it names the USER'S mint line, never this
    /// crate's. Same cost argument as [`ComputationCell::site`]: 16 bytes, no
    /// allocation, kept in release — the use-after-reclaim panic it feeds
    /// ([`Graph::dropped_signal_panic`]) fires in release too, and that is
    /// where an unmappable report hurts most.
    ///
    /// The cell is by definition GONE when the diagnostic needs this, so on
    /// reclaim [`remove_signal_cell_locked`] copies it into the bounded
    /// [`Graph::reclaimed_sites`] tombstone ring, which the panic consults by
    /// key.
    pub(crate) site: &'static std::panic::Location<'static>,
}

/// Outcome of one computation re-run, returned by the stored closure so
/// [`run_computation`] has the memo hit/miss fact in hand AFTER the
/// closure runs.
///
/// A derived's recompute closure ([`crate::derived`]) writes through
/// [`crate::signal::write_derived_memoized`], whose `bool` return is the
/// authoritative hit/miss fact: `false` (value compared `PartialEq`-equal,
/// no output-signal enqueue, no downstream notification — S4-G4) maps to
/// [`Self::Unchanged`]; `true` (value differed, output enqueued) maps to
/// [`Self::Changed`]. Effects ([`crate::effect`]) have no memoized output,
/// so their closure returns [`Self::NotApplicable`] and
/// [`run_computation`] emits NO `cached_hit` companion event for the
/// `effect::run` span (the field is `derived::recompute`-only).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RecomputeOutcome {
    /// Derived recompute produced a value that differed from the prior
    /// value: `write_derived_memoized` returned `true`, the output signal
    /// was enqueued, downstream WILL be notified. `cached_hit == false`.
    Changed,
    /// Derived recompute produced a value equal to the prior value (memo
    /// hit): `write_derived_memoized` returned `false`, the output signal
    /// was NOT enqueued, no downstream notification (S4-G4).
    /// `cached_hit == true`.
    Unchanged,
    /// The computation is an effect — no memoized output, so the
    /// `cached_hit` hit/miss distinction does not apply. No companion
    /// event is emitted for the `effect::run` span.
    NotApplicable,
}

/// Storage cell for a derived recomputation or an effect.
pub(crate) struct ComputationCell {
    /// The closure invoked on register and on every dirty re-run. Stored
    /// as `Rc<dyn Fn() -> RecomputeOutcome>` so the cell is object-safe,
    /// the closure is cheaply cloneable (`run_computation` clones the `Rc`
    /// to invoke it outside the graph's `RefCell` borrow), AND the
    /// memo-hit/miss fact rides back out of the closure so the
    /// `derived::recompute` span can emit `cached_hit`. The
    /// derived closure ([`crate::derived`]) returns
    /// [`RecomputeOutcome::Changed`] / [`RecomputeOutcome::Unchanged`]
    /// from its `write_derived_memoized` write-back; an effect
    /// ([`crate::effect`]) returns [`RecomputeOutcome::NotApplicable`].
    pub(crate) f: Rc<dyn Fn() -> RecomputeOutcome>,
    /// The signals this computation read on its most recent run.
    pub(crate) deps: Vec<SignalKey>,
    /// Set when at least one of `deps` has been written since the
    /// computation last ran.
    pub(crate) dirty: DirtyMark,
    /// Event dispatch is non-reentrant, unlike ordinary effects. The queue also
    /// owns payload cleanup when this computation is quarantined/abandoned.
    pub(crate) event_queue: Option<std::rc::Weak<dyn crate::event::EventQueue>>,
    /// Per-flush re-run counter. Reset at the top of the OUTERMOST flush
    /// (a reentrant flush called from a computation body inherits the
    /// enclosing meter rather than zeroing it — N1); bumped before each
    /// re-run; if it exceeds the iteration cap a cycle has been detected.
    pub(crate) iter_count: RunMeter,
    /// Kind of computation: derived (recomputation that writes back to
    /// `output`) or effect (no output, just side effects).
    pub(crate) kind: ComputationKind,
    /// The derived's output signal — the cell its recompute closure
    /// writes back to via `write_derived_memoized`. `Some` for
    /// [`ComputationKind::Derived`] (populated by [`crate::derived`],
    /// which has the key in hand at registration); `None` for
    /// [`ComputationKind::Effect`].
    ///
    /// This back-link (computation → its output signal) is one
    /// of the edge classes the per-round Kahn rank in [`flush_graph`]
    /// sorts by — joined with `deps` (computation → input signal; the
    /// signal-side [`SignalCell::subscribers`] list is the same edge set
    /// viewed from the signal) it makes producer-before-consumer order
    /// computable over the dirty subgraph. It also makes the
    /// [`ComputationKey`] rustdoc's [`ComputationCell::output`] intra-doc
    /// link valid.
    pub(crate) output: Option<SignalKey>,
    /// The scope this computation was **registered** in — resolved ONCE at
    /// registration and never re-resolved (F-B / N4).
    ///
    /// Two jobs:
    ///
    /// 1. **Deterministic nested ownership (N4).** [`run_computation`] pushes
    ///    this key onto [`Graph::scope_stack`] for the duration of every run, so
    ///    a `Signal::new` / `derived` / `effect` minted inside this
    ///    computation's body resolves to THIS scope on every run —
    ///    registration-time and flush-time alike. Before this field the owner
    ///    was re-resolved from the live stack, which holds the caller's scope
    ///    during registration but is EMPTY inside [`flush_graph`] (⇒ the
    ///    never-disposed default scope): the same source line homed its mint in
    ///    two different owners depending on which run executed it, and the
    ///    flush-run copy escaped its logical owner's teardown permanently.
    /// 2. **Scope-list pruning.** [`detach_computation_from_scope`] uses it to
    ///    remove this key from its owning [`ScopeCell::computations`] vec on
    ///    dispose, so that vec tracks LIVE computations instead of growing
    ///    without bound.
    ///
    /// This is the scope the computation was registered in, which is not
    /// necessarily a scope that is still alive: a `derived` now outlives its
    /// registering scope (see [`ScopeCell::computations`]). **A stale key is a
    /// state, not an accident, so every consumer answers for it explicitly**
    /// (W5-DU — a silently-skipped push here was a leak):
    ///
    /// * [`detach_computation_from_scope`] — a clean no-op; the whole
    ///   [`ScopeCell`] went with the scope, so there is nothing to prune.
    /// * [`enrol_computation_in_scope`] — REPORTS the miss to its caller
    ///   instead of swallowing it, because the two kinds owe different
    ///   answers: a `derived` is unit-owned and survives un-enrolled, while an
    ///   effect's only other owner is its [`crate::EffectHandle`], which is
    ///   why the guard-less [`crate::effect`] (`EffectHandle::into_scope`) refuses
    ///   to hand ownership to a scope that no longer exists and disposes the
    ///   effect instead.
    /// * [`computation_owner_scope_is_live`] — the predicate `into_scope` asks.
    pub(crate) scope: ScopeKey,
    /// **Where in the DEVELOPER'S source this computation was registered.**
    ///
    /// The cycle report is the signature diagnostic of a reactive runtime, and
    /// it used to name a `ComputationKey` and nothing else — a `pub(crate)`
    /// slotmap slot index that never appears in any public API and changes with
    /// allocation order. Unmappable to source by construction: the developer
    /// was told a cycle exists and nothing about where. In an app with a few
    /// hundred registrations that is unactionable, and the RELEASE arm was
    /// strictly worse (the same opaque key, minus the re-run depth, through a
    /// `log::error!` that emits nothing without a sink).
    ///
    /// Nothing new had to be plumbed to the call site: [`crate::derived`],
    /// [`crate::derived_with_eq`], [`crate::effect`] and [`crate::root_effect`]
    /// all already carry `#[track_caller]` for the leak sentinel. This is that
    /// same `&'static Location` — 16 bytes, no allocation, cheap enough to keep
    /// in release, which is the point: the release report needs it most.
    pub(crate) site: &'static std::panic::Location<'static>,
}

/// Whether a computation is a derived signal's recompute (`Derived`) or a
/// user-registered side effect (`Effect`). The output `SignalKey` for
/// `Derived` is stored on [`ComputationCell::output`] (the
/// flush's Kahn rank needs it) and is additionally captured by the
/// recompute closure itself for the memoized write-back (see
/// [`crate::derived`]).
pub(crate) enum ComputationKind {
    /// Derived signal recompute — the closure writes back into its
    /// output signal via the memoizing path.
    Derived,
    /// Effect — no output signal. The handle owns disposal.
    Effect,
}

/// Storage cell for a scope.
///
/// **V2: scopes own COMPUTATIONS only, never signal cells.** A cell rides its
/// owning `Signal` handles and is reclaimed through the graveyard when the
/// last handle drops (`dispose_signal_cell`).
pub(crate) struct ScopeCell {
    /// The **live** computations (deriveds + effects) registered while this
    /// scope was the active tracking scope. `SignalScope::drop` walks this list
    /// to sweep what it owns.
    ///
    /// # What the sweep owns (the derived/effect asymmetry)
    ///
    /// * **Effects are scope-owned.** An effect has no handle-side owner that
    ///   *must* exist (`EffectHandle` is an early-dispose option, and
    ///   the guard-less `effect` / `root_effect` never return it), so the
    ///   scope is its lifetime, and the sweep disposes it unconditionally.
    /// * **Deriveds are UNIT-owned, not scope-owned (F-B).** A `derived` is a
    ///   PAIR — output cell + recompute computation — and the `Signal<T>` handle
    ///   owns BOTH halves (`SignalToken::producer`, signal.rs). Disposing the
    ///   computation here while a live handle still holds the cell would tear
    ///   the unit in half: reads would keep succeeding against a cell nothing
    ///   recomputes, i.e. a *silently frozen* signal — no panic, no diagnostic,
    ///   `has_pending()` false. So the sweep SKIPS a derived whose output cell
    ///   is still present, and the pair is retired together by the graveyard
    ///   drain when the last handle drops. The sweep's only remaining derived
    ///   job is the **orphan backstop**: a `Derived` whose output cell is
    ///   already gone has no owner left anywhere, so it is disposed here.
    ///
    /// # Pruning
    ///
    /// Entries are removed on dispose ([`detach_computation_from_scope`], via
    /// [`dispose_computation`] and [`crate::EffectHandle::drop`]). Without that
    /// prune the never-disposed default scope accumulated one permanent entry
    /// per `derived`/`effect` ever created outside an explicit scope — the sole
    /// reader is `SignalScope::drop`, so nothing else would ever have shrunk it.
    pub(crate) computations: Vec<ComputationKey>,
}

/// Iteration cap for cycle detection.
///
/// This meters **re-runs of one EXISTING computation**. The companion budget
/// for work that is always *new* is [`FLUSH_ROUND_CAP`].
pub(crate) const FLUSH_ITER_CAP: u32 = 8;

/// **Per-flush ROUND budget** — the runaway guard for work that is always
/// NEW.
///
/// [`FLUSH_ITER_CAP`] meters RE-RUNS of an existing computation, and nothing
/// metered anything else: a computation minted DURING a flush starts at
/// `iter_count = 0` (step (1)'s reset has already run) and the flush loop had
/// no counter of its own. A body that mints a fresh source signal plus a
/// fresh computation over it on every re-run — a recursive model walker that
/// mints per-node reactive state, a paginator that mints a signal per fetched
/// page — therefore presented the scheduler with an unbounded supply of nodes
/// whose meter never left 1, and the frame thread spun inside `flush_graph`
/// forever with no panic, no `log::error!` and no diagnostic. The crate
/// metered re-runs and never metered new work.
///
/// A **round** is one wavefront of the flush: one settle pass of the dirty
/// derived subgraph ([`settle_deriveds`]) or one pass of the outer
/// drain/settle/effect loop. Both charge the same budget, because a newborn
/// can be scheduled through either. The budget is owned by the OUTERMOST
/// flush and carried through nested ones for the same reason
/// [`FLUSH_ITER_CAP`] is (N1): otherwise a runaway body re-enters `flush()`
/// and refills its own budget.
///
/// **Why 64.** 8 is the bound on same-frame
/// effect→write→effect hops onto ONE computation. 64 is eight times that,
/// measured across the WHOLE graph instead of per computation, so every shape
/// the crate's own cap-boundary and runaway-classification witnesses build
/// (9-10 rounds) sits an order of magnitude inside it, and the ordinary
/// converging frame costs 1-3. A frame that needs more than 64 sequential
/// write rounds is running an iterative algorithm inside the reactive graph,
/// which is outside the model — the same judgement call `FLUSH_ITER_CAP`
/// itself is and, like it, a compile-time constant that is **not**
/// runtime-configurable.
///
/// Exhausting it is strictly worse than a cap trip: the cap QUARANTINES one
/// node and lets the rest of the round finish, whereas exhausting the round
/// budget abandons whatever dirty work is left (after force-quiescing it, so
/// the wake gate cannot busy-spin). That is why it panics in debug and logs
/// the full [`runaway_round_report`] in release.
pub(crate) const FLUSH_ROUND_CAP: u32 = 64;

/// A computation's dirty bit. It can be set only together with an entry in
/// the graph's list of dirty computations ([`Graph::mark_computation_dirty`]),
/// which is what lets a flush cost what changed and not what exists.
#[derive(Default)]
pub(crate) struct DirtyMark {
    dirty: bool,
    /// Whether the graph's list holds this computation's key.
    listed: bool,
}

impl DirtyMark {
    /// Whether the computation is dirty.
    pub(crate) fn get(&self) -> bool {
        self.dirty
    }

    /// Mark the computation clean. Its list entry is dropped the next time
    /// the list is read.
    pub(crate) fn clear(&mut self) {
        self.dirty = false;
    }

    /// Mark the computation dirty and list it once.
    fn set(&mut self, key: ComputationKey, list: &mut Vec<ComputationKey>) {
        self.dirty = true;
        if !self.listed {
            self.listed = true;
            list.push(key);
        }
    }
}

/// A computation's per-flush re-run count, kept with the graph's list of
/// computations that have one, on the same terms as [`DirtyMark`].
#[derive(Default)]
pub(crate) struct RunMeter {
    runs: u32,
    listed: bool,
}

impl RunMeter {
    /// Runs counted in this flush.
    pub(crate) fn get(&self) -> u32 {
        self.runs
    }

    /// Start counting from zero again.
    fn reset(&mut self) {
        self.runs = 0;
    }
}

/// A computation's position in the arena's own iteration order.
fn slot_of(key: ComputationKey) -> u32 {
    // The low half of a slotmap key is its slot index; the arena iterates
    // by slot.
    key.data().as_ffi() as u32
}

/// The graph itself. Lives behind `RefCell` inside the thread-local
/// [`crate::runtime::Runtime`] (see `runtime.rs`).
pub(crate) struct Graph {
    pub(crate) observers: crate::read_observer::Observers,
    pub(crate) signals: SlotMap<SignalKey, SignalCell>,
    pub(crate) scopes: SlotMap<ScopeKey, ScopeCell>,
    pub(crate) computations: SlotMap<ComputationKey, ComputationCell>,
    /// Signals that have been written and need a flush. Drained at the
    /// top of every flush iteration.
    pub(crate) dirty_signals: Vec<SignalKey>,
    /// Every computation whose dirty mark is set, and possibly some whose
    /// mark has since been cleared or that are gone. Only [`DirtyMark::set`]
    /// adds to it, so a flush finds the dirty computations here without
    /// looking at the clean ones.
    dirty_computations: Vec<ComputationKey>,
    /// Every computation whose run meter is above zero, on the same terms.
    metered_computations: Vec<ComputationKey>,
    /// Computation tracking stack — set during a derived/effect
    /// recompute so [`Signal::get`] knows which computation to subscribe.
    pub(crate) tracking_stack: Vec<ComputationKey>,
    /// Active scope stack — pushed by [`crate::SignalScope::run`].
    pub(crate) scope_stack: Vec<ScopeKey>,
    /// Widget-side subscription index. Maps [`WidgetKey`] —
    /// `(owner, WidgetId)` — → list of `(SignalKey, FieldTag)` edges that
    /// widget has subscribed to.
    ///
    /// **The owner column is load-bearing, not decorative.** `WidgetId`s
    /// are per-arena and collide across windows; this map is
    /// process-global (one thread-local graph serves every per-window
    /// `Runtime`). Keyed on the bare id, window A's `unregister_widget`
    /// removed the single shared row and retained A's id out of every
    /// signal in it — including window B's live signals — permanently
    /// killing B's reactivity with no panic and no log. See [`WidgetKey`].
    ///
    /// **Edge key contract.** A widget that
    /// reads the same `Signal<T>` from BOTH its `paint()` body AND its
    /// `layout()` body registers TWO distinct edges:
    /// `(W, S, FieldTag::PaintOnly)` and
    /// `(W, S, FieldTag::LayoutAffecting)`. The pair is intentionally
    /// not collapsed at registration time so that:
    ///
    /// 1. Frame-conditional reads (`if some_other_signal.get() {
    ///    layout_signal.get() }`) can grow / shrink the per-frame edge
    ///    set monotonically without losing the prior frame's edge.
    /// 2. An explicit unsubscribe ("this widget no longer reads
    ///    `signal_x` from `paint()`") can address each edge separately.
    /// 3. A developer-tools panel can visualize the per-edge
    ///    `FieldTag` annotation.
    ///
    /// **Why the `FieldTag` column lives here and NOT on the signal-side
    /// `widget_subscribers` list.** Signal-side traversal in the
    /// `signal.set(...)` propagation walks `widget_subscribers` to find
    /// the subscribed widgets, then looks up each widget's per-signal
    /// FieldTag(s) by filtering `widget_to_signals[widget]` by
    /// `signal_key == self.id`. Storing the tag only here halves the
    /// storage cost (no signal-side duplication) and removes the
    /// "two-column-must-stay-in-sync" invariant that a signal-side
    /// FieldTag column would impose. The asymmetry is deliberate.
    ///
    /// Populated via [`Self::subscribe_widget`] (the push hook); walked
    /// at widget-drop time by [`crate::SignalRuntime::unregister_widget`].
    pub(crate) widget_to_signals: rustc_hash::FxHashMap<WidgetKey, Vec<(SignalKey, FieldTag)>>,
    /// Last actual dependency write or explicit invalidation, keyed like the
    /// subscription index. This is cache metadata, not another dependency graph.
    pub(crate) widget_invalidation_revisions:
        rustc_hash::FxHashMap<WidgetKey, WidgetInvalidationRevisions>,
    widget_invalidation_clock: u64,
    /// Non-closure pending-paint wake flag.
    ///
    /// Set `true` by [`crate::SignalRuntime::mark_pending_paint`] — the
    /// reroute target for `openapp_widget::Runtime::mark_paint_dirty`'s
    /// wake. The 9 pseudo-state transition arms (HOVER / ACTIVE /
    /// PRESSED / FOCUS) flip *arena pseudo-state bits* that are
    /// __runtime-internal and NOT signal-backed, so there is no
    /// `Signal::set` to push onto [`Self::dirty_signals`]. This flag is
    /// the bridge that makes such a transition observable on the SAME
    /// pending-work channel a signal write uses: [`crate::SignalRuntime::has_pending`]
    /// ORs it in.
    ///
    /// **Why this lives on the graph.** This flag is read by
    /// `has_pending()` — the framework's own pending-work channel —
    /// so a band-aid-immune witness (`has_pending() == true` after a
    /// transition) observes it.
    ///
    /// **Rewritten by — not merely cleared by** — [`flush_graph`] step (1)
    /// (frame top, alongside the dirty-signals drain). Step (1) assigns the
    /// `paint_residual` its caller computed, so "the flush clears this flag"
    /// is true of exactly one of the two entry points:
    ///
    /// * [`crate::SignalRuntime::flush`] (window-agnostic) empties the whole
    ///   attribution set, so its residual is always `false` and the flag does
    ///   come down. The post-`flush()` `!has_pending()` precondition and the
    ///   dedup-gate property (a no-op repeat event never re-arms it) are
    ///   statements about THIS form.
    /// * [`crate::SignalRuntime::flush_for`] (window-attributed) removes only
    ///   the flushing window's entry, so its residual is `true` whenever
    ///   another window still owes a paint — and step (1) then RE-RAISES this
    ///   flag rather than clearing it. That is the point: `has_pending()` must
    ///   keep answering `true` so the host schedules the frame the other
    ///   window is owed (adversarial finding N5). `!has_pending()` after a
    ///   `flush_for` is therefore not a precondition anyone may rely on.
    ///
    /// **Lockstep with the per-window attribution.** This flag answers only
    /// "does SOME window owe a paint?"; WHICH window is tracked beside it in
    /// `SignalRuntime`'s `PENDING_PAINT_OWNERS` /
    /// `PENDING_PAINT_GLOBAL_BROADCAST`. The two must never skew: `true` here
    /// over an empty attribution busy-spins the event loop (nothing draws, so
    /// nothing drains this flag), and `false` here over a non-empty one parks
    /// the loop over an owed frame.
    ///
    /// **The flush writes both halves atomically with respect to user code
    /// `SignalRuntime::flush_serving` discharges the attribution
    /// set FIRST and hands the leftover to [`flush_graph`] as
    /// `paint_residual`, which step (1) publishes here — with no derived or
    /// effect body running in between. That ordering is what lets a
    /// `mark_pending_paint*` performed BY a computation body keep its
    /// attribution: the mark lands after the discharge, so nothing strips it,
    /// and the flag it raises cannot be left standing over an emptied set.
    /// [`crate::SignalRuntime::forget_owner`] reconciles the
    /// same pair outside a flush (it lowers this flag when the teardown scrub
    /// removes the last owner and no broadcast is owed).
    pub(crate) pending_paint: bool,
    /// Bounded tombstone ring of recently reclaimed cells' mint sites —
    /// `(key, SignalCell::site)` pairs pushed by [`remove_signal_cell_locked`]
    /// (the crate's single arena-removal point), oldest evicted at
    /// [`RECLAIMED_MINT_SITE_CAP`].
    ///
    /// Sole consumer is [`Self::dropped_signal_panic`]: by the time that
    /// diagnostic fires the cell is GONE, so a cell-resident
    /// [`SignalCell::site`] can no longer be read — the ring is what lets the
    /// panic name the exact `Signal::new(...)` line that minted the
    /// use-after-reclaim victim. A ring (not a map keyed by every key ever
    /// minted) because retention must be bounded: a `for_each` churn path
    /// mints and reclaims per diff, and an ever-growing side map would be a
    /// leak with a diagnostic's job. An evicted entry degrades the panic to
    /// its (fully descriptive) class-level message, never to a wrong site —
    /// slotmap keys are versioned, so a key can never alias a later cell's
    /// entry.
    pub(crate) reclaimed_sites:
        std::collections::VecDeque<(SignalKey, &'static std::panic::Location<'static>)>,
}

/// Capacity of [`Graph::reclaimed_sites`]. 512 entries × 24 bytes ≈ 12 KiB,
/// flat forever. The use-after-reclaim read that needs the breadcrumb fires
/// within a frame or two of the reclaim (a11y publish / paint / layout over a
/// zombie), so the victim is in practice always among the last few hundred
/// reclaims; anything older degrades gracefully to the class-level message.
pub(crate) const RECLAIMED_MINT_SITE_CAP: usize = 512;

impl Graph {
    /// An empty graph: three empty arenas, empty stacks, no dirty work and no
    /// anchor scopes. Written out field by field rather than derived, so a
    /// field added later has to be given a value here by somebody who looked
    /// at it.
    pub(crate) fn new() -> Self {
        Self {
            signals: SlotMap::with_key(),
            scopes: SlotMap::with_key(),
            computations: SlotMap::with_key(),
            dirty_signals: Vec::new(),
            dirty_computations: Vec::new(),
            metered_computations: Vec::new(),
            tracking_stack: Vec::new(),
            observers: Default::default(),
            scope_stack: Vec::new(),
            widget_to_signals: rustc_hash::FxHashMap::default(),
            widget_invalidation_revisions: rustc_hash::FxHashMap::default(),
            widget_invalidation_clock: 0,
            pending_paint: false,
            reclaimed_sites: std::collections::VecDeque::new(),
        }
    }

    /// Returns the slotmap key of the active scope, if any.
    pub(crate) fn current_scope(&self) -> Option<ScopeKey> {
        self.scope_stack.last().copied()
    }

    /// Register a [`crate::Signal`] read against the active computation.
    /// No-op when there is no active computation (a bare `signal.get()`
    /// from outside any tracking context simply reads the value).
    ///
    /// # Disposed-while-running tolerance
    ///
    /// The tracking-stack top names a computation that may ALREADY BE GONE
    /// from [`Self::computations`]: a computation can be disposed *while it is
    /// still running*, through ordinary public API and with no handle misuse —
    ///
    /// * an effect that drops its own [`crate::EffectHandle`] mid-body (a
    ///   self-cancelling effect: "run once, then unsubscribe"), and
    /// * an effect that drops the [`crate::SignalScope`] owning it (a subtree
    ///   teardown: "close the document", then read app-global state)
    ///
    /// both remove the cell via [`dispose_computation`] but leave `comp` on
    /// `tracking_stack` (only [`run_computation`]'s `PopOnDrop` pops it).
    /// Every OTHER site on this path already tolerates that — [`Self::enqueue_write`]
    /// below uses `computations.get_mut`, the flush's derived + effect loops
    /// `get_mut(..) => continue`, and `dispose_computation` /
    /// `SignalScope::drop` are contractually idempotent — so this one direct
    /// index was the lone intolerant site, panicking with slotmap's opaque
    /// `invalid SlotMap key used` on the very next `signal.get()` in the body.
    ///
    /// The correct behavior is that same tolerance: a disposed computation has
    /// no dep set to maintain, so the record is simply a no-op and the read
    /// returns the live value. Bailing out BEFORE the add-branch is
    /// load-bearing, not merely defensive: that branch pushes `comp` into
    /// `signals[sig].subscribers`, which would resurrect a dangling subscriber
    /// onto a live signal for a cell that no longer exists — the exact hazard
    /// [`run_computation`]'s `PopOnDrop` rustdoc names ("a later bare
    /// `Signal::get` mis-subscribes a fresh signal to the dead comp …
    /// re-running it next flush"), which that guard covers only for the
    /// panic-unwind route, not for this dispose-while-running route.
    ///
    /// Pinned by `tests/adv_v2_derived_effect_ownership.rs` A12 (own handle)
    /// and A13 (owning scope).
    pub(crate) fn record_read(&mut self, sig: SignalKey) {
        self.observers.record(sig, self.tracking_stack.len());
        if let Some(comp) = self.tracking_stack.last().copied() {
            // UNTRACKED BARRIER (W4-4). A null key on top of the stack means
            // the innermost frame deliberately suspended attribution — see
            // [`UntrackedGuard`]. Reads there belong to NO computation: they
            // must not be filed against the enclosing one, which is a different
            // fact from "the top names a disposed computation" below even though
            // both bail here.
            if comp.is_null() {
                return;
            }
            // The running computation disposed itself mid-run ⇒ nothing to
            // record, and nothing may be pushed onto the signal's subscriber
            // list (see the rustdoc above).
            let Some(cell) = self.computations.get_mut(comp) else {
                return;
            };
            // Add `sig` to the computation's dep set if not already present.
            if !cell.deps.contains(&sig) {
                cell.deps.push(sig);
                self.signals[sig].subscribers.push(comp);
            }
        }
    }

    /// Mark a signal dirty and propagate to its computation subscribers.
    pub(crate) fn enqueue_write(&mut self, sig: SignalKey) {
        self.observers.invalidate(sig);
        if !self.signals[sig].dirty {
            self.signals[sig].dirty = true;
            self.dirty_signals.push(sig);
        }
        // Mark every dependent computation dirty.
        let subs = self.signals[sig].subscribers.snapshot();
        for c in subs {
            self.mark_computation_dirty(c);
        }
    }

    /// Set a computation's dirty mark. A key that is gone is ignored.
    pub(crate) fn mark_computation_dirty(&mut self, comp: ComputationKey) {
        if let Some(cell) = self.computations.get_mut(comp) {
            cell.dirty.set(comp, &mut self.dirty_computations);
        }
    }

    /// The dirty computations, in the arena's iteration order. Forgets the
    /// listed ones that are clean or gone.
    pub(crate) fn dirty_computations(&mut self) -> Vec<ComputationKey> {
        let Self {
            computations,
            dirty_computations,
            ..
        } = self;
        dirty_computations.retain(|key| match computations.get_mut(*key) {
            Some(cell) if cell.dirty.dirty => true,
            Some(cell) => {
                cell.dirty.listed = false;
                false
            }
            None => false,
        });
        let mut dirty = dirty_computations.clone();
        dirty.sort_unstable_by_key(|key| slot_of(*key));
        dirty
    }

    /// Whether some dirty computation satisfies `wanted`.
    pub(crate) fn any_dirty_computation(&self, wanted: impl Fn(&ComputationCell) -> bool) -> bool {
        self.dirty_computations.iter().any(|key| {
            self.computations
                .get(*key)
                .is_some_and(|cell| cell.dirty.dirty && wanted(cell))
        })
    }

    /// Count one more run of `comp` in this flush and return the count.
    /// `None` for a key that is gone.
    pub(crate) fn charge_run(&mut self, comp: ComputationKey) -> Option<u32> {
        let cell = self.computations.get_mut(comp)?;
        cell.iter_count.runs += 1;
        if !cell.iter_count.listed {
            cell.iter_count.listed = true;
            self.metered_computations.push(comp);
        }
        Some(cell.iter_count.runs)
    }

    /// Zero the run meters `keep` does not hold back.
    fn reset_run_meters(&mut self, keep: impl Fn(&ComputationCell) -> bool) {
        let Self {
            computations,
            metered_computations,
            ..
        } = self;
        metered_computations.retain(|key| match computations.get_mut(*key) {
            Some(cell) if cell.iter_count.runs > 0 && keep(cell) => true,
            Some(cell) => {
                cell.iter_count.reset();
                cell.iter_count.listed = false;
                false
            }
            None => false,
        });
    }

    /// The computations with a run count, in the arena's iteration order.
    fn metered_computations(&self) -> Vec<ComputationKey> {
        let mut metered: Vec<_> = self
            .metered_computations
            .iter()
            .copied()
            .filter(|key| {
                self.computations
                    .get(*key)
                    .is_some_and(|cell| cell.iter_count.runs > 0)
            })
            .collect();
        metered.sort_unstable_by_key(|key| slot_of(*key));
        metered
    }

    /// The monotonic global clock stamped by [`Self::invalidate_widget_revision`]
    /// on every widget-affecting invalidation. Read as a cheap epoch.
    pub(crate) fn widget_invalidation_clock(&self) -> u64 {
        self.widget_invalidation_clock
    }

    /// Stamp a real write; callers already know its owner-qualified recipient.
    pub(crate) fn invalidate_widget_revision(&mut self, key: WidgetKey, layout: bool) {
        self.widget_invalidation_clock = self
            .widget_invalidation_clock
            .checked_add(1)
            .expect("widget invalidation revision exhausted");
        let revision = self.widget_invalidation_revisions.entry(key).or_default();
        revision.any = self.widget_invalidation_clock;
        if layout {
            revision.layout = self.widget_invalidation_clock;
        }
    }

    /// Add a widget-side subscription edge keyed on the full
    /// `(widget, sig, tag)` triple, where `widget` is the owner-qualified
    /// [`WidgetKey`] — `(owner, WidgetId)` — and NOT a bare `WidgetId`.
    ///
    /// The owner comes from the ambient
    /// [`crate::SignalRuntime::push_subscription_owner`] scope active at
    /// registration time (the window whose paint/layout pass is running);
    /// `None` when no owner scope is active. Two windows that both mint
    /// `WidgetId(1)` therefore get two distinct rows, so one window's
    /// teardown can no longer evict the other's live subscription.
    ///
    /// The real caller is the widget read-tracking pipeline: every
    /// `signal.get()` inside a widget's `paint()` body registers a
    /// `(widget, sig, FieldTag::PaintOnly)` edge; every `signal.get()`
    /// inside a widget's `layout()` body registers a
    /// `(widget, sig, FieldTag::LayoutAffecting)` edge.
    ///
    /// # Idempotency (full-tuple dedup)
    ///
    /// Registering the same `(widget, sig, tag)` triple twice is a
    /// no-op. Registering the SAME `(widget, sig)` with TWO DIFFERENT
    /// tags produces TWO DISTINCT edges in
    /// [`Self::widget_to_signals`][widget]. The dedup explicitly checks
    /// the full triple — short-circuiting on `(widget, sig)` alone would
    /// silently drop the second registration when a widget reads the
    /// same signal from both `paint()` and `layout()`, which would break
    /// the three-bit dirty propagation.
    ///
    /// The signal-side `widget_subscribers` list still dedups on
    /// `widget` alone — one [`WidgetKey`] appears at MOST once on the
    /// signal-side list, regardless of how many `(widget, sig, *)` edges
    /// it has. This is the asymmetric column shape documented on
    /// [`Self::widget_to_signals`]. Note "one widget" means one
    /// `(owner, WidgetId)` pair: the SAME `WidgetId` under two different
    /// owners is two different widgets and appears twice, which is the
    /// point.
    ///
    /// # Mutation-resistance pin (BT-3)
    ///
    /// `tests/seam_graph_subscribe_widget_idempotent_on_full_tuple.rs`
    /// pins this contract empirically: register `(W, S, PaintOnly)` →
    /// length 1; register `(W, S, PaintOnly)` again → length unchanged;
    /// register `(W, S, LayoutAffecting)` → length 2; register
    /// `(W, S, LayoutAffecting)` again → length unchanged. The signal-
    /// side `widget_subscribers` stays at length 1 across all four
    /// registrations.
    pub(crate) fn subscribe_widget(&mut self, widget: WidgetKey, sig: SignalKey, tag: FieldTag) {
        let widget_entries = self.widget_to_signals.entry(widget).or_default();
        // Full-tuple dedup: `(W, S, PaintOnly)` and `(W, S, LayoutAffecting)`
        // are distinct edges per P3.6 Decision 2; only short-circuit when
        // the EXACT triple is already present.
        let already_registered = widget_entries.iter().any(|(s, t)| *s == sig && *t == tag);
        if already_registered {
            return;
        }
        widget_entries.push((sig, tag));
        // Signal-side dedup is on `widget` alone — a widget appears at
        // most once on each signal's subscriber list, regardless of edge
        // count. The signal-side list is the "find subscribers" index in
        // P3.7's propagation; the per-edge FieldTag(s) are recovered by
        // filtering `widget_to_signals[widget]` for `s == sig`.
        let cell = &mut self.signals[sig];
        if !cell.widget_subscribers.contains(&widget) {
            cell.widget_subscribers.push(widget);
        }
    }

    // ─── Legible use-after-dispose diagnostics (DX) ──────────────────────────
    //
    // A cell can be removed out from under a key that some path still holds:
    // under V2 the graveyard drain reclaims a cell the instant its last owning
    // handle drops, and any key-based path still carrying that `SignalKey` (a
    // stale `WeakSignal`-derived key, a widget reverse-edge, a computation's
    // `deps` entry) then indexes a REMOVED slotmap key. A bare `g.signals[id]`
    // index then panics via slotmap's `Index` impl with the OPAQUE message
    // "invalid SlotMap key used" — from deep inside `record_read`/a11y-publish/
    // paint/layout, with nothing pointing back at the cause. The dominant cause
    // is a `Signal::new(...)` / `derived(...)` minted INSIDE a `for_each` /
    // `dynamic` / `crossfade` view closure: those run in a transient per-item
    // scope disposed on the next diff. The two helpers below replace the opaque
    // slotmap panic with an actionable one that names that footgun and its fix.
    //
    // This is a pure DIAGNOSTIC upgrade — the read/write ALREADY panicked (in
    // release too; the pre-existing `Signal::get` `debug_assert` only affected
    // the debug message). The happy path pays one slotmap membership probe (the
    // same lookup the index already performs); all message formatting lives in
    // the `#[cold]` [`Self::dropped_signal_panic`], off the hot path.

    /// Diverging, actionable panic for a read/write against a signal whose
    /// backing cell is gone. Branches on scope-liveness so the message
    /// distinguishes the common reactive-view footgun (owning scope torn down)
    /// from a genuine internal invariant violation (scope live, cell missing).
    /// `id` is the victim's key — used to look the mint site up in the
    /// [`Self::reclaimed_sites`] tombstone ring so the message can name the
    /// exact `Signal::new(...)` line (the support-desk B1 breadcrumb; an
    /// evicted/unknown key degrades to the class-level message alone). `op`
    /// names the calling method (e.g. `"Signal::peek"`).
    #[cold]
    #[inline(never)]
    pub(crate) fn dropped_signal_panic(&self, id: SignalKey, scope: ScopeKey, op: &str) -> ! {
        // Newest-first scan: keys are slotmap-versioned (never reused with the
        // same version), so a hit is always THE victim, never an alias. Cold
        // path — a 512-entry linear scan is irrelevant here.
        let breadcrumb = self
            .reclaimed_sites
            .iter()
            .rev()
            .find(|(key, _)| *key == id)
            .map(|(_, site)| {
                format!(
                    "\n\nThis signal was minted at {site} — that is the line to \
                     move out of the view closure (or whose signal should be \
                     owned by the item's data / app state instead)."
                )
            })
            .unwrap_or_default();
        if self.scopes.contains_key(scope) {
            // Scope still live but the cell is gone — NOT the per-item-scope
            // footgun; an openapp-signals internal invariant was violated.
            panic!(
                "openapp-signals: {op} touched a signal whose backing cell is \
                 missing even though its owning scope is still live — an internal \
                 openapp-signals invariant was violated (please report). This is \
                 NOT the usual for_each/dynamic per-item-scope footgun.{breadcrumb}"
            );
        }
        panic!(
            "openapp-signals: {op} touched a signal whose owning reactive scope \
             was already torn down.\n\
             \n\
             The usual cause is a `Signal::new(...)` or `derived(...)` created \
             INSIDE a `for_each` / `dynamic` / `crossfade` (or `show` / `suspend`) \
             view closure. Those closures run in a TRANSIENT per-item scope that \
             is disposed on the next diff/rebuild, which removes the signal cell; \
             a later read — often during a11y publish, paint, or layout, far from \
             the closure that minted it — then finds nothing and panics here.\n\
             \n\
             Fix: per-row reactive state must be a PRE-EXISTING signal OWNED by \
             the item's data or by app state, and merely READ inside the view \
             closure — never minted in it (see the `examples/todo` `TodoItem.done` \
             pattern). More: the `for_each` / `dynamic` rustdoc and docs/WIDGETS.md \
             (\"Reactive views — per-item state must live OUTSIDE the view \
             closure\").{breadcrumb}"
        );
    }

    /// Fail fast, with the actionable [`Self::dropped_signal_panic`] message, if
    /// `id`'s backing cell is gone. Call before any `&mut g.signals[id]` write
    /// index (or any read that must run BEFORE `g.signals[id]`, e.g. the
    /// `record_read` in `Signal::get`) so the panic names the real cause instead
    /// of slotmap's opaque "invalid SlotMap key used". One membership probe on
    /// the happy path; no heap work.
    #[inline]
    pub(crate) fn guard_signal_alive(&self, id: SignalKey, scope: ScopeKey, op: &str) {
        if !self.signals.contains_key(id) {
            self.dropped_signal_panic(id, scope, op);
        }
    }

    /// Non-panicking counterpart of [`Self::guard_signal_alive`]: report whether
    /// `id`'s backing cell is still present (its owning reactive scope not yet
    /// torn down). Same single membership probe, no heap work, no panic — the
    /// ONLY sanctioned use is a framework-internal self-scheduling site that must
    /// self-heal a disposed target instead of crashing (the animation registry
    /// tick — see `openapp_widget::animation`). NEVER expose this as a public
    /// non-panicking read/write path: the `dropped_signal_panic` diagnostic is
    /// the load-bearing catch for genuine `for_each`/`dynamic` per-item-scope
    /// misuse and must keep firing on the public `Signal` API.
    #[inline]
    pub(crate) fn signal_is_alive(&self, id: SignalKey) -> bool {
        self.signals.contains_key(id)
    }

    /// Immutable signal-cell lookup that panics with the actionable
    /// [`Self::dropped_signal_panic`] message (not slotmap's opaque index panic)
    /// when the cell is gone. A single slotmap lookup — identical cost to
    /// `&g.signals[id]` on the happy path. Prefer this to a bare index at every
    /// public `Signal<T>` READ site.
    #[inline]
    pub(crate) fn signal_cell(&self, id: SignalKey, scope: ScopeKey, op: &str) -> &SignalCell {
        match self.signals.get(id) {
            Some(cell) => cell,
            None => self.dropped_signal_panic(id, scope, op),
        }
    }
}

/// The graph's interior-mutability cell — a `RefCell<Graph>` whose
/// `borrow()` / `borrow_mut()` produce a **house-standard diagnostic**
/// instead of `RefCell`'s five bare words on a re-entrant borrow.
///
/// # Why a newtype (P2 — "five bare words")
///
/// Every path into the graph funnels through this cell, so it is the single
/// chokepoint where a re-entrant borrow can be explained. Before this type,
/// user code that re-entered the graph from inside a borrow (a payload
/// `Clone` / `PartialEq` / `Debug` / `Drop`, a widget hook, a `Deref` impl
/// that peeks) died on `RefCell already borrowed` / `RefCell already mutably
/// borrowed` — no mention of signals, no offending operation, no hint at the
/// rule being broken, in a crate whose every other failure mode is a
/// multi-paragraph actionable report.
///
/// The known in-crate hooks are all *structurally* out of the borrow now (see
/// [`SignalCell`]'s `Rc<dyn Any>` rationale and the C-1 drop-stash comments in
/// `signal.rs`), so this diagnostic is the **backstop** for the ones nobody
/// has enumerated yet, not the primary fix.
///
/// # Cost
///
/// Zero. `RefCell::borrow` is itself `try_borrow().unwrap_or_else(cold panic)`;
/// these are the same two lines with a different cold branch. The methods
/// deliberately keep the `borrow` / `borrow_mut` names so every existing call
/// site reads identically.
pub(crate) struct GraphCell {
    inner: RefCell<Graph>,
}

impl GraphCell {
    /// Wrap a [`Graph`] in the diagnostic-carrying cell. Takes the graph by
    /// value: a `GraphCell` is the sole owner of the graph it guards.
    pub(crate) fn new(graph: Graph) -> Self {
        Self {
            inner: RefCell::new(graph),
        }
    }

    /// Shared borrow of the graph. Panics with [`reentrant_graph_borrow_panic`]
    /// (not `RefCell`'s bare message) when a mutable borrow is already live.
    #[inline]
    pub(crate) fn borrow(&self) -> std::cell::Ref<'_, Graph> {
        match self.inner.try_borrow() {
            Ok(g) => g,
            Err(_) => reentrant_graph_borrow_panic(false),
        }
    }

    /// Shared borrow of the graph, or `None` while a mutable borrow is live.
    /// For read-only diagnostics (e.g. [`crate::SignalRuntime::mint_site`])
    /// that must answer "unknown" rather than panic inside a graph write.
    #[inline]
    pub(crate) fn try_borrow(&self) -> Option<std::cell::Ref<'_, Graph>> {
        self.inner.try_borrow().ok()
    }

    /// Exclusive borrow of the graph. Panics with
    /// [`reentrant_graph_borrow_panic`] (not `RefCell`'s bare message) when any
    /// borrow is already live.
    #[inline]
    pub(crate) fn borrow_mut(&self) -> std::cell::RefMut<'_, Graph> {
        match self.inner.try_borrow_mut() {
            Ok(g) => g,
            Err(_) => reentrant_graph_borrow_panic(true),
        }
    }
}

/// The house-standard re-entrancy report. Cold + never inlined so the happy
/// path of [`GraphCell::borrow`] / [`GraphCell::borrow_mut`] stays a single
/// predictable branch.
#[cold]
#[inline(never)]
fn reentrant_graph_borrow_panic(wanted_mut: bool) -> ! {
    let wanted = if wanted_mut {
        "write the signal graph"
    } else {
        "read the signal graph"
    };
    panic!(
        "openapp-signals: RE-ENTRANT GRAPH BORROW — something tried to {wanted} \
         while a signal operation on this thread already held the graph.\n\
         \n\
         WHAT THIS MEANS. The reactive graph is a single `RefCell` arena \
         (one thread, one mutable arena — ARCH §4.3). A signal operation \
         borrows it, and any *other* signal call made while that borrow is \
         live is a re-entrant borrow, which `RefCell` cannot grant. The \
         re-entry is almost always USER code the framework called INTO while \
         it held the arena.\n\
         \n\
         WHERE IT COMES FROM. The framework deliberately runs every hook it \
         knows about OUTSIDE the borrow: payload `Drop` (stashed and dropped \
         after release — the C-1 discipline in `Signal::set` / \
         `Signal::update` / `dispose_signal_cell`), payload `Clone` / \
         `PartialEq` / `Debug` (run against an `Rc` snapshot after the borrow \
         releases — `Signal::peek` / `Signal::get` / `write_derived_memoized` \
         / `Signal::set`'s trace capture), every `derived` / `effect` body \
         (`run_computation` releases before it calls you), and every \
         `openapp_trace::Subscriber::on_trace` dispatch (each emit site in \
         this crate collects under the borrow and emits after it drops — \
         `SignalRuntime::unregister_widget_subscriptions` is the shape). If \
         you are seeing this, the re-entry came from a hook that is NOT on \
         that list \
         — e.g. a `Deref`/`Index`/`Hash`/`Ord` impl on a payload type, a \
         custom `Drop` reached through a container the crate does not stash, \
         or framework-internal code that borrowed and then called back into \
         the public `Signal` API.\n\
         \n\
         HOW TO FIX IT. Do the signal work OUTSIDE the trait impl: read what \
         you need into a local BEFORE the operation that re-enters, or move \
         the signal access into an `effect` (which the flush runs with no \
         borrow held). If the re-entry is inside framework code, hoist the \
         call out of the `borrow()` / `borrow_mut()` scope the same way the \
         hooks listed above were hoisted — never widen the borrow.\n\
         \n\
         Run with `RUST_BACKTRACE=1` to see which impl re-entered."
    )
}

/// Shared graph handle. `Rc<GraphCell>` matches the SolidJS
/// "single thread, single mutable arena" model. Cloning hands out a new
/// reference; the underlying graph is the same.
pub(crate) type SharedGraph = Rc<GraphCell>;

/// Cycle-detection result code returned from [`flush_graph`]. Used by the
/// runtime to decide whether to debug-panic or release-log.
///
/// **Every variant is returned from a flush that has reached QUIESCENCE.**
/// A failure code no longer doubles as an abandon-the-round instruction: the
/// cap trip quarantines its offender and the round runs on ([`FLUSH_ITER_CAP`]
/// / [`runaway_quarantine`]), and the round-budget bail-out force-quiesces
/// what it drops ([`quiesce_abandoned`]). So `!has_pending()` holds after
/// `flush()` on every path, which is what the pending-paint discharge in
/// [`flush_graph`] step (1) has always claimed.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum FlushOutcome {
    /// Flush converged with no dirty work remaining.
    Converged,
    /// At least one computation exceeded [`FLUSH_ITER_CAP`] re-runs in a
    /// single flush; cycle detected. `node` is the FIRST such computation —
    /// the one the report names, unchanged from the pre-quarantine shape.
    ///
    /// The flush that returns this has still CONVERGED: the offender (and
    /// any later one) was quarantined for the remainder of the flush and
    /// force-quiesced, and every unrelated derived and effect ran to
    /// completion. The variant reports a diagnosis, not an abort.
    CycleHit { node: ComputationKey },
    /// The flush consumed more than [`FLUSH_ROUND_CAP`] rounds — a runaway
    /// that the per-computation meter cannot see because every round's work
    /// is NEW. The remaining dirty work has been
    /// force-quiesced by [`quiesce_abandoned`]; the diagnostic is
    /// [`runaway_round_report`].
    RoundBudgetExhausted,
}

/// Snapshot of the most recently COMPLETED **outermost** flush — the data
/// behind the public `SignalRuntime::last_flush_report`.
///
/// This exists because `flush()` returns `()`: before it, a RELEASE build had
/// no programmatic way whatsoever to notice that its reactive graph was
/// melting (the cycle break's only outward sign was a `log::error!`, a no-op
/// unless the app installed a `log` sink). See
/// `SignalRuntime::last_flush_report` for the API argument.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FlushStats {
    /// Rounds the flush consumed (settle passes + outer passes).
    pub(crate) rounds: u32,
    /// Computations quarantined by the per-computation re-run cap.
    pub(crate) quarantined: u32,
    /// Whether the flush stopped because it exhausted [`FLUSH_ROUND_CAP`].
    pub(crate) round_budget_exhausted: bool,
    /// Process-monotonic count of outermost flushes that reported ANY
    /// runaway. Monotonic so a host that polls at its own cadence — rather
    /// than after every single `flush()` — still cannot miss one.
    pub(crate) runaway_flushes: u64,
}

impl FlushStats {
    /// The "no flush has completed yet" value.
    pub(crate) const EMPTY: Self = Self {
        rounds: 0,
        quarantined: 0,
        round_budget_exhausted: false,
        runaway_flushes: 0,
    };
}

/// Per-flush runaway bookkeeping, owned by the OUTERMOST flush and inherited
/// by nested ones (same N1 argument as `iter_count`: a runaway body that
/// re-enters `flush()` must not refill its own budget).
#[derive(Default)]
struct RunawayState {
    /// Computations the per-computation re-run cap has QUARANTINED in this
    /// flush. A quarantined computation is skipped — and force-quiesced —
    /// for the remainder of the flush, so one runaway node cannot starve the
    /// rest of the graph and cannot leave `has_pending()` pinned true.
    quarantined: std::collections::HashSet<ComputationKey>,
    /// Rounds consumed so far (settle passes + outer passes).
    rounds: u32,
    /// Sticky once [`FLUSH_ROUND_CAP`] is blown, so a nested flush that
    /// blew it cannot hand a fresh budget back to its caller.
    round_budget_exhausted: bool,
    /// Live computation count at outermost flush entry — the baseline the
    /// round-budget diagnostic subtracts to report how much of the work was
    /// NEW.
    computations_at_entry: usize,
}

/// **Panic-origin breadcrumb** — what the host's fault-capture reads after it
/// catches a flush that unwound.
///
/// The crate's effect panic policy (pinned by `event::panic` and
/// `spec_reentrancy-panic_one_effect_panic_aborts_remaining_flush`) is that a
/// panicking computation body propagates out of
/// [`SignalRuntime::flush`](crate::SignalRuntime::flush) untouched: the payload
/// is the user's and carries no graph identity. The host that CATCHES that
/// unwind (the widget runtime's frame boundary, which turns it into the
/// `signal::effect_panic` trace event) still has to say WHICH computation blew
/// up, so the unwind path leaves exactly this breadcrumb behind and nothing
/// else: `run_computation`'s `PopOnDrop` files the computation, and
/// `Event::dispatch`'s guard files the event whose subscriber was running.
///
/// Semantics: the INNERMOST frame wins — each slot is written only while it is
/// empty, so a nested flush that panics inside an outer subscriber reports the
/// inner computation, not the subscriber that happened to be unwinding through.
/// Both slots are consumed together by
/// [`SignalRuntime::take_panic_origin`](crate::SignalRuntime::take_panic_origin);
/// a host that never takes them leaves a stale pair behind, which is why the
/// take is the ONLY reader and clears both. Purely observational: no code path
/// in this crate reads the breadcrumb, so the policy above is unchanged by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PanicOrigin {
    /// The innermost computation whose body unwound — the same `u64` the
    /// `effect::run` span carries as `effect_id` (or `derived::recompute` as
    /// `comp_id`), so a DevTools consumer can join the fault to its span.
    pub computation_id: u64,
    /// Whether that computation was an effect (an `Event` subscriber is one)
    /// or a `derived` recompute.
    pub kind: PanicOriginKind,
    /// `Some(id)` when the computation was an [`Event`](crate::Event)'s
    /// dispatcher delivering to a subscriber: the event's
    /// [`SignalId::as_u64`](crate::SignalId::as_u64). `None` for a plain
    /// `effect` / `derived` body.
    pub event_id: Option<u64>,
}

/// The two computation kinds a [`PanicOrigin`] can name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanicOriginKind {
    /// A `derived` recompute body panicked.
    Derived,
    /// An `effect` body panicked — including an `Event` subscriber, which
    /// runs inside the event's dispatcher effect.
    Effect,
}

// w7-17: callbacks finish independently; a failed callback is not retried in
// the same delivery. Nested flushes share the failure set but own their panic,
// so a caller can catch an inner failure without aborting the outer batch.
/// The original user payload retained until healthy delivery has completed.
pub(crate) type CallbackPanic = Box<dyn Any + Send>;
/// Identity of a callback suppressed for the rest of this delivery.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum CallbackKey {
    Effect(ComputationKey),
    Listener(u64, u64),
}
/// Nested frames own their first panic and share failed callback identities.
/// Reuse storage: a healthy frame does not allocate a new Rc/HashSet.
#[derive(Default)]
struct CallbackDeliveries {
    failed: std::collections::HashSet<CallbackKey>,
    frames: Vec<Option<CallbackPanic>>,
}
thread_local! {
    /// Active flush frames, restored by the delivery guard on every exit.
    static CALLBACK_DELIVERIES: RefCell<CallbackDeliveries> = RefCell::new(CallbackDeliveries::default());
}
/// Stack ownership for normal completion and exceptional exits.
struct CallbackDeliveryGuard;
impl CallbackDeliveryGuard {
    /// Push a frame sharing its parent's failed callback set.
    #[cfg_attr(debug_assertions, inline(never))]
    fn enter() -> Self {
        CALLBACK_DELIVERIES.with(|state| state.borrow_mut().frames.push(None));
        Self
    }
    /// Hand the first fault back after graph bookkeeping completes.
    #[cfg_attr(debug_assertions, inline(never))]
    fn take_first(&self) -> Option<CallbackPanic> {
        CALLBACK_DELIVERIES.with(|state| state.borrow_mut().frames.last_mut().unwrap().take())
    }
}
impl Drop for CallbackDeliveryGuard {
    #[cfg_attr(debug_assertions, inline(never))]
    fn drop(&mut self) {
        let _ = CALLBACK_DELIVERIES.try_with(|state| {
            let mut state = state.borrow_mut();
            state.frames.pop();
            if state.frames.is_empty() {
                state.failed.clear();
            }
        });
    }
}
/// Whether this callback has already failed in the current delivery.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn callback_failed(key: CallbackKey) -> bool {
    CALLBACK_DELIVERIES.with(|state| state.borrow().failed.contains(&key))
}
/// Discharge only failed effects; healthy rounds do no extra graph traversal.
#[cfg_attr(debug_assertions, inline(never))]
fn scrub_failed_callbacks(graph: &SharedGraph) {
    CALLBACK_DELIVERIES.with(|state| {
        let state = state.borrow();
        if state.failed.is_empty() {
            return;
        }
        let mut graph = graph.borrow_mut();
        for key in &state.failed {
            if let CallbackKey::Effect(comp) = key {
                if let Some(cell) = graph.computations.get_mut(*comp) {
                    cell.dirty.clear();
                }
            }
        }
    });
}
/// Keep the first payload, report later faults, and prevent same-delivery retries.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn record_callback_panic(key: CallbackKey, payload: CallbackPanic) {
    let unowned = CALLBACK_DELIVERIES.with(|state| {
        let mut state = state.borrow_mut();
        if state.frames.is_empty() {
            return Some(payload);
        }
        state.failed.insert(key);
        let first = state.frames.last_mut().unwrap();
        if first.is_none() {
            *first = Some(payload);
        } else {
            let message = payload
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| payload.downcast_ref::<&str>().copied())
                .unwrap_or("<non-string panic>");
            log::error!("openapp-signals: additional user callback panic: {key:?}: {message}");
        }
        None
    });
    if let Some(payload) = unowned {
        std::panic::resume_unwind(payload);
    }
}
/// File the original listener's event/computation identity before aggregation.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn note_listener_panic(graph: &SharedGraph, event_id: u64) {
    PANIC_EVENT.with(|slot| {
        if slot.get().is_none() {
            slot.set(Some(event_id));
        }
    });
    let comp = graph.borrow().tracking_stack.last().copied();
    if let Some(comp) = comp {
        note_panicking_computation(computation_key_to_u64(comp), PanicOriginKind::Effect);
    }
}

thread_local! {
    /// See [`PanicOrigin`]. `None` between faults; filled once by the innermost
    /// unwinding computation frame.
    static PANIC_ORIGIN: std::cell::Cell<Option<PanicOrigin>> = const { std::cell::Cell::new(None) };
    /// See [`PanicOrigin::event_id`]. Filed by the event-dispatch guard, which
    /// unwinds BEFORE the enclosing dispatcher computation's `PopOnDrop`, so the
    /// computation note picks it up when it fills `PANIC_ORIGIN`.
    static PANIC_EVENT: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

/// Unwind-path note from [`run_computation`]: the computation `id` of `kind`
/// is unwinding. First writer wins (innermost frame). Never panics — it runs
/// inside a `Drop` while the thread is already panicking.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn note_panicking_computation(id: u64, kind: PanicOriginKind) {
    // `try_with`, not `with`: this runs from a `Drop` while unwinding, and a
    // thread-local that is itself being torn down must be skipped, never
    // touched (G79 — a panic in a TLS destructor is a fatal abort).
    let _ = PANIC_ORIGIN.try_with(|slot| {
        if slot.get().is_none() {
            let event_id = PANIC_EVENT.try_with(|e| e.take()).ok().flatten();
            slot.set(Some(PanicOrigin {
                computation_id: id,
                kind,
                event_id,
            }));
        }
    });
}

/// Consume the breadcrumb (see [`PanicOrigin`]). Clears BOTH slots so a
/// stale event note from a fault nobody reported cannot leak into the next.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn take_panic_origin() -> Option<PanicOrigin> {
    PANIC_EVENT.with(|e| e.set(None));
    PANIC_ORIGIN.with(|slot| slot.take())
}

/// RAII guard `Event::dispatch` holds while it runs subscriber handlers: on the
/// unwind path it files the event id (first writer wins), on the normal path it
/// is a no-op. Lives here so the two breadcrumb slots stay private to this
/// module.
pub(crate) struct EventDispatchPanicGuard(u64);

impl EventDispatchPanicGuard {
    /// `event_id` is the event's backing `SignalId::as_u64()`.
    pub(crate) fn new(event_id: u64) -> Self {
        Self(event_id)
    }
}

impl Drop for EventDispatchPanicGuard {
    #[cfg_attr(debug_assertions, inline(never))]
    fn drop(&mut self) {
        if std::thread::panicking() {
            // `try_with` (G79): a `Drop` may run during thread-local
            // teardown; a missing slot means nobody is left to report to.
            let _ = PANIC_EVENT.try_with(|e| {
                if e.get().is_none() {
                    e.set(Some(self.0));
                }
            });
        }
    }
}

thread_local! {
    /// See [`RunawayState`]. Deliberately a thread-local rather than a
    /// `Graph` field: every mutation site already holds the graph's
    /// `RefCell` borrow, and a separate cell keeps the quarantine bookkeeping
    /// out of the borrow-checker's way at those sites.
    static RUNAWAY: RefCell<RunawayState> = RefCell::new(RunawayState::default());

    /// See [`FlushStats`]. Written by the OUTERMOST flush only, at its exit —
    /// including the exit that is about to debug-panic, so a host (or a
    /// witness) that catches the panic can still read what happened.
    static LAST_FLUSH: std::cell::Cell<FlushStats> =
        const { std::cell::Cell::new(FlushStats::EMPTY) };

    /// **Cumulative drain stats accumulator** (frame-diagnostics).
    ///
    /// `(Σ n_signals, Σ n_subscribers)` summed across every flush since the
    /// last [`reset_drain_stats`]. The headless frame probe resets this at the
    /// start of a frame's observation window and reads it when it drains the
    /// [`crate::SignalRuntime`] frame report, so the report's `signal_writes`
    /// / `effects_run` count the drains that happened between the harness's
    /// per-tick `take_frame_report` calls — which, in the headless split path,
    /// span the pre-`App::draw` `clear_color` flush AND the in-`draw` frame
    /// flush. Enabled by the production `frame-diagnostics` diagnostic feature.
    #[cfg(any(test, feature = "frame-diagnostics"))]
    static DRAIN_STATS_ACCUM: std::cell::Cell<(u64, u64)> = const { std::cell::Cell::new((0, 0) )};
}

/// Add one flush's `(n_signals, n_subscribers)` to the
/// frame-diagnostics drain accumulator. Called from `flush_serving` after each
/// flush's counts are known. Enabled by the `frame-diagnostics` diagnostic feature.
#[cfg(any(test, feature = "frame-diagnostics"))]
pub(crate) fn accumulate_drain_stats(n_signals: u64, n_subscribers: u64) {
    DRAIN_STATS_ACCUM.with(|c| {
        let (s, u) = c.get();
        c.set((s.saturating_add(n_signals), u.saturating_add(n_subscribers)));
    });
}

/// Read the cumulative `(Σ n_signals, Σ n_subscribers)` since the
/// last [`reset_drain_stats`]. Enabled by the `frame-diagnostics` diagnostic feature.
#[cfg(any(test, feature = "frame-diagnostics"))]
pub(crate) fn drain_stats() -> (u64, u64) {
    DRAIN_STATS_ACCUM.with(|c| c.get())
}

/// Zero the drain accumulator, starting a fresh observation
/// window. Enabled by the `frame-diagnostics` diagnostic feature.
#[cfg(any(test, feature = "frame-diagnostics"))]
pub(crate) fn reset_drain_stats() {
    DRAIN_STATS_ACCUM.with(|c| c.set((0, 0)));
}

/// Start a fresh runaway budget. Called by the OUTERMOST flush only.
#[cfg_attr(debug_assertions, inline(never))]
fn runaway_reset(computations_at_entry: usize) {
    RUNAWAY.with(|r| {
        let mut r = r.borrow_mut();
        r.quarantined.clear();
        r.rounds = 0;
        r.round_budget_exhausted = false;
        r.computations_at_entry = computations_at_entry;
    });
}

/// Charge one round against [`FLUSH_ROUND_CAP`]. Returns `false` once the
/// budget is blown — and keeps returning `false` for the rest of the flush.
#[cfg_attr(debug_assertions, inline(never))]
fn runaway_charge_round() -> bool {
    RUNAWAY.with(|r| {
        let mut r = r.borrow_mut();
        if r.round_budget_exhausted {
            return false;
        }
        r.rounds = r.rounds.saturating_add(1);
        if r.rounds > FLUSH_ROUND_CAP {
            r.round_budget_exhausted = true;
            return false;
        }
        true
    })
}

/// Quarantine `node` for the remainder of this flush.
#[cfg_attr(debug_assertions, inline(never))]
fn runaway_quarantine(node: ComputationKey) {
    RUNAWAY.with(|r| {
        r.borrow_mut().quarantined.insert(node);
    });
}

/// `true` iff `node` is quarantined. Fast-paths the (overwhelmingly common)
/// empty case to one `is_empty` check.
#[cfg_attr(not(debug_assertions), inline)]
#[cfg_attr(debug_assertions, inline(never))]
fn runaway_is_quarantined(node: ComputationKey) -> bool {
    RUNAWAY.with(|r| {
        let r = r.borrow();
        !r.quarantined.is_empty() && r.quarantined.contains(&node)
    })
}

/// Force `dirty = false` on every quarantined computation.
///
/// This is the (a) half of the quiescence fix: a quarantined node is
/// re-dirtied by any downstream write that reaches it, and `has_pending()`
/// (runtime.rs) ORs in `any_dirty_computation(|_| true)` — so
/// without this scrub, a flush that broke a cycle left the wake gate pinned
/// `true` forever, the host scheduled a frame per wake, and every frame
/// burned another cap's worth of the user's cycle with no progress.
#[cfg_attr(debug_assertions, inline(never))]
fn scrub_quarantined(graph: &SharedGraph) {
    let empty = RUNAWAY.with(|r| r.borrow().quarantined.is_empty());
    if empty {
        return;
    }
    let queues = RUNAWAY.with(|r| {
        let r = r.borrow();
        let mut g = graph.borrow_mut();
        let mut queues = Vec::new();
        for &k in &r.quarantined {
            if let Some(cell) = g.computations.get_mut(k) {
                cell.dirty.clear();
                if let Some(queue) = cell.event_queue.as_ref().and_then(std::rc::Weak::upgrade) {
                    queues.push(queue);
                }
            }
        }
        queues
    });
    for queue in queues {
        queue.discard_pending();
    }
}

/// Zero every computation's per-flush re-run meter because the graph just
/// reached QUIESCENCE.
///
/// [`FLUSH_ITER_CAP`] meters "re-runs **without quiescing**". The
/// only place the runtime can prove quiescence is [`flush_rounds`]'s
/// convergence test — no dirty signal, no dirty computation — so that is where
/// the budget is handed back, at ANY nesting depth. [`flush_graph`] step (1)'s
/// outermost-only reset remains as the entry-side floor: a flush that ended in
/// [`FlushOutcome::CycleHit`] or [`FlushOutcome::RoundBudgetExhausted`] never
/// reaches quiescence, so the next OUTERMOST flush must still start clean.
///
/// Caller must NOT hold the graph borrow.
fn refund_iter_counts_at_quiescence(graph: &SharedGraph) {
    // A nested drain that deferred a running Event has not settled that
    // Event's cascade. Keep its meter so nested pumping cannot evade caps.
    graph.borrow_mut().reset_run_meters(event_is_dispatching);
}

/// Force the whole graph quiescent — the last-resort companion to
/// [`FLUSH_ROUND_CAP`].
///
/// Unlike the cap trip (which quarantines ONE node and finishes the round),
/// blowing the round budget means the flush cannot be completed at all, so
/// the dirty work it has not reached is DROPPED. Dropping it silently would
/// re-create the exact busy-spin the quarantine closes, so the drop is made
/// explicit: the dirty-signal queue is drained, every signal's and every
/// computation's dirty bit is cleared, and the caller reports
/// [`FlushOutcome::RoundBudgetExhausted`] loudly (debug panic / release
/// `log::error!` with [`runaway_round_report`]).
fn quiesce_abandoned(graph: &SharedGraph) {
    let mut g = graph.borrow_mut();
    let drained: Vec<SignalKey> = std::mem::take(&mut g.dirty_signals);
    for sig in drained {
        if let Some(cell) = g.signals.get_mut(sig) {
            cell.dirty = false;
        }
    }
    let queues: Vec<_> = g
        .computations
        .iter_mut()
        .filter_map(|(_, cell)| {
            cell.dirty.clear();
            cell.event_queue.as_ref().and_then(std::rc::Weak::upgrade)
        })
        .collect();
    drop(g);
    for queue in queues {
        queue.discard_pending();
    }
}

/// Publish [`FlushStats`] for the outermost flush that just finished.
#[cfg_attr(debug_assertions, inline(never))]
fn publish_last_flush_stats(round_budget_exhausted: bool) {
    let (rounds, quarantined) = RUNAWAY.with(|r| {
        let r = r.borrow();
        (r.rounds, r.quarantined.len() as u32)
    });
    LAST_FLUSH.with(|c| {
        let prev = c.get();
        let runaway = quarantined > 0 || round_budget_exhausted;
        c.set(FlushStats {
            rounds,
            quarantined,
            round_budget_exhausted,
            runaway_flushes: prev.runaway_flushes.saturating_add(u64::from(runaway)),
        });
    });
}

/// Read the [`FlushStats`] of the most recently completed outermost flush.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn last_flush_stats() -> FlushStats {
    LAST_FLUSH.with(|c| c.get())
}

/// Rounds the current flush consumed, for the `signal::flush.runaway`
/// companion event (W6R-2). Read from the same `RUNAWAY` cell
/// [`runaway_round_report`] formats.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn runaway_rounds() -> u64 {
    RUNAWAY.with(|r| r.borrow().rounds as u64)
}

/// The house-standard runaway report for [`FlushOutcome::RoundBudgetExhausted`].
///
/// The per-computation cycle report can name ONE offender because the meter
/// it trips is per-computation. The round budget's offender is a *shape*, not
/// a node — every round's work may be brand new — so the report names the
/// three facts that identify the shape: how many rounds were spent, how much
/// the computation arena GREW during the flush (the signature of a body that
/// mints reactive state per run), and the top re-run offenders by
/// `iter_count` (the signature of a cascade that is deep rather than
/// self-replicating). Cold: only ever built on the failure path.
#[cold]
#[inline(never)]
pub(crate) fn runaway_round_report(graph: &SharedGraph) -> String {
    let (rounds, at_entry) = RUNAWAY.with(|r| {
        let r = r.borrow();
        (r.rounds, r.computations_at_entry)
    });
    let g = graph.borrow();
    let now = g.computations.len();
    let mut offenders: Vec<(ComputationKey, u32, &'static str, String)> = g
        .metered_computations()
        .into_iter()
        .filter_map(|k| Some((k, g.computations.get(k)?)))
        .map(|(k, c)| {
            (
                k,
                c.iter_count.get(),
                match c.kind {
                    ComputationKind::Derived => "derived",
                    ComputationKind::Effect => "effect",
                },
                // W4-S-5: name the developer's own source line, not just the
                // opaque slot key. See `ComputationCell::site`.
                format!("{}:{}:{}", c.site.file(), c.site.line(), c.site.column()),
            )
        })
        .collect();
    // Stable sort on the count alone: `SlotMap::iter` is deterministic, so
    // ties keep arena order and the report is reproducible without paying for
    // a key-formatting comparator.
    offenders.sort_by_key(|o| std::cmp::Reverse(o.1));
    offenders.truncate(5);
    let top = if offenders.is_empty() {
        "  (none — every computation this flush ran was created DURING it, \
         which is itself the diagnosis)"
            .to_string()
    } else {
        offenders
            .iter()
            .map(|(k, n, kind, site)| {
                format!("  {kind} registered at {site} ({k:?}) — {n} re-run(s) this flush")
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let growth = now.saturating_sub(at_entry);

    format!(
        "openapp-signals: RUNAWAY FLUSH — the flush consumed {rounds} write \
         rounds, past the per-flush round budget of {FLUSH_ROUND_CAP} \
         (per ARCH §4.3 cycle handling). The remaining dirty work has been \
         DROPPED and the graph force-quiesced, so the wake gate cannot \
         busy-spin; this frame's pending updates are lost.\n\
         \n\
         WHAT THIS MEANS. A round is one wavefront: the dirty derived \
         subgraph settles, then every dirty effect runs once. A well-behaved \
         frame costs one to three. The per-computation cap \
         (FLUSH_ITER_CAP = {FLUSH_ITER_CAP}) cannot see this failure, because \
         it meters RE-RUNS of an existing computation and every round here \
         may be doing work that is brand NEW.\n\
         \n\
         THE GRAPH GREW BY {growth} COMPUTATION(S) DURING THIS FLUSH \
         ({at_entry} at entry, {now} now). A large growth is the signature of \
         the common cause: a `derived` / `effect` body that MINTS reactive \
         state — `Signal::new`, `derived(..)`, `effect(..)` — on every run, \
         and then writes it, scheduling the newborn into the same flush. A \
         recursive model walker, a paginator that mints a signal per page, or \
         a tree view that builds a derived per expanded row all have this \
         shape. Reactive state must be minted where it is OWNED (app state, \
         the item's data), and merely READ from a body — the same rule the \
         `for_each` / `dynamic` per-item-scope diagnostic states.\n\
         \n\
         TOP RE-RUN OFFENDERS THIS FLUSH (highest first):\n\
         {top}\n\
         \n\
         A near-zero growth with high re-run counts above means the opposite \
         shape: a long acyclic effect→write→effect cascade. Collapse it by \
         computing the chain in one body, or by making the intermediate steps \
         `derived` (deriveds settle inside ONE round) instead of effects that \
         write.\n\
         \n\
         Run with `RUST_BACKTRACE=1` to see which body was executing."
    )
}

/// Diagnostic counts accumulated across a single [`flush_graph`] call,
/// returned ALONGSIDE [`FlushOutcome`]. These ride
/// the **companion event inside the `signal::flush` span** —
/// `SignalRuntime::flush` emits exactly one event carrying these two
/// totals after `flush_graph` returns and before `span_exit!` (span fields
/// ride `SpanEnter` only, and the counts are not knowable until the flush
/// loop has run, so they cannot be at-entry span fields). `FlushOutcome`'s
/// variants are deliberately UNCHANGED (test-pinned) — the counts are a
/// separate struct in the return tuple, not a new variant or variant field.
///
/// Both fields are pure accumulation over work the flush loop already does
/// (no extra graph traversal): incrementing a `u64` per drained dirty
/// signal / per signal-side subscriber edge already in hand. The cost is
/// independent of whether a trace subscriber is installed; the
/// subscriber-gated cost lives entirely in the emit at the call site.
#[derive(Debug, Default, PartialEq, Eq, Clone, Copy)]
pub(crate) struct FlushCounts {
    /// Total dirty signals **drained** across every round of this flush
    /// (the round-1 drain plus every later round's
    /// derived-/effect-written re-drain). The `n_signals` field of the
    /// `signal::flush` trace row.
    pub(crate) n_signals: u64,
    /// Total **subscriber notifications** across this flush: summed over
    /// every drained dirty signal, the number of computation subscribers
    /// on that signal's signal-side [`SignalCell::subscribers`] list (the
    /// computations the write notifies). The `n_subscribers` field of the
    /// trace row.
    pub(crate) n_subscribers: u64,
}

thread_local! {
    /// **Reentrant-flush nesting depth** (adversarial finding N1).
    ///
    /// [`flush_graph`] is documented-reentrant: an effect / derived body may
    /// call [`crate::SignalRuntime::flush`] from inside a flush that is
    /// already running (pinned by
    /// `spec_flush-cycles_nested_flush_from_effect_is_safe` and
    /// `spec_flush-cycles_nested_flush_inner_drains_outer_sees_quiescent`).
    /// This counter is `0` outside any flush and `n` inside `n` nested
    /// flushes; step (1)'s `iter_count` reset is performed by the OUTERMOST
    /// flush ONLY, so the runaway meter is not zeroed at ENTRY by the very
    /// body it is metering. It is still discharged when the nested flush
    /// CONVERGES ([`refund_iter_counts_at_quiescence`], W5-FM-1) — a cyclic
    /// body's nested flush never converges, so the two rules do not collide.
    /// See [`FlushDepthGuard`].
    static FLUSH_DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// Equality token advanced only by a converged outermost flush.
    static COMPLETED_FLUSH_EPOCH: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };

    /// **Derived-recompute nesting depth.**
    ///
    /// Non-zero exactly while [`run_computation`] has a
    /// [`ComputationKind::Derived`] closure on this thread's stack — i.e. while
    /// the round it belongs to is only PARTIALLY APPLIED: the running derived
    /// has not written its output signal yet, because `write_derived_memoized`
    /// only runs after the closure returns.
    ///
    /// [`crate::SignalRuntime::flush`] reads this through
    /// [`inside_derived_recompute`] and makes a flush called from such a body a
    /// **guarded no-op**. See that method's rustdoc for the semantics argument;
    /// the short form is that a half-applied round has nothing coherent to
    /// publish, and the enclosing flush converges the very same work before it
    /// returns.
    static DERIVED_BODY_DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// RAII token for [`DERIVED_BODY_DEPTH`].
///
/// Entered by [`run_computation`] around the closure invocation of a
/// [`ComputationKind::Derived`] computation ONLY, and released on drop —
/// including the unwind path, so a panicking derived body cannot strand the
/// counter and permanently mute every later `flush()` on the thread.
struct DerivedBodyGuard;

impl DerivedBodyGuard {
    /// Increment the depth and hand back the token whose `Drop` decrements it.
    #[cfg_attr(debug_assertions, inline(never))]
    fn enter() -> Self {
        DERIVED_BODY_DEPTH.with(|d| d.set(d.get() + 1));
        Self
    }
}

impl Drop for DerivedBodyGuard {
    #[cfg_attr(debug_assertions, inline(never))]
    fn drop(&mut self) {
        DERIVED_BODY_DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
    }
}

/// `true` while a `derived` closure is executing on this thread — i.e. while
/// the current flush round is half-applied. See [`DERIVED_BODY_DEPTH`].
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn inside_derived_recompute() -> bool {
    DERIVED_BODY_DEPTH.with(|d| d.get() > 0)
}

/// Exact-handle service may not bypass the active scheduler's runaway meter.
/// An untracked barrier remains a nonempty stack, including a derived's first
/// evaluation before its computation cell exists. Flush depth also covers
/// callbacks reached during queue/drain cleanup outside a computation body.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn is_effect_service_boundary(graph: &SharedGraph) -> bool {
    FLUSH_DEPTH.with(|depth| depth.get() == 0)
        && !inside_derived_recompute()
        && graph.borrow().tracking_stack.is_empty()
}

/// Expose completion only after callback/flush stacks have fully unwound.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn completed_flush_epoch(graph: &SharedGraph) -> Option<u64> {
    is_effect_service_boundary(graph).then(|| COMPLETED_FLUSH_EPOCH.with(|epoch| epoch.get()))
}

/// RAII depth token for [`FLUSH_DEPTH`].
///
/// Incremented at [`flush_graph`] entry, decremented on drop — including on
/// the unwind path, so a panicking computation body (the
/// `spec_reentrancy-panic_*` family) cannot strand the counter above zero and
/// permanently suppress the outermost reset.
struct FlushDepthGuard;

impl FlushDepthGuard {
    /// Enter a flush; returns the guard plus `true` when THIS call is the
    /// outermost (depth 0 → 1) flush.
    #[cfg_attr(debug_assertions, inline(never))]
    fn enter() -> (Self, bool) {
        let outermost = FLUSH_DEPTH.with(|d| {
            let next = d.get() + 1;
            d.set(next);
            next == 1
        });
        (Self, outermost)
    }
}

impl Drop for FlushDepthGuard {
    #[cfg_attr(debug_assertions, inline(never))]
    fn drop(&mut self) {
        FLUSH_DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
    }
}

/// Prepare derived values using the normal ranking and runaway guards,
/// retaining all non-derived delivery work for the ordinary flush.
pub(crate) fn settle_derived_graph(graph: &SharedGraph) -> FlushOutcome {
    let (_guard, outermost) = FlushDepthGuard::enter();
    if outermost {
        let mut g = graph.borrow_mut();
        g.reset_run_meters(|_| false);
        runaway_reset(g.computations.len());
    }
    let mut counts = FlushCounts::default();
    let mut offender = None;
    let settled = settle_deriveds(graph, &mut counts, &mut offender);
    // **hu-01 — derived preparation DRAINS dirty signals too.** `settle_deriveds`
    // takes `dirty_signals` and clears their dirty bits, so a write consumed
    // here never reaches the frame flush's counts. Feed the SAME diagnostic
    // accumulator `SignalRuntime::flush` feeds; otherwise every frame whose
    // dispatch settled a derived (a keystroke into a caret-derived field)
    // reports `FrameReport.signal_writes == 0` for writes that really
    // happened. A signal's dirty bit is cleared by whichever drain takes it
    // first, so nothing is counted twice. Production is `#[cfg]`-elided.
    #[cfg(any(test, feature = "frame-diagnostics"))]
    accumulate_drain_stats(counts.n_signals, counts.n_subscribers);
    let outcome = if !settled {
        // This entry point owns only derived preparation. Preserve queued
        // effects, Event payloads, signal notifications and paint attribution.
        let mut g = graph.borrow_mut();
        for key in g.dirty_computations() {
            if let Some(cell) = g.computations.get_mut(key) {
                if cell.output.is_some() {
                    cell.dirty.clear();
                }
            }
        }
        FlushOutcome::RoundBudgetExhausted
    } else if let Some(node) = offender {
        FlushOutcome::CycleHit { node }
    } else {
        FlushOutcome::Converged
    };
    if outermost {
        publish_last_flush_stats(!settled);
    }
    outcome
}

/// Run a single end-to-end flush against `graph`. Returns whether the
/// flush converged or hit the iteration cap.
///
/// `paint_residual` is the value step (1) writes into [`Graph::pending_paint`]
/// — the "does SOME window still owe a paint?" bool left over after the
/// caller's per-window discharge of `SignalRuntime`'s attribution set. It is
/// passed in (rather than hardcoded to `false` here, with the caller restoring
/// it afterwards) so that the flag and the attribution it mirrors are written
/// in the SAME user-code-free window — see
/// [`crate::SignalRuntime::flush`].
///
/// Flush algorithm (round-based, dependency-ordered):
///
/// 1. Reset every computation's per-flush re-run counter to 0 — **only when
///    this is the outermost flush**. A reentrant (nested) `flush()` called
///    from a computation body inherits the enclosing flush's meter instead of
///    zeroing it, so a cycle that re-enters `flush()` from its own body still
///    trips [`FLUSH_ITER_CAP`] and produces the documented cycle report (N1).
///    This entry-side reset is a FLOOR, not the meter's boundary: the boundary
///    is QUIESCENCE, and a flush that reaches it — at any depth — hands the
///    budget back itself ([`refund_iter_counts_at_quiescence`]). The
///    two compose: the only way to enter a flush with a spent meter is to have
///    ended the previous one over the cap or over the round budget, and then
///    the outermost entry clears it.
///    Also publishes `paint_residual` into [`Graph::pending_paint`].
/// 2. Outer loop (one pass per "round" of dirty work):
///    a. Drain `dirty_signals`. If empty AND no computation is dirty,
///    we've converged.
///    b. Clear the dirty bit on each drained signal.
///    c. Settle the dirty **derived** subgraph to a fixed point —
///    [`settle_deriveds`], which is also re-entered from (2d).
///    d. Run the dirty **effect** computations. The snapshot of dirty
///    effects is collected once, but every entry is **re-validated
///    against the live cell state** before it runs (it may have been
///    run, or disposed, by user code the loop called into since the
///    snapshot was taken), and the derived subgraph is
///    **re-settled before any entry that consumes it** (an
///    earlier effect's write can re-dirty a
///    derived a later effect reads, and a two-phase round would hand
///    that later effect the pre-recompute value). The re-settle is
///    needs-based — see [`consumes_dirty_derived`] — so an
///    effect that merely writes, with no consumer left in the
///    snapshot, does not spend the writer's or the derived's re-run
///    budget. The needs predicate is recomputed from the live graph
///    for every entry and never cached across a computation body.
///    e. Effects may write signals — those writes appear in
///    `dirty_signals` and trigger another iteration of the outer
///    loop. The two runaway guards are [`FLUSH_ITER_CAP`] (re-runs of ONE
///    computation — quarantines the offender and finishes the round) and
///    [`FLUSH_ROUND_CAP`] (rounds spent by the whole flush — catches the
///    runaway whose every round is NEW work, which the per-computation
///    meter is blind to).
///
/// # Termination and quiescence (BINDING)
///
/// Both guards leave the graph QUIESCENT, and a failure code is never an
/// abandon-the-round instruction:
///
/// * A cap trip **quarantines** the offending computation — clears its dirty
///   bit, skips it for the rest of the flush, and keeps going. Every
///   unrelated derived and effect still runs. Previously the trip `return`ed
///   from the middle of the derived loop BEFORE clearing that node's dirty
///   bit, so one runaway node both starved every other subscriber in the
///   process for that frame AND pinned `has_pending()` true forever, making
///   the host burn a flat cap's worth of the cycle every frame with no
///   progress.
/// * Blowing the round budget cannot be made local, so it force-quiesces the
///   graph ([`quiesce_abandoned`]) and reports loudly.
///
/// The outcome of the whole flush is published for the host through
/// [`last_flush_stats`] — `flush()` returns `()`, so before that a release
/// build had no way at all to observe either failure.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn flush_graph(
    graph: &SharedGraph,
    paint_residual: bool,
) -> (FlushOutcome, FlushCounts, Option<CallbackPanic>) {
    // P4.14.3: diagnostic counts for the `signal::flush` span's companion
    // event (§15.3 (Emit points)). Pure accumulation over the drains the loop
    // already performs — `n_signals` sums every drained dirty signal across
    // all rounds; `n_subscribers` sums each drained signal's signal-side
    // computation-subscriber count (the computations the write notifies).
    // No extra graph traversal, no subscriber-conditional work here — the
    // emit short-circuit lives at the call site.
    let mut counts = FlushCounts::default();

    // **N1 — the runaway meter is reset by the OUTERMOST flush ONLY.**
    //
    // `flush()` is documented-reentrant, so a cyclic computation may call it
    // from its own body. When step (1) below zeroed EVERY `iter_count`
    // unconditionally, such a body reset the very meter that is supposed to
    // stop it: `iter_count` never climbed past 1, the `> FLUSH_ITER_CAP` trip
    // never fired, and what should have been a legible "cycle detected …
    // exceeded iteration cap" report was instead unbounded recursion (hang /
    // stack overflow). Carrying the meter across nested flushes makes the
    // documented diagnostic fire on the nested shape exactly as it does on
    // the flat one. The RAII guard restores the depth on the unwind path too.
    //
    // **W5-FM-1 — and the meter is handed BACK at quiescence, at any depth.**
    // N1's boundary ("outermost flush entry") is coarser than §4.3's ("re-runs
    // without quiescing"), which made a converged NESTED drain spend a
    // different computation's budget. `flush_rounds` refunds the meter on its
    // Converged arm; this entry reset survives as the floor for the flushes
    // that ended over a cap and therefore never reached quiescence.
    let (_depth_guard, outermost) = FlushDepthGuard::enter();
    let delivery = CallbackDeliveryGuard::enter();

    // (1) reset iter counters (outermost flush only) + publish the P4.2.3
    // pending-paint residual.
    //
    // The pending-paint flag (set by `SignalRuntime::mark_pending_paint`
    // from `mark_paint_dirty`'s rerouted wake) is a frame-scoped "a paint
    // is owed" mark. A `flush()` is the frame-top drain of pending work,
    // so it discharges the flag alongside the dirty-signals drain below.
    // Discharging it here keeps the post-`flush()` `!has_pending()`
    // precondition holding and preserves the dedup-gate property: a no-op
    // repeat event never calls `mark_paint_dirty`, so it never re-arms the
    // flag, so `has_pending()` stays false after the flush. (Unlike the
    // `iter_count` reset this stays unconditional: a nested flush is still a
    // drain of pending work, and the flag is a "some paint is owed" bit, not
    // a runaway meter.)
    //
    // **W4-3 — the value written is the caller's `paint_residual`, not a bare
    // `false`.** The caller (`SignalRuntime::flush_serving`) discharges the
    // per-window attribution set IMMEDIATELY before this call, with no user
    // code in between, and hands the leftover down. Writing the two halves of
    // the same fact in one user-code-free window is what makes a
    // `mark_pending_paint*` performed BY a derived/effect body survive intact:
    // the marks land after the discharge, so nothing strips their attribution,
    // and the global flag they raise can no longer coexist with an emptied
    // attribution set (the busy-spin state `flush_serving`'s own comment
    // forbids).
    {
        let mut g = graph.borrow_mut();
        if outermost {
            g.reset_run_meters(|_| false);
            // Same outermost-only boundary, same N1 reason: the ROUND budget
            // and the quarantine set are per-flush state a nested flush
            // inherits rather than refills.
            runaway_reset(g.computations.len());
        }
        g.pending_paint = paint_residual;
    }

    let outcome = flush_rounds(graph, &mut counts);

    // Publish the host-visible summary at the OUTERMOST exit only — before
    // the caller's debug panic, so a host (or a witness) that catches the
    // panic can still read what happened.
    if outermost {
        publish_last_flush_stats(matches!(outcome, FlushOutcome::RoundBudgetExhausted));
        if matches!(outcome, FlushOutcome::Converged) {
            COMPLETED_FLUSH_EPOCH.with(|epoch| epoch.set(epoch.get().wrapping_add(1)));
        }
    }
    (outcome, counts, delivery.take_first())
}

/// Whether an Event dispatcher is already owned by an enclosing flush.
fn event_is_dispatching(cell: &ComputationCell) -> bool {
    cell.event_queue
        .as_ref()
        .and_then(std::rc::Weak::upgrade)
        .is_some_and(|queue| queue.is_dispatching())
}

/// The round loop of [`flush_graph`], split out so the entry bookkeeping
/// (step (1)) and the exit bookkeeping ([`publish_last_flush_stats`]) each
/// happen exactly once regardless of which of the loop's several exits fires.
fn flush_rounds(graph: &SharedGraph, counts: &mut FlushCounts) -> FlushOutcome {
    // The FIRST computation THIS invocation quarantined. Deliberately local
    // rather than read back out of [`RunawayState`]: the quarantine set is
    // shared with the enclosing flush (N1), and a nested flush must report
    // only what IT diagnosed — otherwise an offender the outer flush already
    // reported would be re-reported (and, in debug, re-panicked) from inside
    // the effect body that happened to call `flush()` next.
    let mut first_offender: Option<ComputationKey> = None;

    loop {
        // Force-quiesce anything the quarantine covers before the
        // convergence test reads dirty bits, so a quarantined node that a
        // later write re-dirtied cannot keep the loop (or `has_pending()`)
        // alive.
        scrub_quarantined(graph);
        // A committed write may re-dirty its own failed effect. Discharge that
        // bit without rerunning user code or charging the runaway meter.
        scrub_failed_callbacks(graph);

        // (2a) Drain pending dirty signals.
        let dirty: Vec<SignalKey> = {
            let mut g = graph.borrow_mut();
            std::mem::take(&mut g.dirty_signals)
        };
        let any_dirty_comp = graph
            .borrow()
            .any_dirty_computation(|c| !event_is_dispatching(c));
        if dirty.is_empty() && !any_dirty_comp {
            return match first_offender {
                Some(node) => FlushOutcome::CycleHit { node },
                None => {
                    // **W5-FM-1 — THE METER'S BOUNDARY IS QUIESCENCE, NOT
                    // NESTING DEPTH.**
                    //
                    // ARCH §4.3 defines the cap over re-runs "without
                    // quiescing", and names exactly two shapes it may fire on:
                    // a genuine dynamic cycle, or an acyclic effect cascade
                    // deeper than [`FLUSH_ITER_CAP`] rounds. N1 (the
                    // outermost-only reset in [`flush_graph`] step (1)) chose
                    // *outermost flush entry* as the boundary instead, which is
                    // strictly coarser: a body that legitimately pumps the
                    // graph — apply a row, settle, apply the next — carried one
                    // unit of every OTHER computation's budget across each
                    // fully-converged nested drain, so nine pumps reported a
                    // cycle on a two-node acyclic graph.
                    //
                    // Refunding the budget HERE, at the convergence test, is
                    // the total form of the same rule and subsumes step (1)'s
                    // reset: reaching this arm means no signal is dirty, no
                    // computation is dirty, and nothing was quarantined by THIS
                    // invocation — i.e. the graph is quiescent by the very
                    // definition §4.3 meters against. Every meter must
                    // therefore read zero, at any depth.
                    //
                    // N1 STAYS CLOSED, and not by accident: a body whose own
                    // re-entrant `flush()` is what feeds the cycle never
                    // REACHES this arm — its nested flush recurses instead of
                    // converging (`g2` of the wave-5 flush-meter suite pins a
                    // genuine cycle reported through two levels of nesting).
                    // And a body that converges its nested flush and then
                    // re-dirties itself is not left unguarded either: the
                    // per-flush ROUND budget ([`FLUSH_ROUND_CAP`], charged
                    // below and deliberately NOT refunded here) is the guard
                    // that sees work whose meter keeps being legitimately
                    // discharged.
                    //
                    // Deliberately NOT refunded here: the quarantine set and
                    // the round budget. Both are per-FLUSH state shared with
                    // the enclosing flush (N1), and both exist precisely to
                    // survive a body that can manufacture quiescence.
                    refund_iter_counts_at_quiescence(graph);
                    FlushOutcome::Converged
                }
            };
        }

        // Charge the round. The budget is the ONLY guard that can see a
        // runaway whose every round mints fresh computations (each newborn's
        // `iter_count` reaches exactly 1, so `FLUSH_ITER_CAP` never fires).
        if !runaway_charge_round() {
            quiesce_abandoned(graph);
            return FlushOutcome::RoundBudgetExhausted;
        }

        // P4.14.3 counts: every drained dirty signal counts toward
        // `n_signals`; its signal-side subscriber list length counts toward
        // `n_subscribers` (the computations this write notifies).
        counts.n_signals += dirty.len() as u64;

        // (2b) Clear dirty bit on each drained signal.
        {
            let mut g = graph.borrow_mut();
            for sig in &dirty {
                if let Some(cell) = g.signals.get_mut(*sig) {
                    counts.n_subscribers += cell.subscribers.len() as u64;
                    cell.dirty = false;
                }
            }
        }

        // (2c) Settle the dirty derived subgraph to a fixed point.
        if !settle_deriveds(graph, counts, &mut first_offender) {
            quiesce_abandoned(graph);
            return FlushOutcome::RoundBudgetExhausted;
        }

        // (2d) Run dirty effects.
        //
        // The dirty-effect SET is snapshotted once, but the snapshot is NOT
        // the schedule: two things happen between entries.
        //
        // **RE-VALIDATION (adversarial wave-4 W4-1).** Every entry is checked
        // against the LIVE cell state before it runs. `run_computation` hands
        // control to user code, and user code can legally run — or destroy —
        // a LATER entry of this very snapshot: a `SignalRuntime::flush()` from
        // inside an effect body is documented-reentrant (two
        // `spec_flush-cycles_nested_flush_*` witnesses pin it), and the nested
        // flush collects the still-dirty siblings, clears their bits and runs
        // them. Replaying the stale snapshot afterwards re-ran those siblings
        // a SECOND time — duplicated side effects (a request sent twice, a row
        // appended twice) from one write, compounding with the number of
        // pumping effects. Re-reading `dirty` closes it at the root: a cleared
        // bit means "somebody already ran this in this flush", which is
        // precisely the condition under which the entry must be skipped.
        //
        // **NEEDS-BASED RE-SETTLING (adversarial wave-4 scheduling W1).** An
        // effect in the snapshot may WRITE a signal, re-dirtying a derived
        // that (2c) has already finished with. Under a strict two-phase round
        // every effect AFTER the writer read that derived's PRE-recompute
        // value — a torn read at the framework's side-effect boundary
        // (persistence, IPC, `openapp-net`), and one the next round cannot
        // take back because the side effect has already left the process.
        // So the derived subgraph is re-settled before any entry that
        // CONSUMES it.
        //
        // "Consumes it" is load-bearing, not an optimisation: re-settling
        // before EVERY entry would make the derived re-run once per writing
        // effect, and `FLUSH_ITER_CAP` would then false-trip on the ordinary
        // fan shape (N sibling effects each writing a source of one aggregate
        // derived — a list whose rows each publish a height, summed by a
        // `total`). `consumes_dirty_derived` identifies effects
        // that would read stale data, so the aggregate settles
        // ONCE, immediately before the first effect that actually reads it.
        //
        // Residual, and it is the DOCUMENTED one: the closure is computed over
        // RECORDED dependency edges, so an effect that grows a brand-new edge
        // onto a dirty derived mid-run is not predicted and reads the
        // pre-recompute value. That is S4-G2's "as of round start" qualifier
        // (ARCH §4.3) — the same qualifier the Kahn rank in (2c) carries for
        // the derived phase — and it self-repairs identically: the read
        // subscribes the effect to the derived's output, the derived settles,
        // and the effect re-runs with the converged value.
        let dirty_effects: Vec<ComputationKey> = {
            let mut g = graph.borrow_mut();
            let mut dirty = g.dirty_computations();
            dirty.retain(|k| {
                g.computations.get(*k).is_some_and(|cell| {
                    matches!(cell.kind, ComputationKind::Effect) && !event_is_dispatching(cell)
                })
            });
            dirty
        };
        for comp in dirty_effects {
            // Cheap pre-check: skip an entry that user code already ran or
            // disposed, WITHOUT paying for a consumer walk. The authoritative
            // re-validation is the `dirty` re-read in the metering block
            // below, which also covers a disposal performed by the re-settle.
            {
                let g = graph.borrow();
                match g.computations.get(comp) {
                    Some(cell) if cell.dirty.get() => {}
                    _ => continue,
                }
            }

            // Re-check this effect's recorded ancestors against the live graph.
            // User code between entries can change dependencies, dispose nodes,
            // or shrink and regrow the dirty queue; never cache this predicate
            // across an effect (the W4-4 queue-length counterexample).
            if consumes_dirty_derived(graph, comp)
                && !settle_deriveds(graph, counts, &mut first_offender)
            {
                quiesce_abandoned(graph);
                return FlushOutcome::RoundBudgetExhausted;
            }

            {
                let mut g = graph.borrow_mut();
                let cell = match g.computations.get_mut(comp) {
                    Some(c) => c,
                    None => continue,
                };
                // RE-VALIDATE against the LIVE cell state (W4-1), now also
                // covering anything the re-settle above ran or disposed.
                if !cell.dirty.get() {
                    continue;
                }
                // A quarantined effect may have been re-dirtied by an earlier
                // entry of this very snapshot. It is not runnable again in
                // this flush; clear the bit so the convergence test and
                // `has_pending()` do not see it.
                if runaway_is_quarantined(comp) || callback_failed(CallbackKey::Effect(comp)) {
                    cell.dirty.clear();
                    continue;
                }
                let runs = g.charge_run(comp).unwrap_or(0);
                let Some(cell) = g.computations.get_mut(comp) else {
                    continue;
                };
                if runs > FLUSH_ITER_CAP {
                    // QUARANTINE, do not abandon (wave-4 scheduling W3 /
                    // release-divergence W1). Clearing `dirty` here is the
                    // line the old early `return` jumped over — the one that
                    // left `has_pending()` true forever.
                    cell.dirty.clear();
                    runaway_quarantine(comp);
                    if first_offender.is_none() {
                        first_offender = Some(comp);
                    }
                    continue;
                }
                cell.dirty.clear();
            }
            let parent_depth = openapp_trace::__parent_depth();
            if let Err(payload) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                run_computation(graph, comp)
            })) {
                openapp_trace::__truncate_parent_stack(parent_depth);
                record_callback_panic(CallbackKey::Effect(comp), payload);
            }
        }
        // Loop back to (2a) — the effects may have written signals.
    }
}

/// Settle the dirty **derived** subgraph to a fixed point — [`flush_graph`]
/// step (2c), extracted so the effect phase (2d) can re-enter it between
/// effects.
///
/// Runs the derived subgraph in dependency (Kahn) rank order, once each per
/// pass. The pass repeats ONLY on genuine
/// post-run re-dirtying: an in-closure write, a dynamic self-edge (both
/// cap-metered), or the legitimate acyclic route where a tracked dep set grew
/// mid-round onto a not-yet-run dirty producer (invisible at sort time —
/// it happened after the round started). NOTE: no debug-assert against
/// within-round re-runs — the dynamic dep-growth route makes a re-run
/// legitimate on acyclic graphs.
///
/// # The rank set is the transitive dirty CLOSURE, not the dirty set
///
/// Ranking only the CURRENTLY-dirty
/// deriveds cannot order a chain: `d2` is not dirty until `d1` has actually
/// run, so `src → d1 → … → dL` advanced exactly one link per pass and took L
/// passes. Each link still reached `iter_count == 1`, so a plain chain was
/// merely slow — but any node reading more than one link (a summary, a
/// validity flag, a status line over a pipeline) was re-dirtied as the
/// wavefront swept past it and re-ran about once every two passes. At L = 17
/// its `iter_count` reached 9 and a **pure-derived, effect-free, fully
/// acyclic** graph hard-panicked with "cycle detected", refuting S4-G2's
/// "always converges in one round and can never be reported as a cycle"
/// verbatim.
///
/// The seed set is still the dirty deriveds, but the ranked set is closed
/// downstream over the RECORDED edges (`output` → `SignalCell::subscribers`
/// → consumer's `output` …) by [`dirty_derived_closure`]. A member that is
/// not dirty when the rank reaches it is skipped by the same live-state
/// re-validation the loop already performs, and because the order is
/// topological every member IS dirty by the time it is reached if it is going
/// to be dirty at all — so the whole chain collapses into ONE pass with every
/// `iter_count` at 1, which is precisely what S4-G2 promises. Those recorded
/// edges are the "as of round start" deps the guarantee is quantified over,
/// so the closure adds no new qualifier: dep-set growth mid-round remains the
/// documented, legitimate re-run route.
///
/// # Returns
///
/// `true` when the derived subgraph settled. `false` when the flush blew
/// [`FLUSH_ROUND_CAP`] — the caller force-quiesces and reports
/// [`FlushOutcome::RoundBudgetExhausted`].
///
/// A [`FLUSH_ITER_CAP`] trip is NOT an early exit: the offender is
/// quarantined (dirty bit cleared, skipped for the rest of the flush) and
/// recorded in `first_offender`, and settling continues. Because a
/// derived-only cycle can never leave this loop, the cap still classifies it
/// here regardless of how many times (2d) re-enters.
fn settle_deriveds(
    graph: &SharedGraph,
    counts: &mut FlushCounts,
    first_offender: &mut Option<ComputationKey>,
) -> bool {
    loop {
        // Force-quiesce quarantined nodes before the dirty set is read, so a
        // quarantined derived that a later node re-dirtied cannot keep this
        // loop spinning.
        scrub_quarantined(graph);

        // Collect the rank SET: the dirty deriveds plus everything
        // transitively downstream of them over the recorded edges. The
        // slotmap iteration order inside the collection is
        // membership-collection only — it is NOT the execution order (that
        // was the pre-P4.14.2 S4-G2 bug: slot reuse made slot order diverge
        // from dependency order and acyclic graphs false-tripped the cycle
        // cap).
        let (dirty_derived, seed_count) = dirty_derived_closure(graph);
        if dirty_derived.is_empty() {
            return true;
        }

        // Charge the pass against the per-flush round budget. A settle pass
        // is a round: a derived body can mint a fresh signal + a fresh
        // derived and write it, which schedules the newborn back into this
        // very loop with `iter_count = 0` — the effect-free half of the
        // always-new runaway (RC-3).
        if !runaway_charge_round() {
            return false;
        }

        // Kahn-rank the subgraph — O(subgraph) per pass. Edges
        // join a producer to the consumers that read its output:
        // `ComputationCell::output` (computation → its output
        // signal) matched against `ComputationCell::deps`
        // (computation → input signal); the signal-side
        // `SignalCell::subscribers` list is the same edge set
        // viewed from the signal. Self-edges (a derived reading
        // its own output) impose no rank constraint — they are
        // the dynamic-self-cycle route, classified by the
        // `iter_count` meter, not by the sort.
        //
        // **THE CLOSURE IS AN ORDERING AID, AND IT IS DROPPED WHEN IT DOES
        // NOT SORT.** The extra, not-yet-dirty members exist only to give the
        // wavefront its full topological order in one pass. If the recorded
        // edges over the CLOSURE admit no rank while the edges over the dirty
        // SEEDS alone do, then the unsortability was contributed by a member
        // that is not even scheduled yet — canonically a downstream node an
        // upstream one also reads back (a memo comparison that reads an
        // aggregate over its own chain, `adv_break_v2_wave6_meta::g4`) — and
        // the aid is not usable. Falling back to the seeds is exactly the
        // pre-closure behaviour, which is sound (just slower), so the closure
        // can only ever make ordering better, never worse. Only when the
        // SEEDS themselves are unsortable is there a genuine derived-only
        // cycle among the scheduled nodes, and then the historical
        // collect-order remainder runs and the `iter_count` meter classifies
        // it — the cycle-report shape is unchanged.
        let ranked: Vec<ComputationKey> = {
            let g = graph.borrow();
            match kahn_rank(&g, &dirty_derived) {
                Some(order) => order,
                None if seed_count < dirty_derived.len() => {
                    let seeds = &dirty_derived[..seed_count];
                    kahn_rank(&g, seeds).unwrap_or_else(|| collect_order_fallback(&g, seeds))
                }
                None => collect_order_fallback(&g, &dirty_derived),
            }
        };

        // Run rank order, once each. The per-node bump → cap-check
        // → clear-dirty → run sequence is byte-identical to the
        // pre-P4.14.2 loop: `iter_count` metering is UNCHANGED
        // (test-pinned — bump-then-check means a body runs for
        // counts 1..=FLUSH_ITER_CAP and the trip fires on the
        // following bump, before the body runs).
        for comp in ranked {
            {
                let mut g = graph.borrow_mut();
                let cell = match g.computations.get_mut(comp) {
                    Some(c) => c,
                    None => continue,
                };
                // RE-VALIDATE against the LIVE cell state — the (2c) twin of
                // W4-1's effect-phase defect. An earlier node in this very
                // rank order hands control to user code, which may run a
                // LATER node (a nested `flush()` from a derived body settles
                // the siblings; so does an in-body `SignalRuntime::flush`
                // reached through a payload hook). Re-running it off the stale
                // rank order would double-recompute it and spend cap budget it
                // does not owe.
                if !cell.dirty.get() {
                    continue;
                }
                // A quarantined derived may have been re-dirtied by an
                // earlier node in this very rank order. Clear the bit and
                // skip: it is not runnable again in this flush.
                if runaway_is_quarantined(comp) {
                    cell.dirty.clear();
                    continue;
                }
                let runs = g.charge_run(comp).unwrap_or(0);
                let Some(cell) = g.computations.get_mut(comp) else {
                    continue;
                };
                if runs > FLUSH_ITER_CAP {
                    // QUARANTINE, do not abandon (wave-4 scheduling W3 /
                    // release-divergence W1). `cell.dirty = false` used to be
                    // the line BELOW this early `return` — jumping over it is
                    // what left `has_pending()` true forever and made the
                    // host re-run the identical trip on every subsequent
                    // frame. Everything else in the round still runs.
                    cell.dirty.clear();
                    runaway_quarantine(comp);
                    if first_offender.is_none() {
                        *first_offender = Some(comp);
                    }
                    continue;
                }
                cell.dirty.clear();
            }
            run_computation(graph, comp);
        }
        // Drain any signals written by the derived recomputes.
        let new_dirty: Vec<SignalKey> = {
            let mut g = graph.borrow_mut();
            std::mem::take(&mut g.dirty_signals)
        };
        // P4.14.3 counts: re-drained signals (rounds 2+) count too —
        // exactly the multi-round work that is invisible at flush entry
        // (why the counts cannot be at-entry span fields).
        counts.n_signals += new_dirty.len() as u64;
        {
            let mut g = graph.borrow_mut();
            for sig in &new_dirty {
                if let Some(cell) = g.signals.get_mut(*sig) {
                    counts.n_subscribers += cell.subscribers.len() as u64;
                    cell.dirty = false;
                }
            }
        }
        // Loop again to pick up newly-marked derived comps.
    }
}

/// The **derived rank set** for one [`settle_deriveds`] pass: every currently
/// dirty derived, plus every derived transitively downstream of one over the
/// RECORDED edges.
///
/// # Why the closure and not the dirty set
///
/// A dirty bit is set by [`Graph::enqueue_write`] when a producer's output is
/// written, so in a chain `d1 → d2 → … → dL` only `d1` is dirty when the
/// source is written: `d2` becomes dirty only once `d1` has actually run.
/// Ranking the dirty SET therefore cannot order the chain at all — the
/// wavefront advanced one link per pass. Each link still ran once, so the
/// per-link meter stayed at 1; but a node reading MORE than one link (a
/// summary over a pipeline, an "is this valid" flag, a status line) was
/// re-dirtied as the wavefront swept past and re-ran roughly every second
/// pass, so ITS meter grew with the chain length. At 17 links it reached 9,
/// blew [`FLUSH_ITER_CAP`], and a graph with no cycle and not a single effect
/// in it was reported as a cycle. Sixteen links converged. That cliff is a
/// property of the scheduler, not of the application.
///
/// Closing the set downstream makes the rank complete, so the entire chain
/// (plus its summary, last) settles in ONE pass with every meter at 1. The
/// extra members are ranked, not run: the loop's live-state re-validation
/// skips any member that is not dirty when the topological order reaches it,
/// and a memo-suppressed producer therefore costs its consumers nothing but
/// their place in the sort.
///
/// # Cost
///
/// One BFS over the reachable derived subgraph per pass, with signal-visit
/// memoisation. It replaces up to L full passes, each of which paid an arena
/// scan of its own, so on the shape it exists for it is strictly cheaper; the
/// case it can lose on is a wide fan under a producer whose recompute turns
/// out to be memo-equal, where the sort ranks consumers that never run.
/// Kahn-rank `nodes` by their recorded producer→consumer edges, appending
/// whatever did not rank in collect order.
///
/// Edges join a producer to the consumers that read its output:
/// [`ComputationCell::output`] (computation → its output signal) matched
/// against [`ComputationCell::deps`] (computation → input signal); the
/// signal-side [`SignalCell::subscribers`] list is the same edge set viewed
/// from the signal. Self-edges (a derived reading its own output) impose no
/// rank constraint — they are the dynamic-self-cycle route, classified by the
/// `iter_count` meter, not by the sort.
///
/// The `bool` is `true` when every node ranked. `false` means: No valid rank
/// over the remainder ⇒ a genuine derived-only cycle among the dirty nodes.
/// That is deliberately NOT a sort-time panic — the returned schedule is what
/// DID rank, then we append the unsortable remainder in collect order and let
/// the per-computation `iter_count` metering classify it, so the cycle-report
/// shape (named computation + re-run depth) is that of a plain
/// fixed-point iteration.
fn rank_pass(g: &Graph, nodes: &[ComputationKey]) -> (Vec<ComputationKey>, bool) {
    let n = nodes.len();
    // Output signal → subgraph index of its producer.
    let mut producer_of: std::collections::HashMap<SignalKey, usize> =
        std::collections::HashMap::with_capacity(n);
    for (i, &comp) in nodes.iter().enumerate() {
        if let Some(cell) = g.computations.get(comp) {
            if let Some(out) = cell.output {
                producer_of.insert(out, i);
            }
        }
    }
    let mut edges: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut indegree: Vec<usize> = vec![0; n];
    for (i, &comp) in nodes.iter().enumerate() {
        if let Some(cell) = g.computations.get(comp) {
            for dep in &cell.deps {
                if let Some(&p) = producer_of.get(dep) {
                    if p != i {
                        edges[p].push(i);
                        indegree[i] += 1;
                    }
                }
            }
        }
    }
    let mut ready: std::collections::VecDeque<usize> =
        (0..n).filter(|&i| indegree[i] == 0).collect();
    let mut order: Vec<usize> = Vec::with_capacity(n);
    while let Some(i) = ready.pop_front() {
        order.push(i);
        for &j in &edges[i] {
            indegree[j] -= 1;
            if indegree[j] == 0 {
                ready.push_back(j);
            }
        }
    }
    let sortable = order.len() == n;
    if !sortable {
        let mut placed = vec![false; n];
        for &i in &order {
            placed[i] = true;
        }
        order.extend((0..n).filter(|&i| !placed[i]));
    }
    (order.into_iter().map(|i| nodes[i]).collect(), sortable)
}

/// [`rank_pass`] restricted to the sortable case — `None` when the recorded
/// edges over `nodes` admit no topological order.
fn kahn_rank(g: &Graph, nodes: &[ComputationKey]) -> Option<Vec<ComputationKey>> {
    let (order, sortable) = rank_pass(g, nodes);
    sortable.then_some(order)
}

/// [`rank_pass`]'s schedule regardless of sortability — the historical
/// unsortable-set path.
fn collect_order_fallback(g: &Graph, nodes: &[ComputationKey]) -> Vec<ComputationKey> {
    rank_pass(g, nodes).0
}

/// Returns `(rank set, seed count)`. The first `seed_count` entries are the
/// currently-dirty deriveds — the SEEDS, which are what the pass would have
/// ranked before the closure existed and what [`settle_deriveds`] falls back
/// to when the closure does not sort.
fn dirty_derived_closure(graph: &SharedGraph) -> (Vec<ComputationKey>, usize) {
    let mut g = graph.borrow_mut();
    let dirty = g.dirty_computations();
    let g = &*g;
    let mut set: Vec<ComputationKey> = Vec::new();
    let mut seen: std::collections::HashSet<ComputationKey> = std::collections::HashSet::new();
    let mut seen_signals: std::collections::HashSet<SignalKey> = std::collections::HashSet::new();
    let mut frontier: std::collections::VecDeque<SignalKey> = std::collections::VecDeque::new();

    for k in dirty {
        let Some(cell) = g.computations.get(k) else {
            continue;
        };
        if matches!(cell.kind, ComputationKind::Derived) && seen.insert(k) {
            set.push(k);
            if let Some(out) = cell.output {
                if seen_signals.insert(out) {
                    frontier.push_back(out);
                }
            }
        }
    }
    let seed_count = set.len();
    if set.is_empty() {
        return (set, 0);
    }
    while let Some(sig) = frontier.pop_front() {
        let Some(cell) = g.signals.get(sig) else {
            continue;
        };
        for consumer in cell.subscribers.iter() {
            let Some(comp) = g.computations.get(*consumer) else {
                continue;
            };
            if !matches!(comp.kind, ComputationKind::Derived) {
                continue;
            }
            if !seen.insert(*consumer) {
                continue;
            }
            set.push(*consumer);
            if let Some(out) = comp.output {
                if seen_signals.insert(out) {
                    frontier.push_back(out);
                }
            }
        }
    }
    (set, seed_count)
}

/// Whether this computation has a dirty derived ancestor over recorded edges.
///
/// Walk upstream through each input signal's producer instead of scanning the
/// entire arena and expanding every dirty derived's consumers for every effect.
/// This is the reverse of the same reachability relation. Re-read live edges
/// and dirty flags on EVERY call: arbitrary user code runs between effects.
/// A newly discovered dependency mid-body retains the existing next-round
/// repair behavior; the contract is over previously recorded dependencies.
///
/// Cycles are bounded by visited computation keys. Ordinary source-only effects
/// allocate no traversal storage. No graph borrow crosses user code.
fn consumes_dirty_derived(graph: &SharedGraph, comp: ComputationKey) -> bool {
    let g = graph.borrow();
    let Some(cell) = g.computations.get(comp) else {
        return false;
    };
    // Source-only effects cannot consume any derived value. Asking the dirty
    // list first is cheaper than allocating an ancestor traversal
    // (especially when many effects share a deep, already-settled chain).
    if cell
        .deps
        .iter()
        .all(|dep| g.signals.get(*dep).is_none_or(|s| s.producer.is_none()))
    {
        return false;
    }
    if !g.any_dirty_computation(|c| c.output.is_some()) {
        return false;
    }
    let mut frontier = Vec::new();
    for dep in &cell.deps {
        if let Some(producer) = g.signals.get(*dep).and_then(|signal| signal.producer) {
            frontier.push(producer);
        }
    }
    // Most dependency paths are short. Keep their visited keys on the stack;
    // promote to a hash set for larger/cyclic graphs to retain a linear bound.
    let mut short_seen = [ComputationKey::null(); 16];
    let mut short_len = 0;
    let mut long_seen: Option<std::collections::HashSet<ComputationKey>> = None;
    while let Some(producer) = frontier.pop() {
        if let Some(seen) = &mut long_seen {
            if !seen.insert(producer) {
                continue;
            }
        } else {
            if short_seen[..short_len].contains(&producer) {
                continue;
            }
            if short_len < short_seen.len() {
                short_seen[short_len] = producer;
                short_len += 1;
            } else {
                let mut seen: std::collections::HashSet<_> = short_seen.into_iter().collect();
                seen.insert(producer);
                long_seen = Some(seen);
            }
        }
        let Some(cell) = g.computations.get(producer) else {
            continue;
        };
        if cell.dirty.get() {
            return true;
        }
        for dep in &cell.deps {
            if let Some(parent) = g.signals.get(*dep).and_then(|signal| signal.producer) {
                frontier.push(parent);
            }
        }
    }
    false
}

/// Re-execute a computation: clear its previous dep set (unsubscribing
/// from each prior signal), push it onto the tracking stack, run the
/// closure (which re-records reads), and pop.
///
/// # Trace-span emission
///
/// Following the trace contract,
/// this site emits one of two named **spans** depending on the
/// computation kind, ENTERING immediately before the closure invocation
/// and EXITING after it returns (and after the tracking-stack pop):
///
/// - [`ComputationKind::Derived`] → `derived::recompute` span with
///   `comp_id` attribute (slotmap key as opaque `u64`).
/// - [`ComputationKind::Effect`] → `effect::run` span with `effect_id`
///   attribute.
///
/// These are spans, not `event!` one-shots: the EVENT kind would make them
/// structurally unreachable as Frame-Flame-Graph inner bars (the collector
/// ingests SpanEnter records only). As spans, a re-execution that runs
/// IN-TICK (during
/// `Runtime::flush_signals`, inside the live `frame` span) nests as an
/// inner bar under `frame`. A perf gate holds the spans to the
/// ~3ns no-subscriber budget. See the inline emit-site comment for
/// the cost rationale + ordering invariant.
///
/// Note: for `derived::recompute` the emitted field is the
/// computation's own slotmap key `comp_id` (a stable opaque identifier per
/// derived signal), not the output signal id. The output `SignalKey` is
/// stored on the cell ([`ComputationCell::output`] — the Kahn back-link),
/// so the emit site could name the output signal; the emitted field stays
/// `comp_id` because it is part of the trace event's shape, and
/// downstream tooling joins `comp_id` to the output `Signal<T>`
/// via the per-derived index.
pub(crate) fn run_computation(graph: &SharedGraph, comp: ComputationKey) {
    // Clear the previous dep set, capture the kind for the trace emit
    // (read out of the graph borrow before the borrow drops).
    let (kind, owner, prev_deps) = {
        let mut g = graph.borrow_mut();
        let prev_deps = std::mem::take(&mut g.computations[comp].deps);
        for sig in &prev_deps {
            if let Some(cell) = g.signals.get_mut(*sig) {
                cell.subscribers.remove(&comp);
            }
        }
        g.tracking_stack.push(comp);
        // N4 — PINNED SCOPE RESOLUTION. Push the computation's
        // REGISTRATION-TIME owning scope for the duration of the run, so a
        // `Signal::new` / `derived` / `effect` minted inside the body resolves
        // to the SAME owner on every run.
        //
        // Without this push the mint site read the live `scope_stack`, which is
        // the caller's scope during the registration run but EMPTY inside
        // `flush_graph` — so the identical source line homed its mint in the
        // caller's scope the first time and in the never-disposed DEFAULT scope
        // on every flush-driven re-run. Ownership decided by which run happened
        // to execute the line, and the flush-run copies escaped their logical
        // owner's teardown permanently (the BUG #06 leak class). Pinning the
        // owner here makes it DETERMINISTIC — and that is the whole of what it
        // buys.
        //
        // It does NOT make the mint "reachable by the sweep", which is what
        // this comment used to claim and what adversarial wave 5 (W5-DU)
        // refuted. The pinned owner can itself be DEAD by the time this runs:
        // a `derived` deliberately outlives its registering scope (the F-B skip
        // in `SignalScope::drop`), and an effect may drop the scope that owns
        // it from inside its own body and keep running. The scope pushed here
        // is then a key that no longer resolves, and
        // `enrol_computation_in_scope` returns `false` — which is precisely why
        // that function reports the miss instead of swallowing it, and why
        // `EffectHandle::into_scope` refuses to hand sole ownership to a scope
        // that cannot take it. Determinism is the property; sweep-reachability
        // is conditional on the pinned owner still being alive.
        //
        // An explicit `SignalScope::run` nested INSIDE the body still wins: it
        // pushes on top of this key, and `Graph::current_scope` reads the stack
        // top. Popping is the `PopOnDrop` guard's job below, so an unwind out of
        // the body cannot strand the entry.
        let owner = g.computations[comp].scope;
        g.scope_stack.push(owner);
        let kind = match g.computations[comp].kind {
            ComputationKind::Derived => ComputationKindCopy::Derived,
            ComputationKind::Effect => ComputationKindCopy::Effect,
        };
        (kind, owner, prev_deps)
    };

    // RAII guard so `tracking_stack.pop()` + the N4 `scope_stack.pop()` fire on
    // EVERY exit path, including a panic-unwind out of `f()` below. Mirrors the
    // crate's own `scope.rs` `Pop` (scope.rs:59-68) and
    // `runtime.rs` `WidgetTrackingGuard` (runtime.rs:770-784). Without
    // this, a panic in `f()` orphans `comp` on `tracking_stack`, and a
    // later bare `Signal::get` mis-subscribes a fresh signal to the dead
    // comp (record_read, graph.rs:201-209), re-running it next flush.
    //
    // **W4-S4 — the DEP SET rides the same guard.** The take-and-unsubscribe
    // above destroys the computation's subscriptions on the ASSUMPTION that the
    // closure's reads re-record them. A panic mid-body falsifies that
    // assumption: only the prefix the closure reached is re-recorded, the
    // unwind escapes `flush_graph`, and the computation is left registered,
    // reachable and subscribed to a PREFIX of its dependencies — permanently
    // deaf to the rest, with `has_pending()` reporting the graph settled and no
    // wake left to repair it. So the pre-run dep set is carried on the guard and
    // UNIONED back on the unwind path; the normal path disarms it via
    // [`PopOnDrop::keep_recorded_deps`] once `f()` has returned.
    //
    // Design (the two candidate semantics, and why this one):
    //
    // * **Union-restore (chosen).** On unwind the deps are `old ∪ recorded so
    //   far`, restricted to cells that still exist. It is a SUPERSET of both
    //   candidate answers, so no edge that either the old or the partial run
    //   justified can be lost; the cost is bounded by one extra idempotent
    //   re-run of a computation that no longer reads that dep, after which the
    //   normal take-and-re-record prunes it. A plain replace-with-old would drop
    //   a dep the failing run had just GROWN (dynamic dep growth), so the union
    //   is strictly the safer direction.
    // * **Mark-dirty-for-retry (rejected).** Also setting `dirty = true` would
    //   re-run the body on the next flush. A panicking body is usually
    //   deterministic, so that converts one transient panic into a panic on
    //   EVERY subsequent flush — an unbreakable loop — and it contradicts the
    //   w7-17's policy: skip the failed callback for this delivery, finish
    //   healthy callbacks, then re-raise; the next flush remains usable. The run that was in flight when
    //   the panic happened is genuinely lost, but its loss is LOUD (the panic
    //   propagates to the host); the silent, permanent amputation of the dep set
    //   is the defect, and restoring the edges is exactly what removes it.
    struct PopOnDrop<'a> {
        graph: &'a SharedGraph,
        comp: ComputationKey,
        owner: ScopeKey,
        /// For the panic-origin breadcrumb (see [`PanicOrigin`]).
        kind: PanicOriginKind,
        /// The pre-run dep set, restored on the unwind path only. `take`n to
        /// `None` by [`Self::keep_recorded_deps`] once `f()` returns normally.
        prev_deps: Option<Vec<SignalKey>>,
    }
    impl PopOnDrop<'_> {
        /// Disarm the dep-set restoration: `f()` returned normally, so the
        /// freshly-recorded dep set is the truth and the old one must go.
        fn keep_recorded_deps(&mut self) {
            self.prev_deps = None;
        }
    }
    impl Drop for PopOnDrop<'_> {
        fn drop(&mut self) {
            // Panic-origin breadcrumb (see [`PanicOrigin`]): BEFORE touching the
            // graph, so a host catching this unwind learns which computation it
            // was even if the repair below has nothing to do. Thread-local
            // `Cell`s only — nothing here can panic while panicking.
            if std::thread::panicking() {
                note_panicking_computation(computation_key_to_u64(self.comp), self.kind);
            }
            let mut g = self.graph.borrow_mut();
            let popped_scope = g.scope_stack.pop();
            debug_assert_eq!(popped_scope, Some(self.owner));
            let popped = g.tracking_stack.pop();
            debug_assert_eq!(popped, Some(self.comp));

            // Still armed ⇒ `f()` unwound. Union the pre-run deps back in and
            // re-establish the matching subscriber edges. A computation that
            // disposed itself mid-run (the D1 shape) is gone from the slotmap —
            // nothing to repair, and nothing may be pushed onto a live signal's
            // subscriber list for it.
            let Some(prev) = self.prev_deps.take() else {
                return;
            };
            let comp = self.comp;
            let restored: Vec<SignalKey> = {
                let Some(cell) = g.computations.get_mut(comp) else {
                    return;
                };
                for sig in prev {
                    // A dep whose cell was reclaimed since the run began can
                    // never wake anyone again; re-adding it would only leave a
                    // dangling key in `deps`.
                    if !cell.deps.contains(&sig) {
                        cell.deps.push(sig);
                    }
                }
                cell.deps.clone()
            };
            for sig in restored {
                match g.signals.get_mut(sig) {
                    Some(scell) => {
                        if !scell.subscribers.contains(&comp) {
                            scell.subscribers.push(comp);
                        }
                    }
                    // Dead cell: drop the edge from BOTH sides so `deps` never
                    // names a key the slotmap has retired.
                    None => {
                        if let Some(cell) = g.computations.get_mut(comp) {
                            cell.deps.retain(|d| *d != sig);
                        }
                    }
                }
            }
        }
    }
    let mut _pop = PopOnDrop {
        graph,
        comp,
        owner,
        kind: match kind {
            ComputationKindCopy::Derived => PanicOriginKind::Derived,
            ComputationKindCopy::Effect => PanicOriginKind::Effect,
        },
        prev_deps: Some(prev_deps),
    };

    // Clone the Rc so we can invoke the closure outside the graph
    // borrow (the closure itself takes the graph borrow when it
    // reads/writes signals).
    let f: Rc<dyn Fn() -> RecomputeOutcome> = {
        let g = graph.borrow();
        Rc::clone(&g.computations[comp].f)
    };

    // P4.4.3 (Step 1, Approach A): emit `derived::recompute` (Derived) or
    // `effect::run` (Effect) as a `span_enter!`/`span_exit!` PAIR wrapping
    // the closure invocation, instead of the pre-P4.4.3 `event!` one-shot.
    //
    // Why spans. ARCH §15.3 (Emit points)
    // declares BOTH `derived::recompute` and `effect::run` as **spans**;
    // the pre-P4.4.3 impl shipped them as `event!` — a producer-vs-spec
    // contract drift (locked finding F6). The Frame Flame Graph
    // (ARCH §15.5) renders "inner bars = widgets/signals/effects", but the
    // collector (`panes.rs` `FrameFlameGraph::collect`) ingests SpanEnter
    // records only, so an EVENT-form effect/derived was structurally
    // unreachable as an inner bar regardless of the parent it carried.
    // Emitting them as spans (a) closes the §15.3 drift and (b) makes them
    // flame-reachable with NO collector change for these two kinds (the
    // collector already ingests SpanEnter; `signal::set` stays an event —
    // §15.3 (Emit points) declares it one — and is reached via the collector's
    // synthetic-parenting path, P4.4.3 Step 2).
    //
    // Cost (U1 gate, Step 0). The conversion does not regress the §15.1
    // ~3ns/emit-when-no-subscriber budget on this foundational hot path:
    // both `event!` and the span pair short-circuit on the SAME
    // `is_active()` relaxed atomic load (no alloc, no parent-stack touch
    // when no subscriber is installed). The net-new no-subscriber gate
    // (`tests/p4_4_3_u1_perf_gate.rs`) measured both at ~0-2ns; the
    // subscriber-installed span-pair cost (~150ns, two dispatches) is
    // budgeted by §15.9 (Cost model, ~40µs/frame for the
    // DevTools-open path). Numbers recorded in
    // `docs/build/impl/p4-4-3-signal-effect-spans-collector-ingest.md`.
    //
    // Ordering. The span ENTERS before `f()` (replacing the event emit at
    // the same point, preserving the pre-card "emit before the closure
    // runs" intent above) so any nested signal writes / events / spans
    // emitted DURING `f()` attribute under this re-execution span — exactly
    // the §15.5 "inner bars = effects" nesting the flame graph wants. It
    // EXITS after `f()` returns AND after the tracking-stack pop, so the
    // span brackets the full re-execution.
    //
    // Field keys (`comp_id` / `effect_id`) are preserved verbatim — the
    // §15.3 key reconciliation (F9) is P4.4.5's plate, not this card's.
    //
    // P4.14.4 (`cached_hit`). The `derived::recompute` span's §15.3
    // `cached_hit` (bool) field cannot ride the `SpanEnter`: it is only
    // known AFTER `f()` runs (the closure's `write_derived_memoized`
    // write-back returns the hit/miss fact), and `span_exit!` carries no
    // fields (`Trace::SpanExit` = id + duration only; openapp-trace
    // lib.rs / trace.rs). So `cached_hit` rides a single companion event
    // `derived::recompute.cached_hit` emitted INSIDE the span — after
    // `f()` returns, before `span_exit!` — exactly the carriage
    // P4.14.3's `signal::flush.counts` uses (`span_enter!` pushed the
    // parent stack, so the event parents under THIS span). The event is
    // derived-only: effects return `RecomputeOutcome::NotApplicable` and
    // emit no companion (the field is `derived::recompute`-only, §15.3).
    let comp_u64 = computation_key_to_u64(comp);
    let recompute_span = match kind {
        ComputationKindCopy::Derived => openapp_trace::span_enter!(
            "derived::recompute",
            "comp_id" => comp_u64,
        ),
        ComputationKindCopy::Effect => openapp_trace::span_enter!(
            "effect::run",
            "effect_id" => comp_u64,
        ),
    };

    // Run the closure; it returns the memo hit/miss outcome (derived) or
    // `NotApplicable` (effect). The outcome is computed REGARDLESS of
    // whether a trace subscriber is installed (the closure runs either
    // way); only the companion-event EMIT below is `is_active()`-gated, so
    // the no-subscriber U1 budget is unchanged (P4.14.4).
    //
    // **W4-2 — the derived-body marker.** A `Derived` closure runs with
    // [`DERIVED_BODY_DEPTH`] raised, because for its whole duration the round
    // is HALF-APPLIED: this derived's own output is not written until the
    // closure returns (`write_derived_memoized` runs inside `f`'s tail, after
    // the user code). `SignalRuntime::flush` reads the marker and makes a
    // flush invoked from such a body a guarded no-op, so the effect phase can
    // never publish a torn generation — the pumping derived at N-1 beside its
    // siblings at N. The guard is RAII, so a panicking body cannot strand it.
    let outcome = {
        let _derived_body = match kind {
            ComputationKindCopy::Derived => Some(DerivedBodyGuard::enter()),
            ComputationKindCopy::Effect => None,
        };
        f()
    };
    // `f()` returned normally: the reads it just performed ARE the dep set, so
    // the pre-run copy the guard carries for the unwind path is now stale.
    _pop.keep_recorded_deps();

    // P4.14.4: emit the `cached_hit` companion event for the
    // `derived::recompute` span, INSIDE the span (parents under it) and
    // BEFORE `span_exit!`. `cached_hit == true` ⇔ the recompute produced
    // an equal value (memo hit; `write_derived_memoized` returned `false`
    // ⇒ `RecomputeOutcome::Unchanged`) ⇔ no downstream notification
    // (S4-G4). Effects (`NotApplicable`) emit nothing — the field is
    // `derived::recompute`-only. The `event!` macro is itself
    // `is_active()`-gated, so this is a single relaxed-atomic load +
    // branch when no subscriber is installed.
    match outcome {
        RecomputeOutcome::Changed => openapp_trace::event!(
            "derived::recompute.cached_hit",
            "cached_hit" => false,
        ),
        RecomputeOutcome::Unchanged => openapp_trace::event!(
            "derived::recompute.cached_hit",
            "cached_hit" => true,
        ),
        RecomputeOutcome::NotApplicable => {}
    }

    // The tracking stack is popped by `_pop` (the `PopOnDrop` RAII guard
    // above) at end of scope — on the normal path AFTER `span_exit!`
    // below, and on the panic-unwind path while unwinding through `f()`.
    // (No need to swap the closure back — cloning the `Rc` left the
    // cell's copy intact.)

    // Close the recompute span AFTER the tracking-stack pop so the span's
    // duration brackets the full re-execution (LIFO-correct w.r.t. any
    // nested spans `f()` opened — those have already exited).
    openapp_trace::span_exit!(recompute_span);
}

/// RAII **untracked barrier** on [`Graph::tracking_stack`].
///
/// While the guard is alive, [`Graph::record_read`] files nothing: reads
/// performed by the guarded code belong to no computation. Nested
/// [`run_computation`] calls are unaffected — they push their OWN key on top of
/// the barrier, so a `derived` / `effect` registered inside guarded code still
/// tracks its own body correctly. That is why this is a stack barrier and not a
/// global "untracked" flag.
///
/// **Why it exists.** [`crate::derived`]'s registration evaluates the caller's
/// closure once for the initial value BEFORE the computation exists, described
/// in-source as running "outside the tracking context". It was outside the NEW
/// computation's context but not outside the CALLER's: minted inside a running
/// derived/effect body, every read that first evaluation performed was recorded
/// as a dependency of the PARENT. The parent then re-ran on every write to the
/// inner derived's SOURCES — subscribed straight through the memo it had just
/// paid for, permanently, with no way for the caller to see the edge.
/// [`crate::effect`] never had the bug because its registration pass goes
/// through `run_computation`, which pushes the new computation first; this
/// guard gives `derived`'s value-capturing run the same isolation.
///
/// The barrier is the slotmap NULL key, which no live computation can equal
/// (`SlotMap::insert` never returns it), so `record_read`'s existing
/// "top names nothing live ⇒ record nothing" shape carries it exactly.
pub(crate) struct UntrackedGuard<'a> {
    graph: &'a SharedGraph,
}

impl<'a> UntrackedGuard<'a> {
    /// Suspend dependency attribution until the returned guard drops. RAII, so
    /// a panic out of the guarded code cannot strand the barrier.
    pub(crate) fn enter(graph: &'a SharedGraph) -> Self {
        graph
            .borrow_mut()
            .tracking_stack
            .push(ComputationKey::null());
        UntrackedGuard { graph }
    }
}

impl Drop for UntrackedGuard<'_> {
    fn drop(&mut self) {
        let popped = self.graph.borrow_mut().tracking_stack.pop();
        debug_assert_eq!(
            popped,
            Some(ComputationKey::null()),
            "openapp-signals: tracking-stack barrier underflow — an \
             `UntrackedGuard` popped an entry that is not its own barrier. The \
             push/pop discipline diverged (W4-4)."
        );
    }
}

/// Copy of [`ComputationKind`] used to carry the kind out of the
/// graph borrow so the trace-event emit can run after the borrow
/// drops without a re-borrow.
#[derive(Clone, Copy)]
enum ComputationKindCopy {
    Derived,
    Effect,
}

/// Convert a [`ComputationKey`] slotmap key to an opaque `u64` for
/// the `comp_id` / `effect_id` trace attribute.
///
/// Encodes via `slotmap::KeyData::as_ffi`; identical scheme to
/// [`crate::signal::signal_key_to_u64`]. Downstream consumers
/// disambiguate by event name (`derived::recompute` vs
/// `effect::run`).
pub(crate) fn computation_key_to_u64(key: ComputationKey) -> u64 {
    key.data().as_ffi()
}

/// Enrol `comp` in `scope`'s sweep list — the registration-side counterpart of
/// [`detach_computation_from_scope`] — and report **whether the scope was
/// there to take it**.
///
/// # Why this returns a `bool`
///
/// Both registration sites used to spell this inline as
/// `if let Some(sc) = g.scopes.get_mut(scope) { sc.computations.push(key) }`,
/// which is a NON-TOTAL write: the `None` arm — "the resolved owner does not
/// exist" — was reachable and had no handler, so the computation was left
/// registered in the graph and listed in NO scope's sweep list at all.
///
/// The arm is reachable because a running computation's pinned owner
/// ([`run_computation`]'s N4 push) can name a scope that is already gone: a
/// `derived` deliberately outlives its registering scope (the F-B skip in
/// `SignalScope::drop`), and an effect may drop the scope that owns it from
/// inside its own body and then keep running. There is no third answer here —
/// either the scope takes the computation or it cannot — so the outcome is
/// handed to the caller, which knows what its OWN kind's other owner is:
///
/// * `derived` — survivable. A derived is UNIT-owned by the handle
///   `derived()` returns (the graveyard retires both halves together), so an
///   un-enrolled derived is still fully reclaimable; the sweep entry is only
///   the orphan backstop.
/// * `effect` — the handle is then the SOLE owner, which is what makes
///   `EffectHandle::into_scope` (the guard-less [`crate::effect`]'s "give the
///   handle up" step) the point where the ownership question must be answered rather
///   than swallowed.
///
/// Caller must already hold the graph `borrow_mut`.
pub(crate) fn enrol_computation_in_scope(
    g: &mut Graph,
    scope: ScopeKey,
    comp: ComputationKey,
) -> bool {
    match g.scopes.get_mut(scope) {
        Some(sc) => {
            sc.computations.push(comp);
            true
        }
        None => false,
    }
}

/// Does `comp` still have a live owning [`crate::SignalScope`]?
///
/// `false` when the computation is gone, or when its pinned
/// [`ComputationCell::scope`] no longer resolves — the dead-owner state
/// W5-DU is about. Used by `EffectHandle::into_scope` to refuse to hand
/// sole ownership to a scope that cannot take it.
pub(crate) fn computation_owner_scope_is_live(graph: &SharedGraph, comp: ComputationKey) -> bool {
    let g = graph.borrow();
    match g.computations.get(comp) {
        Some(cell) => g.scopes.contains_key(cell.scope),
        None => false,
    }
}

/// Remove `comp` from `scope`'s [`ScopeCell::computations`] list.
///
/// The list is the sweep index `SignalScope::drop` walks; nothing else reads
/// it, so before this prune existed the vec was **push-only** and the
/// never-disposed default scope accumulated one permanent `ComputationKey` per
/// `derived`/`effect` ever registered outside an explicit scope — unbounded
/// growth in any program that churns default-scope computations (every
/// `derived()` at top level, every `root_effect`). Pruning at dispose keeps the
/// vec proportional to the LIVE computations in the scope.
///
/// `swap_remove` because the list is an unordered membership set — the sweep
/// iterates it in whatever order it finds, and every disposal step in that sweep
/// is order-independent (each entry is removed from the slotmap and retained-out
/// of its own deps' subscriber lists). The `position` scan is O(live entries in
/// this scope), which for an explicit per-widget/per-build scope is a handful;
/// the default scope is the only large one, and its entries are now bounded by
/// what is actually alive rather than by the program's whole allocation history.
///
/// A `scope` key that no longer resolves (a `derived` outliving its registering
/// scope — see [`ScopeCell::computations`]) is a clean no-op: the whole
/// [`ScopeCell`] went with the scope. This is the one member of the
/// [`ComputationCell::scope`] stale-key trio whose non-total-looking `if let
/// Some` IS total — there is nothing left to prune — which is why it, unlike
/// [`enrol_computation_in_scope`], does not report the miss.
///
/// Caller must already hold the graph `borrow_mut`.
pub(crate) fn detach_computation_from_scope(g: &mut Graph, comp: ComputationKey, scope: ScopeKey) {
    if let Some(sc) = g.scopes.get_mut(scope) {
        if let Some(pos) = sc.computations.iter().position(|k| *k == comp) {
            sc.computations.swap_remove(pos);
        }
    }
}

/// Dispose a computation: remove it from the slotmap, unsubscribe it
/// from every signal it currently depends on, and prune it from its owning
/// scope's sweep list. Used by [`crate::EffectHandle::drop`], by the graveyard
/// drain (a derived's producer half), and during scope teardown.
pub(crate) fn dispose_computation(graph: &SharedGraph, comp: ComputationKey) {
    // DROP-REENTRANCY: the removed `ComputationCell` carries the USER
    // CLOSURE, whose own `Drop` may re-enter the graph — an effect
    // closure that (transitively) owns a `SignalScope` / `EffectHandle`
    // / `Animated` chain (the NumberField §34 commit-engine shape)
    // runs `SignalScope::drop` → `graph().borrow()` when it is freed.
    // Dropping the cell INSIDE the live `borrow_mut` therefore panics
    // ("already mutably borrowed"). Move the cell OUT of the borrow
    // scope, release the borrow, THEN drop it. Pinned by
    // `tests/effect_dispose_drop_reentrancy.rs`.
    let removed = {
        let mut g = graph.borrow_mut();
        remove_computation_locked(&mut g, comp)
    };
    drop(removed);
}

/// The `borrow_mut`-holding half of [`dispose_computation`]: remove the cell
/// and scrub every edge that names it, returning the removed cell for the
/// caller to drop AFTER the borrow releases.
///
/// Split out so [`dispose_derived_pair`] can retire a derived's two halves
/// under ONE borrow. Every caller MUST drop the returned cell outside the
/// borrow — the user closure it carries may re-enter the graph.
pub(crate) fn remove_computation_locked(
    g: &mut Graph,
    comp: ComputationKey,
) -> Option<ComputationCell> {
    // C-10 leak sentinel, effect DISPOSAL half (D-09): an effect leaving the
    // graph leaves its registration site's live count. TLS-only; safe under
    // this borrow, like `note_signal_disposed`.
    #[cfg(debug_assertions)]
    crate::leak_sentinel::note_effect_disposed(comp);
    let cell = g.computations.remove(comp);
    if let Some(cell) = &cell {
        if let Some(output) = cell.output {
            if let Some(signal) = g.signals.get_mut(output) {
                if signal.producer == Some(comp) {
                    signal.producer = None;
                }
            }
        }
        for sig in &cell.deps {
            if let Some(scell) = g.signals.get_mut(*sig) {
                scell.subscribers.remove(&comp);
            }
        }
        // Prune the owning scope's sweep list — the list is push-only
        // otherwise, and its only reader is `SignalScope::drop`.
        detach_computation_from_scope(g, comp, cell.scope);
        // If this was a derived, we also want to drop its output signal
        // — but the output signal is conceptually owned by the same
        // scope as the derived's caller, so it lives or dies with the
        // scope. (Phase 1's tests register derived inside scopes that
        // are torn down at the end.)
    }
    cell
}

/// Dispose a SINGLE signal cell — the per-cell counterpart of
/// [`crate::SignalScope::drop`] (scope.rs) + [`dispose_computation`].
///
/// **V2:** the sole caller is the graveyard drain
/// ([`crate::signal::drain_graveyard`]), which reaches here once a cell's LAST
/// owning handle has dropped. (The deleted `Signal::new_disposable` /
/// `DisposableSignal` guard was V1's caller.) Note that "last handle dropped"
/// and "cell removed" are two distinct instants separated by the drain — which
/// is why the debug leak sentinel decrements at the TOKEN's `Drop` rather than
/// here: its count is meant to track reachability, not slotmap occupancy.
///
/// Scrubs ALL FOUR residue vectors — three of them are correctness bugs, not
/// just leaks, if missed:
///
/// 1. **The cell.** `g.signals.remove(key)`. The removed [`SignalCell`] is
///    STASHED and dropped only AFTER the graph borrow is released
///    (DROP-REENTRANCY: its `Rc<dyn Any>` payload / subscriber closures may
///    re-enter `graph().borrow()` — the same hazard `SignalScope::drop`
///    (scope.rs:130-139) and [`dispose_computation`] guard against).
/// 2. **Computation subscribers.** For each subscribing computation, retain-out
///    `key` from its `deps` and re-settle its `dirty` bit — never leave it
///    indexing the removed cell (would panic on the next flush), and never
///    CLEAR an already-set `dirty` while a LIVE dep survives (would
///    over-suppress a still-needed sibling recompute — permanently, since the
///    surviving deps' SIGNAL bits are already drained mid-flush and cannot be
///    reconstructed from). The one sound clear is "no live dep remains"; see
///    the comment at the loop for the full argument.
/// 3. **Widget reverse-edges.** SINGLE-SIGNAL scrub: remove THIS `key` from
///    each subscribing widget's `widget_to_signals[widget]` set. Deliberately
///    NOT `unregister_widget` (that evicts the LIVE widget from ALL its other
///    signals). Mirrors the retain shape at runtime.rs:557-576 for one key.
/// 4. **The dirty queue.** `g.dirty_signals.retain(|s| *s != key)`
///    (scope.rs:256) so `has_pending()` is false post-dispose.
///
/// `_scope` is the disposed cell's owning scope (the disposable anchor scope);
/// it is not needed for the DETACHED scrub (the anchor scope's `signals` vec is
/// permanently empty per Decision 2) and is accepted only for call-site
/// symmetry with the other disposal entry points.
pub(crate) fn dispose_signal_cell(graph: &SharedGraph, key: SignalKey, _scope: ScopeKey) {
    let removed: Option<SignalCell> = {
        let mut g = graph.borrow_mut();
        remove_signal_cell_locked(&mut g, key)
    };
    // DROP-REENTRANCY: the graph borrow is released — NOW the stashed cell's
    // `Rc<dyn Any>` payload can run arbitrary Drop code (which may re-borrow
    // the graph) safely.
    drop(removed);
}

/// Retire a [`crate::derived`]'s two halves — output cell AND recompute
/// computation — under ONE graph borrow (W4-WD-3).
///
/// The graveyard drain used to call [`dispose_signal_cell`] and then
/// [`dispose_computation`], each taking its own borrow and each dropping its
/// stash in between. The removed PAYLOAD's `Drop` runs in that gap, outside any
/// borrow, and is arbitrary user code: a payload that pumps
/// [`crate::SignalRuntime::flush`] (a `SignalScope` / `EffectHandle` /
/// `Animated` chain, an animation tick, a teardown that settles the graph)
/// observed a state the `Grave` rustdoc says is unreachable — output cell
/// deleted, recompute still registered, still subscribed, still dirty from a
/// pending write — and the flush duly RAN it. The result was half-applied: the
/// closure's write to its own output was swallowed by
/// `write_derived_memoized`'s missing-cell skip while every other side effect
/// it performed landed on live app state, so a projection the app had already
/// destroyed could overwrite the state it was derived from, after the drop,
/// with no handle left to explain the write.
///
/// Removing both slotmap entries before releasing the borrow closes the window
/// by construction: there is no instant at which a live recompute points at a
/// dead output cell, so no re-entrant flush can find one to run. The two
/// stashes are then dropped in the SAME order the split path used (payload
/// first, closure second), outside the borrow, so the drop-reentrancy contract
/// both halves rely on is unchanged.
///
/// (Trade-off, deliberate: if the payload `Drop` panics, the closure stash is
/// now dropped while unwinding rather than skipped, so a SECOND panic from the
/// closure's own `Drop` aborts. That is Rust's double-panic rule, and it is the
/// price of never publishing a torn pair — the previous ordering "avoided" it
/// only by leaving the recompute alive, which is the defect.)
pub(crate) fn dispose_derived_pair(graph: &SharedGraph, key: SignalKey, comp: ComputationKey) {
    let (removed_cell, removed_comp) = {
        let mut g = graph.borrow_mut();
        let cell = remove_signal_cell_locked(&mut g, key);
        let comp_cell = remove_computation_locked(&mut g, comp);
        (cell, comp_cell)
    };
    // Borrow released: NOW arbitrary user `Drop` code may run and re-enter.
    drop(removed_cell);
    drop(removed_comp);
}

/// The `borrow_mut`-holding half of [`dispose_signal_cell`]: perform all four
/// scrubs and return the removed cell for the caller to drop AFTER the borrow
/// releases. See [`dispose_signal_cell`] for the step-by-step contract.
///
/// Split out so [`dispose_derived_pair`] can retire a derived's two halves
/// under ONE borrow. Every caller MUST drop the returned cell outside the
/// borrow — the payload it carries may re-enter the graph.
fn remove_signal_cell_locked(g: &mut Graph, key: SignalKey) -> Option<SignalCell> {
    g.observers.remove_source(key);
    // C-10 leak sentinel, DISPOSAL half (W5-BH-5): this is the crate's single
    // arena-removal point, so it is where a cell leaves the graveyard backlog
    // the sentinel put it on at last-handle drop. TLS-only; safe under this
    // borrow, exactly like the reclaim half is safe inside `SignalToken::drop`.
    #[cfg(debug_assertions)]
    crate::leak_sentinel::note_signal_disposed(key);
    {
        // (1) Remove the cell (payload dropped after the borrow, by the caller).
        let removed_cell = g.signals.remove(key);
        if let Some(cell) = &removed_cell {
            // Tombstone the mint site (bounded ring) so a later
            // use-after-reclaim read can still name the `Signal::new(...)`
            // line that minted this cell — see [`Graph::reclaimed_sites`].
            // This is the single arena-removal point (the sentinel comment
            // above), so every reclaim passes here exactly once.
            if g.reclaimed_sites.len() == RECLAIMED_MINT_SITE_CAP {
                g.reclaimed_sites.pop_front();
            }
            g.reclaimed_sites.push_back((key, cell.site));
            // (2) Computation subscribers: retain-out `key`, then re-settle the
            // subscriber's `dirty` bit. Borrow-split: read the surviving deps'
            // dirty flags from `g.signals` (the removed `key` cell is already
            // gone, so it can't be re-read), which would alias the
            // `g.computations.get_mut` borrow — snapshot the deps first, drop
            // that borrow, compute, then re-borrow to write.
            //
            // THE CLEAR IS THE HAZARD. The inherited SD-3 shape ASSIGNED
            // `still_dirty` unconditionally, i.e. it CLEARED an owed run
            // whenever no surviving dep's SIGNAL bit happened to be set. That
            // reconstruction is unsound because `ComputationCell::dirty` and
            // `SignalCell::dirty` are not the same fact at the same time:
            // `Graph::enqueue_write` sets both, but `flush_graph` phase (2b)
            // clears every drained SIGNAL bit at the top of a round while the
            // COMP bits deliberately stay set — they are exactly what the
            // dirty-derived collection and the effect phase later snapshot to
            // decide who runs. A reclaim landing between those two points (a
            // graveyard drain inside a derived recompute, phase (2c)) therefore
            // reads EVERY surviving dep as clean and writes `false` over a
            // `true` that a LIVE dep legitimately set. The loss is silent and
            // permanent — the subscriber never runs again, and `has_pending()`
            // reports `false`, so no host wake repairs it.
            //
            // So the bit may only be cleared on a predicate this function can
            // actually PROVE from what it holds. Signal bits prove nothing
            // (they are round-scoped); the surviving dep SET does: if no live
            // dep remains, then trivially no live dep owes this computation a
            // run, and holding `dirty` would just keep the runtime awake for a
            // write nobody can observe. That is the sound clear, and the only
            // one — hence `has_live_dep && (already_dirty || still_dirty)`.
            //
            // The V1 worry the blanket clear was written for — a subscriber
            // dirtied ONLY by the removed dep re-running against a dead cell —
            // does not survive V2, so keeping the bit in the live-dep case is
            // safe: the `deps.retain` directly above already dropped the dead
            // dep, and under V2 a cell is removed only once its LAST owning
            // handle dropped, so the closure cannot reach it by a strong handle
            // either (`WeakSignal::upgrade` reads `None`). The re-run therefore
            // reads survivors only; it costs at most ONE idempotent extra run,
            // where the clear costs a required one. Take the cheap direction.
            //
            // **THE `has_live_dep &&` CONJUNCT IS THE RECLAIM-FREEZE, AND IT IS
            // OWNER-ADJUDICATED. DO NOT SET THE BIT UNCONDITIONALLY HERE.**
            //
            // Wave 6 filed W6-PT-2 against this block asking for the opposite:
            // a body reading through `WeakSignal::upgrade` whose target is
            // reclaimed WOULD evaluate to a different value (the `unwrap_or`
            // sentinel), so — the finding argued — losing a dep is a change of
            // inputs and the subscriber must re-run once and converge. That was
            // implemented, measured and reverted, and left OPEN as a doctrine
            // question. The owner has since RULED, for the incumbent semantics:
            //
            //   A reclaimed tracked dependency FREEZES its subscriber at the
            //   last value the subscriber COMPUTED. The freeze is FINAL — the
            //   body is never entered again on account of the disposal, no
            //   `unwrap_or` fallback is ever published, and a recompute the
            //   disposal interrupts is CANCELLED rather than resurrected.
            //
            // THE RATIONALE, recorded so the next reader does not re-litigate:
            //
            //  * **A dead dep can no longer diverge.** The inputs did not change
            //    to a new value; they ceased to exist. The cell is gone, its
            //    last value is the last it will ever have, and the cached output
            //    is the honest final function of the inputs as they last stood —
            //    nothing can make it stale again. A re-run would replace that
            //    truthful final answer with a FABRICATED one: the body's "not
            //    there yet" error branch, promoted to a value the graph
            //    publishes and every downstream subscriber then reacts to.
            //  * **A re-run would execute USER CODE IN A TEARDOWN WINDOW.** This
            //    function runs under the graph borrow inside a graveyard drain,
            //    and a drain is reachable from the middle of a flush (phase
            //    (2c)) and from a payload's `Drop`. Setting the bit schedules an
            //    arbitrary user closure against a graph that is mid-reclaim —
            //    exactly the re-entrancy surface the D1-D4 lifetime discipline
            //    closed. The freeze keeps the reclaim pure bookkeeping.
            //  * **It is deterministic.** Freeze has one outcome regardless of
            //    how many deps died, in what order, and whether the drain ran
            //    inside or outside a flush. The re-run's outcome depends on all
            //    three.
            //
            // The corpus states the same contract in four places, all GREEN:
            // `adv_v2_derived_effect_ownership.rs::a2_middle_derived_cell_reclaimed_downstream_freezes_at_last_value`
            // ("pin the defined downstream behavior", with an explicit
            // assertion that the sentinel is never observed),
            // `adv_v2_graveyard_droporder.rs::g03_orphaned_subscriber_recompute_is_cancelled_not_resurrected`
            // ("cancelled, not resurrected"),
            // `adv_break_v2_wave6_proptest_verify.rs::v9` (which registered the
            // conflict in advance), and — since the ruling — the re-baselined
            // W6-PT-2 witness itself:
            // `adv_break_v2_wave6_proptest.rs::w2_reclaiming_a_tracked_dep_freezes_its_subscriber_finally_and_never_reruns_it`
            // plus its generated property arm, which check the frozen value, the
            // subscriber body's own re-entry counter, both `has_pending()`
            // quiescence points and the cancelled interrupted recompute. Change
            // this conjunct and all of them go red together, by design.
            //
            // The developer-facing half of the ruling is documented, not merely
            // enforced: `derived`'s rustdoc and `Signal::downgrade` /
            // `WeakSignal` now carry the freeze contract, because they are what
            // recommend the `WeakReadSignal`-reading body that reaches it.
            for comp_key in cell.subscribers.iter() {
                let remaining_deps = if let Some(comp) = g.computations.get_mut(*comp_key) {
                    comp.deps.retain(|s| *s != key);
                    comp.deps.clone()
                } else {
                    continue;
                };
                // Live = the dep key still resolves to a cell. A dep whose cell
                // was reclaimed in an earlier drain can linger here only if the
                // deps/subscribers edge pair ever went asymmetric; treating it
                // as dead is the conservative reading either way.
                let has_live_dep = remaining_deps.iter().any(|d| g.signals.contains_key(*d));
                let still_dirty = remaining_deps
                    .iter()
                    .any(|d| g.signals.get(*d).is_some_and(|c| c.dirty));
                if !has_live_dep {
                    if let Some(comp) = g.computations.get_mut(*comp_key) {
                        comp.dirty.clear();
                    }
                } else if still_dirty {
                    g.mark_computation_dirty(*comp_key);
                }
            }
            // (3) Widget reverse-edges: SINGLE-SIGNAL scrub — remove ONLY this
            // `key` from each subscribing widget's edge set. NOT
            // `unregister_widget` (that would wholesale-evict the widget).
            for widget_key in &cell.widget_subscribers {
                if let Some(edges) = g.widget_to_signals.get_mut(widget_key) {
                    edges.retain(|(s, _tag)| *s != key);
                }
            }
        }
        // (4) Scrub the dirty queue of the now-removed key.
        g.dirty_signals.retain(|s| *s != key);
        removed_cell
    }
}

/// Where `comp` was registered in the developer's source, formatted
/// `file:line:col`, or a bounded stand-in when the key no longer resolves.
/// Used by the cycle / runaway reports so they name something actionable — see
/// [`ComputationCell::site`].
pub(crate) fn site_of(graph: &SharedGraph, comp: ComputationKey) -> String {
    graph
        .borrow()
        .computations
        .get(comp)
        .map(|c| format!("{}:{}:{}", c.site.file(), c.site.line(), c.site.column()))
        .unwrap_or_else(|| "<already disposed>".to_string())
}

/// Take an `iter_count` snapshot of a computation, so the cycle report can name
/// the node's actual re-run depth.
///
/// **No longer `#[cfg(debug_assertions)]`** (W4-RD-2): the release arm used to
/// report the same opaque key MINUS the depth, precisely because this accessor
/// was debug-only — making the shipped diagnostic strictly weaker than the one
/// the developer already had a panic for. Both profiles carry the depth now.
pub(crate) fn iter_count_of(graph: &SharedGraph, comp: ComputationKey) -> u32 {
    graph
        .borrow()
        .computations
        .get(comp)
        .map(|c| c.iter_count.get())
        .unwrap_or(0)
}

#[cfg(test)]
#[test]
/// Contaminate, reset and observe this owner's actual registered state.
fn w606_registered_drain_slot_restores_actual_values() {
    openapp_test_worker::on_main(|| {
        let mut registry = openapp_test_worker::reset_registry::Registry::new();

        DRAIN_STATS_ACCUM.with(|c| c.set((17, 19)));
        openapp_test_worker::reset_registry::declare(&mut registry, crate::__test_resets())
            .unwrap();
        registry
            .reset_selected(&["openapp_signals::runtime::drain_stats"])
            .unwrap();
        assert_eq!(drain_stats(), (0, 0));
    });
}

/// Retire only dirty work with no remaining observer, computation, or widget consumer.
pub(crate) fn retire_observer_sources(g: &mut Graph, sources: impl IntoIterator<Item = SignalKey>) {
    let completed: std::collections::HashSet<_> = sources
        .into_iter()
        .filter(|s| {
            !g.observers.signal_pending(*s)
                && g.signals.get(*s).is_some_and(|cell| {
                    cell.subscribers.is_empty() && cell.widget_subscribers.is_empty()
                })
        })
        .collect();
    for signal in &completed {
        if let Some(cell) = g.signals.get_mut(*signal) {
            cell.dirty = false;
        }
    }
    g.dirty_signals.retain(|s| !completed.contains(s));
}

/// Reverse ancestry must agree with forward dirty-consumer reachability after
/// dependency changes, including fans, joins and mixed dirty ancestor sets.
#[cfg(test)]
#[test]
fn effect_ancestry_matches_forward_reachability() {
    openapp_test_worker::on_main(|| {
        use crate::{derived, guarded_root_effect, Signal, SignalRuntime};
        let branch = Signal::new(false);
        let source = Signal::new(1_u64);
        let mut values = vec![source.read_only()];
        for i in 0..280 {
            let a = if i < 40 {
                values.last().unwrap().clone()
            } else {
                values[(i * 7) % values.len()].clone()
            };
            let b = values[(i * 11 + 3) % values.len()].clone();
            let branch = branch.clone();
            values.push(derived(
                move || if branch.get() { a.get() } else { b.get() },
            ));
        }
        let _effects: Vec<_> = (0..40)
            .map(|i| {
                let a = values[i * 7].clone();
                let b = values[(i * 3 + 2) % values.len()].clone();
                guarded_root_effect(move || {
                    let _ = (a.get(), b.get());
                })
            })
            .collect();
        let graph = crate::runtime::with_runtime(|rt| rt.graph().clone());
        for choice in [false, true] {
            branch.set(choice);
            SignalRuntime::flush();
            let mut random = 13_u64;
            for _ in 0..40 {
                let (expected, effects) = {
                    let mut g = graph.borrow_mut();
                    let keys: Vec<_> = g.computations.keys().collect();
                    for key in keys {
                        random = random.wrapping_mul(6364136223846793005).wrapping_add(1);
                        if g.computations[key].output.is_some() && (random >> 32) % 11 == 0 {
                            g.mark_computation_dirty(key);
                        } else {
                            g.computations[key].dirty.clear();
                        }
                    }
                    // The dirty list is the arena's dirty cells, in its order.
                    let scanned: Vec<_> = g
                        .computations
                        .iter()
                        .filter(|(_, cell)| cell.dirty.get())
                        .map(|(key, _)| key)
                        .collect();
                    assert_eq!(g.dirty_computations(), scanned);
                    // Independent reference: the previous forward algorithm.
                    let mut frontier: Vec<_> = g
                        .computations
                        .iter()
                        .filter(|(_, cell)| cell.dirty.get())
                        .filter_map(|(_, cell)| cell.output)
                        .collect();
                    let mut seen_signals = std::collections::HashSet::new();
                    let mut expected = std::collections::HashSet::new();
                    while let Some(signal) = frontier.pop() {
                        if !seen_signals.insert(signal) {
                            continue;
                        }
                        if let Some(cell) = g.signals.get(signal) {
                            for &consumer in cell.subscribers.iter() {
                                if expected.insert(consumer) {
                                    if let Some(out) =
                                        g.computations.get(consumer).and_then(|c| c.output)
                                    {
                                        frontier.push(out);
                                    }
                                }
                            }
                        }
                    }
                    let effects: Vec<_> = g
                        .computations
                        .iter()
                        .filter(|(_, cell)| matches!(cell.kind, ComputationKind::Effect))
                        .map(|(key, _)| key)
                        .collect();
                    (expected, effects)
                };
                for effect in effects {
                    assert_eq!(
                        consumes_dirty_derived(&graph, effect),
                        expected.contains(&effect)
                    );
                }
            }
            for (_, cell) in graph.borrow_mut().computations.iter_mut() {
                cell.dirty.clear();
            }
        }
    });
}

/// One write costs the same to flush, and to ask about, whether the graph
/// holds a hundred idle computations or fifty thousand.
#[cfg(test)]
#[test]
fn a_flush_costs_what_changed_not_what_exists() {
    openapp_test_worker::on_main(|| {
        use crate::{derived, guarded_root_effect, Signal, SignalRuntime};
        /// The fastest of many rounds of: write, ask what is pending, flush.
        fn fastest_round(idle: usize) -> std::time::Duration {
            let sources: Vec<_> = (0..idle).map(|i| Signal::new(i as u64)).collect();
            let _idle: Vec<_> = sources
                .iter()
                .map(|source| {
                    let source = source.clone();
                    guarded_root_effect(move || {
                        let _ = source.get();
                    })
                })
                .collect();
            let written = Signal::new(0_u64);
            let doubled = derived({
                let written = written.clone();
                move || written.get() * 2
            });
            let seen = std::rc::Rc::new(std::cell::Cell::new(0_u64));
            let _reader = guarded_root_effect({
                let seen = seen.clone();
                move || seen.set(doubled.get())
            });
            SignalRuntime::flush();
            let mut fastest = std::time::Duration::MAX;
            for round in 1..=300_u64 {
                let started = std::time::Instant::now();
                written.set(round);
                assert!(SignalRuntime::has_pending_reactive_work());
                assert!(SignalRuntime::has_pending_derived());
                SignalRuntime::flush();
                assert!(!SignalRuntime::has_pending());
                fastest = fastest.min(started.elapsed());
                assert_eq!(seen.get(), round * 2);
            }
            fastest
        }
        let small = fastest_round(100);
        let large = fastest_round(50_000);
        // A flush that walks the arena is hundreds of times slower here.
        assert!(
            large < small * 20 + std::time::Duration::from_micros(50),
            "a round took {large:?} beside 50,000 idle computations and {small:?} beside 100"
        );
    });
}
