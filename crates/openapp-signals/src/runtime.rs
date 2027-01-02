//! [`SignalRuntime`] — the thread-local reactive runtime.
//!
//! The runtime owns the slotmap arena (signals + scopes + computations),
//! the dirty queue, the tracking-stack used by reads to identify the
//! active computation, and the scope stack used by writes to identify the
//! owning scope.
//!
//! The runtime is main-thread-only. Two layers of enforcement:
//!
//! 1. **Compile-time:** [`crate::Signal<T>`] embeds
//!    `PhantomData<*const T>` which makes it unconditionally `!Send`.
//!    Cross-thread sends fail to compile.
//! 2. **Runtime (debug builds only):** [`assert_main_thread`] uses an
//!    `OnceLock<ThreadId>` that captures the first calling thread; every
//!    subsequent public-API call asserts equality. This mirrors the
//!    pattern in `crates/openapp-trace/src/subscriber.rs`.

use std::cell::RefCell;
use std::marker::PhantomData;
use std::rc::Rc;

use openapp_geo::WidgetId;

use crate::field_tag::FieldTag;
use crate::graph::PanicOrigin;
use crate::graph::{
    flush_graph, FlushOutcome, Graph, GraphCell, ScopeCell, ScopeKey, SharedGraph, SignalKey,
    WidgetKey,
};
use crate::signal::SignalId;

#[derive(Clone)]
struct PendingWidgetDirty {
    key: WidgetKey,
    tag: FieldTag,
    revision: u64,
    source: Option<SignalKey>,
    source_value: Option<std::rc::Weak<dyn std::any::Any>>,
}

/// Exact named-owner PaintOnly work present before a paint transaction.
/// Fields are private; dropping this receipt acknowledges nothing.
#[doc(hidden)]
pub struct PaintDebtReceipt {
    owner: u64,
    revisions: std::collections::HashMap<WidgetId, u64>,
}
impl PaintDebtReceipt {
    /// Actual pending recipients, for runtime damage marking before callbacks.
    pub fn widgets(&self) -> impl Iterator<Item = WidgetId> + '_ {
        assert_main_thread();
        self.revisions.keys().copied()
    }
}

/// What the most recently completed outermost [`SignalRuntime::flush`] did.
///
/// Returned by [`SignalRuntime::last_flush_report`], which carries the full
/// argument for why this is a poll rather than a `flush()` return value. The
/// short form: `flush()` returns `()` and the release build's only other
/// signal is a `log::error!` into a sink most apps never install, so a
/// shipped app had no way at all to notice that its reactive graph was
/// melting.
///
/// A converged frame reports `rounds` of 1-3 and everything else zero /
/// `false`; [`Self::is_runaway`] is the one-call summary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FlushReport {
    /// Rounds the flush consumed. A round is one wavefront: the dirty derived
    /// subgraph settles, then every dirty effect runs once. Bounded by the
    /// per-flush round budget (64) — see
    /// [`Self::round_budget_exhausted`].
    pub rounds: u32,
    /// How many computations the per-computation re-run cap QUARANTINED
    /// during that flush. Non-zero means a genuine dynamic cycle, or an
    /// acyclic cascade that re-dirtied one computation more than the
    /// iteration cap (8) times — both count as runaway reactivity and are
    /// reported identically. Quarantining is local: the
    /// rest of the graph still converged, and the flush still left
    /// [`SignalRuntime::has_pending`] false.
    pub quarantined: u32,
    /// `true` when the flush stopped because it exhausted its round budget.
    /// This is strictly worse than a quarantine: the dirty work the flush had
    /// not reached was DROPPED (after being force-quiesced, so the wake gate
    /// cannot busy-spin), so that frame lost updates.
    pub round_budget_exhausted: bool,
    /// **Process-monotonic** count of outermost flushes that reported any
    /// runaway. This is the field a host should watch: unlike the per-flush
    /// fields above it cannot be missed by a poll that runs at its own
    /// cadence rather than after every single `flush()`.
    pub runaway_flushes: u64,
}

impl FlushReport {
    /// `true` when that flush did not converge cleanly — some computation was
    /// quarantined by the re-run cap, or the round budget was exhausted.
    #[must_use]
    pub fn is_runaway(&self) -> bool {
        self.quarantined > 0 || self.round_budget_exhausted
    }
}

/// Debug-mode contract check: the calling thread must match the thread
/// that first touched the runtime.
///
/// One [`std::sync::OnceLock<std::thread::ThreadId>`] is shared across
/// every public entry point on [`crate::Signal`], [`crate::derived`],
/// [`crate::effect`], [`crate::SignalScope`], and [`SignalRuntime`].
/// First call (whichever it is) captures its `ThreadId`; subsequent
/// calls assert equality before any graph mutation. In release builds
/// this expands to an empty inline function and is optimized away.
///
/// Mirrors `crates/openapp-trace/src/subscriber.rs:50–73` verbatim.
#[cfg(debug_assertions)]
pub(crate) fn assert_main_thread() {
    use std::sync::OnceLock;
    use std::thread::ThreadId;
    /// The affinity thread, captured process-globally by whichever thread
    /// touches the reactive API first. Every later caller is compared
    /// against it — that comparison IS the rule this function enforces.
    static MAIN: OnceLock<ThreadId> = OnceLock::new();
    let cur = std::thread::current().id();
    let main = *MAIN.get_or_init(|| cur);
    debug_assert_eq!(
        cur, main,
        "openapp-signals: Signal/derived/effect access must be \
         single-threaded (per ARCH §4.3 thread affinity); reached from \
         {cur:?} but runtime was first touched on {main:?}"
    );
}

/// Release-mode no-op stand-in for [`assert_main_thread`].
#[cfg(not(debug_assertions))]
#[inline(always)]
pub(crate) fn assert_main_thread() {}

/// **W5-FM-3 — how many FOREIGN [`SignalRuntime::flush_for`] calls a
/// pending-paint attribution may survive before it is evicted.**
///
/// The self-draining bound on [`PENDING_PAINT_OWNERS`]; see that item for the
/// full argument. Read this number as "frame drains served by some OTHER
/// window", not as frames: with `W` live windows each draining once per frame,
/// an unserviced mark survives roughly `PENDING_PAINT_OWNER_STRIKE_CAP / W`
/// frames. It is deliberately far larger than any wake latency a host can
/// exhibit (the event loop fans a redraw out on the very next iteration), so
/// the eviction can only ever reach a mark whose owner is not drawing at all —
/// while still being FINITE, which is the whole finding.
pub(crate) const PENDING_PAINT_OWNER_STRIKE_CAP: u32 = 256;

struct ReclaimOnExit;
impl Drop for ReclaimOnExit {
    fn drop(&mut self) {
        if std::thread::panicking() {
            // The drain runs arbitrary payload `Drop` code. On the
            // unwind path a panic escaping here would be a SECOND
            // panic while unwinding, i.e. `abort` — trading a leak for
            // a process kill. Contain it: the frame is already failing
            // and the surviving graves are simply reclaimed by the next
            // drain, which is exactly the pre-existing behaviour for
            // this path.
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                crate::signal::drain_graveyard,
            ));
        } else {
            crate::signal::drain_graveyard();
        }
    }
}

/// The thread-local reactive runtime.
///
/// Owns the slotmap arena of signals + scopes + computations, the dirty
/// queue, the current parent computation stack, and the scope stack.
/// Single-threaded: every public API on [`crate::Signal`],
/// [`crate::derived()`], [`crate::effect()`] panics in debug builds when
/// called from a thread other than the one that first touched the
/// runtime (the "main" thread).
///
/// Signals are `!Send` (enforced by
/// `PhantomData<*const T>` in [`crate::Signal`]). The runtime itself
/// lives behind a `thread_local!` so cross-thread access is structurally
/// impossible — the internal `assert_main_thread` check is
/// belt-and-braces, mirroring the pattern in
/// `crates/openapp-trace/src/subscriber.rs`.
pub struct SignalRuntime {
    pub(crate) graph: SharedGraph,
    /// Lazily-allocated thread-local default scope used by
    /// [`crate::Signal::new`] (and [`crate::derived`]) when called
    /// outside any [`crate::SignalScope::run`] context.
    ///
    /// The default scope is allocated on first
    /// use and reused for every subsequent default-scope construction
    /// on this thread. The default scope is **never disposed** — it
    /// lives for the thread's lifetime (process-end on the main
    /// thread). The `SignalScope` value backing it is intentionally
    /// not stored; we keep only the `ScopeKey` so a `Drop` cannot fire.
    pub(crate) default_scope: RefCell<Option<ScopeKey>>,
}

impl SignalRuntime {
    /// An empty runtime: a fresh [`Graph`] and no default scope yet. The
    /// default scope is minted lazily on first use, so a thread that never
    /// touches the reactive API pays for nothing.
    pub(crate) fn new() -> Self {
        Self {
            graph: Rc::new(GraphCell::new(Graph::new())),
            default_scope: RefCell::new(None),
        }
    }

    /// Crate-internal accessor: returns a clone of the [`Rc`] handle to
    /// the inner [`Graph`]. Cheap — bumps the refcount.
    pub(crate) fn graph_handle(&self) -> SharedGraph {
        Rc::clone(&self.graph)
    }

    /// Crate-internal accessor: borrow the graph for inline use. Calls
    /// borrow on the underlying `RefCell`.
    pub(crate) fn graph(&self) -> &SharedGraph {
        &self.graph
    }

    /// Returns the lazily-allocated thread-local default scope key,
    /// allocating it if this is the first call.
    ///
    /// **Auto-scope mechanism.** Used by
    /// [`crate::Signal::new`] and [`crate::derived`] when called
    /// outside any [`crate::SignalScope::run`] context. The default
    /// scope is never disposed: it lives for the thread's lifetime,
    /// holding any signals constructed in it for as long as the
    /// thread runs. See [`crate::scope::current_or_default_scope_key`]
    /// for the unified resolution helper.
    pub(crate) fn default_scope(&self) -> ScopeKey {
        if let Some(k) = *self.default_scope.borrow() {
            return k;
        }
        let mut g = self.graph.borrow_mut();
        let k = g.scopes.insert(ScopeCell {
            computations: Vec::new(),
        });
        drop(g);
        *self.default_scope.borrow_mut() = Some(k);
        k
    }

    /// Drain the dirty queue in **write rounds**: within a
    /// round the dirty derived subgraph is Kahn-ranked by its recorded
    /// dependency edges and each ranked derived runs once, then dirty
    /// effects run once; if those effects wrote signals, a new round
    /// opens. Called once per frame by the widget runtime; unit tests
    /// call `flush()` directly.
    ///
    /// Idempotent: calling `flush()` twice in a row with no writes
    /// between is a no-op (the second call inspects the empty dirty
    /// queue and returns immediately).
    ///
    /// **Cycle detection.** A cycle (computation re-runs more than 8
    /// times in a single flush) is **quarantined, not escalated**: the
    /// offending computation's dirty bit is cleared and it is skipped for
    /// the remainder of the flush, while every other dirty derived and the
    /// whole effect phase still run to completion. The flush then panics in
    /// debug with a cycle report; in release it logs an error via the
    /// [`log`] facade and returns. **Either way the flush leaves the graph
    /// quiescent** — `has_pending()` is false afterwards, so the host's
    /// wake gate cannot spin on work no later flush would drain. A
    /// **reentrant** flush (one called from an effect body) inherits the
    /// enclosing flush's re-run meter rather than resetting it, so a cycle
    /// that re-enters `flush()` from its own body is still reported instead
    /// of recursing without bound (adversarial finding N1).
    ///
    /// **Runaway detection (the work that is always NEW).** The re-run
    /// meter above cannot see a flush whose every round mints a *fresh*
    /// signal and a fresh computation over it — each newborn's meter
    /// reaches exactly 1. A second guard meters the flush itself: a
    /// per-flush ROUND budget (64), charged by both the derived
    /// settle pass and the outer effect loop and, like the re-run meter,
    /// owned by the outermost flush. Blowing it cannot be made local, so
    /// the flush force-quiesces the graph, DROPS the dirty work it never
    /// reached — a real loss of that frame's updates — and reports it as
    /// loudly as a cycle (adversarial RC-3). It counts rounds and not
    /// computations created: minting hundreds of nodes from one body inside
    /// one flush is a single round and is not a runaway.
    ///
    /// **Both are observable without a `log` sink** through
    /// [`Self::last_flush_report`], which is the only in-process channel a
    /// release build has.
    ///
    /// **Reentrancy from a `derived` body is a GUARDED NO-OP.** A
    /// derived recompute is the one context where the enclosing round is
    /// half-applied — the running derived's output signal is not written
    /// until its closure returns — so a flush called from there could only
    /// publish a torn generation (the pumping derived at N-1 beside its
    /// siblings at N). This call therefore returns immediately and does
    /// nothing at all: no graph work, no pending-paint discharge, no
    /// graveyard drain. It needs no continuation of its own — the flush
    /// already in flight re-collects the dirty derived set after every ranked
    /// pass and re-opens a round after the effect phase, so every write the
    /// body made is converged before control returns to the caller. Reentrancy
    /// from an EFFECT body is unaffected: an effect runs against a fully
    /// applied round, and the nested flush drains normally.
    ///
    /// **Pending-paint attribution (WINDOW-AGNOSTIC form).** This entry
    /// point serves no particular window, so it clears the pending-paint
    /// attribution WHOLESALE — every entry of `PENDING_PAINT_OWNERS` plus
    /// the `PENDING_PAINT_GLOBAL_BROADCAST` bit. Multi-window hosts must
    /// call [`Self::flush_for`] instead, which discharges only the flushing
    /// window's own owed paint and leaves every other window's intact
    /// (adversarial finding N5); this window-agnostic form is for
    /// single-window hosts, tests, and callers with no window identity, for
    /// which "clear everything" and "clear mine" coincide.
    pub fn flush() {
        assert_main_thread();
        Self::flush_serving(None);
    }

    /// Epoch of the last converged outermost flush, at a callback-free boundary.
    /// Returns `None` inside a flush or computation, including nested flushes.
    /// Native bridges can use this to retain a discrete payload until all
    /// subscribers have had a chance to run without flushing the graph themselves.
    /// Equality, rather than ordering, should be used because the counter wraps.
    #[doc(hidden)]
    pub fn completed_flush_epoch() -> Option<u64> {
        assert_main_thread();
        with_runtime(|rt| crate::graph::completed_flush_epoch(&rt.graph))
    }

    /// Revision of the most recent dependency write or explicit invalidation
    /// for this widget. Queue inspection, application and draining do not change
    /// it. `None`-owner invalidations also apply to named owners, matching the
    /// existing unattributed enqueue semantics. Missing/retired entries read zero.
    pub fn widget_invalidation_revision(owner: Option<u64>, widget_id: WidgetId) -> u64 {
        assert_main_thread();
        with_runtime(|rt| {
            let graph = rt.graph.borrow();
            let own = graph
                .widget_invalidation_revisions
                .get(&(owner, widget_id))
                .map(|revision| revision.any)
                .unwrap_or(0);
            let unattributed = graph
                .widget_invalidation_revisions
                .get(&(None, widget_id))
                .map(|revision| revision.any)
                .unwrap_or(0);
            own.max(unattributed)
        })
    }

    /// Revision of the last LayoutAffecting dependency write or explicit
    /// invalidation for this widget. Paint/accessibility-only writes and queue
    /// replay do not advance it. Ownerless invalidations apply to named owners.
    pub fn widget_layout_invalidation_revision(owner: Option<u64>, widget_id: WidgetId) -> u64 {
        assert_main_thread();
        with_runtime(|rt| {
            let graph = rt.graph.borrow();
            let own = graph
                .widget_invalidation_revisions
                .get(&(owner, widget_id))
                .map_or(0, |revision| revision.layout);
            let unattributed = graph
                .widget_invalidation_revisions
                .get(&(None, widget_id))
                .map_or(0, |revision| revision.layout);
            own.max(unattributed)
        })
    }

    /// Whether memoized derived values still require preparation.
    /// Queued effects, event payloads and pending paints do not affect this query.
    pub fn has_pending_derived() -> bool {
        assert_main_thread();
        with_runtime(|rt| {
            rt.graph
                .borrow()
                .any_dirty_computation(|cell| cell.output.is_some())
        })
    }

    /// Whether a previous flush boundary left **reactive work** — dirty
    /// signals, dirty derived / effect computations, or queued `Event`
    /// payloads (an `Event::fire` enqueues a write to its backing signal, so
    /// it appears in `dirty_signals`) — that a subsequent handler would
    /// otherwise observe stale.
    ///
    /// It DELIBERATELY excludes owed paint, the graveyard, and the id-keyed
    /// widget-dirty queue: those change no value a handler reads and are
    /// discharged by the next real frame, not by an intervening handler. The
    /// event boundary keys on this so an event that arrives against a
    /// settled graph pays an `O(1)` predicate and runs no flush.
    pub fn has_pending_reactive_work() -> bool {
        assert_main_thread();
        with_runtime(|rt| {
            let g = rt.graph.borrow();
            !g.dirty_signals.is_empty() || g.any_dirty_computation(|_| true)
        })
    }

    /// The monotonic global clock stamped on every widget-affecting
    /// invalidation (a signal write reaching a widget subscriber, or an
    /// id-keyed `enqueue_pending_widget_dirty`). Read as a cheap epoch: an
    /// unchanged value proves no widget's reactive inputs moved since the last
    /// read. Geometry preparation pairs it with the bounds generation and
    /// the pseudo-state epoch to skip an unchanged tree's walk entirely.
    pub fn widget_invalidation_clock() -> u64 {
        assert_main_thread();
        with_runtime(|rt| rt.graph.borrow().widget_invalidation_clock())
    }

    /// Settle memoized derived values without delivering effects or events.
    ///
    /// Hosts use this after publishing a coherent set of geometry inputs and
    /// before geometry consumers run. Signal notifications, event payloads and
    /// pending-paint ownership remain queued for the ordinary frame flush.
    /// Calls from a derived body are guarded no-ops, as with [`Self::flush`].
    /// The existing iteration and round budgets guard runaway derivations;
    /// diagnostics are available through [`Self::last_flush_report`].
    pub fn settle_derived() {
        assert_main_thread();
        if crate::graph::inside_derived_recompute() {
            return;
        }
        let _reclaim_on_exit = ReclaimOnExit;
        with_runtime(|rt| {
            let outcome = crate::graph::settle_derived_graph(&rt.graph);
            let report = match outcome {
                FlushOutcome::Converged => return,
                FlushOutcome::CycleHit { node } => format!(
                    "openapp-signals: cycle detected during derived preparation at {}; re-run depth {} exceeded iteration cap {}. Derived computations must be pure.",
                    crate::graph::site_of(&rt.graph, node), crate::graph::iter_count_of(&rt.graph, node), crate::graph::FLUSH_ITER_CAP),
                FlushOutcome::RoundBudgetExhausted => format!(
                    "openapp-signals: derived preparation exceeded its {} round budget; unfinished derived work was discarded. Queued effects, events and paint ownership remain pending. Derived computations must be pure.",
                    crate::graph::FLUSH_ROUND_CAP),
            };
            #[cfg(debug_assertions)]
            panic!("{report}");
            #[cfg(not(debug_assertions))]
            log::error!("{report}");
        });
    }

    /// **The window-attributed flush** (adversarial finding N5) — identical
    /// to [`Self::flush`] except that it discharges ONLY `owner`'s owed
    /// paint.
    ///
    /// `owner` is the opaque `u64` window token
    /// (`openapp_widget`'s `window.raw().get()`, the same id
    /// `mark_pending_paint_for` / [`Self::owner_has_pending_paint`]
    /// key on) of the window whose frame this flush is serving — i.e. the
    /// per-window runtime that is running its frame-step-4 drain.
    ///
    /// # Why this exists
    ///
    /// Under multi-window EVERY per-window runtime calls a flush, and
    /// [`Self::flush`] clears the attribution set wholesale — so the FIRST
    /// window to flush discarded the owed-paint attribution of every OTHER
    /// window. Nothing then remained to make those windows draw, and the
    /// only reason a frame was not routinely lost was an unenforced winit
    /// ordering property (every `window_needs_redraw` query for one wake
    /// completes in `about_to_wait` BEFORE any `RedrawRequested` → draw →
    /// flush). This entry point removes that dependency: a flush discharges
    /// the attribution it is actually serving, and a paint owed to a
    /// different window survives untouched, exactly as that window's arena
    /// dirty bits and its `caret_needs_redraw` flag already do.
    ///
    /// # What it does NOT narrow
    ///
    /// * The global `crate::graph::Graph::pending_paint` flag behind
    ///   [`Self::has_pending`] carries no window identity, so it is not
    ///   narrowed: it keeps meaning "does SOME window owe a paint?". The
    ///   discharge below runs BEFORE `flush_graph` and its leftover — "did a
    ///   mark owed to a window OTHER than `owner` survive?" — is what
    ///   `flush_graph` step (1) publishes into that flag, so the `NextWake`
    ///   gate and the attribution set stay in lockstep in BOTH directions —
    ///   never `true` over an empty set (a busy-spin), never `false` over a
    ///   non-empty one (a deferred frame no wake would fan out). Writing both
    ///   halves with no user code between them is what makes that hold at
    ///   every nesting depth and across marks made DURING the flush.
    /// * `PENDING_PAINT_GLOBAL_BROADCAST` is still cleared. A broadcast is
    ///   by construction owed by EVERY window, and this layer is
    ///   window-agnostic (it holds no window registry), so it cannot track
    ///   per-window consumption of a wake-all. That residual channel — a
    ///   genuinely-unattributable bare `mark_pending_paint` fired
    ///   outside any owner scope — keeps the pre-existing
    ///   first-flush-wins behavior.
    ///
    /// A mark left behind for a window that is destroyed before it draws
    /// would otherwise be stranded in the set; the window's teardown scrubs it
    /// ([`Self::forget_owner`], run by the window runtime's `Drop`).
    pub fn flush_for(owner: u64) {
        assert_main_thread();
        Self::flush_serving(Some(owner));
    }

    /// **Fault-capture breadcrumb** — consume the origin of the computation
    /// panic that last unwound out of a flush on this thread.
    ///
    /// The flush contains effect / Event listener panics until healthy
    /// delivery finishes, then re-raises the first payload. A failed
    /// derived preparation propagates immediately. The host that catches —
    /// the widget runtime's frame boundary, which reports the fault as the
    /// `signal::effect_panic` trace event — calls this right after its
    /// `catch_unwind` returned `Err` to learn which computation (and, for a
    /// subscriber, which event) was running. Returns `None` when no
    /// computation frame unwound since the last take (a panic raised outside
    /// any computation body, or one already consumed). Clears the breadcrumb:
    /// a second call reports `None`. See [`PanicOrigin`] for the
    /// innermost-frame rule.
    pub fn take_panic_origin() -> Option<PanicOrigin> {
        assert_main_thread();
        crate::graph::take_panic_origin()
    }

