//! [`SignalScope`] — reactive lifetime boundary.

use std::marker::PhantomData;

use crate::graph::{ComputationKind, ScopeCell, ScopeKey};
use crate::runtime::{assert_main_thread, with_runtime};

/// Opaque identifier for a [`SignalScope`] in the runtime registry. The
/// public-API surface lists this in [`current_scope`]'s return type. The
/// internals are a slotmap key — user code cannot construct, inspect, or
/// inter-convert `ScopeId` values; the type is opaque.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ScopeId(pub(crate) ScopeKey);

/// A main-thread, non-owning reference to a reactive scope. Capturing it never
/// extends the owner's lifetime. Useful for restoring ownership around each
/// poll of asynchronous work, including polls after suspension.
#[derive(Clone)]
pub struct ScopeContext {
    key: ScopeKey,
    _marker: PhantomData<*const ()>,
}

impl ScopeContext {
    /// Capture the explicit current owner; there is no immortal-root fallback.
    pub fn current() -> Option<Self> {
        assert_main_thread();
        let id = current_scope()?;
        // A callback can retire its own scope while that scope is still on the
        // stack. Do not let new registrations attach to that dead owner.
        with_runtime(|rt| rt.graph().borrow().scopes.contains_key(id.0)).then_some(Self {
            key: id.0,
            _marker: PhantomData,
        })
    }

    /// Whether this owner is still alive. A retired owner never becomes live
    /// again, so `false` is final. Reading liveness subscribes nothing.
    pub fn is_live(&self) -> bool {
        assert_main_thread();
        with_runtime(|rt| rt.graph().borrow().scopes.contains_key(self.key))
    }

    /// Run under this owner if it is still alive. Returns `None` without
    /// invoking the callback after retirement. The previous context is restored
    /// on both normal return and unwind. Reads do not subscribe the caller;
    /// nested effects still track their own dependencies.
    pub fn try_run<R>(&self, f: impl FnOnce() -> R) -> Option<R> {
        assert_main_thread();
        self.is_live().then(|| {
            let graph = with_runtime(|rt| rt.graph_handle());
            let _untracked = crate::graph::UntrackedGuard::enter(&graph);
            with_scope(self.key, f)
        })
    }
}

/// A reactive lifetime boundary.
///
/// # What a scope owns
///
/// **Effects, and only effects.** Dropping a scope disposes every
/// [`effect`](crate::effect) registered while it was active — removing the
/// computation and unsubscribing its tracked deps. That is the whole sweep.
///
/// It deliberately does **not** own:
///
/// * **Signal cells.** A [`Signal<T>`](crate::Signal) cell rides its handles'
///   lifetimes exclusively (V2 token model); a signal minted inside a scope
///   outlives it for as long as any handle is held.
/// * **Deriveds.** A [`derived`](crate::derived) is a *unit* — output cell plus
///   recompute — and the returned handle owns both halves. Sweeping the
///   recompute here while a live handle held the cell tore the unit and left a
///   readable, permanently-frozen signal (no panic, no diagnostic,
///   `has_pending()` false). The sweep's only remaining derived job is the
///   orphan backstop: a recompute whose output cell is already gone.
///
/// The asymmetry is doctrine, not an oversight: an effect has no mandatory
/// handle-side owner ([`EffectHandle`](crate::EffectHandle) is an early-dispose
/// option the guard-less `effect` never returns), so its scope must be its lifetime; a
/// derived always has one.
///
/// Widgets always run inside a scope (each window owns a top-level scope;
/// each widget build nests inside its window's scope). Code outside an app —
/// a unit test — constructs a top-level scope explicitly via
/// [`SignalScope::new`] + [`SignalScope::run`].
#[must_use = "Dropping this scope disposes its owned effects and subscriptions; retain it for the scope lifetime"]
pub struct SignalScope {
    pub(crate) key: ScopeKey,
    /// `*const ()` makes `SignalScope` unconditionally `!Send + !Sync`
    /// (forbid(unsafe_code)-friendly), pinning it to the main thread —
    /// the same mechanism as
    /// `Signal<T>` (signal.rs:104) and `WidgetTrackingGuard` (runtime.rs:767).
    _marker: PhantomData<*const ()>,
}

