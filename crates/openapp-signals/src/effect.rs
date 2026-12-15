//! [`effect`] free function and [`EffectHandle`] disposal handle.

use std::marker::PhantomData;
use std::rc::Rc;

use crate::graph::{
    dispose_computation, run_computation, ComputationCell, ComputationKey, ComputationKind,
    RecomputeOutcome, ScopeKey,
};
use crate::runtime::{assert_main_thread, with_runtime};

/// Register a side effect that runs when its tracked dependencies change.
///
/// The effect closure runs **once at registration** — that initial run is
/// what captures the dep set (every signal `.get()`-read inside `f`
/// becomes a dependency). On each later signal flush (the reactive pass the
/// runtime runs once per frame) the effect
/// re-runs when **any** of its tracked dependencies was *written* since
/// its last run — a source-signal write re-fires the effect even when the
/// written value compares equal to the old one (source writes are not
/// memoized; pinned by
/// `tests/harden_reactivity-core_source_set_equal_value_still_refires.rs`).
/// Only a *derived* dependency gates on value change: a derived recompute
/// whose output compares equal to its prior value does not notify its
/// subscribers.
///
/// # Lifetime — one call, owned by its scope
///
/// `effect(f)` returns nothing: the effect belongs to the currently-active
/// [`SignalScope`](crate::SignalScope) and is swept when that scope drops —
/// leak-safe by construction, with nothing to hold. Outside any explicit
/// scope the effect lands in the thread-local default scope, which is never
/// disposed (so a top-level `effect()` lives for the thread's lifetime). For
/// an effect that must end **before** its scope does, [`guarded_effect`]
/// returns an [`EffectHandle`] whose drop disposes it — the same split as
/// [`Event::listen`](crate::Event::listen) /
/// [`Event::subscribe`](crate::Event::subscribe).
///
/// **If the resolved scope has ALREADY been dropped** — reachable inside a
/// `derived` that outlives its registering scope, or inside an effect that
/// dropped that scope from its own body — the effect's declared lifetime is
/// already over and there is no owner to give it to: it runs its registration
/// run and is disposed. The debug [`leak_sentinel`](crate::leak_sentinel)
/// records such a mint so the shape is findable; the fix is to give it a live
/// owner ([`SignalScope::run`](crate::SignalScope::run) on a scope that
/// outlives it, or [`root_effect`]). A [`guarded_effect`] in that state is
/// owned by its handle alone: it lives exactly as long as the handle.
///
/// **This is the opposite of [`derived`](crate::derived), deliberately.** A derived is a *unit* — output cell plus recompute — and
/// its returned [`ReadSignal<T>`](crate::ReadSignal) handle owns both halves, so it outlives the scope
/// that minted it and is retired only when its last handle drops. An effect has
/// no output to own, so its scope IS its lifetime, and a handle is only ever an
/// *early-dispose option*. (Sweeping a derived the same way would tear its
/// pair in half and leave a readable, permanently-frozen signal — see
/// `derived`'s lifetime section.)
///
/// **Which scope, on which run.** A computation created inside another
/// computation's body — a nested `effect`/`derived`/`Signal::new` — inherits the
/// *running* computation's own registration scope, identically on the
/// registration run and on every later flush-driven re-run. An explicit
/// `SignalScope::run` entered inside the body still takes precedence.
///
/// **Inside an event listener** the scope is the listener's: a handler given
/// to [`Event::listen`](crate::Event::listen) or
/// [`Event::subscribe`](crate::Event::subscribe) runs with the scope it was
/// registered in, whatever fired the event. An `effect` made in a handler
/// lives until that scope drops, and every payload makes one more: a handler
/// that needs one effect per payload uses [`guarded_effect`] and keeps only
/// the newest handle.
///
/// For the deliberate "outlives any single widget / build" case (e.g. a
/// status-bar effect watching a global signal), use [`root_effect`], which
/// homes the effect in the never-disposed root/default scope regardless of
/// any active scope.
///
/// # Panic safety — registration is owner-first
///
/// If the closure panics on its **registration run**, the effect does not
/// leak: the [`EffectHandle`] is constructed *before* that run, so the panic
/// unwinds through a live owner and the handle's `Drop` disposes the
/// computation (removing it and unsubscribing every dep it had already read)
/// on the way out. The panic propagates to the caller unchanged, and no
/// half-registered effect is left behind to re-run the panicking closure on a
/// later flush. Same guarantee for [`guarded_effect`], [`root_effect`] and
/// [`guarded_root_effect`], which share this registration body.
///
/// Do NOT reach for [`root_effect`] for a per-work-item state-flush bridge
/// (the shape of `openapp_widget`'s `persist_signal` and `debounce`: an effect
/// that flushes a transient signal built in the same scope): use `effect` so
/// the bridge is swept with the scope that owns the signal it feeds. Rooting
/// such a bridge leaks one immortal effect per call.
///
/// # Cross-thread channel-poll
///
/// A signals-only pattern for cross-thread state — a background thread sends
/// through `std::sync::mpsc::Sender`, and a main-thread effect drains the
/// receiver each time it runs. (In an app built on the `openapp` umbrella the
/// sanctioned door for handing work home is `openapp::main_thread_proxy()`:
/// a worker posts a `Send` closure that runs on the main thread at the next
/// drain.) The effect reads a `tick` signal so that a
/// write to `tick` (from a timer, or once per frame) re-runs it:
///
/// ```no_run
/// use openapp_signals::*;
/// use std::sync::mpsc;
///
/// let scope = SignalScope::new();
/// scope.run(|| {
///     let (tx, rx) = mpsc::channel::<i32>();
///     let signal = Signal::new(0_i32);
///     let tick = Signal::new(0_u64);
///
///     std::thread::spawn(move || {
///         for v in [1, 2, 3] {
///             tx.send(v).unwrap();
///         }
///     });
///
///     effect({ let tick = tick.clone(); move || {
///         let _ = tick.get(); // re-run on every tick
///         while let Ok(v) = rx.try_recv() {
///             signal.update(|s| *s += v);
///         }
///     } });
///
///     // Each `tick.update(|t| *t += 1)` re-runs the effect at the next frame,
///     // moving whatever the thread has sent so far into `signal`.
/// });
/// ```
#[track_caller]
pub fn effect(f: impl Fn() + 'static) {
    assert_main_thread();
    guarded_effect(f).into_scope();
}