    /// Shared body of [`Self::flush`] / [`Self::flush_for`]. `serving` is
    /// `Some(owner)` when the flush is a named window's frame drain (clear
    /// that owner's attribution only) and `None` for the window-agnostic
    /// form (clear the whole attribution set).
    #[cfg_attr(debug_assertions, inline(never))]
    fn flush_serving(serving: Option<u64>) {
        assert_main_thread();

        // **W4-2 — a flush nested inside a `derived` recompute is a GUARDED
        // NO-OP.**
        //
        // `flush()` is reentrant by contract and stays so from an EFFECT body:
        // an effect runs against a fully-applied round, so the nested flush has
        // a coherent graph to drain (`spec_flush-cycles_nested_flush_*` pin it,
        // and the (2d) re-validation keeps it from double-running siblings).
        //
        // A `derived` body is the one place where that is not true. The
        // enclosing round is HALF-APPLIED for the whole duration of the
        // closure: the pumping derived's output signal is not written until it
        // returns. A nested flush there re-enters at (2a), runs the OTHER
        // deriveds to the new generation, and then runs the EFFECT phase —
        // publishing the pumping derived at generation N-1 beside its siblings
        // at generation N. That is exactly the torn read `flush_graph`'s
        // round-atomic contract, ARCH §4.3's glitch-freedom guarantee, and the
        // diamond witnesses all say cannot happen.
        //
        // There is no coherent round for such a call to publish, so it
        // publishes none — and it needs no continuation of its own: the
        // enclosing loop re-collects the dirty derived set after every ranked
        // pass and re-opens a round after the effect phase, so every write the
        // body made before (or after) calling `flush()` is converged by the
        // flush already in flight, before it returns to the caller. The
        // graveyard drain is likewise the outer flush's, at its own tail.
        //
        // A `derived` closure is contractually a pure `Fn() -> T`; pumping the
        // runtime from inside one is outside that contract to begin with, and
        // this is the narrowest way to keep such a call harmless instead of
        // corrupting the round it sits in.
        if crate::graph::inside_derived_recompute() {
            return;
        }

        // **W4-RD-4 — the reclaim point runs on EVERY exit path.** The drain
        // used to be a bare trailing statement at the bottom of this function,
        // so anything that unwound out of the body skipped it: an effect body
        // panicking (re-raised after healthy delivery under w7-17)
        // or, in debug, the cycle panic below. Every cell whose last handle
        // dropped during that frame then stayed in the slotmap — one leaked
        // cell per frame, strictly monotonic, while `drain_graveyard`'s own
        // rustdoc calls itself "the single reclaim point … called at the end of
        // every `SignalRuntime::flush`". It also made debug and release
        // DIVERGE on cell count for one cycling flush, which is the shape the
        // release-divergence wave was hunting.
        //
        // The guard is placed AFTER the nested-derived early return above, on
        // purpose: that path documents "no graph work, no pending-paint
        // discharge, NO GRAVEYARD DRAIN — the graveyard drain is likewise the
        // outer flush's, at its own tail", and draining there would publish a
        // reclaim inside a half-applied round.
        let _reclaim_on_exit = ReclaimOnExit;

        with_runtime(|rt| {
            // P4.14.3 (§15.3 (Emit points), `signal::flush` row): wrap the flush in a `signal::flush`
            // span. Span fields ride `SpanEnter` ONLY and `span_exit!`
            // cannot carry fields, but the `n_signals` / `n_subscribers`
            // totals are not knowable until `flush_graph` returns (rounds-2+
            // dirty work never escapes the function) — so the counts ride
            // exactly ONE companion event emitted INSIDE the span, after
            // `flush_graph` returns and before `span_exit!`. `span_enter!`
            // pushes the parent stack (openapp-trace lib.rs:193), so the
            // companion event parents under this span (the same mechanism
            // P4.14.4 uses for `cached_hit`). Both emits short-circuit on
            // `is_active()` (§15.1) — the span pair and the event are each a
            // single relaxed-atomic load + branch when no subscriber is
            // installed; the counts accumulation in `flush_graph` is O(work
            // already done) and subscriber-independent.
            //
            // This span is per-`SignalRuntime::flush`-call, NOT once per
            // frame (the §15.3 row was amended to say so in this commit):
            // under multi-window every per-window runtime flushes, so a
            // frame opens N `signal::flush` spans for N windows. No `window`
            // field is available at this layer (the signals runtime has no
            // window identity) — the row says so rather than inventing one.
            let span = openapp_trace::span_enter!("signal::flush");
            // **P4.7c Option A — LOCKSTEP CLEAR, and (W4-3) ATOMIC WITH
            // RESPECT TO USER CODE.** The per-window attribution and the
            // global `Graph::pending_paint` flag are two halves of one fact,
            // and they must never skew: `pending_paint == true` must NEVER
            // coexist with both an empty `PENDING_PAINT_OWNERS` AND a cleared
            // broadcast bit (that would busy-spin: the unchanged
            // `has_pending()` NextWake gate keeps scheduling `Soon` while
            // `owner_has_pending_paint` returns false for every window, so no
            // window ever draws to drain it).
            //
            // **W4-3 — why the discharge happens HERE, before `flush_graph`.**
            // It used to run AFTER `flush_graph` returned, while
            // `flush_graph`'s own step (1) cleared the global flag at its TOP.
            // User code — every dirty derived and effect — ran BETWEEN the two
            // halves. A `mark_pending_paint{,_for,_broadcast}` from one of
            // those bodies therefore raised the global flag and then had its
            // attribution wiped by the trailing clears, leaving precisely the
            // forbidden asymmetric state the paragraph above names. (That is
            // distinct from N5's symmetric skew, where the flag went down too
            // and a frame was merely lost.) Discharging first and handing the
            // leftover to `flush_graph` as `paint_residual` closes the window:
            // both halves are written with no user code in between, and every
            // mark made DURING the flush lands after the discharge and
            // survives, attribution intact, to be fanned out on the next wake.
            //
            // **N5 — PER-OWNER CLEARING. Timing.** A flush runs MULTIPLE
            // times per frame (once per per-window runtime tick). It used to
            // clear this set WHOLESALE, so the FIRST window's flush discarded
            // every OTHER window's owed-paint attribution; correctness rested
            // entirely on an unenforced winit ordering property (every
            // `window_needs_redraw` query for one `Soon` wake completes in
            // `about_to_wait` BEFORE any `RedrawRequested` → draw → flush).
            //
            // `flush_for(owner)` discharges ONLY the attribution it is
            // actually serving: `owner`'s entry is removed and every other
            // window's mark survives to the next fan-out, exactly as that
            // window's arena dirty bits and `caret_needs_redraw` flag already
            // do — and the surviving mark is what keeps `paint_residual`
            // `true`, so the `has_pending()` NextWake gate stays up over an
            // owed frame instead of parking the loop at `Idle`. The
            // window-agnostic `flush()` keeps the wholesale clear — it names
            // no window, so "clear mine" is undefined for it, and
            // single-window hosts / tests rely on it draining the set; its
            // residual is therefore always `false`.
            //
            // The broadcast bit is cleared by BOTH forms: it is owed by every
            // window and this layer holds no window registry, so per-window
            // consumption of a wake-all is not expressible here (documented on
            // `flush_for`).
            //
            // **W5-FM-3 — THE SURVIVORS ARE AGED, so the set is SELF-DRAINING.**
            // "Remove mine, keep everyone else's" is not a reclamation rule:
            // an entry for a window that never draws is never removed by any
            // flush, and through `paint_residual` it pins the `NextWake` gate
            // `true` forever while `owner_has_pending_paint` answers `false`
            // for every live window — the exact busy-spin the paragraph above
            // forbids, reached without a single mis-use (the `u64` token is
            // unvalidatable at this layer). So every surviving entry takes a
            // STRIKE per foreign flush and is evicted at
            // [`PENDING_PAINT_OWNER_STRIKE_CAP`]; a fresh mark resets its
            // count. See [`PENDING_PAINT_OWNERS`] for why the bound is set
            // where it is (large enough that a live window's owed paint is
            // always serviced first — otherwise the eviction would BE N5).
            let paint_residual = match serving {
                Some(owner) => PENDING_PAINT_OWNERS.with(|s| {
                    let mut s = s.borrow_mut();
                    s.remove(&owner);
                    s.retain(|_, strikes| {
                        *strikes += 1;
                        *strikes < PENDING_PAINT_OWNER_STRIKE_CAP
                    });
                    !s.is_empty()
                }),
                None => {
                    PENDING_PAINT_OWNERS.with(|s| s.borrow_mut().clear());
                    false
                }
            };
            PENDING_PAINT_GLOBAL_BROADCAST.with(|b| b.set(false));
            let (outcome, counts, callback_panic) = flush_graph(&rt.graph, paint_residual);
            // The single companion counts event — INSIDE the span, BEFORE
            // the exit. Gated by `event!`'s own `is_active()` short-circuit.
            openapp_trace::event!(
                "signal::flush.counts",
                "n_signals" => counts.n_signals,
                "n_subscribers" => counts.n_subscribers,
            );
            // **hu-01 — headless frame-probe drain accounting.** Add this
            // flush's drain totals to the diagnostic accumulator the frame
            // probe reads. It sums across BOTH flushes of a headless frame
            // (the pre-`draw` `clear_color` flush and the in-`draw` frame
            // flush), so a keystroke's signal writes are counted no matter
            // which of the two drained them. Reset per observation window by
            // the runtime's `take_frame_report`. Production is
            // `#[cfg]`-elided.
            #[cfg(any(test, feature = "frame-diagnostics"))]
            crate::graph::accumulate_drain_stats(counts.n_signals, counts.n_subscribers);
            // **W6R-2 — the non-converged outcome reaches the framework's own
            // channel, in BOTH profiles.** Before this, an ABANDONED flush was
            // byte-identical to a converged one on the trace ring: same
            // `signal::flush` span, same `signal::flush.counts` companion, same
            // `SpanExit`. Every DevTools §15.5 surface built on that ring — the
            // Frame Flame Graph, the Event Log, the Signal Graph — therefore
            // rendered a per-frame livelock as a healthy frame. The only thing
            // that said otherwise was a `log::error!` into a facade no crate in
            // this workspace installs a sink for, and which does not even
            // execute in debug. There was no build of the framework in which
            // the cycle break was observable through the framework's own
            // tooling.
            //
            // §15.3 already carries the idiom for an outcome that is not
            // knowable until the call returns — a COMPANION EVENT inside the
            // span, before `span_exit!` — in three places
            // (`widget::handle.result`, `derived::recompute.cached_hit`, and
            // `signal::flush.counts` itself). This is the fourth.
            //
            // Emitted HERE rather than by moving the outcome match below
            // `span_exit!` (the finding's literal step 1): the exit must stay
            // above the match so a debug cycle `panic!` cannot leave the span
            // open. Emitting the companion first gets the event inside the span
            // and keeps that ordering.
            match &outcome {
                FlushOutcome::Converged => {}
                FlushOutcome::CycleHit { node } => {
                    // `FieldValue` borrows, so the site string must outlive the
                    // emit — bind it rather than passing a temporary.
                    let site = crate::graph::site_of(&rt.graph, *node);
                    openapp_trace::event!(
                        "signal::flush.cycle",
                        "site" => &site,
                        "depth" => crate::graph::iter_count_of(&rt.graph, *node),
                        "cap" => crate::graph::FLUSH_ITER_CAP as u64,
                    );
                }
                FlushOutcome::RoundBudgetExhausted => {
                    openapp_trace::event!(
                        "signal::flush.runaway",
                        "rounds" => crate::graph::runaway_rounds(),
                    );
                }
            }
            // Exit the span BEFORE the debug-panic match below, so a cycle
            // panic on `CycleHit` does not leave the span open / swallow the
            // exit (the companion events have already been emitted).
            openapp_trace::span_exit!(span);
            if let Some(payload) = callback_panic {
                std::panic::resume_unwind(payload);
            }
            match outcome {
                FlushOutcome::Converged => {}
                FlushOutcome::CycleHit { node } => {
                    // **W4-RD-2 / W4-S-5 — the report names the DEVELOPER'S
                    // SOURCE.** It used to name a `ComputationKey` and nothing
                    // else: a `pub(crate)` slotmap slot index that never appears
                    // in any public API and shifts with allocation order, so it
                    // was unmappable to source by construction. The developer
                    // was told a cycle exists and nothing about where — the
                    // weakest message in a crate whose other diagnostics
                    // (`dropped_signal_panic`, `assert_main_thread`) name the
                    // footgun, the mechanism AND the fix.
                    //
                    // BOTH profiles now carry the registration `file:line:col`
                    // and the one-line fix, and the release arm carries the
                    // re-run depth too. It used to be strictly worse than debug:
                    // the same opaque key MINUS the depth (`iter_count_of` was
                    // `#[cfg(debug_assertions)]`), through a `log::error!` that
                    // emits nothing at all without a `log` sink. The site rides
                    // on `ComputationCell` in every profile precisely so the
                    // release report is not the weaker one.
                    let site = crate::graph::site_of(&rt.graph, node);
                    let depth = crate::graph::iter_count_of(&rt.graph, node);
                    #[cfg(debug_assertions)]
                    {
                        panic!(
                            "openapp-signals: cycle detected in the computation \
                             registered at {site}; re-run depth {depth} \
                             exceeded iteration cap {cap} (per ARCH §4.3 cycle \
                             handling).\n\
                             \n\
                             A computation that writes a signal it also reads \
                             forms a loop. Read it with `peek()` (which does not \
                             subscribe), or split the state so the write target \
                             is not a dependency. An acyclic effect CASCADE more \
                             than {cap} rounds deep is reported identically and \
                             is equally a bug — ARCH §4.3 classifies both as \
                             runaway reactivity.\n\
                             \n\
                             (internal: {node:?})",
                            cap = crate::graph::FLUSH_ITER_CAP,
                        );
                    }
                    #[cfg(not(debug_assertions))]
                    {
                        log::error!(
                            "openapp-signals: cycle detected in the computation \
                             registered at {site}; re-run depth {depth} \
                             exceeded iteration cap {cap}, breaking (per ARCH \
                             §4.3 cycle handling). A computation that writes a \
                             signal it also reads forms a loop — read it with \
                             `peek()`, or split the state. See \
                             `SignalRuntime::last_flush_report()` for the \
                             sink-free channel. (internal: {node:?})",
                            cap = crate::graph::FLUSH_ITER_CAP,
                            node = node,
                        );
                    }
                }
                // RC-3 — the flush blew the per-flush ROUND budget. The
                // per-computation cap cannot see this shape (every round's
                // work may be brand new, so every meter reads 1), and before
                // this arm existed such a flush spun the frame thread with no
                // panic, no log and no diagnostic. The graph has already been
                // force-quiesced by `flush_graph`; what is reported here is
                // that a frame's pending updates were DROPPED to get there.
                FlushOutcome::RoundBudgetExhausted => {
                    let report = crate::graph::runaway_round_report(&rt.graph);
                    #[cfg(debug_assertions)]
                    {
                        panic!("{report}");
                    }
                    #[cfg(not(debug_assertions))]
                    {
                        log::error!("{report}");
                    }
                }
            }
        });
        // V2 graveyard drain — the single reclaim point — fires here, from
        // `_reclaim_on_exit`'s `Drop`, AFTER the `with_runtime` above releases
        // every borrow: cells whose last handle dropped since the previous
        // flush (including handles released BY this flush's own payload
        // overwrites and effect teardowns) are disposed now, cascades
        // included. Frame-aligned teardown, same batching philosophy as the
        // widget arena's deferred removal. It is a guard rather than a
        // statement so the panic paths reach it too (W4-RD-4).
    }

    /// **What the most recently completed OUTERMOST [`Self::flush`] did** —
    /// the host's only programmatic view of a runaway.
    ///
    /// # Why this exists
    ///
    /// A runaway is reported two ways, and in a RELEASE build neither reaches
    /// the host: the debug `panic!` is compiled out, and what replaces it is a
    /// `log::error!` — a no-op unless the app installed a `log` sink, which
    /// most do not. `flush()` returns `()`, so there was no third channel. A
    /// shipped app could burn a core on a cyclic subgraph, or silently drop a
    /// frame's updates to a round-budget bail-out, with nothing whatsoever to
    /// observe. This accessor is that channel.
    ///
    /// # Why an accessor and not a return value from `flush()`
    ///
    /// Both were on the table (the witness names either). A return value is
    /// the more forceful shape, but `flush` / `flush_for` are also the
    /// canonical `FnOnce()` the host and the whole test corpus hand to
    /// combinators; changing their signature breaks every such call site
    /// while adding nothing a poll cannot express — and it could not be
    /// `#[must_use]` anyway, because a frame loop that legitimately ignores a
    /// converged flush is the overwhelmingly common case. A poll can be
    /// missed, so the report carries a **process-monotonic**
    /// [`FlushReport::runaway_flushes`]: a host that samples once a second
    /// still cannot miss a runaway that happened between samples, which is
    /// exactly the property a bare "outcome of the last call" lacks.
    ///
    /// # Semantics
    ///
    /// Reports the last flush that RAN TO COMPLETION at the outermost nesting
    /// level. A flush nested inside a computation body does not publish (it is
    /// a fragment of the enclosing one), and neither does a
    /// `derived`-body-nested flush, which is a documented guarded no-op. Read
    /// from inside a computation body, this therefore describes the PREVIOUS
    /// frame's flush, not the one in flight. The value is thread-local, like
    /// the rest of the runtime.
    ///
    /// ```no_run
    /// use openapp_signals::SignalRuntime;
    /// SignalRuntime::flush();
    /// let report = SignalRuntime::last_flush_report();
    /// if report.is_runaway() {
    ///     // Telemetry / a debug overlay: the graph did not converge cleanly.
    ///     eprintln!("reactive runaway: {report:?}");
    /// }
    /// ```
    pub fn last_flush_report() -> FlushReport {
        assert_main_thread();
        let s = crate::graph::last_flush_stats();
        FlushReport {
            rounds: s.rounds,
            quarantined: s.quarantined,
            round_budget_exhausted: s.round_budget_exhausted,
            runaway_flushes: s.runaway_flushes,
        }
    }

    /// Explicitly drain the V2 reclaim graveyard — dispose every cell whose
    /// last [`crate::Signal`] handle has dropped since the previous drain.
    /// [`Self::flush`] already drains at its end; this direct entry point
    /// exists for tests (deterministic `signal_count` assertions without a
    /// full flush) and for hosts that tear down state outside the frame loop.
    pub fn drain_graveyard() {
        assert_main_thread();
        crate::signal::drain_graveyard();
    }

    /// **Frame diagnostics (`frame-diagnostics`)** — the cumulative `(Σ n_signals, Σ n_subscribers)`
    /// drained across every [`Self::flush`] / [`Self::flush_for`] since the
    /// last [`Self::take_drain_stats`].
    ///
    /// `n_signals` is the number of dirty signal writes flushed; `n_subscribers`
    /// is the number of computation-subscriber notifications those writes
    /// produced (deriveds + effects re-run). The headless frame probe resets
    /// this at the start of a frame and reads it when it drains the frame
    /// report, so a `FrameReport`'s `signal_writes` / `effects_run` count the
    /// drains of THAT frame — including the pre-`App::draw` `clear_color` flush
    /// the headless split path performs before the in-`draw` frame flush.
    #[cfg(any(test, feature = "frame-diagnostics"))]
    pub fn drain_stats() -> (u64, u64) {
        assert_main_thread();
        crate::graph::drain_stats()
    }

    /// Observe and clear the drain accumulator, starting a fresh measurement
    /// window (one headless frame). Unlike a process reset, this observation
    /// may run while the measured frame's runtime is live.
    #[cfg(any(test, feature = "frame-diagnostics"))]
    pub fn take_drain_stats() -> (u64, u64) {
        assert_main_thread();
        let observed = crate::graph::drain_stats();
        crate::graph::reset_drain_stats();
        observed
    }

    /// Where in the developer's source the signal identified by `signal` —
    /// the [`SignalId::as_u64`] value a `signal::set` trace record carries in
    /// its `signal` field — was minted: the live cell's mint site, else a
    /// recently reclaimed cell's (the bounded tombstone ring the
    /// use-after-reclaim panic reads). `None` for an id this thread's runtime
    /// never minted, one reclaimed too long ago, a call made while the
    /// graph is mutably borrowed (inside a graph write), or a number no
    /// `SignalId` encodes to (its version half is even — e.g. a renumbered
    /// fixture id), which would otherwise alias the first cell of its slot.
    ///
    /// DevTools names a signal by this instead of its opaque slot key.
    /// Read-only and never initializes a runtime. Main-thread only, like
    /// every other runtime entry point.
    #[must_use]
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn mint_site(signal: u64) -> Option<&'static std::panic::Location<'static>> {
        assert_main_thread();
        // An occupied slotmap key's version is odd; `from_ffi` would force
        // the bit on and alias an id that never came from `as_u64`.
        if (signal >> 32) & 1 == 0 {
            return None;
        }
        let key = SignalKey::from(slotmap::KeyData::from_ffi(signal));
        RUNTIME
            .try_with(|cell| {
                let runtime = cell.try_borrow().ok()?;
                let graph = runtime.as_ref()?.graph.try_borrow()?;
                graph.signals.get(key).map(|cell| cell.site).or_else(|| {
                    graph
                        .reclaimed_sites
                        .iter()
                        .rev()
                        .find(|(reclaimed, _)| *reclaimed == key)
                        .map(|(_, site)| *site)
                })
            })
            .ok()
            .flatten()
    }

    /// Immutable attribution for live synchronous read observers on this thread.
    /// This reads recorded identities and source sites only: no query, flush,
    /// acknowledgement, runtime initialization or user callback occurs. Returns
    /// an empty snapshot if the graph is unavailable during a writer borrow.
    #[must_use]
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn read_observers() -> Vec<crate::ReadObserverSnapshot> {
        assert_main_thread();
        RUNTIME
            .try_with(|cell| {
                let runtime = cell.try_borrow().ok()?;
                let graph = runtime.as_ref()?.graph.try_borrow()?;
                Some(graph.observers.snapshots(&graph))
            })
            .ok()
            .flatten()
            .unwrap_or_default()
    }

    /// Returns true if there are pending dirty signals or computations
    /// (used by the runtime to decide whether to schedule another
    /// frame).
    ///
    /// **Pending-paint OR-arm.** Also returns true
    /// when the non-closure pending-paint flag is set (see
    /// `mark_pending_paint`). This is the channel
    /// `openapp_widget::Runtime::mark_paint_dirty`'s rerouted wake feeds:
    /// a __runtime-internal pseudo-state transition (HOVER / ACTIVE /
    /// PRESSED / FOCUS) has no `Signal::set` to enqueue, yet must still
    /// register on the framework's OWN pending-work channel so a
    /// band-aid-immune witness can observe it.
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn has_pending() -> bool {
        assert_main_thread();
        // **W4-WD-2 — a queued RECLAIM is pending work.** The graveyard used
        // not to be one of this predicate's terms, so a settled app parked at
        // `Idle` with every cell whose last handle had dropped still resident
        // — payloads, and the derived recompute computations riding their
        // graves, alive indefinitely. Reclaim is frame-aligned by design
        // (`flush()` drains at its end), but nothing SCHEDULED that frame:
        // `drain_orphan_signals` exists precisely so a settled app parks
        // rather than spins, and it parked over an owed drain.
        //
        // This cannot busy-spin. The wake it asks for runs a flush, the flush
        // drains, and the drain empties the queue — one extra frame, then the
        // term goes false. (If a payload `Drop` keeps re-queueing, the metered
        // drain reports it by name rather than looping; see
        // `GRAVEYARD_DRAIN_ROUND_BUDGET`.)
        if crate::signal::graveyard_is_nonempty() {
            return true;
        }
        // W6-OQ-2: an id-keyed `enqueue_pending_widget_dirty` is real pending
        // work with no signal to key on. Drained in lockstep with the queue, so
        // this converges in exactly one frame.
        if PENDING_WIDGET_DIRTY.with(|q| {
            q.borrow()
                .values()
                .flatten()
                .any(|entry| entry.source.is_none())
        }) {
            return true;
        }
        with_runtime(|rt| {
            let g = rt.graph.borrow();
            g.pending_paint
                || g.observers.has_pending()
                || !g.dirty_signals.is_empty()
                || g.any_dirty_computation(|_| true)
        })
    }

    /// **Bug #2 — drain ORPHANED dirty signals (the idle flush-on-wake).**
    /// Remove from the `dirty_signals` queue every dirty signal that has ZERO
    /// subscribers of EITHER kind — no computation subscriber AND no widget
    /// subscriber (nor a live cell at all). Such a signal is a write with no
    /// reactive consumer and no repaint consequence — canonically the
    /// per-window IME facade written `Idle → Idle` on `FocusLost`, with no app
    /// reading `WindowHandle::ime_state`. Clears each orphan's dirty bit +
    /// removes it from the queue.
    ///
    /// It runs NO computations and NEVER touches a signal that HAS a subscriber
    /// — so, unlike a full [`Self::flush`], it has ZERO side effects: it cannot
    /// mark a widget dirty, mint an `Animated`, push a reactive-rebuild, or
    /// clear the pending-paint marks. That precision is the whole point: a
    /// widget-subscribed write (a signal read directly in a widget's `paint`)
    /// or a reactive-node / derived write (a computation subscriber) is LEFT in
    /// `dirty_signals`, so `has_pending()` stays true and the normal
    /// `Soon → paint → flush` path services it EXACTLY as before the fix. Only
    /// the genuinely-orphaned entry — the one that would otherwise wake the
    /// loop forever without ever draining (the ~90%-idle-CPU spin) — is
    /// removed, so a settled app parks at `Idle`.
    ///
    /// `WidgetApp::about_to_wait` calls this on an otherwise-idle wake. Pinned
    /// by `openapp-widgets/tests/behav_idle_wake_no_spin_on_subscriberless_signal.rs`.
    pub fn drain_orphan_signals() {
        assert_main_thread();
        with_runtime(|rt| {
            let mut g = rt.graph.borrow_mut();
            // Collect orphan keys first (immutable reads), then clear + retain
            // (mutable) — keeps the two graph borrows disjoint. A key whose
            // cell is already gone (`None`) has no subscribers by definition,
            // so it counts as an orphan and is dropped from the queue.
            let orphans: Vec<crate::graph::SignalKey> = g
                .dirty_signals
                .iter()
                .copied()
                .filter(|k| {
                    g.signals
                        .get(*k)
                        .is_none_or(|c| c.subscribers.is_empty() && c.widget_subscribers.is_empty())
                })
                .collect();
            if orphans.is_empty() {
                return;
            }
            for k in &orphans {
                if let Some(c) = g.signals.get_mut(*k) {
                    c.dirty = false;
                }
            }
            let drop_set: std::collections::HashSet<crate::graph::SignalKey> =
                orphans.into_iter().collect();
            g.dirty_signals.retain(|k| !drop_set.contains(k));
        });
    }

