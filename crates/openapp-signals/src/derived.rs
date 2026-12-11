//! [`derived`] — computed signal that auto-tracks dependencies.

use std::rc::Rc;

use crate::graph::{
    run_computation, ComputationCell, ComputationKind, RecomputeOutcome, UntrackedGuard,
};
use crate::read_signal::ReadSignal;
use crate::runtime::{assert_main_thread, with_runtime};
use crate::scope::current_or_default_scope_key;
use crate::signal::{allocate_signal_cell, read_signal_from_raw, write_derived_memoized};
use crate::MemoEq;

/// The shared equality predicate a derived cell memoizes with (the
/// `derived_eq_with` seam) — `Rc` because both the registration-time run and
/// the flush-time recomputes hold it.
type EqFn<T> = Rc<dyn Fn(&T, &T) -> bool>;

/// Derived signal — a computed value that tracks its dependencies.
///
/// Returns a [`ReadSignal<T>`] (NOT a separate `Memo<T>`, and NOT a writable
/// [`Signal<T>`](crate::Signal)); per `docs/CRATES.md` Crate 3
/// (`openapp-signals`) the design ships one *cell* type, with internal
/// memoization on the derived path — what differs is the **handle**.
/// Subscribers don't re-fire if the recomputed value compares equal to the
/// previous value, which is what the `T: MemoEq` bound is for.
///
/// Registration invokes the closure **twice** — an untracked run for the
/// initial value, then a tracked run that records the dep set. Both are
/// mint-time cost, and both run the caller's code, so the closure must be pure
/// and cheap enough to run twice (see "Panic safety" below for what happens
/// when either run panics). Afterwards the runtime's per-frame flush re-runs
/// it iff at least one of its tracked deps was written; the recomputed
/// value is then compared against the previous value with
/// [`MemoEq::memo_eq`] and downstream subscribers are only notified when it
/// actually changed.
///
/// # The output is READ-ONLY (finding N2)
///
/// A derived's value is a pure function of its dependencies, and the returned
/// handle enforces that: [`ReadSignal<T>`] has `get` / `peek` / `id` /
/// `downgrade` / `clone` and **no** mutators.
///
/// This used to return a plain `Signal<T>` with the whole mutator surface in
/// scope. `d.set(999)` compiled, and — because the recompute only runs when a
/// **dep** is dirty — the injected value STUCK: nothing recomputed it back,
/// downstream subscribers were notified as if the value had been derived, and
/// the graph carried a value with no honest provenance. No panic, no
/// diagnostic, no self-healing. Making the write a compile error is the fix.
///
/// To publish a value that something else writes, own a
/// [`Signal<T>`](crate::Signal) and hand out
/// [`Signal::read_only`](crate::Signal::read_only) — the same read-only handle
/// from a source you control.
///
/// # `T: MemoEq` — a TOTAL equality (finding P1)
///
/// The bound is [`MemoEq`], not `PartialEq`. `PartialEq` does not promise
/// reflexivity, and `NaN != NaN`: under the old bound a derived whose value
/// went `NaN` compared unequal to itself on every recompute, so it re-notified
/// every subscriber on every no-op write to any upstream dep — memoization
/// permanently off, exactly when a layout divided by a zero extent. `MemoEq`
/// is reflexive by contract. Most types get it from a one-line
/// `impl ReflexiveEq for MyType {}`; `f32`/`f64` and the standard containers
/// have impls here; see the [`MemoEq`] rustdoc for the shapes, and
/// [`derived_with_eq`] for a type you cannot implement it for.
///
/// # Lifetime — the UNIT is owned by the returned handle (F-B)
///
/// A `derived` is a **pair**: the output cell plus the recompute computation.
/// The returned [`ReadSignal<T>`] owns BOTH halves, and the pair is retired
/// together when the last handle drops (the graveyard drain disposes the cell
/// and then the recompute). Consequences:
///
/// * **A `derived` is NOT swept by the [`SignalScope`](crate::SignalScope) it
///   was registered in.** It outlives that scope, still tracking, for as long as
///   any handle is held — its recompute closure holds its own clones of the
///   signals it reads, so its dependencies stay alive with it. This is what
///   makes the per-row / per-build shape safe: mint a `derived` in a transient
///   scope, keep the handle in longer-lived state, and it keeps working after
///   the next diff tears the scope down.
/// * **Dropping the last handle is the only way to stop it.** There is no
///   `dispose` on the handle and no scope sweep to fall back on; hold a
///   [`WeakReadSignal`](crate::WeakReadSignal) in any registry that must not
///   extend the derived's life.
/// * **So the closure must not co-own the handle.** `f` is `impl Fn + 'static`
///   with no `Send` bound — it has to be, or a body could not capture the
///   signals it reads — and the computation owns everything it captured. Route
///   a handle to THIS derived's own output back into its body (through an
///   `Rc<RefCell<Option<_>>>`, a registry, a closure-held cache) and the strong
///   count never reaches zero: the pair is unreachable *and* immortal, and the
///   recompute keeps firing on every upstream write. No escape hatch is
///   involved — this is the closure-carried half of the two cycle shapes
///   [`Signal`](crate::Signal)'s "Reference cycles" section enumerates, and it
///   is the reason the `new_shared_payload` claim is scoped to *payloads*. A
///   body that genuinely needs to reach its own cell holds a
///   [`WeakReadSignal`](crate::WeakReadSignal). Pinned by
///   `tests/adv_break_v2.rs::g2_derived_closure_owning_its_own_handle_is_an_immortal_cycle`.
///
/// # A tracked dep that is RECLAIMED freezes this derived — FINALLY
///
/// The bullets above tell a body that must reach a cell it does not own to hold
/// a [`WeakReadSignal`](crate::WeakReadSignal) / [`WeakSignal`](crate::WeakSignal)
/// and `upgrade()` it. That is still the right advice, and this is the half of
/// the contract it comes with:
///
/// ```text
/// let d = derived(move || weak.upgrade().map(|s| s.get()).unwrap_or(-1));
/// // …the weak target's last owning handle drops, the graveyard drains…
/// d.get()   // ⇒ the LAST VALUE d COMPUTED. NOT -1. Not ever -1.
/// ```
///
/// **When a tracked dependency is reclaimed, this derived freezes at the last
/// value it computed, and the freeze is FINAL:** the body is never entered
/// again on account of the disposal, the `unwrap_or` fallback is never
/// published, a recompute the disposal interrupts is cancelled rather than
/// resurrected, and
/// [`SignalRuntime::has_pending`](crate::SignalRuntime::has_pending) stays
/// quiet, so no host frame is owed. The derived is not broken and not stale in
/// any repairable sense — it holds the honest final function of its inputs as
/// they last stood. A dead dep cannot diverge, so there is nothing left to
/// converge to.
///
/// This is deliberate, not an omission. Re-running the body would publish the
/// fallback branch — a value the developer wrote to mean "not available",
/// promoted to data every downstream subscriber then reacts to — and it would
/// do so by executing user code inside a teardown window (the disposal runs
/// under a graveyard drain, which is reachable from the middle of a flush and
/// from a payload's `Drop`). Freezing keeps the reclaim pure bookkeeping. See
/// the pins in
/// `tests/adv_break_v2_wave6_proptest.rs::w2_reclaiming_a_tracked_dep_freezes_its_subscriber_finally_and_never_reruns_it`,
/// `tests/adv_v2_derived_effect_ownership.rs::a2_…` and
/// `tests/adv_v2_graveyard_droporder.rs::g03_…`.
///
/// **So do not use the fallback branch as a liveness signal.** It is only ever
/// observed on the runs BEFORE the target dies (a registry slot not yet filled,
/// a back-reference not yet installed) — never after. If a consumer must know
/// that the source went away, that fact belongs in a cell the consumer TRACKS:
/// own a `Signal<bool>` (or a `Signal<Option<_>>`) that whoever retires the
/// target writes, and read it from the body. Then the disposal is an input
/// change like any other, expressed by code that runs at a well-defined time
/// rather than inside a reclaim.
///
/// [`effect`](crate::effect) is deliberately the other way round — scope-owned,
/// because it has no mandatory handle-side owner. See `Signal`'s "Ownership" section
/// for why tearing the pair (scope sweeps the recompute, handle keeps the cell)
/// is the failure mode this ownership rule exists to prevent: a readable,
/// permanently-frozen signal with no panic, no diagnostic, and `has_pending()`
/// reporting nothing to do.
///
/// # Minting one INSIDE a computation body is safe
///
/// A `derived` built inside another `derived` / [`effect`](crate::effect) body
/// — the per-row projection minted in a `for_each` / `dynamic` builder — does
/// **not** subscribe the enclosing computation to its own sources. Both
/// registration runs are isolated: the value-capturing run is genuinely
/// untracked, and the dep-recording run tracks against the NEW computation.
/// The parent sees only what it actually reads, so a parent that reads the
/// inner handle re-runs on a real value CHANGE and the memo does its job.
///
/// # Panic safety — registration is owner-first
///
/// The registration runs the caller's closure twice (an untracked run for
/// the initial value, then a tracked run to capture the dep set), and user
/// code may panic in either. **Neither panic leaks.** Nothing is allocated
/// before the untracked run; and the owning [`ReadSignal`] handle — which owns
/// BOTH halves of the derived, output cell *and* recompute computation — is
/// minted *before* the tracked run, so a panic there unwinds through a live
/// owner: the handle's `Drop` queues the pair on the reclaim graveyard and
/// the next drain (every
/// [`SignalRuntime::flush`](crate::SignalRuntime::flush), or an explicit
/// [`SignalRuntime::drain_graveyard`](crate::SignalRuntime::drain_graveyard))
/// disposes both. The panic itself propagates to the caller unchanged.
///
/// # Example
///
/// This example is marked `no_run`: the reactive runtime belongs to the first
/// thread that touches it, and rustdoc runs each doctest on a worker thread of
/// one shared binary, so the example is compiled here but not run.
///
/// ```no_run
/// use openapp_signals::*;
///
/// let scope = SignalScope::new();
/// scope.run(|| {
///     let count = Signal::new(0_i32);
///     let doubled = derived({ let count = count.clone(); move || count.get() * 2 });
///     assert_eq!(doubled.peek(), 0); // computed when the derived is created
///
///     count.set(5);
///     // The write marks `doubled` stale; the app's next frame recomputes it,
///     // and from then on `doubled` reads 10.
/// });
/// ```
#[track_caller]
pub fn derived<T: Clone + MemoEq + 'static>(f: impl Fn() -> T + 'static) -> ReadSignal<T> {
    assert_main_thread();
    derived_core(f, |a, b| {
        // **W5-MEMO-2 — reflexivity is CHECKED, not merely required.**
        //
        // ARCH §4.2 and this tier's own docs claimed the irreflexive mistake is
        // "not expressible" because `ReflexiveEq`'s supertrait is `Eq` and `Eq`
        // cannot be applied to a float-bearing type. That is false, and the
        // false half is the load-bearing half: `Eq` is a METHOD-LESS MARKER
        // with no compiler check. Only `#[derive(Eq)]` rejects a float field —
        // a hand-written `impl Eq for Meters {}` is one warning-free line, and
        // it satisfies `ReflexiveEq: Eq` and therefore the blanket
        // `impl<T: ReflexiveEq> MemoEq for T`. Finding P1 comes straight back,
        // through the route the documentation blesses, with the compiler
        // silent: a NaN-valued derived compares unequal to ITSELF on every
        // recompute and re-notifies every subscriber on every no-op upstream
        // write, forever, at exactly the moment a layout divides by a zero
        // extent.
        //
        // So the runtime checks the contract it depends on. One extra
        // comparison, DEBUG ONLY, at the moment the violation would otherwise
        // silently defeat the memo — and it names the trait, so the developer
        // is pointed at `memo_eq_fields!` rather than left to wonder why their
        // app re-renders forever.
        //
        // Deliberately NOT applied to [`derived_with_eq`]: that is the
        // documented opt-in escape hatch, whose rustdoc already states the
        // obligation ("it should be reflexive … or you re-open finding P1 for
        // this derived") and whose whole purpose is comparisons this crate
        // cannot reason about (compare by id, by version counter, by epsilon).
        // Panicking there would break the hatch. The DENIAL was made on the
        // `MemoEq` route, so the check belongs on the `MemoEq` route.
        #[cfg(debug_assertions)]
        assert_memo_eq_reflexive(b);
        a.memo_eq(b)
    })
}