/// [`effect`] with a guard: the returned [`EffectHandle`] disposes the effect
/// when it drops, **before** its owning scope does — the named early-dispose
/// door, as [`Event::subscribe`](crate::Event::subscribe) is to
/// [`Event::listen`](crate::Event::listen). Keep it in a field (the effect ends
/// with that owner), in a local (it ends with the block), or drop it to stop
/// the effect now. The scope sweep and the guard drop compose idempotently:
/// whichever happens first disposes the effect, and the other becomes a clean
/// no-op on the already-removed (versioned-SlotMap) key — no double-free, no
/// panic. Everything else — scope resolution, registration run, panic safety —
/// is [`effect`]'s.
#[track_caller]
pub fn guarded_effect(f: impl Fn() + 'static) -> EffectHandle {
    assert_main_thread();
    // Scope-owned by default (P5.3-02, D1): home the effect in the
    // currently-active scope — the same scope `derived()` resolves
    // (`derived`'s step 1). `SignalScope::drop` then sweeps it.
    let scope = crate::scope::current_or_default_scope_key();
    let handle = register_effect_in_scope(f, scope);
    // Leak sentinel: an `effect` that resolves to the never-disposed default
    // scope (registered outside any explicit `SignalScope`) is the rooted
    // per-work-item bridge class — record the registration site.
    // Debug-only; `record_effect_registration` no-ops for reclaimable scopes.
    #[cfg(debug_assertions)]
    if let Some(key) = handle.key {
        crate::leak_sentinel::record_effect_registration(
            scope,
            key,
            ::core::panic::Location::caller(),
        );
    }
    handle
}

/// Register an **app-lifetime** effect in the root/default scope (the
/// never-disposed thread-local scope), regardless of any active
/// [`SignalScope`](crate::SignalScope), and return nothing.
///
/// This is the explicit escape hatch for the deliberate "outlives any single
/// widget / build" case — an effect that must keep firing after the enclosing
/// per-widget / per-build scope drops (a status-bar effect watching a global
/// signal, a toolbar that mirrors the active editor, an app-global bridge),
/// created somewhere with nowhere to store a guard. [`effect`] is scope-owned
/// and would be swept when its scope drops; `root_effect` is NOT swept by any
/// droppable scope because the default scope lives until the thread exits.
///
/// ```no_run
/// use openapp_signals::*;
/// let flag = Signal::new(false);
/// root_effect(move || { let _ = flag.get(); });
/// ```
///
/// For the *option* of an explicit early dispose, use [`guarded_root_effect`].
/// Do NOT reach for a per-work-item bridge here (see the state-flush bridge
/// note on [`effect`]): a rooted bridge leaks one immortal effect per call.
#[track_caller]
pub fn root_effect(f: impl Fn() + 'static) {
    assert_main_thread();
    guarded_root_effect(f).into_scope();
}