    /// **The raw GLOBAL `pending_paint` read — retained for the NextWake gate
    /// and tests, NOT the per-window wake decision.**
    ///
    /// Returns ONLY the non-closure `crate::graph::Graph::pending_paint`
    /// flag — the SINGLE PROCESS-GLOBAL bool that the pending-paint marks set
    /// for __runtime-internal pseudo-state transitions (HOVER / ACTIVE /
    /// PRESSED / FOCUS) and model-mutation repaints. This bool answers only
    /// "does SOME window owe a paint?"; it carries no window attribution of
    /// its own.
    ///
    /// **This is not the per-window wake input.**
    /// `openapp_widget::WidgetApp::window_needs_redraw` consults the
    /// per-window [`Self::owner_has_pending_paint`] (which reads the
    /// attributed `PENDING_PAINT_OWNERS` set, falling back to the explicit
    /// `PENDING_PAINT_GLOBAL_BROADCAST` wake-all) — so a pseudo-state or
    /// shared-model repaint owed by window X wakes window X alone instead of
    /// every owned window. `has_pending_paint()` survives only as the raw
    /// global read backing the UNCHANGED [`Self::has_pending`] `NextWake`
    /// schedule gate (which asks the process-wide "is any paint owed?")
    /// and the signals tests; it is intentionally NOT routed into the
    /// per-window redraw fan-out.
    pub fn has_pending_paint() -> bool {
        assert_main_thread();
        with_runtime(|rt| rt.graph.borrow().pending_paint)
    }

    /// Non-closure pending-paint wake hook.
    ///
    /// Records that a paint is owed on the signals graph's
    /// `crate::graph::Graph::pending_paint` flag — the SAME pending-work
    /// channel [`Self::has_pending`] reads, the SAME channel a
    /// `crate::Signal::set` feeds via `crate::graph::Graph::dirty_signals`.
    /// After this call [`Self::has_pending`] returns `true` until the next
    /// [`Self::flush`] drains it.
    ///
    /// **Why this exists.** The reroute target for
    /// `openapp_widget::Runtime::mark_paint_dirty` (the 9 pseudo-state
    /// transition arms — HOVER / ACTIVE / PRESSED / FOCUS). Those arms
    /// flip *arena pseudo-state bits* that are __runtime-internal and NOT
    /// signal-backed, so unlike a per-widget `Cell -> Signal` migration
    /// there is no `Signal::set` to push onto
    /// `dirty_signals`. This hook is the bridge that lets
    /// `mark_paint_dirty` wake via the framework's own pending-work
    /// channel, with no repaint closure or redraw flag.
    ///
    /// Crate-public so the `openapp-widget` runtime can reach it (mirrors
    /// the [`Self::flush`] / [`Self::has_pending`] trampoline shape);
    /// main-thread-asserted like every other entry point.
    ///
    /// **Auto-attribution.** Besides setting the global
    /// `pending_paint` flag (the UNCHANGED [`Self::has_pending`] NextWake
    /// gate the `about_to_wait` scheduler reads), this now ALSO attributes
    /// the owed paint to a window when an ambient owner is in scope: if
    /// [`SUBSCRIPTION_OWNER_STACK`] has a live scope (the upper layer is
    /// inside a window's paint / layout / dispatch pass) its top owner is
    /// inserted into [`PENDING_PAINT_OWNERS`]; otherwise the
    /// genuinely-unattributable mark raises
    /// [`PENDING_PAINT_GLOBAL_BROADCAST`] (the conservative wake-all).
    /// Because the window-agnostic pseudo-state callers
    /// (`table_view` / `tree` / `virtual_list` / `inline_file_picker` /
    /// `scene_view` / `Widget::mark_dirty`) all fire DURING
    /// [`Self::push_subscription_owner`]-scoped layout / paint, they
    /// attribute to the right window for free, with no per-caller edit. The
    /// explicit `mark_pending_paint_for` is the named form for the
    /// dispatch-fired pseudo-state arm.
    #[cfg(any(test, feature = "__test-support", feature = "__runtime-internal"))]
    #[doc(hidden)]
    pub fn mark_pending_paint() {
        assert_main_thread();
        Self::mark_pending_paint_internal();
    }

    /// Scheduler implementation behind the gated `mark_pending_paint` framework/test bridge.
    #[cfg(any(test, feature = "__runtime-internal"))] // __test-support implies __runtime-internal
    pub(crate) fn mark_pending_paint_internal() {
        assert_main_thread();
        with_runtime(|rt| {
            rt.graph.borrow_mut().pending_paint = true;
        });
        // Attribute the owed paint to the ambient owner if one is in scope;
        // otherwise raise the conservative broadcast so a genuinely-
        // unattributable mark still wakes every window (the pre-fix wake-all
        // that keeps no owed paint from being silently dropped).
        match current_subscription_owner() {
            Some(owner) => {
                // W5-FM-3: a fresh mark restarts this owner's strike clock.
                PENDING_PAINT_OWNERS.with(|s| {
                    s.borrow_mut().insert(owner, 0);
                });
            }
            None => {
                PENDING_PAINT_GLOBAL_BROADCAST.with(|b| b.set(true));
            }
        }
    }

    /// **The attributed twin of `mark_pending_paint`.**
    ///
    /// Records that `owner` (an opaque `u64` — the window's
    /// `window.raw().get()`) owes a paint this frame. Inserts `owner` into
    /// [`PENDING_PAINT_OWNERS`] AND sets the global
    /// [`crate::graph::Graph::pending_paint`] flag, so the UNCHANGED
    /// [`Self::has_pending`] NextWake gate still schedules `Soon` while any
    /// window owes a paint. Unlike the bare `mark_pending_paint`
    /// (which auto-attributes via the ambient [`SUBSCRIPTION_OWNER_STACK`] top),
    /// this is the EXPLICIT form for the `openapp_widget`
    /// `Runtime::mark_paint_dirty` dispatch-fired pseudo-state arm, where the
    /// window id is known directly and independence from the ambient stack is
    /// wanted.
    ///
    /// `openapp_widget`'s `window_needs_redraw` arm(1) reads the result via
    /// [`Self::owner_has_pending_paint`], so a pseudo-state (HOVER / PRESS /
    /// FOCUS) or model-mutation paint in window X wakes window X ALONE rather
    /// than force-waking every window through the un-attributed global flag
    /// (the cross-window spurious wake the flameflood bug exhibits).
    ///
    /// The signals layer stays window-agnostic — `owner` is an opaque `u64`,
    /// no `WindowId` type leaks. Main-thread-asserted like every entry point.
    #[cfg(any(test, feature = "__test-support", feature = "__runtime-internal"))]
    #[doc(hidden)]
    pub fn mark_pending_paint_for(owner: u64) {
        assert_main_thread();
        Self::mark_pending_paint_for_internal(owner);
    }

    /// Scheduler implementation behind the gated `mark_pending_paint_for` framework/test bridge.
    #[cfg(any(test, feature = "__runtime-internal"))] // __test-support implies __runtime-internal
    pub(crate) fn mark_pending_paint_for_internal(owner: u64) {
        assert_main_thread();
        with_runtime(|rt| {
            rt.graph.borrow_mut().pending_paint = true;
        });
        // W5-FM-3: a fresh mark restarts this owner's strike clock.
        PENDING_PAINT_OWNERS.with(|s| {
            s.borrow_mut().insert(owner, 0);
        });
    }

    /// **The explicit wake-all twin of `mark_pending_paint`.**
    ///
    /// Sets the global [`crate::graph::Graph::pending_paint`] flag AND
    /// *unconditionally* raises [`PENDING_PAINT_GLOBAL_BROADCAST`], so
    /// [`Self::owner_has_pending_paint`] returns `true` for EVERY window —
    /// independent of the ambient [`SUBSCRIPTION_OWNER_STACK`] top.
    ///
    /// This is the documented FALL-BACK for a model-subscribe listener that
    /// cannot determine its own owning window at subscribe time (a detached
    /// arena with no [`openapp_widget`]-stamped window id). Unlike the bare
    /// `mark_pending_paint` — which attributes to the ambient owner and
    /// thus, fired from a SHARED model's change inside one window's dispatch,
    /// would BLIND every other window — this names the conservative wake-all
    /// intent explicitly, so a shared model is never silently mis-attributed.
    /// Production callers that DO know their window use
    /// `mark_pending_paint_for` instead; this is the safety net.
    ///
    /// Cleared in lockstep with `pending_paint` by EVERY flush — both
    /// [`Self::flush`] and [`Self::flush_for`]. The per-owner narrowing N5
    /// introduced applies to [`PENDING_PAINT_OWNERS`] only; a wake-all is
    /// owed by every window and this layer holds no window registry.
    /// Main-thread-asserted like every entry point.
    #[cfg(any(test, feature = "__test-support", feature = "__runtime-internal"))]
    #[doc(hidden)]
    pub fn mark_pending_paint_broadcast() {
        assert_main_thread();
        Self::mark_pending_paint_broadcast_internal();
    }

    /// Scheduler implementation behind the gated `mark_pending_paint_broadcast` framework/test bridge.
    #[cfg(any(test, feature = "__runtime-internal"))] // __test-support implies __runtime-internal
    pub(crate) fn mark_pending_paint_broadcast_internal() {
        assert_main_thread();
        with_runtime(|rt| {
            rt.graph.borrow_mut().pending_paint = true;
        });
        PENDING_PAINT_GLOBAL_BROADCAST.with(|b| b.set(true));
    }

    /// **The per-window pending-paint read.**
    ///
    /// Returns `true` iff `owner` owes a paint this frame — i.e. `owner` is
    /// in `PENDING_PAINT_OWNERS` (an attributed mark) OR
    /// `PENDING_PAINT_GLOBAL_BROADCAST` is set (a genuinely-unattributable
    /// bare `mark_pending_paint`, which conservatively wakes every
    /// window). Read by `openapp_widget`'s `window_needs_redraw` arm(1) to
    /// fan a pending paint out to only the window(s) that owe one.
    ///
    /// Read-only: does NOT drain `PENDING_PAINT_OWNERS` or clear the
    /// broadcast bit. Both clear in lockstep with
    /// `crate::graph::Graph::pending_paint` inside a flush — the broadcast
    /// bit on every flush, `owner`'s own attributed entry when the flush is
    /// the window-attributed [`Self::flush_for`] (N5). Mirrors
    /// the [`Self::owner_has_pending_widget_dirty`] shape (the signal-dirty
    /// arm's complement). Main-thread-asserted.
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn owner_has_pending_paint(owner: u64) -> bool {
        assert_main_thread();
        if PENDING_PAINT_GLOBAL_BROADCAST.with(|b| b.get()) {
            return true;
        }
        PENDING_PAINT_OWNERS.with(|s| s.borrow().contains_key(&owner))
    }

    /// Crate-private trampoline — return every signal
    /// edge the given widget has registered, keyed on the full
    /// `(SignalId, FieldTag)` pair.
    ///
    /// A widget that reads the same signal from BOTH `paint()` and
    /// `layout()` produces two entries in the returned `Vec` (one per
    /// `FieldTag`). Used by the widget runtime's slotmap drop-handler so a widget
    /// removal can unregister its subscriptions without scanning the
    /// full signal arena; the drop-handler ignores the `FieldTag` and
    /// just iterates the `SignalId`s.
    ///
    /// `key` is the owner-qualified [`crate::graph::WidgetKey`] —
    /// `(owner, WidgetId)` — because a bare `WidgetId` collides across
    /// per-window arenas and would merge two windows' rows.
    ///
    /// Crate-private so user code cannot reach into the registry.
    pub(crate) fn widget_subscriptions(&self, key: WidgetKey) -> Vec<(SignalId, FieldTag)> {
        let g = self.graph.borrow();
        g.widget_to_signals
            .get(&key)
            .map(|v| v.iter().map(|(s, t)| (SignalId(*s), *t)).collect())
            .unwrap_or_default()
    }

    /// Q40 (Staff Adj 7) crate-private trampoline — unregister a widget
    /// from every signal it has subscribed to. Walks the widget-side
    /// index, removes each entry from the corresponding signal-side
    /// `widget_subscribers` list, then drops the widget-side index
    /// entry itself. Idempotent on unknown `widget_id`.
    ///
    /// **Returns the signal-side removals for the caller to EMIT.** This
    /// method performs no trace dispatch: it hands back one `SignalKey` per
    /// `(widget, signal)` pair actually removed, in removal order, and
    /// [`Self::unregister_widget_subscriptions`] emits them once the WHOLE
    /// teardown — both `unregister_widget` calls plus the owner-provenance
    /// scrub — has been applied. See that method for the ordering contract
    /// and why the emit cannot live here.
    ///
    /// **Per-pair semantics.** ONE removal is
    /// reported **per signal-side removal** — i.e. per `(widget, signal)` pair
    /// actually removed from a signal's `widget_subscribers` index, NOT per
    /// widget-side `(SignalKey, FieldTag)` edge. The signal-side list is keyed
    /// on `WidgetKey` alone (the asymmetric-column shape in
    /// `graph.rs`), so a widget that read the same signal from BOTH
    /// `paint()` and `layout()` carries two widget-side edges `(S, PaintOnly)`
    /// + `(S, LayoutAffecting)` but appears at most ONCE on
    /// `S.widget_subscribers` — a naive per-edge report would double-fire. We
    /// therefore report only when the `retain` actually shortened the list
    /// (`len_before > len_after`); the second same-signal edge finds nothing to
    /// remove and reports nothing. The already-disposed-signal arm
    /// (`g.signals.get_mut == None`) likewise removes nothing from any
    /// signal-side index and so reports nothing. The contract is
    /// "exactly one `signal::unsubscribe` per *signal-side* subscription
    /// removed." Collection is gated by one
    /// `openapp_trace::is_active()` check taken BEFORE the graph borrow:
    /// with no subscriber installed the returned vector is never grown
    /// (`Vec::new()` does not allocate) and the per-pair cost stays one branch.
    ///
    /// **Unwind atomicity.** The signal-side lists are scrubbed FIRST and the
    /// widget-side `widget_to_signals` entry is removed LAST. Removing it up
    /// front (the pre-fix shape) made the scrub all-or-nothing in the wrong
    /// direction: an unwind mid-walk stranded every signal the loop had not
    /// reached on a DESTROYED widget with no index path back to it, and
    /// because this call is idempotent-by-emptiness rather than by repair, a
    /// retry removed nothing. With the removal last, an unwind leaves the
    /// widget-side entry intact and a retry finishes the job (`retain` removes
    /// every occurrence, so re-walking an already-scrubbed edge is a no-op).
    /// With the trace dispatch moved to the caller there is no user code left
    /// inside the walk at all, so the ordering is belt-and-braces for whatever
    /// fallible thing is added to the loop next.
    ///
    /// **Owner-scoped (the cross-window collision fix).** `key` is the
    /// owner-qualified [`crate::graph::WidgetKey`], so removing window A's
    /// `WidgetId(1)` touches ONLY the rows A recorded. Keyed on the bare
    /// `WidgetId` this call used to evict window B's live, colliding
    /// widget from B's own signals — a permanent loss of reactivity for B,
    /// with no panic and no log. The public entry point
    /// [`Self::unregister_widget_subscriptions`] takes the owner from its
    /// caller (the arena's drop-handler passes its window token) and
    /// retires only that exact row; deliberately unowned readers use `None`.
    ///
    /// Crate-private so user code cannot reach into the registry.
    pub(crate) fn unregister_widget(&self, key: WidgetKey) -> Vec<SignalKey> {
        // §4.2: decide ONCE, before the borrow, whether anything will be
        // emitted at all. With no subscriber installed `removed` stays an
        // un-allocated `Vec::new()` and the loop below costs one branch per
        // edge — the pre-hoist no-subscriber cost, unchanged.
        let tracing = openapp_trace::is_active();
        let mut removed: Vec<SignalKey> = Vec::new();
        {
            let mut g = self.graph.borrow_mut();
            // Split the borrow across the two index halves: the walk reads the
            // widget-side entry while the scrub mutates the signal-side lists,
            // so the widget-side entry can stay in place until the walk is
            // DONE (unwind atomicity — see the rustdoc above).
            let g = &mut *g;
            g.widget_invalidation_revisions.remove(&key);
            if let Some(signals) = g.widget_to_signals.get(&key) {
                // Each entry is `(SignalKey, FieldTag)` post-P3.6; the
                // drop-handler ignores the `FieldTag` since it removes the
                // widget from EVERY signal it has edges to, regardless of
                // tag. Multiple edges on the same signal (one per FieldTag)
                // produce repeat `retain` calls on the same `widget_subscribers`
                // list — idempotent because the first `retain` removes
                // every `widget_id` occurrence. The per-pair `signal::unsubscribe`
                // emit (above) keys off whether THIS `retain` actually removed
                // anything, so the second same-signal edge does not re-emit.
                for (sig_key, _tag) in signals {
                    if let Some(cell) = g.signals.get_mut(*sig_key) {
                        let len_before = cell.widget_subscribers.len();
                        // Retain-out the OWNER-QUALIFIED key, never the bare id:
                        // `*w != widget_id` here was the cross-window eviction —
                        // it removed every window's colliding widget from this
                        // signal's subscriber list.
                        cell.widget_subscribers.retain(|w| *w != key);
                        // Per-pair semantics: record only an ACTUAL signal-side
                        // removal (P4.14.3 / §15.3 (Emit points)). A no-op retain (the
                        // widget's second FieldTag edge on the same signal, or a
                        // widget not on this signal's list) records nothing, so it
                        // emits nothing.
                        if tracing && cell.widget_subscribers.len() < len_before {
                            removed.push(*sig_key);
                        }
                    }
                    // `g.signals.get_mut(sig_key) == None` (already-disposed
                    // signal) removes nothing from any signal-side index, so it
                    // emits nothing — matching the §15.3 (Emit points) row wording.
                }
                // The walk completed: drop the widget-side entry LAST, so an
                // unwind anywhere above leaves a repairable index rather than a
                // stranded, unreachable edge.
                g.widget_to_signals.remove(&key);
            }
        }
        removed
    }

    /// Emit the `signal::unsubscribe` records for a teardown that has ALREADY
    /// been applied — the single dispatch site for that event.
    ///
    /// `removed` is what [`Self::unregister_widget`] returned: one `SignalKey`
    /// per signal-side removal, in removal order. Calling this is the LAST step
    /// of a teardown, never an interleaved one: `Subscriber::on_trace` is user
    /// code, so the rule that no user code runs under the graph borrow applies,
    /// and the records must describe a graph the subscriber may legally observe.
    /// Both teardown paths obey that — the public
    /// [`Self::unregister_widget_subscriptions`] (the live one) and
    /// `SignalScope::drop` (whose widget walk is unreachable in V2; see the
    /// note there).
    pub(crate) fn emit_unsubscribes(widget_id: WidgetId, removed: &[SignalKey]) {
        for sig_key in removed {
            openapp_trace::event!(
                "signal::unsubscribe",
                "signal" => crate::signal::signal_key_to_u64(*sig_key),
                "widget" => widget_id.raw().get(),
            );
        }
    }

    /// Test-only helper: register a widget-side subscription edge for
    /// the inline unit tests at the bottom of this file.
    ///
    /// The production caller is the widget read-tracking pipeline
    /// (which routes through [`Self::subscribe_widget`] on every
    /// `Signal::get()` inside a widget body); this helper exists so the
    /// `q40_widget_subscriptions_round_trip` test can seed the index
    /// without driving an actual paint/layout pass.
    ///
    /// Takes a `FieldTag` parameter so the test
    /// surface can exercise both `LayoutAffecting` and `PaintOnly` edge
    /// shapes through the round-trip.
    #[cfg(test)]
    pub(crate) fn test_register_widget_subscription(
        &self,
        key: WidgetKey,
        sig: SignalKey,
        tag: FieldTag,
    ) {
        let mut g = self.graph.borrow_mut();
        g.subscribe_widget(key, sig, tag);
    }

    // =========================================================================
    // Q40 cross-crate trampolines (added by P1.12 per Q40 binding text:
    // "openapp-widget (P1.12) accesses them via a thin trampoline").
    //
    // These are the public static counterparts of the `pub(crate)`
    // `widget_subscriptions` / `unregister_widget` methods above. They
    // exist so the P1.12 widget runtime in `openapp-widget` can drive the
    // widget-side subscription index without crossing the `pub(crate)`
    // boundary. Per ARCH §4.3 (Signal Semantics) the index is the structural fix
    // for "subscriber-list memory leak when a widget is removed."
    //
    // Soundness: the static-method shape mirrors `flush()` / `has_pending()`
    // — every entry point routes through `with_runtime` which lazily
    // initializes the thread-local runtime, then drives the inner
    // `pub(crate)` method. `assert_main_thread()` runs first.
    // =========================================================================