impl SignalScope {
    /// Create a new scope under the global runtime (the widget runtime
    /// creates one per window and per widget build).
    ///
    /// The scope lives until it is dropped: dropping it disposes every effect
    /// registered while it was active. There is no separate dispose method.
    /// Scopes nest through [`SignalScope::run`]: inside
    /// `outer.run(|| inner.run(..))` the inner scope is current, and an effect
    /// belongs to the scope current when it was registered.
    pub fn new() -> Self {
        assert_main_thread();
        with_runtime(|rt| {
            let graph = rt.graph();
            let mut g = graph.borrow_mut();
            let key = g.scopes.insert(ScopeCell {
                computations: Vec::new(),
            });
            SignalScope {
                key,
                _marker: PhantomData,
            }
        })
    }

    /// Run `f` with this scope as the current tracking scope.
    ///
    /// Pushes `self.key` onto the runtime's scope stack for the duration
    /// of `f`, then pops it on return. Reentrant: nested
    /// `scope_a.run(|| scope_b.run(|| { ... }))` is well-defined — the
    /// inner closure sees `scope_b` as current.
    pub fn run<R>(&self, f: impl FnOnce() -> R) -> R {
        assert_main_thread();
        with_scope(self.key, f)
    }
}

/// Run under a captured owner without owning or extending its lifetime. A scope
/// disposed during the callback stays disposed; nested effects use the existing
/// dead-owner enrollment rules rather than falling back to the root scope.
pub(crate) fn with_scope<R>(key: ScopeKey, f: impl FnOnce() -> R) -> R {
    assert_main_thread();
    with_runtime(|rt| {
        let graph = rt.graph();
        graph.borrow_mut().scope_stack.push(key);
    });
    // Use a guard struct so the scope stack is popped even if `f`
    // panics. Avoiding `unsafe` here means the guard runs in the
    // caller's stack frame.
    struct Pop;
    impl Drop for Pop {
        fn drop(&mut self) {
            with_runtime(|rt| {
                let graph = rt.graph();
                graph.borrow_mut().scope_stack.pop();
            });
        }
    }
    let _g = Pop;
    f()
}