/// [`root_effect`] with a guard: homed in the never-disposed root scope, and
/// disposed when the returned [`EffectHandle`] drops — so it outlives every
/// droppable scope but not its owner.
#[track_caller]
pub fn guarded_root_effect(f: impl Fn() + 'static) -> EffectHandle {
    assert_main_thread();
    // Home in the root/default scope (never disposed), NOT the active one.
    let scope = with_runtime(|rt| rt.default_scope());
    let handle = register_effect_in_scope(f, scope);
    // Leak sentinel: `root_effect` always homes in the never-disposed
    // default scope — record the registration site. Debug-only.
    #[cfg(debug_assertions)]
    if let Some(key) = handle.key {
        crate::leak_sentinel::record_effect_registration(
            scope,
            key,
            ::core::panic::Location::caller(),
        );
    }
    handle
}

/// A root-scope effect whose [`EffectHandle`] its CALLER owns and disposes
/// together with itself — an [`Event`](crate::Event)'s dispatcher.
///
/// Homed in the never-disposed root scope exactly like [`guarded_root_effect`], so a
/// dropped creation scope cannot sweep it out from under its owner, but NOT
/// recorded by the [`leak_sentinel`](crate::leak_sentinel): its owner is
/// declared — the value holding the handle — so it is not a mint without a
/// reviewable owner. Recording it filed every event in the process under the
/// one `event.rs` line, which read as a leak in any app with a hundred live
/// events. Crate-internal: a public caller states ownership with
/// [`guarded_root_effect`] and its handle.
#[track_caller]
pub(crate) fn owned_root_effect(f: impl Fn() + 'static) -> EffectHandle {
    assert_main_thread();
    let scope = with_runtime(|rt| rt.default_scope());
    register_effect_in_scope(f, scope)
}