    /// Register a widget-side subscription edge keyed on
    /// `(widget_id, signal, tag)` (production widget runtime hook).
    ///
    /// When a widget reads `signal` from inside its `paint()` body the
    /// runtime calls this with `FieldTag::PaintOnly`; from `layout()`
    /// with `FieldTag::LayoutAffecting`. The edge lands in the
    /// bidirectional index (the FieldTag
    /// column is what lets `signal.set(...)` propagation decide
    /// which dirty bits to set).
    ///
    /// # Idempotency (full-tuple dedup)
    ///
    /// Registering the same `(widget_id, signal, tag)` triple twice is
    /// a no-op. Registering the SAME `(widget_id, signal)` with TWO
    /// DIFFERENT tags produces TWO distinct edges — see
    /// `Graph::subscribe_widget` for the underlying
    /// dedup logic.
    ///
    /// # Every call site declares its tag
    ///
    /// There is no tag-less variant (no parallel `subscribe_widget_tagged`
    /// API either): the FieldTag is load-bearing for correctness
    /// of the three-bit dirty propagation, so every call site MUST
    /// declare its tag explicitly.
    ///
    /// # Owner attribution
    ///
    /// The edge is filed under the AMBIENT subscription owner — the token
    /// of the [`Self::push_subscription_owner`] scope in effect at the
    /// call, `None` outside any scope — exactly like the implicit
    /// read-tracking path (`record_widget_read`). That is what makes the
    /// index collision-immune: `WidgetId`s are minted per-arena and
    /// collide across windows, so `(owner, WidgetId)` is the real widget
    /// identity. Removing the edge therefore requires the SAME owner (see
    /// [`Self::unregister_widget_subscriptions`]).
    pub fn subscribe_widget<T: 'static>(
        widget_id: WidgetId,
        signal: impl Into<crate::ReadSignal<T>>,
        tag: FieldTag,
    ) {
        assert_main_thread();
        // W5-RS-2: a widget edge is a pure READ edge, so the READ-ONLY handle
        // is the honest parameter. `impl Into<ReadSignal<T>>` accepts
        // `&Signal<T>`, `Signal<T>`, `&ReadSignal<T>` and `ReadSignal<T>`
        // alike, so no existing call site changes — and a `derived(..)`
        // output, which since finding N2 is the commonest cell class in the
        // framework, becomes expressible here for the first time.
        let signal: crate::ReadSignal<T> = signal.into();
        let owner = current_subscription_owner();
        let key = (owner, widget_id);
        let sig = signal.signal_key();
        with_runtime(|rt| {
            let mut g = rt.graph.borrow_mut();
            g.subscribe_widget(key, sig, tag);
        });
        // (w5-140: the owner rides the subscription key `(owner, widget_id)`
        // above; the `SUBSCRIBER_OWNERS` provenance W6-OQ-3 kept in step here
        // is gone with its readers.)
    }

    /// Count the live widget-side subscriptions for `widget_id`. Returns
    /// `0` for an unknown widget (idempotent).
    ///
    /// Used by the widget runtime's `tests/runtime_signal_unsubscribe.rs`
    /// to assert "subscriber-list cardinality" after the slotmap drop-
    /// handler has run.
    ///
    /// **Sums across owners.** The index is keyed on
    /// `(owner, WidgetId)`, so this returns the total edge count for
    /// `widget_id` under EVERY owner. That is the right shape for a
    /// cardinality probe ("does this id still hold any edge anywhere?"),
    /// but it deliberately cannot distinguish two windows' colliding ids.
    /// Use [`Self::widget_subscription_count_for`] when the assertion is
    /// about ONE window's rows — e.g. any cross-window collision test.
    pub fn widget_subscription_count(widget_id: WidgetId) -> usize {
        assert_main_thread();
        with_runtime(|rt| {
            let g = rt.graph.borrow();
            g.widget_to_signals
                .iter()
                .filter(|((_owner, w), _edges)| *w == widget_id)
                .map(|(_k, edges)| edges.len())
                .sum()
        })
    }

    /// Count the live widget-side subscriptions for `widget_id` **under
    /// `owner`** — the owner-precise counterpart of
    /// [`Self::widget_subscription_count`].
    ///
    /// `owner` is the [`Self::push_subscription_owner`] token the edges
    /// were registered under (`None` for edges registered outside any
    /// owner scope). Returns `0` for an unknown `(owner, widget)` pair.
    ///
    /// This is the accessor a cross-window test needs: window A and window
    /// B both mint `WidgetId(1)`, and only the owner column tells their
    /// rows apart.
    pub fn widget_subscription_count_for(owner: Option<u64>, widget_id: WidgetId) -> usize {
        assert_main_thread();
        with_runtime(|rt| rt.widget_subscriptions((owner, widget_id)).len())
    }

    /// The live widget-side edges of `widget_id` **under `owner`**, each as
    /// the signal's id and the edge's [`FieldTag`] — the rows
    /// [`Self::widget_subscription_count_for`] counts, in registration order.
    ///
    /// Compare an edge's id with a handle's `Signal::id` /
    /// `ReadSignal::id` to name it. A cost gate pins a widget's edges by
    /// signal and tag with this (for example, which reads the tracked
    /// accessibility publish adds), where a count alone cannot say what
    /// grew.
    pub fn widget_edges_for(owner: Option<u64>, widget_id: WidgetId) -> Vec<(SignalId, FieldTag)> {
        assert_main_thread();
        with_runtime(|rt| rt.widget_subscriptions((owner, widget_id)))
    }

    /// Actual transitive input → output edges of the live derived computations
    /// feeding `outputs`. This copies opaque identities only; it neither reads
    /// values nor retains signals, evaluates closures or installs subscriptions.
    #[cfg(feature = "frame-diagnostics")]
    pub fn signal_dependency_edges(outputs: &[SignalId]) -> Vec<(SignalId, SignalId)> {
        assert_main_thread();
        with_runtime(|rt| {
            let graph = rt.graph.borrow();
            let producers: std::collections::HashMap<_, _> = graph
                .computations
                .iter()
                .filter_map(|(_, cell)| cell.output.map(|output| (output, &cell.deps)))
                .collect();
            let mut pending: Vec<_> = outputs.iter().map(|id| id.0).collect();
            let mut seen = std::collections::HashSet::new();
            let mut edges = std::collections::HashSet::new();
            while let Some(output) = pending.pop() {
                if !graph.signals.contains_key(output) || !seen.insert(output) {
                    continue;
                }
                if let Some(inputs) = producers.get(&output) {
                    for input in *inputs {
                        if graph.signals.contains_key(*input) {
                            edges.insert((SignalId(*input), SignalId(output)));
                            pending.push(*input);
                        }
                    }
                }
            }
            let mut edges: Vec<_> = edges.into_iter().collect();
            edges.sort_by_key(|(input, output)| (input.as_u64(), output.as_u64()));
            edges
        })
    }

    /// Count the widgets currently subscribed to `signal`. Returns `0`
    /// for a signal with no subscribers.
    ///
    /// Counterpart of [`Self::widget_subscription_count`] — this counts
    /// the **signal-side** index entry. Used by integration tests to
    /// confirm that after `unregister_widget_subscriptions` the signal's
    /// subscriber list is empty (the load-bearing assertion of the slot-
    /// map drop-handler test). Q40 (Staff Adj 7) trampoline.
    pub fn signal_widget_subscriber_count<T: 'static>(
        signal: impl Into<crate::ReadSignal<T>>,
    ) -> usize {
        assert_main_thread();
        // W5-RS-2 — see `subscribe_widget`.
        let signal: crate::ReadSignal<T> = signal.into();
        with_runtime(|rt| {
            let g = rt.graph.borrow();
            g.signals
                .get(signal.signal_key())
                .map(|cell| cell.widget_subscribers.len())
                .unwrap_or(0)
        })
    }

    /// Count the live signal CELLS in the graph (`Graph::signals` slotmap
    /// cardinality). **Test-support introspection only** — gated behind
    /// `cfg(any(test, feature = "__test-support"))` so it never enters the
    /// public release API.
    ///
    /// This counts reactive CELLS, NOT the subscription EDGES that
    /// [`Self::widget_subscription_count`] / [`Self::signal_widget_subscriber_count`]
    /// count. The two are distinct by design. Mirrors the
    /// existing static-trampoline shape (`assert_main_thread()` then
    /// `with_runtime`).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn signal_count() -> usize {
        assert_main_thread();
        with_runtime(|rt| rt.graph.borrow().signals.len())
    }

    /// Count the live computation CELLS in the graph (`Graph::computations`
    /// slotmap cardinality — deriveds + effects combined). **Test-support
    /// introspection only**, gated behind
    /// `cfg(any(test, feature = "__test-support"))`.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn computation_count() -> usize {
        assert_main_thread();
        with_runtime(|rt| rt.graph.borrow().computations.len())
    }

    /// Count the live `ComputationKind::Derived` computation CELLS.
    /// **Test-support introspection only**, gated behind
    /// `cfg(any(test, feature = "__test-support"))`. Reads
    /// `crate::graph::ComputationCell::kind`.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn derived_count() -> usize {
        assert_main_thread();
        with_runtime(|rt| {
            rt.graph
                .borrow()
                .computations
                .values()
                .filter(|c| matches!(c.kind, crate::graph::ComputationKind::Derived))
                .count()
        })
    }

    /// Count the live `ComputationKind::Effect` computation CELLS.
    /// **Test-support introspection only**, gated behind
    /// `cfg(any(test, feature = "__test-support"))`. Reads
    /// `crate::graph::ComputationCell::kind`.
    ///
    /// **Load-bearing:** the no-leak gate
    /// reads this to prove a leaked, inert effect cell is
    /// actually gone after the scope sweep. A no-leak witness built on
    /// the EDGE-counting helpers FALSE-GREENS the orphaned effect cell
    /// (`effect()` never pushes into `Graph::scopes`, so no
    /// `widget_subscribers` edge tracks it). Only this per-kind CELL count
    /// catches it.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn effect_count() -> usize {
        assert_main_thread();
        with_runtime(|rt| {
            rt.graph
                .borrow()
                .computations
                .values()
                .filter(|c| matches!(c.kind, crate::graph::ComputationKind::Effect))
                .count()
        })
    }

    /// Count the live scope CELLS in the graph (`Graph::scopes` slotmap
    /// cardinality). **Test-support introspection only**, gated behind
    /// `cfg(any(test, feature = "__test-support"))`.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn scope_count() -> usize {
        assert_main_thread();
        with_runtime(|rt| rt.graph.borrow().scopes.len())
    }

    /// **Diagnostic** — for each `dirty_signals` entry, return
    /// `(signal_key_ffi, widget_subscriber_count, computation_subscriber_count)`.
    /// A dirty signal with ZERO subscribers of either kind is reactive dead
    /// weight: `has_pending()` counts it (→ `Soon` wake) but nothing it
    /// touches forces a paint (→ no flush → it is never drained). Test-support
    /// introspection only.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn dirty_signals_detail_for_test() -> Vec<(u64, usize, usize)> {
        use slotmap::Key;
        assert_main_thread();
        with_runtime(|rt| {
            let g = rt.graph.borrow();
            g.dirty_signals
                .iter()
                .map(|k| {
                    let (w, c) = g
                        .signals
                        .get(*k)
                        .map(|cell| (cell.widget_subscribers.len(), cell.subscribers.len()))
                        .unwrap_or((0, 0));
                    (k.data().as_ffi(), w, c)
                })
                .collect()
        })
    }

    /// **Diagnostic** — the owners (opaque window tokens)
    /// holding an attributed pending paint, ascending. While non-empty, the
    /// flush residual keeps [`Self::has_pending`]'s paint arm up, so an entry
    /// for an owner no window serves explains a `Soon` wake nobody pays off.
    /// Read-only frame diagnostics; enabled by `frame-diagnostics`.
    #[cfg(any(test, feature = "frame-diagnostics"))]
    pub fn pending_paint_owners() -> Vec<u64> {
        assert_main_thread();
        let mut owners: Vec<u64> =
            PENDING_PAINT_OWNERS.with(|s| s.borrow().keys().copied().collect());
        owners.sort_unstable();
        owners
    }

    /// Unregister a widget from every signal it has subscribed to.
    ///
    /// Walks the widget-side index in `Graph::widget_to_signals`,
    /// removes each entry from the corresponding signal-side
    /// `widget_subscribers` list, then drops the widget-side index entry
    /// itself. Idempotent on an unknown `(owner, widget_id)` pair.
    ///
    /// # `owner` — the window whose arena minted `widget_id` (BINDING)
    ///
    /// `WidgetId`s are minted per-arena from `NonZeroU64::MIN` upward, so
    /// EVERY window's arena hands out `WidgetId(1)` and the ids collide
    /// across windows by construction — while the graph is ONE
    /// thread-local shared by every per-window `Runtime`. `owner` is the
    /// [`Self::push_subscription_owner`] token the removing window
    /// registered its edges under (`openapp_widget::Runtime` passes
    /// `Some(self.window_id.raw().get())`; the same token its `layout` /
    /// `paint` / `dispatch_event` passes push). Pass `None` only when the
    /// edges were themselves registered outside any owner scope.
    ///
    /// Removal is owner-scoped: `unregister_widget_subscriptions(Some(A),
    /// w)` cannot touch the rows window B registered for its own `w`.
    /// Before the owner column existed this call removed the single shared
    /// row and retained `w` out of EVERY signal it found there, so closing
    /// a dialog in window A permanently killed reactivity for window B's
    /// colliding widget — no panic, no log, and no self-heal (the write B
    /// was owed then looked subscriber-less to
    /// [`Self::drain_orphan_signals`], which reaped it and parked the app
    /// at `Idle`).
    ///
    /// A named owner retires only its exact graph and queue row. An unowned
    /// row cannot be attributed to that window and survives; its ownerless
    /// caller retires it explicitly with `None`. Framework runtime fanout
    /// enters the receiving subscription-owner scope before any same-size
    /// remeasurement, so it does not mint accidental unowned subscriptions.
    ///
    /// **Called by the widget runtime's slotmap drop-handler when
    /// a `WidgetId` is removed from the arena.** This is the structural
    /// enforcement of the signal runtime's auto-unregister contract — without
    /// it, widget-side subscriber lists grow monotonically.
    ///
    /// **Owner scrub.** Removal is keyed on the owner-qualified
    /// `(owner, WidgetId)` row, and the pending widget-dirty bucket of that
    /// owner drops the widget too. The two are kept in
    /// lockstep here so a single "widget removed" call clears BOTH the
    /// graph subscription edges AND the widget's pending dirty entries — without the
    /// scrub a recycled `WidgetId` would inherit stale dirty work, so
    /// [`Self::owner_has_pending_widget_dirty`] would report work the
    /// new widget never owed.
    /// The slotmap drop-handler is the only
    /// production caller, so folding the scrub here covers the whole
    /// removal path. The dirty-queue scrub is owner-scoped for the same
    /// reason the edge scrub is.
    ///
    /// # `signal::unsubscribe` — emitted LAST, with no borrow held
    ///
    /// One `signal::unsubscribe` event per signal-side removal (the per-pair
    /// contract lives on `Self::unregister_widget`), and every one of them is
    /// dispatched **after** this method has finished mutating state: the
    /// exact widget-side row, its signal-side lists, and the owner's pending bucket.
    /// `Subscriber::on_trace` is a hook the runtime invokes on a user type, so
    /// the rule that no user code runs under the graph borrow governs
    /// it exactly as it governs a payload `Clone` or the `signal::set`
    /// `Debug::fmt`. Emitting in-loop under `graph.borrow_mut()` would turn
    /// every widget teardown — every `for_each`
    /// row removal, every `dynamic` rebuild, every window close — into a hard
    /// re-entrant-borrow panic for any DevTools-style subscriber that so much
    /// as `peek`s a signal, and only with a subscriber attached.
    ///
    /// Three consequences, all contractual:
    ///
    /// * **Ordering.** A subscriber sees the teardown ATOMICALLY: on the first
    ///   record it receives, this widget is already absent from both index
    ///   halves and from its owner's pending bucket. It can never observe a
    ///   half-scrubbed teardown — no "edges gone but dirty work still there"
    ///   window, which is exactly what an in-loop emit would expose. Record order is
    ///   the exact owner-qualified widget row's edge order.
    ///   Pinned by `tests/fix_w5w1_trace_dispatch_outside_the_graph_borrow.rs`'s
    ///   `unsubscribe_dispatch_sees_a_fully_applied_teardown`, which produces
    ///   the subscription through `record_widget_read` and asserts it is
    ///   standing before the call; emitting before the scrub completes
    ///   turns that test red.
    /// * **Tracking.** A subscriber that mutates the graph from `on_trace` —
    ///   re-subscribing this widget, writing a signal, dropping a scope — acts
    ///   on a graph this call has already finished with. Its edits STAND and
    ///   are not re-scrubbed by the remaining records of the same teardown: a
    ///   re-subscribe from inside the dispatch survives the call by design,
    ///   because the runtime is not entitled to undo user writes made after the
    ///   operation they observed completed.
    /// * **Unwind.** A subscriber that panics out of `on_trace` unwinds this
    ///   call, but every index is already consistent, so nothing is stranded
    ///   and a retry is a clean no-op. The records after the panicking one are
    ///   lost (a trace-stream gap, not a state corruption).
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn unregister_widget_subscriptions(owner: Option<u64>, widget_id: WidgetId) {
        assert_main_thread();
        let removed = with_runtime(|rt| rt.unregister_widget((owner, widget_id)));
        PENDING_WIDGET_DIRTY.with(|q| {
            if let Some(bucket) = q.borrow_mut().get_mut(&owner) {
                bucket.retain(|entry| entry.key.1 != widget_id);
            }
        });
        // LAST: the `signal::unsubscribe` records (§4.2 / §15.3). See the
        // rustdoc above — every index the teardown owns is fully applied
        // before the first record reaches a subscriber.
        Self::emit_unsubscribes(widget_id, &removed);
    }

    /// **Owner-scoped teardown scrub (the window-close reap).**
    ///
    /// Retire EVERY `(Some(owner), _)` subscription row this window owner
    /// holds in ONE pass — the multi-window counterpart of the per-widget
    /// [`Self::unregister_widget_subscriptions`], called from
    /// `openapp_widget::Runtime`'s `Drop` when a window closes.
    ///
    /// A closed window's `crate::WidgetArena` is dropped without ever
    /// running `remove_widget_now` per id, so before this existed nothing
    /// scrubbed the dead owner's rows: every `(owner, WidgetId)` entry in
    /// `widget_to_signals`, the dead owner's `WidgetKey`s on each signal's
    /// `widget_subscribers` list, and the whole `SUBSCRIBER_OWNERS[owner]`
    /// sub-map survived. A later write to an app-level signal the closed
    /// window had read then re-enqueued it into `dirty_signals`, and
    /// [`Self::drain_orphan_signals`] refused to reap it (its
    /// `widget_subscribers` was non-empty for a widget no live arena holds)
    /// — so [`Self::has_pending`] stayed `true` and `about_to_wait` parked
    /// the loop at `Soon`/`Poll` with no window owing a frame: the ~idle-CPU
    /// busy-spin, and the rows grew unboundedly per open/close cycle.
    ///
    /// This walks the widget-side index for the owner's keys, retains each
    /// key OUT of every signal it subscribed (signal-side), drops the owner's
    /// `SUBSCRIBER_OWNERS` row wholesale, and scrubs the pending widget-dirty
    /// queue of this owner's un-drained work.
    ///
    /// # Collision safety
    ///
    /// `WidgetId`s are minted per-arena and collide across windows, so the
    /// scrub is keyed on the OWNER-qualified `crate::graph::WidgetKey`
    /// everywhere it can be — a live sibling window's colliding `WidgetId` is
    /// never touched. Pending records carry that same exact owner; direct
    /// writers with no subscriptions remain protected. None-attributed rows
    /// are conservative broadcast work and do not belong to the retiring owner.
    ///
    /// # The owed paint
    ///
    /// The owner's entry in `PENDING_PAINT_OWNERS` goes too. Since
    /// [`Self::flush_for`] discharges only the flushing window's own mark, a
    /// paint owed to a window torn down before it draws would otherwise stay
    /// in the set until `PENDING_PAINT_OWNER_STRIKE_CAP` foreign flushes
    /// evicted it — and the flush residual over it keeps [`Self::has_pending`]
    /// up the whole time. This used to be a second door
    /// (`forget_pending_paint_owner`) only the window-close path called, so a
    /// `Runtime` dropped any other way stranded its debt: the next window on
    /// the thread was paid a frame for it on every wake and never idled.
    ///
    /// ## Lockstep with the global gate (the N5 fix-tail)
    ///
    /// [`Self::flush_for`] is not the only way an entry leaves
    /// `PENDING_PAINT_OWNERS`; this scrub is the other one, and it is bound
    /// by the SAME invariant, stated on `flush_for` and enforced in both
    /// directions there:
    ///
    /// > `pending_paint == true` must NEVER coexist with both an empty
    /// > `PENDING_PAINT_OWNERS` AND a cleared broadcast bit.
    ///
    /// Scrubbing the LAST owner used to leave exactly that state — the global
    /// `crate::graph::Graph::pending_paint` flag up over an empty owner set
    /// — which is the idle busy-spin: [`Self::has_pending`] (the `NextWake`
    /// gate) keeps scheduling `Soon`, [`Self::owner_has_pending_paint`]
    /// answers `false` for EVERY window so `window_needs_redraw` draws none of
    /// them, so no [`Self::flush_for`] ever runs to drain the flag, so it
    /// never falls. Waiting for "the next flush" to drain it is not an escape:
    /// with no window drawing there is no next flush. And the sequence is
    /// ordinary — a window is told to repaint and is closed before it draws.
    ///
    /// So the scrub lowers the global flag WITH the last owner. The lowering
    /// is strictly downward and strictly conditional: it happens only when
    /// NOTHING is owed any more — no surviving attributed owner AND no raised
    /// `PENDING_PAINT_GLOBAL_BROADCAST`. Either of those keeps the flag up,
    /// because either means some window will still be woken, will draw, and
    /// will drain it through a real flush; clearing the flag under them would
    /// park the loop at `Idle` over owed work, which is the opposite skew (a
    /// LOST frame) the same invariant forbids. When neither holds, the flag is
    /// useless-true by construction: no window can claim a paint nobody owes.
    ///
    /// The broadcast bit itself is NOT touched — a wake-all is owed by every
    /// window and is not per-owner, so a single window's teardown cannot
    /// consume it (it is drained by the next flush, as before).
    ///
    /// Main-thread-asserted like every entry point.
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn forget_owner(owner: u64) {
        assert_main_thread();
        // Phase 1 — scrub the graph-side widget/signal indices for this owner,
        // collecting the affected `WidgetId`s so the pending-queue scrub below
        // can apply the same collision-safe guard.
        with_runtime(|rt| {
            let mut g = rt.graph.borrow_mut();
            let g = &mut *g;
            g.widget_invalidation_revisions
                .retain(|(o, _), _| *o != Some(owner));
            let keys: Vec<WidgetKey> = g
                .widget_to_signals
                .keys()
                .filter(|(o, _)| *o == Some(owner))
                .copied()
                .collect();
            for key in &keys {
                if let Some(signals) = g.widget_to_signals.remove(key) {
                    // Retain the OWNER-QUALIFIED key out of each signal's
                    // subscriber list — never the bare id (that was the
                    // cross-window eviction `unregister_widget` documents).
                    for (sig_key, _tag) in signals {
                        if let Some(cell) = g.signals.get_mut(sig_key) {
                            cell.widget_subscribers.retain(|w| *w != *key);
                        }
                    }
                }
            }
        });

        // Phase 3 — the pending widget-dirty queue: the dead owner's bucket
        // goes wholesale (w5-140: the queue is keyed by owner, so this is
        // unambiguous; a colliding live window keeps its own bucket).
        PENDING_WIDGET_DIRTY.with(|q| {
            q.borrow_mut().remove(&Some(owner));
        });

        // Phase 4 (card `w5-187`) — the owner's owed paint, the global gate
        // lowered with the LAST owner unless a wake-all is owed (rustdoc
        // above: the N5 fix-tail lockstep).
        let owed_by_a_survivor = PENDING_PAINT_OWNERS.with(|s| {
            let mut s = s.borrow_mut();
            s.remove(&owner);
            !s.is_empty()
        });
        if !owed_by_a_survivor && !PENDING_PAINT_GLOBAL_BROADCAST.with(|b| b.get()) {
            with_runtime(|rt| {
                rt.graph.borrow_mut().pending_paint = false;
            });
        }
    }

    /// Propagate a [`crate::Signal::set`] write to the widget-
    /// side dirty-tracking pipeline.
    ///
    /// Called from `Signal::set` (and `Signal::update`) AFTER
    /// [`crate::graph::Graph::enqueue_write`] has flagged the
    /// signal-side dirty bit, this method walks
    /// [`crate::graph::SignalCell::widget_subscribers`] and collects
    /// the strongest [`FieldTag`] per widget across all
    /// `widget_to_signals[widget]` entries for the written signal.
    /// Each `(widget_id, strongest_tag)` pair is appended to the
    /// thread-local [`PENDING_WIDGET_DIRTY`] queue.
    ///
    /// **Union-by-strongest semantics.** A
    /// widget that has BOTH a [`FieldTag::PaintOnly`] edge AND a
    /// [`FieldTag::LayoutAffecting`] edge from the same signal fires
    /// the LayoutAffecting branch exactly ONCE — the PaintOnly
    /// branch's effect is subsumed by the stronger
    /// LayoutAffecting branch's three-bit cascade + ancestor walk.
    /// Dedup happens at THIS layer (propagation-level
    /// strongest-collect), NOT at
    /// [`crate::graph::Graph::subscribe_widget`]'s edge-storage layer
    /// — modifying the subscribe-side dedup contract would break the
    /// edge-level boundary tests and the three rationale points
    /// at `graph.rs:122-148` (frame-conditional reads, explicit
    /// unsubscribe, devtools per-edge visualization).
    ///
    /// **Crate-private.** [`crate::Signal::set`] is the only caller;
    /// user code reaches the pending queue through
    /// [`Self::take_pending_widget_dirty`] (the public drain hook).
    #[cfg_attr(debug_assertions, inline(never))]
    pub(crate) fn propagate_signal_write_to_widget_dirty(
        &self,
        sig: crate::graph::SignalKey,
        source_value: std::rc::Weak<dyn std::any::Any>,
    ) {
        // Collect subscribers + per-widget strongest tag while
        // holding the graph borrow. The graph borrow is dropped
        // before the queue push so the queue's `RefCell` borrow
        // doesn't conflict with downstream graph operations.
        let entries: Vec<(WidgetKey, FieldTag)> = {
            let g = self.graph.borrow();
            let Some(cell) = g.signals.get(sig) else {
                return;
            };
            cell.widget_subscribers
                .iter()
                .copied()
                .filter_map(|widget_key| {
                    // `widget_key` is `(owner, WidgetId)`: the fan-out looks
                    // the edge set up under the SAME owner-qualified key the
                    // registration used, so window A's rows are never read
                    // for window B's colliding id (and vice versa). The pending
                    // queue retains this exact owner together with its source.

                    // For each widget, walk `widget_to_signals[widget]`
                    // and collect every FieldTag this widget has for
                    // `sig`. Take the strongest (LayoutAffecting >
                    // PaintOnly). A widget on the `widget_subscribers`
                    // list MUST have at least one edge — if the lookup
                    // returns empty, the asymmetric-column invariant
                    // has been violated (the signal-side list says
                    // "this widget subscribed" but the widget-side
                    // list doesn't agree). We defend with a `filter_map`
                    // that skips such widgets rather than panicking;
                    // a future maker introducing the regression would
                    // see this widget's dirty bits stop flipping, the
                    // P3.7 boundary tests turn RED, and the diagnostic
                    // surfaces.
                    // W4-WI-1: the union is a LATTICE JOIN over three
                    // incomparable variants, not a reduce to one tag. See
                    // `field_tag::minimal_cover` for why the incomparable pair
                    // `{PaintOnly, AccessibilityOnly}` yields TWO entries
                    // rather than a promotion to `LayoutAffecting` (which would
                    // force a relayout neither edge asked for), and why any set
                    // containing a `LayoutAffecting` still yields exactly one.
                    g.widget_to_signals.get(&widget_key).map(|edges| {
                        crate::field_tag::minimal_cover(
                            edges.iter().filter(|(s, _)| *s == sig).map(|(_, t)| *t),
                        )
                        .into_iter()
                        .map(move |tag| (widget_key, tag))
                    })
                })
                .flatten()
                .collect()
        };
        if entries.is_empty() {
            return;
        }
        let qualified = {
            let mut graph = self.graph.borrow_mut();
            // Field-tag entries for one subscriber are adjacent. Stamp once
            // per widget/write even when its edge has multiple incomparable tags.
            let mut previous = None;
            for (key, tag) in &entries {
                if previous != Some(*key) {
                    graph.invalidate_widget_revision(*key, *tag == FieldTag::LayoutAffecting);
                    previous = Some(*key);
                }
            }
            entries
                .into_iter()
                .map(|(key, tag)| PendingWidgetDirty {
                    key,
                    tag,
                    revision: graph.widget_invalidation_revisions[&key].any,
                    source: Some(sig),
                    source_value: Some(source_value.clone()),
                })
                .collect::<Vec<_>>()
        };
        PENDING_WIDGET_DIRTY.with(|q| {
            let mut q = q.borrow_mut();
            for entry in qualified {
                if entry.key.0.is_none() {
                    note_unattributed_enqueue();
                }
                q.entry(entry.key.0).or_default().push(entry);
            }
        });
    }

    /// Drain the WHOLE pending widget-dirty queue — every owner's entries
    /// (flattened, `None` first, then owners ascending) — returning every
    /// `(widget_id, strongest_tag)` entry accumulated since the last drain.
    ///
    /// **A window drains its own bucket.** The queue is keyed by
    /// the owner each entry belongs to; a per-window `Runtime` takes its
    /// snapshot through [`Self::take_pending_widget_dirty_for`] before apply,
    /// so callbacks cannot lose later writes and no window takes another's
    /// owned entries. This whole-queue form is for single-runtime tests and the
    /// boundary tests that inspect every entry.
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn take_pending_widget_dirty() -> Vec<(WidgetId, FieldTag)> {
        assert_main_thread();
        PENDING_WIDGET_DIRTY
            .with(|q| std::mem::take(&mut *q.borrow_mut()))
            .into_values()
            .flatten()
            .map(|entry| (entry.key.1, entry.tag))
            .collect()
    }

    /// Peek the WHOLE pending widget-dirty queue (every owner, flattened as
    /// [`Self::take_pending_widget_dirty`] orders it) without draining.
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn peek_pending_widget_dirty() -> Vec<(WidgetId, FieldTag)> {
        assert_main_thread();
        PENDING_WIDGET_DIRTY.with(|q| {
            q.borrow()
                .values()
                .flatten()
                .map(|entry| (entry.key.1, entry.tag))
                .collect()
        })
    }

    /// Clear the WHOLE pending widget-dirty queue (every owner's bucket).
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn clear_pending_widget_dirty() {
        assert_main_thread();
        PENDING_WIDGET_DIRTY.with(|q| q.borrow_mut().clear());
    }

    /// **The entries window `owner` applies:** its own bucket, and
    /// the unattributed bucket (`None`: enqueued outside any owner scope,
    /// owed by every window). Read-only.
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn peek_pending_widget_dirty_for(owner: u64) -> Vec<(WidgetId, FieldTag)> {
        assert_main_thread();
        PENDING_WIDGET_DIRTY.with(|q| {
            let q = q.borrow();
            q.get(&None)
                .into_iter()
                .chain(q.get(&Some(owner)))
                .flatten()
                .map(|entry| (entry.key.1, entry.tag))
                .collect()
        })
    }

    /// Take this owner's snapshot before consumer callbacks can enqueue later writes.
    /// Unattributed broadcasts remain until the explicit orchestrator drain.
    #[doc(hidden)]
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn take_pending_widget_dirty_for(owner: u64) -> Vec<(WidgetId, FieldTag)> {
        assert_main_thread();
        PENDING_WIDGET_DIRTY.with(|q| {
            let mut q = q.borrow_mut();
            let mut out: Vec<_> = q
                .get(&None)
                .into_iter()
                .flatten()
                .map(|entry| (entry.key.1, entry.tag))
                .collect();
            out.extend(
                q.remove(&Some(owner))
                    .into_iter()
                    .flatten()
                    .map(|entry| (entry.key.1, entry.tag)),
            );
            out
        })
    }

    /// **The unattributed bucket alone** (entries enqueued outside
    /// any owner scope): what the multi-window orchestrator hands every
    /// window, since no window can claim it. Read-only.
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn peek_unattributed_pending_widget_dirty() -> Vec<(WidgetId, FieldTag)> {
        assert_main_thread();
        PENDING_WIDGET_DIRTY.with(|q| {
            q.borrow()
                .get(&None)
                .map(|b| b.iter().map(|entry| (entry.key.1, entry.tag)).collect())
                .unwrap_or_default()
        })
    }

    /// Take the unattributed snapshot before any receiving-window callback runs.
    ///
    /// The application fans these exact rows out to every live runtime. Named
    /// buckets are untouched; a later unattributed enqueue belongs to the next
    /// fanout and is not cleared after this snapshot's consumers run.
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn take_unattributed_pending_widget_dirty() -> Vec<(WidgetId, FieldTag)> {
        assert_main_thread();
        PENDING_WIDGET_DIRTY
            .with(|q| q.borrow_mut().remove(&None))
            .into_iter()
            .flatten()
            .map(|entry| (entry.key.1, entry.tag))
            .collect()
    }

    /// **How many entries have ever been enqueued with NO owner**
    /// (the unattributed bucket's producers), for the leg that pins that no
    /// shipped widget produces one. Monotonic per thread.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn unattributed_pending_enqueues_for_test() -> u64 {
        assert_main_thread();
        UNATTRIBUTED_ENQUEUES.with(std::cell::Cell::get)
    }

    /// Push a `(widget_id, tag)` entry onto the pending-widget-dirty queue,
    /// under the ambient subscription owner.
    ///
    /// The non-signal counterpart to
    /// `Self::propagate_signal_write_to_widget_dirty` (which is
    /// signal-keyed): this is the id-keyed entry point used by
    /// `openapp_widget::Widget::mark_dirty`'s default body to route a
    /// non-signal mutation into the SAME queue the signal-write path feeds and
    /// the per-window runtime drains at the top of every frame.
    /// Main-thread asserted.
    #[cfg(any(test, feature = "__test-support", feature = "__runtime-internal"))]
    #[doc(hidden)]
    pub fn enqueue_pending_widget_dirty(widget_id: WidgetId, tag: FieldTag) {
        assert_main_thread();
        Self::enqueue_pending_widget_dirty_internal(widget_id, tag);
    }

    /// Scheduler implementation behind the gated `enqueue_pending_widget_dirty` framework/test bridge.
    #[cfg(any(test, feature = "__runtime-internal"))] // __test-support implies __runtime-internal
    pub(crate) fn enqueue_pending_widget_dirty_internal(widget_id: WidgetId, tag: FieldTag) {
        assert_main_thread();
        Self::enqueue_pending_widget_dirty_for_internal(
            current_subscription_owner(),
            widget_id,
            tag,
        );
    }

    /// **The named door:** push `(widget_id, tag)` into `owner`'s
    /// bucket. For a caller that knows its window but runs outside any owner
    /// scope (a programmatic mutation from an animation tick or a button in
    /// another context). `None` is the unattributed bucket — owed by every
    /// window, and counted ([`Self::unattributed_pending_enqueues_for_test`]):
    /// a producer should name its owner.
    #[cfg(any(test, feature = "__test-support", feature = "__runtime-internal"))]
    #[doc(hidden)]
    pub fn enqueue_pending_widget_dirty_for(
        owner: Option<u64>,
        widget_id: WidgetId,
        tag: FieldTag,
    ) {
        assert_main_thread();
        Self::enqueue_pending_widget_dirty_for_internal(owner, widget_id, tag);
    }

    /// Scheduler implementation behind the gated `enqueue_pending_widget_dirty_for` framework/test bridge.
    #[cfg(any(test, feature = "__runtime-internal"))] // __test-support implies __runtime-internal
    pub(crate) fn enqueue_pending_widget_dirty_for_internal(
        owner: Option<u64>,
        widget_id: WidgetId,
        tag: FieldTag,
    ) {
        assert_main_thread();
        let key = (owner, widget_id);
        if owner.is_none() {
            note_unattributed_enqueue();
        }
        let revision = with_runtime(|rt| {
            let mut graph = rt.graph.borrow_mut();
            graph.invalidate_widget_revision(key, tag == FieldTag::LayoutAffecting);
            graph.widget_invalidation_revisions[&key].any
        });
        PENDING_WIDGET_DIRTY.with(|q| {
            q.borrow_mut()
                .entry(owner)
                .or_default()
                .push(PendingWidgetDirty {
                    key,
                    tag,
                    revision,
                    source: None,
                    source_value: None,
                })
        });
    }

    /// Return every [`FieldTag`] under which `widget_id` is subscribed
    /// to `signal`.
    ///
    /// The returned `Vec` is empty when the widget has no edge to this
    /// signal; contains one entry when the widget has a single edge
    /// (e.g., it reads `signal` only from `paint()` → one `PaintOnly`
    /// entry); and contains two entries when the widget reads the same
    /// `signal` from BOTH `paint()` and `layout()` (one of each tag).
    ///
    /// Used by:
    /// - **Boundary tests** to verify the
    ///   FieldTag on a registered edge — the
    ///   [`Self::widget_subscription_count`] accessor gives only a
    ///   length; this gives the per-tag identity needed to pin
    ///   "PaintOnly vs LayoutAffecting" mutation-resistance.
    ///
    /// **Trampoline.** Static method shape matches
    /// the existing trampoline pattern at `widget_subscription_count` /
    /// `signal_widget_subscriber_count` — main-thread-asserted, routes
    /// through `with_runtime` for the lazy thread-local init.
    /// **Sums across owners** — the index is keyed on
    /// `(owner, WidgetId)`, so this concatenates the tags `widget_id`
    /// holds for `signal` under EVERY owner. Same rationale (and same
    /// caveat) as [`Self::widget_subscription_count`]; use
    /// [`Self::widget_signal_field_tags_for`] when the assertion is about
    /// ONE window's rows.
    pub fn widget_signal_field_tags<T: 'static>(
        widget_id: WidgetId,
        signal: impl Into<crate::ReadSignal<T>>,
    ) -> Vec<FieldTag> {
        assert_main_thread();
        // W5-RS-2 — see `subscribe_widget`.
        let signal: crate::ReadSignal<T> = signal.into();
        let sig_key = signal.signal_key();
        with_runtime(|rt| {
            let g = rt.graph.borrow();
            g.widget_to_signals
                .iter()
                .filter(|((_owner, w), _edges)| *w == widget_id)
                .flat_map(|(_k, edges)| {
                    edges
                        .iter()
                        .filter_map(|(s, t)| if *s == sig_key { Some(*t) } else { None })
                })
                .collect()
        })
    }

    /// Every [`FieldTag`] under which `widget_id` is subscribed to
    /// `signal` **under `owner`** — the owner-precise counterpart of
    /// [`Self::widget_signal_field_tags`].
    ///
    /// `owner` is the [`Self::push_subscription_owner`] token the edges
    /// were registered under (`None` for edges registered outside any
    /// owner scope).
    pub fn widget_signal_field_tags_for<T: 'static>(
        owner: Option<u64>,
        widget_id: WidgetId,
        signal: impl Into<crate::ReadSignal<T>>,
    ) -> Vec<FieldTag> {
        assert_main_thread();
        // W5-RS-2 — see `subscribe_widget`. The owner-precise counterpart has
        // to move with its sibling: it is the same read edge asked about with
        // one more column, and leaving it on `&Signal<T>` would keep exactly
        // the introspection gap the finding is about for multi-window callers.
        let signal: crate::ReadSignal<T> = signal.into();
        let sig_key = signal.signal_key();
        with_runtime(|rt| {
            let g = rt.graph.borrow();
            g.widget_to_signals
                .get(&(owner, widget_id))
                .map(|edges| {
                    edges
                        .iter()
                        .filter_map(|(s, t)| if *s == sig_key { Some(*t) } else { None })
                        .collect()
                })
                .unwrap_or_default()
        })
    }

    // =========================================================================
    // P3.6 widget-tracking stack trampolines.
    //
    // The widget-tracking stack is a thread-local `Vec<(WidgetId, FieldTag)>`
    // that records "which widget body is currently executing and under
    // which FieldTag." Push on entry into `paint()` / `layout()`; pop on
    // exit (RAII via [`WidgetTrackingGuard`]).
    //
    // The stack lives in `openapp-signals` (not `openapp-widget`) because
    // [`crate::Signal::get`] consults it on every read, and the lower-
    // layer crate cannot depend on the upper-layer crate. The widget
    // runtime calls [`Self::push_widget_tracking`] at the top of its
    // `paint_subtree` / `layout_subtree` functions and stores the
    // returned guard for the duration of the widget's body.
    //
    // See `docs/build/questions.md` SA78 for the layering rationale.
    // =========================================================================

    /// Push `(widget_id, tag)` onto the thread-local widget-tracking
    /// stack and return a RAII guard whose `Drop` impl pops the entry.
    ///
    /// **Push discipline (BINDING).** The widget
    /// runtime calls this at the top of `paint_subtree` /
    /// `layout_subtree`, before invoking the widget's `paint(...)` /
    /// `layout(...)` body. The returned guard MUST be bound to a local
    /// variable so its `Drop` fires when the function scope exits — on
    /// every exit path, INCLUDING panic-unwind. A widget body that
    /// panics partway through must NOT leave a stale entry on the
    /// stack; the RAII guard is the structural fix.
    ///
    /// **Pair with `current_widget_tracking()`.** During the widget's
    /// body, [`crate::Signal::get`] reads `current_widget_tracking()` —
    /// which returns the TOP of the stack — to attribute the read to
    /// the correct widget+tag. Nested `paint_subtree(parent) →
    /// paint_subtree(child)` recursion correctly attributes the child's
    /// reads to the child (which pushed last and sits on top).
    ///
    /// **Main-thread enforcement.** The stack is a thread-local, but
    /// `assert_main_thread()` runs first as belt-and-braces: a worker
    /// thread pushing here would corrupt the next main-thread
    /// `Signal::get` read's attribution. Matches the existing trampoline
    /// pattern at `widget_subscription_count` /
    /// `signal_widget_subscriber_count` / `unregister_widget_subscriptions`.
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn push_widget_tracking(widget_id: WidgetId, tag: FieldTag) -> WidgetTrackingGuard {
        assert_main_thread();
        // W4-RD-3: the guard carries the SERIAL of the entry it pushed, so its
        // `Drop` can remove its OWN entry instead of blind-popping the top.
        let serial = WIDGET_TRACKING_SERIAL.with(|c| {
            let next = c.get().wrapping_add(1);
            c.set(next);
            next
        });
        WIDGET_TRACKING_STACK.with(|s| s.borrow_mut().push((serial, widget_id, tag)));
        WidgetTrackingGuard {
            serial,
            _priv: PhantomData,
        }
    }

    /// Return the top of the widget-tracking stack, or `None` if no
    /// widget body is currently executing.
    ///
    /// Used by:
    /// - [`crate::Signal::get`] (via the crate-internal
    ///   `record_widget_read` helper) on every read to attribute the
    ///   widget-side edge to the correct `(WidgetId, FieldTag)`.
    /// - The boundary tests, which inspect the stack at known
    ///   points during a `paint()` / `layout()` pass.
    ///
    /// Returns the TOP entry (last-pushed), NOT the bottom. Reading the
    /// bottom would attribute every nested widget's reads to the
    /// outermost widget — see boundary test BT-8
    /// (`seam_widget_nested_paint_attributes_reads_to_inner_widget`)
    /// for the mutation-resistance pin.
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn current_widget_tracking() -> Option<(WidgetId, FieldTag)> {
        assert_main_thread();
        WIDGET_TRACKING_STACK.with(|s| s.borrow().last().map(|(_, w, t)| (*w, *t)))
    }

    /// Whether a signal read would currently record a dependency.
    ///
    /// Covers live computations, borrowed read observers and widget reads,
    /// respecting computation barriers and retired observer epochs. This query
    /// does not initialize a runtime; data models can use it to allocate their
    /// reactive publication channels only when first observed.
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn is_read_tracking() -> bool {
        if WIDGET_TRACKING_STACK
            .try_with(|stack| !stack.borrow().is_empty())
            .unwrap_or(false)
        {
            return true;
        }
        RUNTIME
            .try_with(|slot| {
                let slot = slot.borrow();
                let Some(runtime) = slot.as_ref() else {
                    return false;
                };
                let graph = runtime.graph();
                let graph = graph.borrow();
                graph
                    .tracking_stack
                    .last()
                    .is_some_and(|key| graph.computations.contains_key(*key))
                    || graph.observers.is_tracking(graph.tracking_stack.len())
            })
            .unwrap_or(false)
    }

    // =========================================================================
    // Flameflood fix — per-owner subscriber provenance API.
    //
    // `WidgetId`s collide across per-window arenas, so the global pending
    // widget-dirty queue (keyed only on `WidgetId`) cannot be attributed to
    // the right window. The upper layer (the widget runtime) wraps each
    // owner's paint/layout pass in [`Self::push_subscription_owner`] with an
    // opaque `u64` token; subscriptions recorded during that scope land under
    // the token in `SUBSCRIBER_OWNERS`. [`Self::owner_has_pending_widget_dirty`]
    // then answers "does this owner own a widget in the pending queue?" —
    // collision-immune, because a widget that never subscribed (a static
    // `Text`) is absent from every owner set.
    //
    // The signals layer stays window-agnostic: the token is just a `u64`.
    // =========================================================================

    /// Push `owner` as the active subscription-owner token and return a
    /// RAII guard whose `Drop` restores the previous owner.
    ///
    /// While the guard is alive, every widget subscription recorded via
    /// `record_widget_read` is filed under `owner` (the subscription row
    /// is keyed `(owner, WidgetId)`). The widget runtime wraps its per-window
    /// paint/layout pass in this scope with `window.raw().get()` as the
    /// token, so subscriptions are attributed to the owning window despite
    /// per-arena `WidgetId` collisions.
    pub fn push_subscription_owner(owner: u64) -> SubscriptionOwnerGuard {
        assert_main_thread();
        SubscriptionOwnerGuard {
            serial: push_subscription_owner_entry(owner),
        }
    }

    /// Returns `true` iff window `owner` owes widget-dirty work: its own
    /// bucket of the pending queue, or the unattributed bucket, is non-empty.
    ///
    /// **Exact by construction.** Every entry carries the owner its
    /// producer knew (the subscriber key's owner on the signal path, the
    /// ambient or named owner on the enqueue path), so no attribution is
    /// reconstructed.
    ///
    /// Read-only: does NOT drain the pending state or mutate any arena.
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn owner_has_pending_widget_dirty(owner: u64) -> bool {
        assert_main_thread();
        PENDING_WIDGET_DIRTY.with(|q| {
            let q = q.borrow();
            q.get(&Some(owner)).is_some_and(|b| !b.is_empty())
                || q.get(&None).is_some_and(|b| !b.is_empty())
        })
    }

    /// Capture only exact PaintOnly debt already present for this owner.
    /// Capture is read-only; no flush, callback or acknowledgement occurs.
    #[doc(hidden)]
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn capture_paint_debt(owner: u64) -> PaintDebtReceipt {
        assert_main_thread();
        let mut revisions = std::collections::HashMap::new();
        PENDING_WIDGET_DIRTY.with(|q| {
            for entry in q
                .borrow()
                .values()
                .flatten()
                .filter(|entry| entry.key.0 == Some(owner) && entry.tag == FieldTag::PaintOnly)
            {
                revisions
                    .entry(entry.key.1)
                    .and_modify(|revision: &mut u64| *revision = (*revision).max(entry.revision))
                    .or_insert(entry.revision);
            }
        });
        PaintDebtReceipt { owner, revisions }
    }

    /// Commit only recipients actually served by a successful paint transaction.
    /// Later same-widget writes have newer stamps and remain queued. Other tags,
    /// owners and unattributed broadcasts are never acknowledged here.
    #[doc(hidden)]
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn acknowledge_paint_debt(
        receipt: PaintDebtReceipt,
        served: &std::collections::HashSet<WidgetId>,
    ) {
        assert_main_thread();
        let completed = PENDING_WIDGET_DIRTY.with(|q| {
            let mut queue = q.borrow_mut();
            let mut candidates = Vec::new();
            for bucket in queue.values_mut() {
                bucket.retain(|entry| {
                    let served_revision = entry.key.0 == Some(receipt.owner)
                        && entry.tag == FieldTag::PaintOnly
                        && served.contains(&entry.key.1)
                        && receipt
                            .revisions
                            .get(&entry.key.1)
                            .is_some_and(|revision| entry.revision <= *revision);
                    if served_revision {
                        if let (Some(source), Some(value)) =
                            (entry.source, entry.source_value.as_ref())
                        {
                            candidates.push((source, value.clone()));
                        }
                    }
                    !served_revision
                });
            }

            if candidates.is_empty() {
                return candidates;
            }
            let pending_sources: std::collections::HashSet<_> = queue
                .values()
                .flatten()
                .filter_map(|entry| entry.source)
                .collect();
            candidates.retain(|(source, _)| !pending_sources.contains(source));
            candidates
        });
        if completed.is_empty() {
            return;
        }
        with_runtime(|rt| {
            let mut graph = rt.graph.borrow_mut();
            // The identity belongs to the original enqueue, before the old payload's
            // Drop can reenter painting. A receipt captured inside a later Drop
            // therefore cannot retire that later, not-yet-fanned-out write.
            let eligible: std::collections::HashSet<_> = completed
                .into_iter()
                .filter_map(|(source, value)| {
                    graph
                        .signals
                        .get(source)
                        .filter(|cell| {
                            cell.subscribers.is_empty()
                                && !graph.observers.signal_pending(source)
                                && std::rc::Weak::ptr_eq(&value, &Rc::downgrade(&cell.value))
                        })
                        .map(|_| source)
                })
                .collect();
            if eligible.is_empty() {
                return;
            }
            let mut removed = Vec::new();
            graph.dirty_signals.retain(|source| {
                if eligible.contains(source) {
                    removed.push(*source);
                    false
                } else {
                    true
                }
            });
            for source in &removed {
                if let Some(cell) = graph.signals.get_mut(*source) {
                    cell.dirty = false;
                }
            }
            // Match ordinary flush accounting: only actual dirty-ledger entries
            // count, and every eligible source has zero computation subscribers.
            #[cfg(any(test, feature = "frame-diagnostics"))]
            crate::graph::accumulate_drain_stats(removed.len() as u64, 0);
        });
    }
}