impl Default for SignalScope {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for SignalScope {
    fn drop(&mut self) {
        // Only attempt teardown if the runtime is still alive on this
        // thread. (At process shutdown the thread-local may already have
        // been destroyed; in that case there's nothing left to clean up.)
        if !crate::runtime::runtime_is_alive() {
            return;
        }
        // Scopes own COMPUTATIONS only — never signal cells: a cell rides its
        // owning `Signal` handles and is reclaimed by
        // `graph::dispose_signal_cell` via the graveyard.
        //
        // DROP-REENTRANCY (the `dispose_computation` sibling, graph.rs):
        // removed `ComputationCell` USER CLOSURES may themselves own graph-
        // reaching state (`SignalScope` / `EffectHandle` / `Animated`
        // chains), whose `Drop` re-borrows the graph. Dropping them
        // INSIDE the live `borrow_mut` below panics ("already mutably
        // borrowed"). Stash every removed cell here and drop the lot
        // AFTER `with_runtime` releases the borrow. Pinned by
        // `tests/effect_dispose_drop_reentrancy.rs`.
        let mut removed_computation_cells: Vec<crate::graph::ComputationCell> = Vec::new();
        with_runtime(|rt| {
            let graph = rt.graph();
            let mut g = graph.borrow_mut();
            // V2: the scope owns no signal cells —
            // removing the `ScopeCell` reclaims nothing signal-side; only the
            // computations sweep below does real work.
            if let Some(scope) = g.scopes.remove(self.key) {
                let observer_sources = g.observers.remove_scope(self.key);
                crate::graph::retire_observer_sources(&mut g, observer_sources);
                // B3 (SD-2) + P5.3-02 (D1) + F-B: dispose the computations this
                // scope OWNS and scrub stale dirty state so the next flush is
                // quiescent. Use its locked helper because
                // we already hold the graph borrow (calling it would take a
                // second `borrow_mut` and panic); the scope's own `ScopeCell`
                // was `remove`d above, so no scope-list prune is owed either.
                //
                // WHICH KINDS THE SWEEP OWNS — the derived/effect asymmetry
                // (ARCH §4.3, Lifetimes):
                //
                // * `Effect` — **scope-owned, always disposed.** An effect has
                //   no mandatory handle-side owner (`EffectHandle` is an
                //   early-dispose *option*, and the guard-less `effect` /
                //   `root_effect` never return it), so the scope
                //   IS its lifetime. `root_effect` opts out by registering in
                //   the never-disposed default scope.
                //
                // * `Derived` — **UNIT-owned; swept only as an orphan
                //   backstop.** A derived is a PAIR (output cell + recompute
                //   computation) and the returned `Signal<T>` handle owns BOTH
                //   halves via `SignalToken::producer`. Disposing the
                //   computation here while a live handle still holds the cell
                //   TORE THE UNIT IN HALF: the cell survived (C3 — the handle
                //   proves it) with nothing left to recompute it, so
                //   `get`/`peek` kept succeeding and kept returning a frozen
                //   value — no panic, no diagnostic, `has_pending()` false, so
                //   no host wake could ever repair it. A per-row/per-build scope
                //   whose handles are kept in longer-lived state left one
                //   permanently-frozen survivor per rebuild (F-B; `r5`/`r6` in
                //   `tests/adv_break_v2.rs`). A derived therefore lives exactly
                //   as long as its LAST HANDLE — the graveyard drain retires
                //   both halves together — and the dep handles its closure
                //   captured keep it working after its registering scope is
                //   gone. The one case still owned here is the ORPHAN: a
                //   `Derived` whose output cell is already gone has no owner
                //   left anywhere in the world, so it is disposed.
                //
                // IDEMPOTENT early-dispose composition (D2 fail-clean): a
                // comp_key whose `EffectHandle` was already dropped EARLY is
                // already `remove`d, so `g.computations.remove(*comp_key)`
                // yields `None` and is skipped — no double-free, no panic.
                // SlotMap keys are versioned, so even a reused slot cannot
                // alias an already-disposed key.
                for comp_key in &scope.computations {
                    let should_dispose = match g.computations.get(*comp_key) {
                        Some(c) => match c.kind {
                            ComputationKind::Effect => true,
                            // Orphan backstop only — see the rationale above.
                            // Orphan backstop only — see the rationale above.
                            ComputationKind::Derived => c
                                .output
                                .map(|out| !g.signals.contains_key(out))
                                .unwrap_or(true),
                        },
                        None => false,
                    };
                    if should_dispose {
                        if let Some(cell) =
                            crate::graph::remove_computation_locked(&mut g, *comp_key)
                        {
                            removed_computation_cells.push(cell);
                        }
                    }
                }
            }
        });
        // The graph borrow is released — NOW the stashed cells (signal
        // payloads + effect/derived closures) can run arbitrary Drop
        // code, including nested scope/effect teardown that re-borrows
        // the graph.
        drop(removed_computation_cells);
    }
}

/// Returns the currently-active scope handle, if any (`None` when called
/// outside any [`SignalScope::run`] context).
///
/// **Semantics:** Returns `None` whenever no
/// [`SignalScope::run`] context is currently active on the calling
/// thread, **even if signals have been constructed via the
/// thread-local default scope** ([`SignalScope::new`]'s
/// auto-allocated counterpart). The default scope is opaque to
/// `current_scope()` callers — the helper is for code that wants to
/// inspect the explicit-scope stack only. Use
/// [`crate::SignalRuntime`]-internal facilities if you need to know
/// the owning scope of a freshly-constructed signal.
///
/// **N4 (pinned scope resolution):** a running `derived`/`effect` body sees the
/// scope that computation was REGISTERED in — the same answer on the
/// registration run and on every later flush-driven re-run (`run_computation`
/// pushes it). The "default scope is opaque" rule above still holds: a
/// computation registered outside any explicit scope is owned by the default
/// scope, and this accessor reports `None` inside its body, exactly as it does
/// at top level.
pub fn current_scope() -> Option<ScopeId> {
    assert_main_thread();
    with_runtime(|rt| {
        let default = *rt.default_scope.borrow();
        let graph = rt.graph();
        let g = graph.borrow();
        g.current_scope()
            // Never surface the thread-local default scope — it is opaque to
            // this accessor (see the rustdoc). Reading the cached key does NOT
            // lazily allocate it: `None` here means no default scope exists
            // yet, so nothing on the stack can be it.
            .filter(|k| Some(*k) != default)
            // **W6-D3 — and never surface a scope that no longer EXISTS.**
            // `Graph::current_scope` is a bare `scope_stack.last()`, and since
            // the F-B fix the stack top can name a dropped scope on every
            // flush-driven re-run of an orphaned computation:
            // `graph::run_computation` pushes the computation's REGISTRATION
            // scope for the duration of the run, and ARCH §4.3 deliberately
            // lets a `derived` outlive the scope it was registered in. Without
            // this filter the public accessor reported that dangling key as
            // `Some(ScopeId)` — an id that names nothing, indistinguishable
            // from a live one, for any consumer that keys on it.
            //
            // SCOPED TO THE REPORTING ACCESSOR, deliberately.
            // `current_or_default_scope_key` — the N4 pinned-owner resolution —
            // does NOT get this filter: pinning the registration scope is what
            // makes a nested mint's owner DETERMINISTIC rather than a function
            // of which run executed the line, and the dead-owner case is
            // already handled totally downstream (`enrol_computation_in_scope`
            // reports the miss and each caller answers for its own kind). This
            // accessor only answers "which explicit scope am I in?", and the
            // honest answer for a scope that has been torn down is `None`.
            .filter(|k| g.scopes.contains_key(*k))
            .map(ScopeId)
    })
}

/// Resolve the owning scope for a brand-new [`crate::Signal`] /
/// [`crate::derived`] cell.
///
/// 1. If an explicit [`SignalScope`] is active on this thread (entered
///    via [`SignalScope::run`]), returns its [`ScopeKey`].
/// 2. Otherwise, if a computation is currently RUNNING, returns that
///    computation's own registration-time owning scope — pushed onto the scope
///    stack for the duration of the run by
///    [`crate::graph::run_computation`]. This is what makes a nested mint's
///    owner deterministic: before it, the stack was the caller's scope during a
///    registration run but EMPTY inside `flush_graph`, so the same source line
///    homed its mint in the caller's scope the first time and in the
///    never-disposed default scope on every re-run (N4).
/// 3. Otherwise, returns the thread-local default scope's key, lazily
///    allocating the default scope on first call.
///
/// (1) and (2) are the same read — the stack top — because a `SignalScope::run`
/// entered inside a computation body pushes above the pinned owner and therefore
/// wins, which is the intended precedence.
///
/// The default scope is **never disposed**: it lives until the thread
/// exits (process-end on the main thread). Existing scope-aware
/// callers (`SignalScope::run(|| Signal::new(...))`) take the explicit
/// branch and never consult the default scope — this preserves
/// the deterministic-disposal contract for users who want
/// explicit scope-lifetime control.
///
/// The auto-scope mechanism. Crate-private; the public
/// surface still routes through [`crate::Signal::new`] /
/// [`crate::derived`].
pub(crate) fn current_or_default_scope_key() -> ScopeKey {
    assert_main_thread();
    with_runtime(|rt| {
        // Fast path: explicit scope active. Borrow the graph just long
        // enough to read the scope stack.
        if let Some(active) = rt.graph().borrow().current_scope() {
            return active;
        }
        // Slow path: no explicit scope; use (and lazily allocate) the
        // thread-local default scope. `default_scope()` takes its own
        // graph borrow, so we must have released ours by here.
        rt.default_scope()
    })
}