/// Shared body for [`guarded_effect`] / [`guarded_root_effect`]: insert the effect cell,
/// register its `comp_key` into `scope` so `SignalScope::drop` can sweep it
/// (mirrors `derived`'s scope-push, derived.rs step 4), **construct the
/// disposal handle**, and only then run it once at registration to capture its
/// initial dep set. The handle-before-run ordering is the panic-safety
/// invariant — see the comment at the construction site. The ONLY difference
/// between the two public entry points is which `scope` key they pass.
#[track_caller]
fn register_effect_in_scope(f: impl Fn() + 'static, scope: ScopeKey) -> EffectHandle {
    // W4-RD-2 / W4-S-5: the DEVELOPER's registration site, captured here rather
    // than at the `ComputationCell` literal below — that literal sits inside a
    // `with_runtime(|rt| …)` CLOSURE, and `#[track_caller]` does not propagate
    // into a closure. `#[track_caller]` on this fn composes with `effect` /
    // `guarded_effect` / `root_effect` / `guarded_root_effect`, which all carry
    // it, so this is the user's call site.
    let site = ::core::panic::Location::caller();
    let key = with_runtime(|rt| {
        let graph = rt.graph();
        let mut g = graph.borrow_mut();
        g.computations.insert(ComputationCell {
            // P4.14.4: the cell's closure now returns `RecomputeOutcome`
            // (the `cached_hit` carrier for deriveds). An effect has no
            // memoized output, so it runs the user closure for its side
            // effects and reports `NotApplicable` — `run_computation`
            // emits NO `cached_hit` companion event for the `effect::run`
            // span (the field is `derived::recompute`-only, §15.3).
            f: Rc::new(move || {
                f();
                RecomputeOutcome::NotApplicable
            }),
            deps: Vec::new(),
            dirty: Default::default(),
            event_queue: None,
            iter_count: Default::default(),
            kind: ComputationKind::Effect,
            // Effects have no output signal (the P4.14.2 back-link is
            // derived-only); they never participate in the flush's
            // derived Kahn rank.
            output: None,
            // N4: pin the owning scope on the cell so every LATER run resolves
            // nested mints to this same owner (`run_computation` pushes it),
            // instead of re-reading a scope stack that is empty inside
            // `flush_graph`. For `root_effect` this is deliberately the
            // never-disposed default scope, so a nested mint inside a rooted
            // effect's body is rooted too — same escape hatch, consistently.
            scope,
            // W4-RD-2 / W4-S-5: the developer's own registration site, so the
            // cycle report names a line they can act on.
            site,
        })
    });
    // P5.3-02 (D1): record this effect against its owning scope so
    // `SignalScope::drop` can dispose it (symmetric to `derived()`,
    // derived.rs step 4). SEPARATE `with_runtime` so the insert's
    // `borrow_mut` above has already dropped — do not nest. A `root_effect`
    // passes the never-disposed default scope here, so it is reachable for
    // explicit early dispose via the handle but never swept by a droppable
    // scope.
    //
    // **W5-DU — the outcome is TOTAL.** `enrol_computation_in_scope` reports
    // whether `scope` was there to take the effect. It may not be: a running
    // computation's pinned owner (the N4 push in `graph::run_computation`) can
    // name a scope that is already gone — a `derived` outliving its
    // registering scope, or an effect that dropped its own owning scope
    // mid-body and kept going. Swallowing that `None` left the effect
    // registered in the graph and listed in NO sweep list, i.e. owned by the
    // returned [`EffectHandle`] alone with nothing to say so; the moment the
    // caller gave that handle up (the plain `effect` form) the effect
    // became unreachable and immortal. Un-enrolled is a legitimate state — the
    // handle is a real owner — so it is recorded rather than rejected here,
    // and `EffectHandle::into_scope` is where the missing owner is dealt with.
    // The dropped-scope provenance itself is surfaced by the C-10 leak
    // sentinel, which tests scope EXISTENCE and not only scope identity
    // (`leak_sentinel::record`); nothing more is owed here.
    let _enrolled = with_runtime(|rt| {
        let graph = rt.graph();
        let mut g = graph.borrow_mut();
        crate::graph::enrol_computation_in_scope(&mut g, scope, key)
    });
    // OWNER-FIRST ORDERING (F-A): build the disposal handle **before** the
    // registration run, not after it.
    //
    // The registration run below is arbitrary user code. This handle used to be
    // constructed after it returned, so a panic in that first run unwound past
    // the point where any owner could exist: the computation stayed registered
    // (subscribed to whatever deps it had already read) with no `EffectHandle`
    // for the caller to drop and — in the never-disposed default scope — no
    // sweep to retire it. The result was a permanent zombie effect, re-running
    // the panicking closure on every later write to a recorded dep, one per
    // occurrence.
    //
    // Constructing it here makes `handle` a live local across the run, so an
    // unwind out of `run_computation` drops it and `EffectHandle::drop`
    // disposes the computation (removes it, unsubscribes its deps) on the way
    // out. The panic still propagates to the caller. On the normal path the
    // handle is simply returned — same value, same ownership, one statement
    // earlier.
    //
    // Unwind-safety of disposing from a `Drop`: `run_computation` invokes the
    // user closure with NO graph borrow held (it clones the `Rc` out first) and
    // its own `PopOnDrop` guard has already released its `borrow_mut` by the
    // time this handle's `Drop` runs, so `dispose_computation`'s `borrow_mut`
    // is uncontended. `dispose_computation` itself stashes the removed cell and
    // drops the user closure only after releasing that borrow, and the captured
    // `Signal` handles it frees only push to the (TLS-only) graveyard — no user
    // payload `Drop` runs on this unwind path, so there is no double-panic.
    let handle = EffectHandle {
        key: Some(key),
        _marker: PhantomData,
    };
    // Run the effect once at registration to capture its initial dep
    // set. The graph borrow is dropped before `run_computation` takes
    // its own borrows. (Stays AFTER the scope-push, unchanged.)
    let graph = with_runtime(|rt| rt.graph_handle());
    run_computation(&graph, key);
    handle
}

/// The guard of a [`guarded_effect`] / [`guarded_root_effect`]. `Drop`
/// disposes the effect **early** — removes it from the runtime and
/// unsubscribes its tracked dependencies — before its owning scope drops.
///
/// The effect is still owned by its scope as well: the scope sweep and the
/// guard drop compose idempotently — whichever fires first disposes the
/// effect; the other is a clean no-op on the already-removed key. An effect
/// that should simply live as long as its scope needs no guard: use
/// [`effect`](crate::effect) (or [`root_effect`](crate::root_effect) for the
/// app's lifetime), which return nothing.
#[must_use = "Dropping this guard disposes the effect now; for an effect that lives as long as its scope, call `effect` (no guard) instead"]
pub struct EffectHandle {
    /// `None` after disposal so a second `Drop` (e.g., from `take`)
    /// is a no-op. No public API takes the key out today, but the field is
    /// `Option` for forward-compatibility.
    pub(crate) key: Option<ComputationKey>,
    /// `*const ()` — unconditionally `!Send + !Sync` (the main-thread pin);
    /// same mechanism as
    /// `Signal<T>` / `WidgetTrackingGuard`.
    _marker: PhantomData<*const ()>,
}