// =========================================================================
// P3.6 widget-tracking stack — thread-local + RAII guard.
//
// The stack is thread-local (one per main thread) so widget read
// tracking is single-threaded by construction. Cross-thread push/pop
// is structurally impossible because [`WidgetTrackingGuard`] is `!Send`
// (the `PhantomData<*const ()>` marker), but `assert_main_thread()` in
// the push trampoline is the belt-and-braces check for
// non-main-thread `signal.get()` calls.
// =========================================================================

thread_local! {
    /// Thread-local queue of pending widget-dirty entries.
    ///
    /// Populated by [`SignalRuntime::propagate_signal_write_to_widget_dirty`]
    /// on every [`crate::Signal::set`] / [`crate::Signal::update`].
    /// Drained by [`SignalRuntime::take_pending_widget_dirty`] (or
    /// peeked + cleared by the per-window apply-and-clear protocol).
    ///
    /// **Shape.** `Vec<(WidgetId, FieldTag)>` carries the per-widget
    /// strongest tag (LayoutAffecting > PaintOnly) computed at
    /// propagation time. Multiple entries for the same `widget_id`
    /// from multiple signal writes within one frame are NOT dedup'd
    /// at queue level — the consuming runtime can `with_dirty_bits`
    /// repeatedly without correctness loss (the per-bit `Cell::set`
    /// is idempotent), and the queue stays cheap to write.
    ///
    /// **Lifecycle.** Cleared at end-of-frame by the runtime's
    /// [`SignalRuntime::clear_pending_widget_dirty`] call. Stale
    /// entries across the frame boundary would re-fire dirty marks
    /// for widgets whose signal writes have already been consumed —
    /// the explicit clear is the structural invariant.
    static PENDING_WIDGET_DIRTY: RefCell<PendingByOwner> =
        const { RefCell::new(std::collections::BTreeMap::new()) };

    /// Count of entries enqueued with NO owner (the unattributed
    /// bucket's producers); read by
    /// `SignalRuntime::unattributed_pending_enqueues_for_test`.
    static UNATTRIBUTED_ENQUEUES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };

    /// **Per-window attribution of the conservative
    /// GLOBAL `pending_paint` flag.**
    ///
    /// The set of owner tokens (opaque `u64`s — each a window's
    /// `window.raw().get()`) that owe a paint this frame because a
    /// __runtime-internal pseudo-state transition (HOVER / ACTIVE / PRESSED /
    /// FOCUS) or model-mutation paint fired while that owner's scope was
    /// ambient. This is separate from qualified widget-dirty records: these
    /// marks request a window paint without a specific widget recipient.
    ///
    /// Populated by [`SignalRuntime::mark_pending_paint_for`] (explicit
    /// owner) and by `SignalRuntime::mark_pending_paint` when
    /// [`SUBSCRIPTION_OWNER_STACK`] has a live scope. Read by
    /// [`SignalRuntime::owner_has_pending_paint`] (the per-window fan-out
    /// gate `openapp_widget`'s `window_needs_redraw` arm(1) consults).
    /// **Draining (N5 — per-owner).** [`SignalRuntime::flush_for`] — the
    /// per-window frame drain — removes ONLY the flushing window's own
    /// entry, so one window's flush can no longer discard the paint another
    /// window owes. The window-agnostic [`SignalRuntime::flush`] (which names
    /// no owner) still clears the whole set, and
    /// [`SignalRuntime::forget_owner`] scrubs a single entry at window
    /// teardown so a destroyed window cannot strand one.
    ///
    /// **A surviving entry is SELF-DRAINING.**
    /// The value stored per owner is a STRIKE COUNT: the number of
    /// [`SignalRuntime::flush_for`] calls served by a *different* owner since
    /// this mark was made. A fresh mark resets it to `0`; the owner's own
    /// flush removes the entry outright; and an entry that reaches
    /// [`PENDING_PAINT_OWNER_STRIKE_CAP`] is EVICTED.
    ///
    /// It has to be, because nothing else can shed it. `flush_for` removes
    /// only the flushing window's own entry, so in the window-attributed API —
    /// the only one a multi-window host uses — every other channel out of this
    /// set is host discipline: [`SignalRuntime::forget_owner`]
    /// at window teardown, or the window-agnostic [`SignalRuntime::flush`].
    /// The token is an opaque `u64` this layer cannot validate, so a mark for
    /// a window that never draws (closed before its first frame with no
    /// teardown scrub, an owner scope entered for a window whose runtime is
    /// already gone, a caller-chosen token no window will ever flush) used to
    /// stay here for the life of the thread — and, through the residual below,
    /// pinned the `NextWake` gate `true` forever while
    /// [`SignalRuntime::owner_has_pending_paint`] answered `false` for every
    /// LIVE window, so no window ever drew to drain it. That is a full core
    /// and the battery, silently.
    ///
    /// **The cap is bounded from BOTH sides, deliberately.** Too small and the
    /// eviction re-opens N5 — a live window's freshly owed paint discarded
    /// before the host could fan a wake out to it (a LOST frame). Too large
    /// and the busy-spin above is merely slower. The strike clock is driven by
    /// FOREIGN flushes, so with `W` live windows each draining once per frame
    /// an unserviced mark survives at least `PENDING_PAINT_OWNER_STRIKE_CAP /
    /// W` frames — with the cap at 256, tens of frames for any realistic
    /// window count, against a host that fans a wake out on the very next
    /// iteration of the event loop. A window that is genuinely alive and owes
    /// a paint therefore always draws long before its mark expires; a window
    /// that has not drawn in hundreds of frame drains is not going to.
    ///
    /// The signals layer stays window-agnostic — the token is an opaque
    /// `u64` chosen by the caller; no `WindowId` type leaks here.
    static PENDING_PAINT_OWNERS: RefCell<std::collections::HashMap<u64, u32>> =
        RefCell::new(std::collections::HashMap::new());

    /// **The None-scope conservative-broadcast fallback.**
    ///
    /// Set `true` by a bare `SignalRuntime::mark_pending_paint` fired with
    /// NO ambient owner scope ([`SUBSCRIPTION_OWNER_STACK`] empty) — the
    /// genuinely-unattributable case (a timer / async callback owing a paint
    /// outside any layout / paint / dispatch scope). While set,
    /// [`SignalRuntime::owner_has_pending_paint`] returns `true` for ANY
    /// owner, reproducing the pre-fix wake-all so no owed paint is silently
    /// dropped. Cleared by EVERY flush — [`SignalRuntime::flush`] and
    /// [`SignalRuntime::flush_for`] alike — in the same lockstep drain as
    /// [`crate::graph::Graph::pending_paint`]. Unlike [`PENDING_PAINT_OWNERS`]
    /// this bit is NOT narrowed per-owner by `flush_for` (N5): a broadcast is
    /// owed by every window and this layer holds no window registry, so
    /// per-window consumption of a wake-all is not expressible here.
    static PENDING_PAINT_GLOBAL_BROADCAST: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };

    /// Monotonic serial source for [`WIDGET_TRACKING_STACK`] entries (W4-RD-3).
    /// Each [`SignalRuntime::push_widget_tracking`] takes the next value and
    /// its guard removes THAT entry on drop, wherever it then sits — the same
    /// mechanism [`SUBSCRIPTION_OWNER_SERIAL`] gives the owner stack, one field
    /// over.
    static WIDGET_TRACKING_SERIAL: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };

    /// Thread-local stack of `(serial, widget_id, field_tag)` entries — one
    /// frame per currently-executing widget body. The leading `serial` is the
    /// entry's own identity from [`WIDGET_TRACKING_SERIAL`]; it is what lets a
    /// guard remove ITS entry rather than whatever is on top (W4-RD-3).
    ///
    /// Pushed by [`SignalRuntime::push_widget_tracking`] at the top of
    /// `paint_subtree` / `layout_subtree`; popped by
    /// [`WidgetTrackingGuard::drop`] at function-scope exit (normal OR
    /// panic-unwind).
    ///
    /// Read by [`record_widget_read`] on every `Signal::get` to
    /// attribute the read to the correct widget. The top of the stack
    /// is the widget whose body is currently executing — recursion into
    /// a child widget pushes a fresh entry that supersedes the parent
    /// until the recursion returns.
    static WIDGET_TRACKING_STACK: RefCell<Vec<(u64, WidgetId, FieldTag)>> =
        const { RefCell::new(Vec::new()) };

    /// **Flameflood fix — per-owner subscriber provenance.**
    ///
    /// The active "owner token" scopes (opaque `u64`s the upper layer pushes
    /// while a specific owner — e.g. one window's runtime — is painting/laying
    /// out its widgets). The INNERMOST live scope is the stack top; an empty
    /// stack means no owner scope is active.
    ///
    /// `WidgetId`s are minted per-arena and therefore COLLIDE across
    /// windows (two arenas both start at `WidgetId(1)`), so a pending
    /// widget-dirty entry keyed only on `widget_id` cannot be attributed
    /// to the right window. This owner token disambiguates: when a widget
    /// subscribes to a signal during its owner's paint/layout scope, the
    /// subscription is recorded under that owner (its row is keyed
    /// `(owner, WidgetId)`). The signals layer stays window-agnostic —
    /// the token is an opaque `u64` chosen by the caller.
    ///
    /// **A STACK, not a stashed-`prev` cell (W4-WI-5).** This used to be a
    /// single `Cell<Option<u64>>` that each guard `replace`d while stashing the
    /// previous value and blindly `set` back on `Drop`. That is correct only
    /// for LIFO release: drop the OUTER guard first and the inner guard's
    /// `Drop` RESURRECTED the outer owner *after every scope had ended*, so
    /// from the first non-LIFO release onward every unattributable
    /// `SignalRuntime::mark_pending_paint` in the process was pinned to a
    /// window that was not painting (instead of raising the conservative
    /// wake-all), and every widget read outside a pass was filed under that
    /// dead owner. Non-LIFO release is not exotic:
    /// guards parked in a `Vec` and removed from the front, a guard moved into
    /// a struct dropped in field order, an explicit `drop(outer)` before an
    /// inner scope ends. Each entry carries a monotonic SERIAL so a guard
    /// removes exactly its OWN entry rather than blind-popping the top: a
    /// non-LIFO release then leaves the still-live inner scope in effect, and
    /// once every guard is gone the stack is empty — never "some earlier
    /// owner". Mirrors [`WIDGET_TRACKING_STACK`], the same shape one field over.
    static SUBSCRIPTION_OWNER_STACK: RefCell<Vec<(u64, u64)>> = const { RefCell::new(Vec::new()) };

    /// Monotonic serial source for [`SUBSCRIPTION_OWNER_STACK`] entries. Each
    /// guard remembers its own serial so its `Drop` can retire exactly its own
    /// scope under any release order.
    static SUBSCRIPTION_OWNER_SERIAL: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };

}