/// Debug-only contract check for [`MemoEq`]'s reflexivity obligation — see the
/// comment at its call site in [`derived`].
///
/// `b` is the value the recompute just produced. Comparing it with ITSELF is
/// the whole of the contract, and it is the cheapest possible probe: for every
/// well-behaved impl this is one inlined `==`.
#[cfg(debug_assertions)]
#[inline]
fn assert_memo_eq_reflexive<T: MemoEq>(b: &T) {
    assert!(
        b.memo_eq(b),
        "openapp-signals: `{ty}`'s `MemoEq` comparison is NOT REFLEXIVE — a \
         value compared unequal to ITSELF, so this `derived`'s memoization is \
         permanently OFF: every subscriber re-fires on every no-op write to \
         any upstream dep, forever (adversarial finding P1).\n\
         \n\
         The usual cause is a hand-written `impl Eq` on a type containing an \
         `f32`/`f64`. `Eq` is a method-less marker with NO compiler check — \
         only `#[derive(Eq)]` rejects a float field — so `impl Eq` + \
         `impl ReflexiveEq` compiles and silently promises a reflexivity the \
         type does not have (`NaN != NaN`).\n\
         \n\
         FIX: declare the type field-wise with `memo_eq_fields!`, which routes \
         each float through `f32`/`f64`'s own TOTAL comparison, and drop the \
         `impl Eq` / `impl ReflexiveEq`. If the comparison genuinely cannot be \
         reflexive, use `derived_with_eq`, which is the documented opt-in \
         hatch and carries the consequence in its own rustdoc.",
        ty = std::any::type_name::<T>()
    );
}