impl EffectHandle {
    /// Framework-internal service door, not part of the app API: an app lets
    /// the scheduler run its effects, and treats this handle as a guard only.
    ///
    /// Runs this dirty effect once at an outer service boundary of the
    /// framework's own runtime. Returns false for a clean or disposed handle, or while any reactive
    /// computation, derived initialization, or flush is active. Refused work
    /// remains pending for the normal scheduler; this cannot bypass its meter.
    /// This services only this handle: it does not flush other effects, drain
    /// events, or converge derived dependencies. The caller must establish its
    /// own input-readiness boundary. The registered scope and normal tracking
    /// are retained; writes during the callback remain pending for a later run.
    ///
    /// Used after publishing direct inputs, before serving the work requested
    /// by the retained effect. It is not a global flush.
    #[doc(hidden)]
    pub fn run_pending(&self) -> bool {
        assert_main_thread();
        let Some(key) = self.key.filter(|_| crate::runtime::runtime_is_alive()) else {
            return false;
        };
        let graph = with_runtime(|rt| rt.graph_handle());
        if !crate::graph::is_effect_service_boundary(&graph) {
            return false;
        }
        {
            let mut g = graph.borrow_mut();
            let Some(cell) = g.computations.get_mut(key) else {
                return false;
            };
            if !cell.dirty.get() {
                return false;
            }
            // As in the normal effect scheduler, consume only the work known
            // before invocation. A callback write can set this bit again.
            cell.dirty.clear();
        }
        run_computation(&graph, key);
        true
    }

    /// Hand the effect to its owning scope and give up the guard — the body of
    /// the guard-less [`effect`](crate::effect) / [`root_effect`](crate::root_effect)
    /// and of `Event::listen`.
    ///
    /// # There must BE an owner to hand it to
    ///
    /// This is a **transfer**, and a transfer needs a recipient. If the
    /// effect's owning [`SignalScope`](crate::SignalScope) no longer exists,
    /// giving up the guard would leave the effect registered, subscribed and
    /// running with nothing in the process able to reach it — permanently. So
    /// in that one case the effect is **disposed instead** (exactly as dropping
    /// the guard would): its declared lifetime was its scope's, and that
    /// lifetime is already over. The state is reachable without misuse — a
    /// `derived` outlives its registering scope and its body's mints inherit
    /// that dead owner; an effect may drop the scope that owns it from inside
    /// its own body and then register a follow-up — and the debug
    /// [`leak_sentinel`](crate::leak_sentinel) records it.
    ///
    /// Main-thread only, like every other public entry point in this crate.
    pub(crate) fn into_scope(mut self) {
        assert_main_thread();
        // W5-DU: only neutralize the handle when an owner exists to take
        // over. `computation_owner_scope_is_live` answers `false` for an
        // already-disposed key too, where clearing vs. not clearing is
        // equivalent (the `Drop` below finds nothing to remove).
        // Mirrors `Drop`'s shutdown guard: on the process-teardown path the
        // thread-local runtime may already be gone, and there is nothing left
        // to own — or to dispose — either way.
        if let Some(key) = self.key.filter(|_| crate::runtime::runtime_is_alive()) {
            let graph = with_runtime(|rt| rt.graph_handle());
            if !crate::graph::computation_owner_scope_is_live(&graph, key) {
                // Leave `self.key` set: `Drop` disposes the effect, which is
                // the whole point — there is no owner left to hand it to.
                return;
            }
        }
        // Clear the key so the impending `Drop` is a clean no-op — the
        // effect stays registered in its owning scope. NOT `mem::forget`:
        // `Drop` still runs, but with `key == None` it disposes nothing
        // (and the `_marker` drop glue runs correctly, so no leak).
        self.key = None;
    }
}

impl Drop for EffectHandle {
    fn drop(&mut self) {
        // Skip teardown if the runtime is already gone (process shutdown
        // path). The slotmap is process-thread-local, so during shutdown
        // its `RefCell` may have been dropped under us.
        if !crate::runtime::runtime_is_alive() {
            return;
        }
        if let Some(key) = self.key.take() {
            let graph = with_runtime(|rt| rt.graph_handle());
            dispose_computation(&graph, key);
        }
    }
}