/// RAII guard returned by [`SignalRuntime::push_widget_tracking`].
///
/// Dropping the guard pops the top entry from the thread-local widget-
/// tracking stack. The pop fires on EVERY exit path of the enclosing
/// scope, including panic-unwind — this is the load-bearing
/// correctness guarantee for the push-discipline contract.
///
/// # `!Send` and `!Sync`
///
/// The guard cannot cross thread boundaries, so it cannot pop the
/// wrong thread's stack. The `PhantomData<*const ()>` marker enforces
/// this at the type level (`*const T` is neither `Send` nor `Sync`).
/// The compile-fail doctests below pin this empirically:
///
/// ```compile_fail
/// use openapp_signals::WidgetTrackingGuard;
/// fn assert_send<T: Send>() {}
/// assert_send::<WidgetTrackingGuard>();   // must NOT compile
/// ```
///
/// ```compile_fail
/// use openapp_signals::WidgetTrackingGuard;
/// fn assert_sync<T: Sync>() {}
/// assert_sync::<WidgetTrackingGuard>();   // must NOT compile
/// ```
///
/// # Release order is irrelevant (W4-RD-3)
///
/// The guard removes ITS OWN entry, identified by a serial minted at push
/// time — it does not pop the top. So dropping an outer guard before an inner
/// one leaves the still-live inner widget in effect, and reads made inside the
/// inner body are attributed to the inner widget however the guards are
/// released. This is the same mechanism [`SubscriptionOwnerGuard`] uses, and it
/// is a correctness property in BOTH profiles rather than a `debug_assert` that
/// would vanish from the shipped build.
pub struct WidgetTrackingGuard {
    /// **This guard's own entry serial in [`WIDGET_TRACKING_STACK`].**
    ///
    /// The guard used to carry NO data at all, so its `Drop` could only
    /// blind-pop whatever was on top. Dropping an OUTER guard before an inner
    /// one therefore removed the INNER widget's entry and silently re-pointed
    /// the whole tracking stack: every read made inside the inner widget's body
    /// while both guards were live got attributed to the OUTER widget, and
    /// `current_widget_tracking()` reported the outer widget while the inner
    /// guard was still alive.
    ///
    /// The `debug_assert!` that used to sit in `Drop` guarded UNDERFLOW, which
    /// is structurally unreachable (guards are 1:1 with pushes and are not
    /// `Clone`), while the reachable violation — non-LIFO release — was
    /// unguarded. And a `debug_assert` could not have been the answer anyway:
    /// it vanishes from the release build, so a shipped app would mis-attribute
    /// in silence.
    ///
    /// Carrying the serial makes the release order IRRELEVANT rather than
    /// merely diagnosed, which is the same shape
    /// [`SubscriptionOwnerGuard`] already uses for the owner stack.
    serial: u64,
    /// `PhantomData<*const ()>` makes the guard `!Send` and `!Sync`
    /// (a raw pointer is neither). Without this marker, accidentally
    /// adding a `Send` field (e.g. a `String` for diagnostics) would
    /// silently let the guard cross thread boundaries. `serial` is `u64`
    /// and would NOT have kept the guard `!Send` on its own.
    _priv: PhantomData<*const ()>,
}

impl Drop for WidgetTrackingGuard {
    #[cfg_attr(debug_assertions, inline(never))]
    fn drop(&mut self) {
        // W4-RD-3: remove THIS guard's entry, wherever it now sits — never the
        // top. `rposition` because a guard's own entry is overwhelmingly near
        // the top (the LIFO case is one comparison), and the scan is over live
        // widget bodies only, which is the current paint/layout recursion
        // depth.
        WIDGET_TRACKING_STACK.with(|s| {
            let mut stack = s.borrow_mut();
            match stack.iter().rposition(|(sn, _, _)| *sn == self.serial) {
                Some(pos) => {
                    stack.remove(pos);
                }
                None => {
                    // Unreachable through the public API: the serial is minted
                    // by the only constructor and the guard is neither `Clone`
                    // nor `Copy`, so exactly one entry exists per guard and
                    // nothing else removes it.
                    debug_assert!(
                        false,
                        "openapp-signals: WidgetTrackingGuard dropped but its \
                         own stack entry (serial {}) is gone. Guards are 1:1 \
                         with pushes and are not `Clone`, so this is an \
                         openapp-signals internal invariant violation (please \
                         report). (P3.6 / SA78)",
                        self.serial
                    );
                }
            }
        });
    }
}

/// **Flameflood fix** — RAII guard returned by
/// [`SignalRuntime::push_subscription_owner`]. Dropping it retires that owner
/// scope, so nested owner scopes (and the no-owner default outside any pass)
/// compose correctly on every exit path, including panic-unwind **and
/// out-of-order release** (W4-WI-5): the guard removes its OWN entry from
/// `SUBSCRIPTION_OWNER_STACK`, never blind-pops the top, so dropping an outer
/// guard first leaves the still-live inner scope in effect and the LAST guard
/// to drop always leaves no ambient owner at all.
///
/// `#[must_use]`, like its sibling [`WakeWindowScope`]: a bare
/// `push_subscription_owner(id);` statement binds nothing, so the guard drops
/// at the end of that statement and the "scope" is an instantly-closed no-op —
/// a silent misattribution of everything the caller meant to cover.
#[must_use]
pub struct SubscriptionOwnerGuard {
    /// This scope's entry serial in [`SUBSCRIPTION_OWNER_STACK`]; retired on
    /// drop, whatever the release order.
    serial: u64,
}

impl Drop for SubscriptionOwnerGuard {
    fn drop(&mut self) {
        pop_subscription_owner(self.serial);
    }
}

/// Push `owner` onto [`SUBSCRIPTION_OWNER_STACK`] and return the entry's
/// serial. Shared by [`SignalRuntime::push_subscription_owner`] and
/// [`WakeWindowScope::enter`] — the two names for one scope kind.
#[cfg_attr(debug_assertions, inline(never))]
fn push_subscription_owner_entry(owner: u64) -> u64 {
    let serial = SUBSCRIPTION_OWNER_SERIAL.with(|c| {
        let next = c.get().wrapping_add(1);
        c.set(next);
        next
    });
    SUBSCRIPTION_OWNER_STACK.with(|s| s.borrow_mut().push((serial, owner)));
    serial
}

/// Retire the [`SUBSCRIPTION_OWNER_STACK`] entry with this `serial` — the
/// guard's own, wherever it now sits. The scan is over live owner scopes only
/// (one or two in practice: a window's pass, plus at most a nested
/// [`WakeWindowScope`]).
#[cfg_attr(debug_assertions, inline(never))]
fn pop_subscription_owner(serial: u64) {
    SUBSCRIPTION_OWNER_STACK.with(|s| {
        let mut stack = s.borrow_mut();
        match stack.iter().rposition(|(sn, _)| *sn == serial) {
            Some(pos) => {
                stack.remove(pos);
            }
            None => debug_assert!(
                false,
                "openapp-signals: SUBSCRIPTION_OWNER_STACK underflow — a \
                 subscription-owner guard dropped with its own entry already \
                 gone. Each guard owns exactly one entry and removes it once; \
                 a miss means the stack was mutated behind the guards (W4-WI-5)."
            ),
        }
    });
}

/// RAII guard for the ambient wake-owner scope.
///
/// A named-intent wrapper over [`SignalRuntime::push_subscription_owner`]
/// for the `openapp_widget` `Runtime::dispatch_event` entry, where no
/// per-pass owner scope is otherwise active (unlike layout / paint, which
/// already run under `push_subscription_owner`). While the guard is alive a
/// bare `SignalRuntime::mark_pending_paint` fired by an event handler
/// auto-attributes the owed paint to the dispatching window — so a
/// pseudo-state transition during event dispatch wakes only that window
/// instead of raising the conservative broadcast.
///
/// [`WakeWindowScope::enter`] pushes the SAME `SUBSCRIPTION_OWNER_STACK` as
/// `push_subscription_owner`, and `Drop` retires its own entry, so it composes
/// correctly with an already-active owner scope (layout / paint) on every exit
/// path, including panic-unwind and out-of-order release (W4-WI-5). The signals
/// layer stays window-agnostic — the token is an opaque `u64`.
#[must_use]
pub struct WakeWindowScope {
    /// The one owner scope this wrapper owns; `Drop` retires it. Holding the
    /// guard (rather than duplicating its push/pop) keeps the two named forms
    /// of one scope kind on a single implementation.
    _owner: SubscriptionOwnerGuard,
}

impl WakeWindowScope {
    /// Enter the wake-owner scope for `owner` (an opaque `u64` — the
    /// window's `window.raw().get()`), pushing it onto the ambient owner stack.
    /// Main-thread-asserted like every signals entry point.
    #[doc(hidden)]
    pub fn enter(owner: u64) -> Self {
        // Kept as the FIRST statement even though the delegate asserts too:
        // every public entry point in this crate carries the guard visibly at
        // its head (the §4.3 thread-affinity discipline the source-scanning
        // pins read), and a delegation is not a reason to drop it.
        assert_main_thread();
        WakeWindowScope {
            _owner: SignalRuntime::push_subscription_owner(owner),
        }
    }
}

/// Crate-internal helper invoked from [`crate::Signal::get`] on every
/// read.
///
/// If the thread-local widget-tracking stack is non-empty (i.e. some
/// widget's `paint()` / `layout()` body is currently executing), this
/// registers a `((owner, widget_id), sig, field_tag)` edge in the
/// bidirectional subscription index. If the stack is empty (a bare
/// `signal.get()` from outside any widget body — `main()`, an effect
/// closure, a derived closure), this is a strict no-op: the
/// computation-side tracking via `Graph::record_read` already fired,
/// and there is no widget to attribute the read to.
///
/// **Owner attribution.** The `owner` half of the key is the AMBIENT
/// [`current_subscription_owner`] token — the window whose `layout` /
/// `paint` / `dispatch_event` pass is currently running, or `None`
/// outside any [`SignalRuntime::push_subscription_owner`] scope. It is
/// load-bearing, not decorative: `WidgetId`s are minted per-arena from
/// 1 upward, so every window's arena hands out `WidgetId(1)` while this
/// graph is ONE thread-local shared by every per-window `Runtime`. Keyed
/// on the bare id the two windows share one row and either window's
/// teardown evicts the other's live subscription (see
/// [`crate::graph::WidgetKey`] and
/// [`SignalRuntime::unregister_widget_subscriptions`]). The same single
/// reader attributes the pending-dirty queue entries,
/// so the index and the wake provenance can never disagree
/// about whose read this was.
///
/// **Defensive contract (BT-9 pin).** The empty-stack case is a no-op,
/// NOT a panic — `Signal::get()` is legitimately called from many
/// non-widget contexts (initialization, derivations, effects, event
/// handlers, async pollers). A buggy hook that panicked on empty
/// stack would break every existing call site. The `is_some()` check
/// is the structural pin; see
/// `tests/seam_signal_get_outside_widget_body_is_widget_side_noop.rs`.
///
/// **Dirty propagation.** The `(WidgetKey, SignalKey,
/// FieldTag)` edge shape is the
/// load-bearing input to the three-bit dirty propagation
/// `SignalRuntime::propagate_signal_write_to_widget_dirty` performs;
/// this function only populates the edges.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn record_widget_read(g: &mut Graph, sig: SignalKey) {
    let active = WIDGET_TRACKING_STACK.with(|s| s.borrow().last().map(|(_, w, t)| (*w, *t)));
    if let Some((widget_id, tag)) = active {
        // The widget-side index is keyed on `(owner, WidgetId)`, NOT the bare
        // per-arena `WidgetId` — see `crate::graph::WidgetKey`. The owner is
        // the ambient `push_subscription_owner` token (the window whose
        // paint / layout / dispatch pass is running), so window A's
        // `WidgetId(1)` and window B's `WidgetId(1)` are two distinct rows
        // and A's teardown cannot evict B's live subscription.
        let owner = current_subscription_owner();
        g.subscribe_widget((owner, widget_id), sig, tag);
        // (w5-140: the owner rides the subscription key itself; the separate
        // `SUBSCRIBER_OWNERS` provenance index this used to write is gone.)
    }
}

/// The pending widget-dirty queue, keyed by the owner (window) each
/// entry belongs to; `None` is the unattributed bucket (owed by every window).
/// A `BTreeMap` so the whole-queue flatten is deterministic. Each entry also
/// retains its invalidation revision and optional source/value identity for paint receipts.
type PendingByOwner = std::collections::BTreeMap<Option<u64>, Vec<PendingWidgetDirty>>;

/// Count one entry enqueued with NO owner (the unattributed
/// bucket), for `SignalRuntime::unattributed_pending_enqueues_for_test`.
/// No `assert_main_thread()`: its callers are past their own guard, and the
/// counter is thread-local.
#[cfg_attr(debug_assertions, inline(never))]
fn note_unattributed_enqueue() {
    UNATTRIBUTED_ENQUEUES.with(|c| c.set(c.get() + 1));
}

/// The ambient subscription-owner token — the
/// [`SignalRuntime::push_subscription_owner`] /
/// [`WakeWindowScope::enter`] scope currently in effect, or `None` outside
/// any scope.
///
/// This is the SINGLE reader of [`SUBSCRIPTION_OWNER_STACK`] used to
/// attribute a widget-side registration, so the graph index
/// ([`crate::graph::WidgetKey`]) and the pending-dirty queue
/// can never disagree about which owner a read
/// belongs to. No `assert_main_thread()`: the sole callers are already
/// past their own guard, and the stack is thread-local anyway.
///
/// The INNERMOST live scope wins (stack top), and an empty stack — every guard
/// dropped, in any order — is `None`, the genuinely-unattributable case
/// `SignalRuntime::mark_pending_paint` answers with the conservative
/// wake-all (W4-WI-5).
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn current_subscription_owner() -> Option<u64> {
    SUBSCRIPTION_OWNER_STACK.with(|s| s.borrow().last().map(|(_, owner)| *owner))
}

thread_local! {
    /// The thread-local runtime instance. Each thread that touches
    /// [`crate::Signal`] / [`crate::derived`] / [`crate::effect`] gets
    /// its own `SignalRuntime`. Cross-thread access is structurally
    /// impossible (the cell is `!Send`); the debug-mode
    /// [`assert_main_thread`] check belt-and-braces guards against
    /// per-thread misuse where a worker thread accidentally calls into
    /// the API.
    static RUNTIME: RefCell<Option<SignalRuntime>> = const { RefCell::new(None) };
}

/// Crate-private: borrow the thread-local runtime, lazily initializing
/// it on first access. Panics if called during thread-local destruction
/// (the `RefCell` is in the `Destroyed` phase).
///
/// Reentrancy: the outer cell holds the runtime behind a `RefCell` so
/// reentrant `with_runtime` calls (e.g., an effect closure that calls
/// `signal.set()` which itself takes the outer borrow) don't panic.
/// The first call takes a `borrow_mut` only to initialize the slot;
/// every subsequent call uses `borrow()` and is reentrant-safe.
pub(crate) fn with_runtime<R>(f: impl FnOnce(&SignalRuntime) -> R) -> R {
    // The generic shell is compiled in whichever crate calls it (an app, a hot
    // patch); the thread-local is named only in the non-generic fn below
    // (tests/misc_12/conf_tls_outside_hot_patches.rs).
    let mut f = Some(f);
    let mut out = None;
    with_runtime_dyn(&mut |rt| {
        out = Some((Option::take(&mut f)
            .expect("with_runtime_dyn runs its closure once"))(
            rt
        ))
    });
    out.expect("with_runtime_dyn ran its closure")
}

/// [`with_runtime`]'s body: the one place the runtime thread-local is named.
#[cfg_attr(debug_assertions, inline(never))]
fn with_runtime_dyn(f: &mut dyn FnMut(&SignalRuntime)) {
    RUNTIME.with(|cell| {
        // Lazy init: take borrow_mut only when the slot is empty.
        if cell.borrow().is_none() {
            *cell.borrow_mut() = Some(SignalRuntime::new());
        }
        let borrow = cell.borrow();
        let rt = borrow
            .as_ref()
            .expect("just initialized above (or by prior call)");
        f(rt)
    })
}