/// [`derived`] with the memo comparison supplied explicitly.
///
/// The escape hatch for a value type that cannot implement [`MemoEq`] — most
/// often a **third-party** type, where the orphan rule forbids the impl in your
/// crate as firmly as it forbids it in this one, and occasionally a type with
/// no meaningful `PartialEq` at all (compare by id, by version counter, by
/// epsilon). Only `T: Clone` is required.
///
/// `eq` carries the same obligation [`MemoEq::memo_eq`] documents, and it is
/// on you: returning `true` suppresses the downstream notification, so an `eq`
/// that reports equality for values that genuinely differ leaves every
/// subscriber **silently stale**. It should be reflexive — `eq(&v, &v) == true`
/// for every value, `NaN` included — or you re-open finding P1 for this
/// derived. Prefer `|a, b| a.memo_eq(b)` composed field-wise over a bare
/// `|a, b| a == b`.
///
/// Like `eq` inside `derived`, the comparison runs with **no graph borrow
/// held**, so it may freely read, write, mint or drop signals (C-1 / P2).
///
/// ```standalone_crate
/// use openapp_signals::*;
///
/// // A type with no `MemoEq` impl — compared by a field of your choosing.
/// #[derive(Clone)]
/// struct Doc { id: u64, body: String }
///
/// let scope = SignalScope::new();
/// scope.run(|| {
///     let rev = Signal::new(1_u64);
///     let doc = derived_with_eq(
///         |a: &Doc, b: &Doc| a.id == b.id,
///         { let rev = rev.clone(); move || Doc { id: rev.get(), body: String::new() } },
///     );
///     assert_eq!(doc.peek().id, 1);
/// });
/// ```
#[track_caller]
pub fn derived_with_eq<T: Clone + 'static>(
    eq: impl Fn(&T, &T) -> bool + 'static,
    f: impl Fn() -> T + 'static,
) -> ReadSignal<T> {
    assert_main_thread();
    derived_core(f, eq)
}