/// Crate-private: returns true if the thread-local runtime is still
/// accessible. Drop impls call this before reaching for the runtime so
/// they no-op gracefully during thread-local destruction.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn runtime_is_alive() -> bool {
    RUNTIME
        .try_with(|cell| cell.try_borrow().is_ok())
        .unwrap_or(false)
}

/// Crate-private: returns true once the thread-local runtime is being, or has
/// been, destroyed. Unlike [`runtime_is_alive`], a runtime that is merely
/// borrowed does not count. A write made from a `Drop` at that point has no
/// cell to reach and no reader left, so the writers return instead of ending
/// the process with a panic inside a destructor.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn runtime_is_destroyed() -> bool {
    RUNTIME.try_with(|_| ()).is_err()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{derived, guarded_effect, Signal, SignalScope};
    use std::num::NonZeroU64;

    /// Run `f` on the singleton worker thread and return its result.
    /// Panics from `f` propagate back to the calling thread.
    ///
    /// `pub(crate)`: shared with `signal.rs`'s `mint_site_breadcrumb_tests` —
    /// the `OnceLock<ThreadId>` affinity pin is process-global, so a SECOND
    /// per-module worker would trip it; every in-crate test body must route
    /// through THIS worker.
    pub(crate) use openapp_test_worker::on_main;

    /// A `signal::set` trace id resolves to the line that minted the
    /// signal, live or recently reclaimed; a number no `SignalId` encodes to
    /// resolves to nothing rather than aliasing its slot's first cell.
    #[test]
    fn mint_site_names_the_minting_line_and_rejects_non_ids() {
        on_main(|| {
            let mint_line = line!() + 1;
            let signal = Signal::new(1_u8);
            let id = signal.id().as_u64();
            let site = SignalRuntime::mint_site(id).expect("live signal");
            assert_eq!((site.file(), site.line()), (file!(), mint_line));
            assert!(
                SignalRuntime::mint_site(id & 0xffff_ffff).is_none(),
                "an even version is no SignalId"
            );
            drop(signal);
            SignalRuntime::flush();
            let site = SignalRuntime::mint_site(id).expect("a reclaimed cell keeps its tombstone");
            assert_eq!(site.line(), mint_line);
        });
    }

    /// Native delivery may advance only after all outer subscribers complete.
    #[test]
    fn completed_flush_epoch_waits_for_all_subscribers_and_nested_flushes() {
        on_main(|| {
            let initial = SignalRuntime::completed_flush_epoch().unwrap();
            let source = Signal::new(0);
            let nested = Signal::new(0);
            let nested_read = nested.clone();
            let _nested_effect = crate::guarded_root_effect(move || {
                nested_read.get();
                assert_eq!(SignalRuntime::completed_flush_epoch(), None);
            });
            let observed = std::rc::Rc::new(std::cell::Cell::new(0));
            let seen = observed.clone();
            let value = source.clone();
            let _effect = crate::guarded_root_effect(move || {
                let current = value.get();
                assert_eq!(SignalRuntime::completed_flush_epoch(), None);
                if current > 0 {
                    nested.set(current);
                    SignalRuntime::flush();
                    assert_eq!(SignalRuntime::completed_flush_epoch(), None);
                }
                seen.set(current);
            });
            assert_eq!(SignalRuntime::completed_flush_epoch(), Some(initial));
            source.set(1);
            assert_eq!(SignalRuntime::completed_flush_epoch(), Some(initial));
            SignalRuntime::flush();
            assert_eq!(observed.get(), 1);
            assert_eq!(
                SignalRuntime::completed_flush_epoch(),
                Some(initial.wrapping_add(1))
            );
            SignalRuntime::flush_for(73);
            assert_eq!(
                SignalRuntime::completed_flush_epoch(),
                Some(initial.wrapping_add(2))
            );
        });
    }

    /// A `WidgetId` with the given raw value, for tests that need an id
    /// without an arena. `raw` must be non-zero.
    fn fake_widget(raw: u64) -> WidgetId {
        WidgetId::from_raw(NonZeroU64::new(raw).unwrap())
    }

    /// Q40 trampoline `widget_subscriptions` returns the
    /// `(SignalId, FieldTag)` edges a widget has been registered
    /// against, and `unregister_widget` drops every entry from both
    /// directions of the index.
    ///
    /// The test helper takes a `FieldTag`, so this test seeds one
    /// `LayoutAffecting` edge and one `PaintOnly` edge so the round-
    /// trip exercises both FieldTags (round-trip = "every edge
    /// returned by `widget_subscriptions` survives until
    /// `unregister_widget` clears it").
    #[test]
    fn q40_widget_subscriptions_round_trip() {
        on_main(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let s_a = Signal::new(0_i32);
                let s_b = Signal::new("b".to_string());
                // Owner-qualified widget key — a bare `WidgetId` collides
                // across per-window arenas, so `(owner, id)` is the identity
                // both halves of the index are keyed on.
                let widget = (Some(0xC0FFEE_u64), fake_widget(1));

                with_runtime(|rt| {
                    rt.test_register_widget_subscription(
                        widget,
                        s_a.signal_key(),
                        FieldTag::LayoutAffecting,
                    );
                    rt.test_register_widget_subscription(
                        widget,
                        s_b.signal_key(),
                        FieldTag::PaintOnly,
                    );

                    let subs = rt.widget_subscriptions(widget);
                    assert_eq!(subs.len(), 2);
                    // Both tag variants present in the round-trip.
                    let tags: Vec<FieldTag> = subs.iter().map(|(_, t)| *t).collect();
                    assert!(tags.contains(&FieldTag::LayoutAffecting));
                    assert!(tags.contains(&FieldTag::PaintOnly));

                    // INV9 (ARCH §4.3 L1615-1620) — the subscription
                    // index is BIDIRECTIONAL: every widget-side edge has a
                    // matching signal-side `widget_subscribers` entry.
                    // Pin the signal-side BEFORE unregister so the
                    // post-unregister drop is observable on BOTH sides.
                    {
                        let g = rt.graph.borrow();
                        assert!(
                            g.signals
                                .get(s_a.signal_key())
                                .unwrap()
                                .widget_subscribers
                                .contains(&widget),
                            "INV9 pre-unregister baseline: signal s_a must \
                             carry the widget on its signal-side \
                             widget_subscribers list"
                        );
                        assert!(
                            g.signals
                                .get(s_b.signal_key())
                                .unwrap()
                                .widget_subscribers
                                .contains(&widget),
                            "INV9 pre-unregister baseline: signal s_b must \
                             carry the widget on its signal-side \
                             widget_subscribers list"
                        );
                    }

                    rt.unregister_widget(widget);

                    let after = rt.widget_subscriptions(widget);
                    assert!(
                        after.is_empty(),
                        "unregister_widget left widget-side entries"
                    );

                    // INV9 (LOAD-BEARING) — unregister MUST clear the
                    // widget from EVERY signal's signal-side
                    // `widget_subscribers` list too, not just the
                    // widget-side index. `widget_subscriptions(widget)`
                    // above reads ONLY the widget-side `widget_to_signals`
                    // map, so it stays empty even if the signal-side
                    // `cell.widget_subscribers.retain(...)` loop
                    // (runtime.rs:231-235) is skipped — that skip is the
                    // monotonic subscriber-list leak ARCH §4.3 L1615-1620
                    // closes. These signal-side assertions FAIL under that
                    // perturbation; the widget-side check alone does not.
                    {
                        let g = rt.graph.borrow();
                        assert!(
                            !g.signals
                                .get(s_a.signal_key())
                                .unwrap()
                                .widget_subscribers
                                .contains(&widget),
                            "INV9: unregister_widget left the widget on the \
                             signal-side subscriber list of s_a \
                             (monotonic subscriber-list leak — ARCH §4.3 \
                             L1620)"
                        );
                        assert!(
                            g.signals
                                .get(s_a.signal_key())
                                .unwrap()
                                .widget_subscribers
                                .is_empty(),
                            "INV9: s_a's signal-side widget_subscribers \
                             list must be empty after the sole subscriber \
                             unregisters"
                        );
                        assert!(
                            !g.signals
                                .get(s_b.signal_key())
                                .unwrap()
                                .widget_subscribers
                                .contains(&widget),
                            "INV9: unregister_widget left the widget on the \
                             signal-side subscriber list of s_b \
                             (monotonic subscriber-list leak — ARCH §4.3 \
                             L1620)"
                        );
                    }
                });
            });
        });
    }

    /// `unregister_widget` is idempotent on unknown ids — calling it
    /// for a widget that never subscribed must not panic.
    #[test]
    fn q40_unregister_unknown_widget_is_noop() {
        on_main(|| {
            with_runtime(|rt| {
                rt.unregister_widget((None, fake_widget(99)));
                assert!(rt.widget_subscriptions((None, fake_widget(99))).is_empty());
            });
        });
    }

    /// `default_scope()` is allocated lazily on first call and reused
    /// on every subsequent call. In debug and release alike
    /// the auto-scope mechanism is the
    /// canonical fallback for `Signal::new` outside any explicit
    /// scope.
    #[test]
    fn default_scope_is_lazily_allocated_once() {
        on_main(|| {
            with_runtime(|rt| {
                let a = rt.default_scope();
                let b = rt.default_scope();
                assert_eq!(a, b, "default scope not stable across calls");
            });
        });
    }

    /// `Signal<T>::scope_key()` returns the active scope's key — used
    /// by widget-runtime debug asserts (and part of the
    /// struct's public API).
    #[test]
    fn signal_scope_key_matches_active_scope() {
        on_main(|| {
            let scope = SignalScope::new();
            let scope_own_key = scope.key;
            let signal_scope_key = scope.run(|| {
                let s = Signal::<i32>::new(0);
                s.scope_key()
            });
            assert_eq!(signal_scope_key, scope_own_key);
        });
    }

    /// `SignalId` is a `pub(crate)` opaque newtype wrapping a slotmap
    /// key. Confirm `Hash`/`Eq` work so it can be a hashmap key.
    #[test]
    fn signal_id_is_hashable_and_eq() {
        on_main(|| {
            use std::collections::HashSet;
            let scope = SignalScope::new();
            scope.run(|| {
                let s_a = Signal::<i32>::new(0);
                let s_b = Signal::<i32>::new(0);
                let id_a = SignalId(s_a.signal_key());
                let id_b = SignalId(s_b.signal_key());
                let mut set: HashSet<SignalId> = HashSet::new();
                set.insert(id_a);
                set.insert(id_b);
                assert_eq!(set.len(), 2);
                let id_a_again = SignalId(s_a.signal_key());
                assert_eq!(id_a, id_a_again);
                assert_ne!(id_a, id_b);
            });
        });
    }

    /// Length of the given scope's [`crate::graph::ScopeCell::computations`]
    /// sweep list. Crate-internal — this vec has NO public observable, which is
    /// why the prune witness below is an in-src unit test rather than an
    /// integration test under `tests/`.
    fn scope_sweep_list_len(scope: crate::graph::ScopeKey) -> usize {
        with_runtime(|rt| {
            rt.graph()
                .borrow()
                .scopes
                .get(scope)
                .map(|s| s.computations.len())
                .unwrap_or(0)
        })
    }

    /// **`ScopeCell::computations` is PRUNED on
    /// dispose.**
    ///
    /// The vec is the sweep index `SignalScope::drop` walks. Only `derived()`
    /// and `effect()` ever pushed into it and only `SignalScope::drop` ever read
    /// it, so nothing shrank it: every `derived`/`effect` registered outside an
    /// explicit scope left a permanent `ComputationKey` in the NEVER-DISPOSED
    /// default scope, long after both halves of the computation were reclaimed.
    /// Growth was linear in the program's whole allocation history — an
    /// unbounded leak in exactly the churn shape V2's handle ownership exists to
    /// retire.
    ///
    /// Two arms, so a prune that merely *shrinks* the vec cannot pass:
    ///
    /// 1. **Bounded.** 50 rounds of (default-scope `derived` + default-scope
    ///    `effect`), each fully retired before the next, must leave the default
    ///    scope's list at its starting length — not at +100.
    /// 2. **Correct.** Pruning uses `swap_remove`, which MOVES the last entry.
    ///    Dropping one effect handle out of three inside an explicit scope must
    ///    remove that key and no other: the scope's later sweep still disposes
    ///    the two survivors.
    #[test]
    fn disposing_a_computation_prunes_it_from_its_scopes_sweep_list() {
        on_main(|| {
            // ARM 1 — the default scope's list is bounded by what is LIVE.
            let default_scope = with_runtime(|rt| rt.default_scope());
            SignalRuntime::drain_graveyard();
            let base_len = scope_sweep_list_len(default_scope);

            for _ in 0..50 {
                let d = derived(|| 1_i32);
                let e = guarded_effect(|| {});
                drop(d); // queues the whole unit (cell + recompute)
                drop(e); // disposes the effect immediately
                SignalRuntime::drain_graveyard();
            }

            assert_eq!(
                scope_sweep_list_len(default_scope),
                base_len,
                "the never-disposed default scope's sweep list must track LIVE \
                 computations only. 100 fully-retired computations later it is \
                 {} entries long (was {base_len}) — one permanent entry per \
                 computation ever registered, i.e. unbounded growth.",
                scope_sweep_list_len(default_scope)
            );

            // ARM 2 — `swap_remove` removes the RIGHT key.
            let fired = std::rc::Rc::new(std::cell::Cell::new(0_u32));
            let src = Signal::new(0_i32);
            let comps_before = SignalRuntime::computation_count();
            {
                let scope = SignalScope::new();
                let scope_key = scope.key;
                let watcher = |src: &Signal<i32>| {
                    let (src, fired) = (src.clone(), std::rc::Rc::clone(&fired));
                    guarded_effect(move || {
                        fired.set(fired.get() + 1);
                        let _ = src.get();
                    })
                };
                let middle = scope.run(|| {
                    watcher(&src).into_scope(); // first — stays
                    let middle = watcher(&src); // second — disposed early
                    watcher(&src).into_scope(); // third — the swap_remove SOURCE
                    middle
                });
                assert_eq!(
                    scope_sweep_list_len(scope_key),
                    3,
                    "three effects registered in the explicit scope"
                );
                drop(middle); // early dispose of the MIDDLE entry
                assert_eq!(
                    scope_sweep_list_len(scope_key),
                    2,
                    "the early dispose pruned exactly one entry"
                );
                assert_eq!(
                    SignalRuntime::computation_count(),
                    comps_before + 2,
                    "…and disposed exactly one computation"
                );
            } // scope drops — must still sweep BOTH survivors
            assert_eq!(
                SignalRuntime::computation_count(),
                comps_before,
                "the swap_remove must not have evicted a LIVE sibling from the \
                 sweep list: both persisted effects are still swept by the \
                 scope's teardown"
            );

            // …and neither survivor is a zombie that keeps firing.
            let before = fired.get();
            src.set(1);
            SignalRuntime::flush();
            assert_eq!(fired.get(), before, "every effect in the scope is gone");
        });
    }

    /// Signal access from a thread other than the one that first
    /// touched the runtime panics in debug.
    #[cfg(debug_assertions)]
    #[test]
    fn assert_main_thread_panics_from_worker_thread() {
        on_main(|| {
            // Touch the runtime on the worker thread first to capture
            // its ThreadId in the OnceLock.
            let _ = SignalScope::new();
        });
        // Now call from THIS test's thread (a different thread from
        // the singleton worker) — must panic on the debug-assert.
        let r = std::panic::catch_unwind(|| {
            SignalRuntime::flush();
        });
        assert!(
            r.is_err(),
            "expected debug-assert panic from non-worker thread"
        );
    }
}

#[cfg(test)]
mod paint_debt_receipt_controls {
    use super::tests::on_main;
    use super::*;
    use std::{collections::HashSet, num::NonZeroU64};
    /// Construct a nonzero fixture recipient identity.
    fn id(n: u64) -> WidgetId {
        WidgetId::from_raw(NonZeroU64::new(n).unwrap())
    }
    /// Enqueue an actual invalidation under its requested owner scope.
    fn enqueue(owner: Option<u64>, widget: WidgetId, tag: FieldTag) {
        let _owner = owner.map(SignalRuntime::push_subscription_owner);
        SignalRuntime::enqueue_pending_widget_dirty_internal(widget, tag);
    }
    #[test]
    /// Only the exact served revision retires; unrelated work remains queued.
    fn receipt_preserves_late_other_owner_broadcast_and_nonpaint_debt() {
        on_main(|| {
            SignalRuntime::clear_pending_widget_dirty();
            let a = id(7701);
            let skipped = id(7702);
            enqueue(Some(801), a, FieldTag::PaintOnly);
            enqueue(Some(801), skipped, FieldTag::PaintOnly);
            enqueue(Some(802), a, FieldTag::PaintOnly);
            enqueue(None, a, FieldTag::PaintOnly);
            enqueue(Some(801), a, FieldTag::LayoutAffecting);
            enqueue(Some(801), a, FieldTag::AccessibilityOnly);
            enqueue(Some(801), a, FieldTag::InteractionState);
            let receipt = SignalRuntime::capture_paint_debt(801);
            let old = PENDING_WIDGET_DIRTY.with(|q| {
                q.borrow()
                    .values()
                    .flatten()
                    .find(|e| e.key == (Some(801), a) && e.tag == FieldTag::PaintOnly)
                    .unwrap()
                    .revision
            });
            enqueue(Some(801), a, FieldTag::PaintOnly);
            SignalRuntime::acknowledge_paint_debt(receipt, &HashSet::from([a]));
            PENDING_WIDGET_DIRTY.with(|q| {
                let q = q.borrow();
                assert_eq!(q.values().map(Vec::len).sum::<usize>(), 7);
                assert!(!q.values().flatten().any(|e| e.key == (Some(801), a)
                    && e.tag == FieldTag::PaintOnly
                    && e.revision == old));
                assert!(q.values().flatten().any(|e| e.key == (Some(801), a)
                    && e.tag == FieldTag::PaintOnly
                    && e.revision > old));
            });
            assert!(SignalRuntime::owner_has_pending_widget_dirty(801));
            assert!(SignalRuntime::owner_has_pending_widget_dirty(802));
            assert!(
                SignalRuntime::owner_has_pending_widget_dirty(803),
                "unowned row remains broadcast"
            );
            SignalRuntime::clear_pending_widget_dirty();
        });
    }
    #[test]
    /// Unfinished paints do not acknowledge queued recipient work.
    fn dropped_or_unwound_receipt_and_empty_served_set_acknowledge_nothing() {
        on_main(|| {
            SignalRuntime::clear_pending_widget_dirty();
            let widget = id(7711);
            enqueue(Some(811), widget, FieldTag::PaintOnly);
            let original = SignalRuntime::peek_pending_widget_dirty();
            let _ = std::panic::catch_unwind(|| {
                let _receipt = SignalRuntime::capture_paint_debt(811);
                panic!("paint aborted");
            });
            assert_eq!(SignalRuntime::peek_pending_widget_dirty(), original);
            SignalRuntime::acknowledge_paint_debt(
                SignalRuntime::capture_paint_debt(811),
                &HashSet::new(),
            );
            assert_eq!(
                SignalRuntime::peek_pending_widget_dirty(),
                original,
                "skipped/partial owner was not served"
            );
            SignalRuntime::acknowledge_paint_debt(
                SignalRuntime::capture_paint_debt(811),
                &HashSet::from([widget]),
            );
            assert!(SignalRuntime::peek_pending_widget_dirty().is_empty());
            assert!(!SignalRuntime::owner_has_pending_widget_dirty(811));
        });
    }
    #[test]
    /// Shared-source fanout preserves other owners and subsequent writes.
    fn shared_signal_rows_keep_other_owner_and_new_write_after_receipt() {
        on_main(|| {
            SignalRuntime::clear_pending_widget_dirty();
            let widget = id(7721);
            let value = crate::Signal::new(0u32);
            for owner in [821, 822] {
                let _owner = SignalRuntime::push_subscription_owner(owner);
                let _widget = SignalRuntime::push_widget_tracking(widget, FieldTag::PaintOnly);
                let _ = value.get();
            }
            value.set(1);
            let receipt = SignalRuntime::capture_paint_debt(821);
            SignalRuntime::acknowledge_paint_debt(receipt, &HashSet::from([widget]));
            assert!(!SignalRuntime::owner_has_pending_widget_dirty(821));
            assert!(SignalRuntime::owner_has_pending_widget_dirty(822));
            let second = SignalRuntime::capture_paint_debt(822);
            value.set(2);
            SignalRuntime::acknowledge_paint_debt(second, &HashSet::from([widget]));
            assert!(SignalRuntime::owner_has_pending_widget_dirty(821));
            assert!(
                SignalRuntime::owner_has_pending_widget_dirty(822),
                "new same-signal write survives old receipt"
            );
            SignalRuntime::unregister_widget_subscriptions(Some(821), widget);
            assert!(!SignalRuntime::owner_has_pending_widget_dirty(821));
            assert!(
                SignalRuntime::owner_has_pending_widget_dirty(822),
                "retired owner cannot scrub colliding live owner"
            );
            SignalRuntime::unregister_widget_subscriptions(Some(822), widget);
            SignalRuntime::clear_pending_widget_dirty();
        });
    }
    #[test]
    /// Named retirement preserves another owner’s direct queued work.
    fn retiring_a_preserves_b_direct_enqueue_with_colliding_id_and_no_subscriptions() {
        on_main(|| {
            for whole_owner in [false, true] {
                SignalRuntime::clear_pending_widget_dirty();
                let widget = id(7731);
                assert_eq!(SignalRuntime::widget_subscription_count(widget), 0);
                enqueue(Some(831), widget, FieldTag::PaintOnly);
                enqueue(Some(832), widget, FieldTag::PaintOnly);
                enqueue(None, widget, FieldTag::PaintOnly);
                if whole_owner {
                    SignalRuntime::forget_owner(831);
                } else {
                    SignalRuntime::unregister_widget_subscriptions(Some(831), widget);
                }
                PENDING_WIDGET_DIRTY.with(|q| {
                    let keys: Vec<_> = q
                        .borrow()
                        .values()
                        .flatten()
                        .map(|entry| entry.key)
                        .collect();
                    assert_eq!(keys, vec![(None, widget), (Some(832), widget)]);
                });
                assert_eq!(SignalRuntime::peek_pending_widget_dirty_for(832).len(), 2);
                assert!(SignalRuntime::owner_has_pending_widget_dirty(832));
                assert!(
                    SignalRuntime::owner_has_pending_widget_dirty(833),
                    "unowned row was not attributable to retired A"
                );
            }
            SignalRuntime::clear_pending_widget_dirty();
        });
    }

    #[test]
    /// Receiving-owner projection preserves source and field-tag separation.
    fn owner_projection_preserves_distinct_sources_and_tags_at_colliding_ids() {
        on_main(|| {
            SignalRuntime::clear_pending_widget_dirty();
            let widget = id(7741);
            let a = crate::Signal::new(0u32);
            let b = crate::Signal::new(0u32);
            {
                let _o = SignalRuntime::push_subscription_owner(841);
                let _w = SignalRuntime::push_widget_tracking(widget, FieldTag::PaintOnly);
                let _ = a.get();
            }
            {
                let _o = SignalRuntime::push_subscription_owner(842);
                let _w = SignalRuntime::push_widget_tracking(widget, FieldTag::LayoutAffecting);
                let _ = b.get();
            }
            a.set(1);
            b.set(1);
            assert_eq!(
                SignalRuntime::peek_pending_widget_dirty_for(841),
                vec![(widget, FieldTag::PaintOnly)]
            );
            assert_eq!(
                SignalRuntime::peek_pending_widget_dirty_for(842),
                vec![(widget, FieldTag::LayoutAffecting)]
            );
            SignalRuntime::acknowledge_paint_debt(
                SignalRuntime::capture_paint_debt(841),
                &HashSet::from([widget]),
            );
            assert!(SignalRuntime::peek_pending_widget_dirty_for(841).is_empty());
            assert_eq!(
                SignalRuntime::peek_pending_widget_dirty_for(842),
                vec![(widget, FieldTag::LayoutAffecting)]
            );
            SignalRuntime::unregister_widget_subscriptions(Some(841), widget);
            SignalRuntime::unregister_widget_subscriptions(Some(842), widget);
            SignalRuntime::clear_pending_widget_dirty();
        });
    }
}

#[cfg(test)]
mod exact_owner_retirement_controls {
    use super::tests::on_main;
    use super::*;
    #[test]
    /// Named retirement leaves unrelated unowned graph readers live.
    fn retiring_named_owner_preserves_unowned_subscription_and_future_writes() {
        on_main(|| {
            SignalRuntime::clear_pending_widget_dirty();
            let widget = WidgetId::from_raw(std::num::NonZeroU64::new(7751).unwrap());
            let unowned = crate::Signal::new(0u32);
            let owned = crate::Signal::new(0u32);
            {
                let _widget = SignalRuntime::push_widget_tracking(widget, FieldTag::PaintOnly);
                let _ = unowned.get();
            }
            {
                let _owner = SignalRuntime::push_subscription_owner(851);
                let _widget = SignalRuntime::push_widget_tracking(widget, FieldTag::PaintOnly);
                let _ = owned.get();
            }
            assert_eq!(
                SignalRuntime::widget_subscription_count_for(None, widget),
                1
            );
            assert_eq!(
                SignalRuntime::widget_subscription_count_for(Some(851), widget),
                1
            );
            SignalRuntime::unregister_widget_subscriptions(Some(851), widget);
            assert_eq!(
                SignalRuntime::widget_subscription_count_for(Some(851), widget),
                0
            );
            assert_eq!(
                SignalRuntime::widget_subscription_count_for(None, widget),
                1,
                "named owner retirement cannot identify the unrelated unowned row as its own"
            );
            unowned.set(1);
            assert!(
                SignalRuntime::peek_pending_widget_dirty().contains(&(widget, FieldTag::PaintOnly))
            );
            assert!(
                SignalRuntime::owner_has_pending_widget_dirty(852),
                "future unowned publication remains conservatively owed"
            );
            SignalRuntime::clear_pending_widget_dirty();
            owned.set(1);
            assert!(
                !SignalRuntime::peek_pending_widget_dirty()
                    .iter()
                    .any(|(id, _)| *id == widget),
                "retired named subscription really stopped"
            );
            SignalRuntime::unregister_widget_subscriptions(None, widget);
            assert_eq!(SignalRuntime::widget_subscription_count(widget), 0);
            SignalRuntime::clear_pending_widget_dirty();
        });
    }
}

#[cfg(test)]
mod source_reclaim_pending_paint_controls {
    use super::tests::on_main;
    use super::*;
    #[test]
    /// Source reclamation does not prove recipient paint was served.
    fn reclaiming_written_source_preserves_its_unconsumed_widget_paint() {
        on_main(|| {
            SignalRuntime::drain_graveyard();
            SignalRuntime::clear_pending_widget_dirty();
            let widget = WidgetId::from_raw(std::num::NonZeroU64::new(7761).unwrap());
            let before = SignalRuntime::signal_count();
            let source = crate::Signal::new(0u32);
            {
                let _owner = SignalRuntime::push_subscription_owner(861);
                let _widget = SignalRuntime::push_widget_tracking(widget, FieldTag::PaintOnly);
                let _ = source.get();
            }
            source.set(1);
            assert!(
                SignalRuntime::peek_pending_widget_dirty().contains(&(widget, FieldTag::PaintOnly))
            );
            drop(source);
            SignalRuntime::drain_graveyard();
            assert_eq!(
                SignalRuntime::signal_count(),
                before,
                "source was actually reclaimed"
            );
            assert!(
                SignalRuntime::peek_pending_widget_dirty().contains(&(widget, FieldTag::PaintOnly)),
                "source disposal does not prove widget painted its already-enqueued invalidation"
            );
            assert!(
                SignalRuntime::owner_has_pending_widget_dirty(861),
                "exact recipient still owes the unconsumed paint"
            );
            SignalRuntime::unregister_widget_subscriptions(Some(861), widget);
            SignalRuntime::clear_pending_widget_dirty();
        });
    }
}

#[cfg(test)]
mod paint_debt_global_pending_controls {
    use super::tests::on_main;
    use super::*;
    use std::{cell::Cell, collections::HashSet, num::NonZeroU64, rc::Rc};
    /// Construct the shared numeric fixture recipient.
    fn widget() -> WidgetId {
        WidgetId::from_raw(NonZeroU64::new(7891).unwrap())
    }
    /// Register a real paint read with explicit owner provenance.
    fn subscribe(value: &crate::Signal<u32>, owner: u64) {
        let _owner = SignalRuntime::push_subscription_owner(owner);
        let _widget = SignalRuntime::push_widget_tracking(widget(), FieldTag::PaintOnly);
        let _ = value.get();
    }
    /// Acknowledge this fixture recipient through the production receipt API.
    fn acknowledge(owner: u64) {
        SignalRuntime::acknowledge_paint_debt(
            SignalRuntime::capture_paint_debt(owner),
            &HashSet::from([widget()]),
        );
    }
    #[test]
    /// Serving widget-only signal dirt must leave the host globally idle.
    fn served_widget_only_source_leaves_no_global_reactive_wake() {
        on_main(|| {
            let scope = crate::SignalScope::new();
            scope.run(|| {
                SignalRuntime::flush();
                SignalRuntime::clear_pending_widget_dirty();
                let value = crate::Signal::new(1u32);
                subscribe(&value, 891);
                value.set(2);
                assert!(SignalRuntime::has_pending());
                assert_eq!(value.peek(), 2);
                acknowledge(891);
                assert!(!SignalRuntime::owner_has_pending_widget_dirty(891));
                assert!(
                    !SignalRuntime::has_pending(),
                    "served widget-only source must not schedule an empty host frame"
                );
                SignalRuntime::unregister_widget_subscriptions(Some(891), widget());
            });
        });
    }
    #[test]
    /// Paint service cannot consume independent reactive deliveries.
    fn paint_ack_preserves_observer_effect_and_event_delivery() {
        on_main(|| {
            let scope = crate::SignalScope::new();
            scope.run(|| {
                SignalRuntime::flush();
                SignalRuntime::clear_pending_widget_dirty();
                let value = crate::Signal::new(1u32);
                subscribe(&value, 892);
                let observer = crate::ReadObserver::new();
                let revision = observer.revision();
                assert_eq!(observer.track(|| value.get()), 1);
                observer.acknowledge(revision);
                let seen = Rc::new(Cell::new(0));
                let effect_seen = seen.clone();
                let effect_value = value.clone();
                let _effect = crate::guarded_effect(move || effect_seen.set(effect_value.get()));
                let event = crate::Event::<u32>::new();
                let delivered = Rc::new(Cell::new(0));
                let event_seen = delivered.clone();
                let _subscription = event.subscribe(move |value| event_seen.set(*value));
                SignalRuntime::flush();
                value.set(2);
                event.fire(17);
                acknowledge(892);
                assert!(SignalRuntime::has_pending());
                assert!(
                    observer.is_dirty(),
                    "paint cannot acknowledge a separate read observer"
                );
                assert_eq!(seen.get(), 1, "acknowledgement does not execute an effect");
                assert_eq!(
                    delivered.get(),
                    0,
                    "acknowledgement does not dispatch an event"
                );
                SignalRuntime::flush();
                assert_eq!(seen.get(), 2);
                assert_eq!(delivered.get(), 17);
                assert!(
                    observer.is_dirty(),
                    "ordinary flush does not serve the host query"
                );
                let revision = observer.revision();
                assert_eq!(observer.track(|| value.get()), 2);
                observer.acknowledge(revision);
                SignalRuntime::unregister_widget_subscriptions(Some(892), widget());
            });
        });
    }
    #[test]
    /// Unserved owners and subsequent writes retain global wake work.
    fn global_pending_survives_other_owner_and_later_same_source_write() {
        on_main(|| {
            let scope = crate::SignalScope::new();
            scope.run(|| {
                SignalRuntime::flush();
                SignalRuntime::clear_pending_widget_dirty();
                let value = crate::Signal::new(1u32);
                subscribe(&value, 893);
                subscribe(&value, 894);
                value.set(2);
                acknowledge(893);
                assert!(SignalRuntime::owner_has_pending_widget_dirty(894));
                assert!(
                    SignalRuntime::has_pending(),
                    "unserved owner still needs the host"
                );
                let receipt = SignalRuntime::capture_paint_debt(894);
                value.set(3);
                SignalRuntime::acknowledge_paint_debt(receipt, &HashSet::from([widget()]));
                assert!(SignalRuntime::owner_has_pending_widget_dirty(893));
                assert!(SignalRuntime::owner_has_pending_widget_dirty(894));
                assert!(
                    SignalRuntime::has_pending(),
                    "later same-source write is not the served publication"
                );
                assert_eq!(value.peek(), 3);
                SignalRuntime::unregister_widget_subscriptions(Some(893), widget());
                SignalRuntime::unregister_widget_subscriptions(Some(894), widget());
            });
        });
    }
}

#[cfg(test)]
mod paint_debt_enqueue_identity_controls {
    use super::tests::on_main;
    use super::*;
    use crate::SignalSetFallback;
    use std::{
        cell::{Cell, RefCell},
        collections::HashSet,
        num::NonZeroU64,
        rc::Rc,
    };
    /// Test value whose real replacement destructor can reenter acknowledgement.
    #[derive(Clone)]
    struct Payload {
        value: u32,
        on_drop: Option<Rc<dyn Fn()>>,
    }
    impl Drop for Payload {
        fn drop(&mut self) {
            if let Some(callback) = self.on_drop.take() {
                callback();
            }
        }
    }
    /// Both capture timings preserve a newer write before its widget fanout.
    #[test]
    fn later_payload_drop_cannot_retire_its_inflight_source_write() {
        on_main(|| {
            for capture_inside_drop in [false, true] {
                let scope = crate::SignalScope::new();
                scope.run(|| {
                    SignalRuntime::flush();
                    SignalRuntime::clear_pending_widget_dirty();
                    let widget = WidgetId::from_raw(NonZeroU64::new(7901).unwrap());
                    let owner = 901;
                    // Deliberate local destructor callback; it owns no signal handle.
                    let value = crate::Signal::new_shared_payload(Payload {
                        value: 0,
                        on_drop: None,
                    });
                    let source = value.key();
                    {
                        let _owner = SignalRuntime::push_subscription_owner(owner);
                        let _widget =
                            SignalRuntime::push_widget_tracking(widget, FieldTag::PaintOnly);
                        assert_eq!(value.get().value, 0);
                    }
                    let receipt = Rc::new(RefCell::new(None));
                    let calls = Rc::new(Cell::new(0));
                    let callback_receipt = receipt.clone();
                    let callback_calls = calls.clone();
                    value.set(Payload {
                        value: 1,
                        on_drop: Some(Rc::new(move || {
                            callback_calls.set(callback_calls.get() + 1);
                            with_runtime(|rt| {
                                let graph = rt.graph.borrow();
                                assert_eq!(
                                    graph.signals[source]
                                        .value
                                        .downcast_ref::<Payload>()
                                        .unwrap()
                                        .value,
                                    2
                                );
                            });
                            let receipt = callback_receipt
                                .borrow_mut()
                                .take()
                                .unwrap_or_else(|| SignalRuntime::capture_paint_debt(owner));
                            SignalRuntime::acknowledge_paint_debt(
                                receipt,
                                &HashSet::from([widget]),
                            );
                            assert!(
                                !SignalRuntime::owner_has_pending_widget_dirty(owner),
                                "old row was served before the new fanout"
                            );
                            with_runtime(|rt| {
                                let graph = rt.graph.borrow();
                                assert!(
                                    graph.signals[source].dirty,
                                    "new value already installed must remain dirty"
                                );
                                assert!(
                                    graph.dirty_signals.contains(&source),
                                    "new write has not fanned out yet"
                                );
                            });
                            assert!(SignalRuntime::has_pending());
                        })),
                    });
                    if !capture_inside_drop {
                        *receipt.borrow_mut() = Some(SignalRuntime::capture_paint_debt(owner));
                    }
                    value.set(Payload {
                        value: 2,
                        on_drop: None,
                    });
                    assert_eq!(calls.get(), 1);
                    assert!(
                        SignalRuntime::owner_has_pending_widget_dirty(owner),
                        "new write subsequently fans out"
                    );
                    assert!(SignalRuntime::has_pending());
                    assert_eq!(value.peek().value, 2);
                    SignalRuntime::acknowledge_paint_debt(
                        SignalRuntime::capture_paint_debt(owner),
                        &HashSet::from([widget]),
                    );
                    assert!(
                        !SignalRuntime::has_pending(),
                        "serving the completed fresh write now settles its ledger"
                    );
                    SignalRuntime::unregister_widget_subscriptions(Some(owner), widget);
                });
            }
        });
    }
    /// Retiring a served signal's paint record contributes exactly once to the actual drain accumulator.
    #[test]
    fn served_signal_ledger_counts_once_and_normal_flush_cannot_count_it_again() {
        on_main(|| {
            let scope = crate::SignalScope::new();
            scope.run(|| {
                SignalRuntime::flush();
                SignalRuntime::clear_pending_widget_dirty();
                let widget = WidgetId::from_raw(NonZeroU64::new(7902).unwrap());
                let value = crate::Signal::new(0u32);
                {
                    let _owner = SignalRuntime::push_subscription_owner(902);
                    let _widget = SignalRuntime::push_widget_tracking(widget, FieldTag::PaintOnly);
                    assert_eq!(value.get(), 0);
                }
                let _ = SignalRuntime::take_drain_stats();
                value.set(1);
                SignalRuntime::acknowledge_paint_debt(
                    SignalRuntime::capture_paint_debt(902),
                    &HashSet::from([widget]),
                );
                assert_eq!(SignalRuntime::drain_stats(), (1, 0));
                SignalRuntime::flush();
                assert_eq!(SignalRuntime::drain_stats(), (1, 0));
                SignalRuntime::unregister_widget_subscriptions(Some(902), widget);
            });
        });
    }
    /// A read observer alone is sufficient to retain its source notification.
    #[test]
    fn unserved_observer_without_computation_subscribers_keeps_its_source_dirty() {
        on_main(|| {
            let scope = crate::SignalScope::new();
            scope.run(|| {
                SignalRuntime::flush();
                SignalRuntime::clear_pending_widget_dirty();
                let widget = WidgetId::from_raw(NonZeroU64::new(7903).unwrap());
                let value = crate::Signal::new(0u32);
                {
                    let _owner = SignalRuntime::push_subscription_owner(903);
                    let _widget = SignalRuntime::push_widget_tracking(widget, FieldTag::PaintOnly);
                    assert_eq!(value.get(), 0);
                }
                let observer = crate::ReadObserver::new();
                let revision = observer.revision();
                assert_eq!(observer.track(|| value.get()), 0);
                observer.acknowledge(revision);
                value.set(1);
                SignalRuntime::acknowledge_paint_debt(
                    SignalRuntime::capture_paint_debt(903),
                    &HashSet::from([widget]),
                );
                assert!(observer.is_dirty());
                with_runtime(|rt| {
                    let graph = rt.graph.borrow();
                    assert!(graph.signals[value.key()].subscribers.is_empty());
                    assert!(
                        graph.dirty_signals.contains(&value.key()),
                        "unserved observer keeps the notification"
                    );
                });
                assert!(SignalRuntime::has_pending());
                let revision = observer.revision();
                assert_eq!(observer.track(|| value.get()), 1);
                observer.acknowledge(revision);
                SignalRuntime::flush();
                assert!(!SignalRuntime::has_pending());
                SignalRuntime::unregister_widget_subscriptions(Some(903), widget);
            });
        });
    }

    /// Actual update writeback protects both capture timings before fanout.
    #[test]
    fn updated_payload_drop_cannot_retire_its_inflight_source_write() {
        on_main(|| {
            for capture_inside_drop in [false, true] {
                let scope = crate::SignalScope::new();
                scope.run(|| {
                    SignalRuntime::flush();
                    SignalRuntime::clear_pending_widget_dirty();
                    let widget = WidgetId::from_raw(NonZeroU64::new(7901).unwrap());
                    let owner = 901;
                    // Deliberate local destructor callback; it owns no signal handle.
                    let value = crate::Signal::new_shared_payload(Payload {
                        value: 0,
                        on_drop: None,
                    });
                    let source = value.key();
                    {
                        let _owner = SignalRuntime::push_subscription_owner(owner);
                        let _widget =
                            SignalRuntime::push_widget_tracking(widget, FieldTag::PaintOnly);
                        assert_eq!(value.get().value, 0);
                    }
                    let receipt = Rc::new(RefCell::new(None));
                    let calls = Rc::new(Cell::new(0));
                    let callback_receipt = receipt.clone();
                    let callback_calls = calls.clone();
                    value.set(Payload {
                        value: 1,
                        on_drop: Some(Rc::new(move || {
                            callback_calls.set(callback_calls.get() + 1);
                            with_runtime(|rt| {
                                let graph = rt.graph.borrow();
                                assert_eq!(
                                    graph.signals[source]
                                        .value
                                        .downcast_ref::<Payload>()
                                        .unwrap()
                                        .value,
                                    2
                                );
                            });
                            let receipt = callback_receipt
                                .borrow_mut()
                                .take()
                                .unwrap_or_else(|| SignalRuntime::capture_paint_debt(owner));
                            SignalRuntime::acknowledge_paint_debt(
                                receipt,
                                &HashSet::from([widget]),
                            );
                            assert!(
                                !SignalRuntime::owner_has_pending_widget_dirty(owner),
                                "old row was served before the new fanout"
                            );
                            with_runtime(|rt| {
                                let graph = rt.graph.borrow();
                                assert!(
                                    graph.signals[source].dirty,
                                    "new value already installed must remain dirty"
                                );
                                assert!(
                                    graph.dirty_signals.contains(&source),
                                    "new write has not fanned out yet"
                                );
                            });
                            assert!(SignalRuntime::has_pending());
                        })),
                    });
                    if !capture_inside_drop {
                        *receipt.borrow_mut() = Some(SignalRuntime::capture_paint_debt(owner));
                    }
                    value.update(|payload| {
                        // The local clone must not retain a second armed destructor.
                        payload.on_drop = None;
                        payload.value = 2;
                    });
                    assert_eq!(calls.get(), 1);
                    assert!(
                        SignalRuntime::owner_has_pending_widget_dirty(owner),
                        "new write subsequently fans out"
                    );
                    assert!(SignalRuntime::has_pending());
                    assert_eq!(value.peek().value, 2);
                    SignalRuntime::acknowledge_paint_debt(
                        SignalRuntime::capture_paint_debt(owner),
                        &HashSet::from([widget]),
                    );
                    assert!(
                        !SignalRuntime::has_pending(),
                        "serving the completed fresh write now settles its ledger"
                    );
                    SignalRuntime::unregister_widget_subscriptions(Some(owner), widget);
                });
            }
        });
    }
    /// Actual derived publication protects both receipt capture timings during Drop.
    #[test]
    fn derived_payload_drop_cannot_retire_its_inflight_source_write() {
        on_main(|| {
            for capture_inside_drop in [false, true] {
                let scope = crate::SignalScope::new();
                scope.run(|| {
                    SignalRuntime::flush();
                    SignalRuntime::clear_pending_widget_dirty();
                    let widget = WidgetId::from_raw(NonZeroU64::new(7904).unwrap());
                    let owner = 904;
                    let driver = crate::Signal::new(0u32);
                    let hook = Rc::new(RefCell::new(None::<Rc<dyn Fn()>>));
                    let derive_driver = driver.clone();
                    let derive_hook = hook.clone();
                    let value = crate::derived_with_eq(
                        |a: &Payload, b: &Payload| a.value == b.value,
                        move || {
                            let value = derive_driver.get();
                            Payload {
                                value,
                                on_drop: if value == 1 {
                                    derive_hook.borrow().clone()
                                } else {
                                    None
                                },
                            }
                        },
                    );
                    let source = value.id().0;
                    {
                        let _owner = SignalRuntime::push_subscription_owner(owner);
                        let _widget =
                            SignalRuntime::push_widget_tracking(widget, FieldTag::PaintOnly);
                        assert_eq!(value.get().value, 0);
                    }
                    let receipt = Rc::new(RefCell::new(None));
                    let calls = Rc::new(Cell::new(0));
                    let callback_receipt = receipt.clone();
                    let callback_calls = calls.clone();
                    *hook.borrow_mut() = Some(Rc::new(move || {
                        callback_calls.set(callback_calls.get() + 1);
                        with_runtime(|rt| {
                            let graph = rt.graph.borrow();
                            assert_eq!(
                                graph.signals[source]
                                    .value
                                    .downcast_ref::<Payload>()
                                    .unwrap()
                                    .value,
                                2
                            );
                        });
                        let receipt = callback_receipt
                            .borrow_mut()
                            .take()
                            .unwrap_or_else(|| SignalRuntime::capture_paint_debt(owner));
                        SignalRuntime::acknowledge_paint_debt(receipt, &HashSet::from([widget]));
                        assert!(!SignalRuntime::owner_has_pending_widget_dirty(owner));
                        with_runtime(|rt| {
                            let graph = rt.graph.borrow();
                            assert!(graph.signals[source].dirty);
                            assert!(
                                graph.dirty_signals.contains(&source),
                                "derived output is installed before fanout"
                            );
                        });
                        assert!(SignalRuntime::has_pending());
                    }));
                    driver.set(1);
                    SignalRuntime::settle_derived();
                    assert!(SignalRuntime::owner_has_pending_widget_dirty(owner));
                    if !capture_inside_drop {
                        *receipt.borrow_mut() = Some(SignalRuntime::capture_paint_debt(owner));
                    }
                    driver.set(2);
                    SignalRuntime::settle_derived();
                    assert_eq!(calls.get(), 1);
                    assert!(
                        SignalRuntime::owner_has_pending_widget_dirty(owner),
                        "derived publication subsequently fans out"
                    );
                    assert_eq!(value.peek().value, 2);
                    SignalRuntime::acknowledge_paint_debt(
                        SignalRuntime::capture_paint_debt(owner),
                        &HashSet::from([widget]),
                    );
                    assert!(!SignalRuntime::has_pending());
                    SignalRuntime::unregister_widget_subscriptions(Some(owner), widget);
                });
            }
        });
    }
}

#[cfg(test)]
mod owner_queue_take_controls {
    use super::tests::on_main;
    use super::*;
    /// Named take preserves foreign rows, broadcasts and writes after its snapshot.
    #[test]
    fn taking_one_owner_does_not_consume_foreign_or_unowned_rows() {
        on_main(|| {
            SignalRuntime::clear_pending_widget_dirty();
            let widget = WidgetId::from_raw(std::num::NonZeroU64::new(7991).unwrap());
            for owner in [Some(991), Some(992), None] {
                let _owner = owner.map(SignalRuntime::push_subscription_owner);
                SignalRuntime::enqueue_pending_widget_dirty_internal(
                    widget,
                    FieldTag::LayoutAffecting,
                );
            }
            assert_eq!(
                SignalRuntime::take_pending_widget_dirty_for(991),
                vec![(widget, FieldTag::LayoutAffecting); 2]
            );
            PENDING_WIDGET_DIRTY.with(|queue| {
                let queue = queue.borrow();
                assert_eq!(queue.len(), 2);
                assert!(queue
                    .values()
                    .flatten()
                    .any(|entry| entry.key.0 == Some(992)));
                assert!(queue.values().flatten().any(|entry| entry.key.0.is_none()));
            });
            {
                let _owner = SignalRuntime::push_subscription_owner(991);
                SignalRuntime::enqueue_pending_widget_dirty_internal(widget, FieldTag::PaintOnly);
            }
            assert!(
                SignalRuntime::peek_pending_widget_dirty_for(991)
                    .contains(&(widget, FieldTag::PaintOnly)),
                "a write during consumption remains after the earlier take"
            );
            assert_eq!(
                SignalRuntime::take_pending_widget_dirty_for(992),
                vec![(widget, FieldTag::LayoutAffecting); 2]
            );
            assert!(
                SignalRuntime::owner_has_pending_widget_dirty(993),
                "None remains a broadcast until the explicit global drain"
            );
            SignalRuntime::clear_pending_widget_dirty();
        });
    }
}

#[cfg(any(test, feature = "__test-support"))]
/// Clear this owner's drain accumulator between fixtures.
fn reset_drain_stats_for_test() {
    assert_main_thread();
    crate::graph::reset_drain_stats();
}
#[cfg(any(test, feature = "__test-support"))]
/// Declare this owner's actual reset slots for the composed registry.
pub(crate) fn register_resets(
    registry: &mut openapp_trace::__test_reset::Resets,
) -> Result<(), openapp_trace::__test_reset::Refused> {
    use openapp_trace::__test_reset::{Affinity, Reset};
    registry.register(Reset::new(
        "openapp_signals::runtime::drain_stats",
        Affinity::OwnerThread,
        &["openapp_signals::graph::DRAIN_STATS_ACCUM"],
        reset_drain_stats_for_test,
    ))
}