/// Shared registration body for [`derived`] / [`derived_with_eq`].
///
/// `eq` is the memo comparison; it runs OUTSIDE any graph borrow (see
/// [`write_derived_memoized`]).
#[track_caller]
fn derived_core<T: Clone + 'static>(
    f: impl Fn() -> T + 'static,
    eq: impl Fn(&T, &T) -> bool + 'static,
) -> ReadSignal<T> {
    // W4-RD-2 / W4-S-5: capture the DEVELOPER's registration site here, at the
    // top of the `#[track_caller]` body. It cannot be taken at the
    // `ComputationCell` literal below: that literal sits inside a
    // `with_runtime(|rt| …)` CLOSURE, and `#[track_caller]` does not propagate
    // into a closure — `Location::caller()` there would report this file.
    let site = ::core::panic::Location::caller();
    assert_main_thread();

    // 1. Resolve the owning scope (active explicit scope OR the
    //    thread-local default scope, lazily allocated on first use per
    //    Phase 1.5 / P1.5.3). Mirrors `Signal::new`'s scope-resolution
    //    so `derived()` outside any explicit scope no longer panics.
    let scope = current_or_default_scope_key();

    // 2. Run the closure once *outside* the tracking context to capture
    //    the initial value. We then overwrite the placeholder cell with
    //    that value — this lets the cell exist before the tracked
    //    re-run records dependencies properly.
    //
    //    Why two runs? The first run produces the initial value; the
    //    second run (the tracked one) records the dep set. Running once
    //    isn't enough: we need a real `T` in the cell before subscribers
    //    can `.get()` it. We could instead re-architect to capture
    //    dependencies on the first run and write the value back — that
    //    is what the tracked-run path does, so we use it directly with
    //    a pre-allocated cell carrying the type-tagged placeholder.
    //
    //    **W4-4 — "outside the tracking context" is now literally true.** A
    //    bare `f()` here is outside the NEW computation's tracking context but
    //    NOT outside the CALLER's: minted inside a running derived/effect body,
    //    `Graph::tracking_stack` still names the enclosing computation, so
    //    `Graph::record_read` filed every read this evaluation performed as a
    //    dependency of the PARENT. The parent ended up subscribed to this
    //    derived's SOURCES on top of its output — the memo bypassed for the
    //    life of that edge, so the inline `derived` shape the crate's own
    //    rustdoc promotes (a per-row projection minted in a `for_each` /
    //    `dynamic` body) re-ran its parent on every source write instead of
    //    only on a real value change. The barrier suspends attribution for
    //    exactly this call; a `derived`/`effect` registered INSIDE `f` still
    //    tracks its own body, because `run_computation` pushes on top of the
    //    barrier. `effect()` never needed this — its registration pass goes
    //    through `run_computation`, which pushes the new computation first.
    //    Pinned by `tests/adv_break_v2_wave4_reentrancy.rs::w4_*`.

    let initial = {
        let graph = with_runtime(|rt| rt.graph_handle());
        let _untracked = UntrackedGuard::enter(&graph);
        f()
    };
    let output_key = allocate_signal_cell::<T>(initial, scope);

    // 3. Wrap the user's closure so the recompute path memoizes on
    //    output and writes back to `output_key`. The closure is shared
    //    via `Rc` because both the registration-time run and the
    //    flush-time runs invoke it.
    let f_rc: Rc<dyn Fn() -> T> = Rc::new(f);
    let eq_rc: EqFn<T> = Rc::new(eq);
    let recompute_closure = {
        let f_rc = Rc::clone(&f_rc);
        let eq_rc = Rc::clone(&eq_rc);
        move || -> RecomputeOutcome {
            #[cfg(any(test, feature = "__test-support"))]
            crate::evaluation_probe::evaluated(crate::SignalId(output_key));
            let v = f_rc();
            // Write through the memoizing path: only propagate if the
            // value actually changed. The `bool` it returns IS the memo
            // hit/miss fact `run_computation` needs for the
            // `derived::recompute` span's `cached_hit` companion event
            // (P4.14.4 — this was the `let _changed = …` discard that
            // dropped the fact, the gap D2's `cached_hit` item named).
            // `true` (value differed, output enqueued, downstream
            // notified) ⇒ `Changed` ⇒ `cached_hit == false`; `false`
            // (value compared `MemoEq`-equal, no enqueue, no downstream
            // notification — S4-G4) ⇒ `Unchanged` ⇒ `cached_hit == true`.
            if write_derived_memoized::<T>(output_key, v, &*eq_rc) {
                RecomputeOutcome::Changed
            } else {
                RecomputeOutcome::Unchanged
            }
        }
    };

    // 4. Insert the computation into the slotmap.
    let comp_key = with_runtime(|rt| {
        let graph = rt.graph();
        let mut g = graph.borrow_mut();
        let key = g.computations.insert(ComputationCell {
            f: Rc::new(recompute_closure),
            deps: Vec::new(),
            dirty: Default::default(),
            event_queue: None,
            iter_count: Default::default(),
            kind: ComputationKind::Derived,
            // P4.14.2: the output back-link the flush's per-round Kahn
            // rank sorts by (producer-before-consumer over the dirty
            // subgraph). Same key the recompute closure above writes
            // back to via `write_derived_memoized`.
            output: Some(output_key),
            // N4: pin the owning scope on the cell so every LATER run resolves
            // nested mints to this same owner (`run_computation` pushes it),
            // instead of re-reading a scope stack that is empty inside
            // `flush_graph`.
            scope,
            // W4-RD-2 / W4-S-5: the developer's own registration site, so the
            // cycle report can name a line they can act on. `derived` /
            // `derived_with_eq` / `derived_core` all carry `#[track_caller]`,
            // so this is the USER's call site, not this file's.
            site,
        });
        g.signals[output_key].producer = Some(key);
        key
    });

    // Record this computation against its owning scope so SignalScope::drop
    // can dispose it (symmetric to EffectHandle::drop). Without this a
    // scoped `derived` is structurally un-disposable (B3 / SD-2).
    //
    // **W5-DU — the `false` outcome is TOTAL and BENIGN here, unlike on the
    // effect side.** `scope` can name a scope that no longer exists: it is the
    // pinned owner `run_computation` pushes, and a `derived` deliberately
    // outlives its registering scope, so a `derived` minted from another
    // orphaned derived's body resolves to a swept scope. That costs this
    // derived only the ORPHAN BACKSTOP (`SignalScope::drop`'s "a Derived whose
    // output cell is already gone has no owner left anywhere" arm) — the unit
    // is owned by the handle returned below, and the graveyard retires both
    // halves when that handle drops, exactly as for an in-scope derived. The
    // sweep entry is a backstop, never the derived's lifetime. (An EFFECT has
    // no such second owner, which is why `EffectHandle::into_scope` has to answer
    // the same question rather than ignore it.)
    let _enrolled = with_runtime(|rt| {
        let graph = rt.graph();
        let mut g = graph.borrow_mut();
        crate::graph::enrol_computation_in_scope(&mut g, scope, comp_key)
    });

    // 5. Mint the OWNING handle — **before** any more user code runs.
    //
    // This handle owns BOTH halves of the derived: the output cell and the
    // recompute computation. When the last handle drops, the graveyard drain
    // disposes the cell and then `comp_key` — without that back-link the
    // computation is unreachable-but-immortal (registered against a scope that,
    // by default, is never disposed), still running the user's closure on every
    // source write and still pinning every handle that closure captured.
    //
    // **OWNER-FIRST ORDERING (F-A).** This mint used to be the LAST statement,
    // after step 6's tracked registration run. That put arbitrary user code
    // (`f`, re-entered under tracking) inside a window where the cell and the
    // computation existed with NO owner anywhere in the world — and V2's only
    // reclaim path is last-handle-drop, so a panic in that window stranded both
    // halves PERMANENTLY and LINEARLY (N panicking registrations ⇒ N stranded
    // cells), with the computation left as a live zombie re-running the
    // panicking closure on every later write to a dep it had already recorded.
    // Minting here means the tracked run below unwinds through a LIVE owner:
    // `handle` is a local, so `SignalToken::drop` runs on the unwind path and
    // queues the pair (cell + producer) on the graveyard exactly as an ordinary
    // last-handle drop does. The panic still propagates to the caller.
    //
    // The residual window — allocation (step 2) through this mint — contains NO
    // user code at all: an `Rc::new` of the caller's closure, a slotmap insert
    // and a `Vec::push`. That is what `g1`/`r1` in `tests/adv_break_v2.rs` pin
    // from both sides.
    let handle = read_signal_from_raw::<T>(output_key, scope, Some(comp_key));

    // 6. Run the computation under tracking once so its dep set is
    //    populated. The closure above writes the value back via the
    //    memoizing path; on this very first tracked run the value
    //    matches the placeholder (we wrote it just above) so
    //    `write_derived_memoized` returns false and the output signal
    //    is NOT marked dirty — subscribers attached after `derived()`
    //    returns won't re-fire on the registration's no-op write.
    let graph = with_runtime(|rt| rt.graph_handle());
    run_computation(&graph, comp_key);

    handle
}
