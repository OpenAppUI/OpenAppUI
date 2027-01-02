//! [`Signal<T>`] — the public reactive handle.

use std::any::{Any, TypeId};
use std::cell::RefCell;
use std::marker::PhantomData;
use std::rc::Rc;

use crate::graph::{
    dispose_derived_pair, dispose_signal_cell, ComputationKey, ScopeKey, SignalCell, SignalKey,
};
use crate::runtime::{assert_main_thread, record_widget_read, runtime_is_alive, with_runtime};
use crate::scope::current_or_default_scope_key;

/// Opaque, stable identifier for a [`Signal`] in the runtime registry.
///
/// Two `Signal<T>` handles that point at the SAME underlying signal cell
/// return equal `SignalId`s (e.g. a handle and its [`Signal::clone`] — a
/// clone co-owns the same cell). Two `Signal<T>` handles allocated by
/// separate `Signal::new` calls return DIFFERENT `SignalId`s, even if the
/// type and value match.
///
/// `SignalId` is intentionally OPAQUE — its only operations are
/// `Clone` / `Copy` / `PartialEq` / `Eq` / `Hash` / `Debug`. User code
/// cannot construct one from a raw integer, walk its internals, or
/// reconstruct a `Signal<T>` from it. The slotmap-key field is
/// `pub(crate)` so the slotmap-key surface stays internal to this
/// crate; only the opaque newtype is public.
///
/// # Identity vs equality
///
/// `SignalId` answers "is this the same SIGNAL CELL?" — a structural
/// identity question — NOT "do these two signals carry equal values?".
/// Two distinct `Signal<i32>::new(0)` handles compare `!=` on their
/// `SignalId`s even though both carry the value `0`. Reading the value
/// uses [`Signal::peek`] / [`Signal::get`].
///
/// # Why it is public
///
/// - The widget runtime's slotmap drop-handler walks the widget-side
///   index and reports each edge's signal as a `SignalId`.
/// - The public [`Signal::id`] accessor below exposes it so a caller can
///   check signal identity directly.
///   Hot reload relies on this: `theme_from_path`
///   returns a signal whose `.set()` is called on
///   every reload — NOT a fresh `Signal::new` per reload. The seam test
///   `seam_hot_reload_signal_scope_preserved.rs` asserts the
///   round-tripped `SignalId` is bit-equal across reloads; without a
///   public accessor the test would have to inspect a side-channel
///   (subscriber count, value sequence) that is strictly weaker
///   evidence than a literal identity check.
///
/// Only the existing `Hash`/`Eq`/`Debug` derivations are reachable
/// externally — the field stays `pub(crate)` and there are no public
/// constructors.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SignalId(pub(crate) SignalKey);

impl SignalId {
    /// The stable `u64` this identity encodes to — the SAME value the trace
    /// stream carries in `signal::set`'s `signal` field. Canonical cross-event
    /// join key. Opaque: it cannot reconstruct a `Signal<T>` handle.
    pub fn as_u64(self) -> u64 {
        signal_key_to_u64(self.0)
    }
}

/// Reactive OWNING handle (V2 token model). A `Signal<T>` is a shared owner
/// of its backing cell: `clone` co-owns, and when the LAST handle drops the
/// cell is reclaimed (queued on the graveyard, drained at the end of the next
/// [`crate::SignalRuntime::flush`]). The ownership rule is one sentence:
/// **hold a handle while you care; the cell dies when nobody does.**
///
/// # Thread affinity
///
/// `Signal<T>` is `!Send` (and `!Sync`) — both the internal `Rc` token and
/// the `PhantomData<*const T>` marker enforce that statically. Every
/// public method also asserts at runtime in debug builds that
/// it runs on the same thread that first touched the
/// [`crate::SignalRuntime`]. Cross-thread state is handled by the
/// channel-poll pattern — see the [`crate::effect()`] rustdoc.
///
/// # Clone
///
/// This example is marked `no_run`: the reactive runtime belongs to the first
/// thread that touches it, and rustdoc runs each doctest on a worker thread of
/// one shared binary, so the example is compiled here but not run.
///
/// ```no_run
/// use openapp_signals::{Signal, SignalScope};
///
/// let scope = SignalScope::new();
/// scope.run(|| {
///     let count = Signal::new(0_i32);
///     // Clone shares the SAME cell (no `T: Clone` bound): a closure that
///     // writes the signal captures its own clone of the handle.
///     let cb = {
///         let count = count.clone();
///         move |_: ()| count.update(|c| *c += 1)
///     };
///     cb(());
///     // A write is visible to reads at once; derived signals and effects
///     // catch up at the app's next frame.
///     assert_eq!(count.peek(), 1);
/// });
/// ```
///
/// # `!Send`
///
/// ```compile_fail
/// use openapp_signals::Signal;
/// fn assert_send<T: Send>() {}
/// assert_send::<Signal<i32>>();   // must NOT compile
/// ```
///
/// # Ownership (V2 token model — "scoped or owned" collapsed to "owned")
///
/// The v1 doctrine table (five lifetime rows, a litmus test, three
/// app-lifetime recipes) is retired: cells no longer have a chosen owner,
/// because **the handles ARE the owner**. Consequences:
///
/// - **No leak-by-losing-track.** A cell nobody holds a handle to is
///   reclaimed on the next flush. There is no immortal default; v1's
///   `new_process_global` / `DisposableSignal` / `SharedDisposableSignal`
///   are deleted.
/// - **No read-after-reclaim.** Holding a handle IS proof the cell is alive;
///   v1's dropped-scope panic class is unrepresentable through this API.
/// - **Scopes own EFFECTS, not cells and not deriveds.**
///   [`SignalScope`](crate::SignalScope) sweeps the effects registered in it;
///   signal cells ride their handles' lifetimes exclusively. A
///   [`derived`](crate::derived) is a *unit* — output cell **plus** recompute —
///   and this handle owns BOTH halves, so a `derived` lives exactly as long as
///   its last handle and is **not** swept by the scope that minted it. That
///   asymmetry is deliberate: an effect has no mandatory handle-side owner
///   (`EffectHandle` is an early-dispose option the guard-less `effect` never returns),
///   whereas tearing a derived's two halves apart would leave a readable,
///   permanently-frozen signal — reads succeeding, `has_pending()` false, no
///   diagnostic.
/// - **App-lifetime = held handle.** Store the handle in app state (or any
///   long-lived owner). Registries that must NOT extend cell lifetimes hold
///   [`WeakSignal`] instead.
/// - **Payloads are data** (`T: Send` on [`Signal::new`]) — a payload
///   provably cannot own a handle, so reference cycles *through values* are a
///   compile error. The deliberate exception is
///   [`Signal::new_shared_payload`], the one greppable spelling that can
///   construct a **payload-carried** cycle. That scoping is load-bearing, not
///   hedging: a computation CLOSURE is an owner too, and it is not covered —
///   see "Reference cycles" immediately below.
///
/// ## Reference cycles — the two shapes, and why neither is prevented
///
/// V2's only reclaim path is "the last handle dropped", so any `Rc` cycle
/// that holds a cell's strong count above zero forever defeats it. Two
/// constructions reach that state. The crate makes the first greppable and
/// the second a documented discipline; neither is made impossible.
///
/// 1. **Payload-carried.** A cell whose VALUE transitively owns a handle to
///    that same cell. `T: Send` on [`Signal::new`] rules this out at compile
///    time on the default path, and [`Signal::new_shared_payload`] is the
///    single audited spelling that admits it. Pinned by
///    `tests/v2_ownership_witnesses.rs::w5_self_cycle_through_escape_hatch_never_reclaims_documented_limitation`.
/// 2. **Closure-carried.** [`crate::derived`] / [`crate::effect`] take
///    `impl Fn + 'static` with **no `Send` bound** — deliberately, since a
///    body must be able to capture handles — so a plain `Rc<RefCell<..>>`
///    captured by a `derived`'s closure and holding that same `derived`'s own
///    handle closes the loop with no escape hatch, no `mem::forget` and no
///    guard given up anywhere in sight. The output cell and its recompute are
///    then unreachable *and* immortal, and the recompute keeps firing on
///    every upstream write. Pinned by
///    `tests/adv_break_v2.rs::g2_derived_closure_owning_its_own_handle_is_an_immortal_cycle`.
///
/// Shape 2 is the generic `Rc`-cycle hazard every `Rc` graph in Rust carries;
/// a bound that forbade it would forbid capturing shared state in a reactive
/// body at all. The discipline is the same one `Rc` has always demanded: a
/// computation closure must not co-own a handle to its own output — reach the
/// cell through a [`WeakReadSignal`](crate::WeakReadSignal) if a body
/// genuinely needs to. Both shapes are visible to the diagnostics below, and
/// in exactly the same way: the cell's live count never returns to zero, so
/// `LeakCheck::around` fails on the non-flat cell/computation counts and — for
/// a default-scope mint, which is all the sentinel records — a repeated
/// occurrence climbs its per-site table.
///
/// ## Leak diagnostics
///
/// `LeakCheck` (the `__test-support`-gated
/// `crate::leak_check::LeakCheck::around(|| { .. })` harness) asserts a
/// closure leaves the cell / computation / scope counts flat — a lingering
/// handle (a clone held by something longer-lived than intended, the one
/// residual liveness hazard of this model) fails it. The debug-build
/// **leak-sentinel** records mint sites (`#[track_caller]`) for growth-by-site
/// reporting. Neither has any release-build cost.
///
/// ## `effect` vs `root_effect`
///
/// Effects remain scope-owned by default. A per-work-item state-flush bridge
/// (the shape of `openapp_widget`'s `persist_signal` and `debounce`) must use
/// [`crate::effect`] — swept with the scope it was registered in — NOT
/// [`crate::root_effect`]. Homing such a bridge in the never-disposed root
/// scope leaks one immortal effect per call. Reach for `root_effect` only
/// for a genuinely app-global effect that has a named owner. (An effect
/// closure's captured handles keep its dep cells alive for the effect's own
/// lifetime — dispose the effect, or its scope, to release them. The same is
/// true of a derived's recompute closure, which is what lets a derived keep
/// working after the scope it was minted in is gone.)
pub struct Signal<T: 'static> {
    /// Shared ownership of the backing cell (V2 token model). The `Rc` strong
    /// count IS the cell's lifetime: `clone` co-owns, and the LAST handle's
    /// drop queues the cell for reclaim (see [`SignalToken`]). `Rc` also makes
    /// `Signal<T>` unconditionally `!Send + !Sync` — the main-thread
    /// pin — without an `unsafe` negative impl; the `PhantomData<*const T>`
    /// marker below keeps that guarantee independent of the token field.
    pub(crate) token: Rc<SignalToken>,
    /// Owning-scope key AT MINT TIME — diagnostic provenance only (trace
    /// attribution, panic-message classification). The cell's lifetime is the
    /// token's, never the scope's.
    pub(crate) scope: ScopeKey,
    pub(crate) _marker: PhantomData<*const T>,
}

/// Cloning SHARES the cell — it bumps the token's `Rc` count and never copies
/// the value, so there is no `T: Clone` bound. This replaces v1's `Copy`: a
/// handle now PARTICIPATES in the cell's lifetime, which is what makes both
/// v1 failure classes unrepresentable (a lost handle reclaims instead of
/// leaking; a held handle proves the cell is alive instead of dangling).
impl<T: 'static> Clone for Signal<T> {
    fn clone(&self) -> Self {
        Signal {
            token: Rc::clone(&self.token),
            scope: self.scope,
            _marker: PhantomData,
        }
    }
}

impl<T: 'static> Signal<T> {
    /// Slotmap key of the backing cell (crate-internal shorthand; the field
    /// moved behind the owning token in V2).
    #[inline]
    pub(crate) fn key(&self) -> SignalKey {
        self.token.key
    }
}

thread_local! {
    /// Deferred-reclaim queue (the "graveyard"). [`SignalToken`]'s `Drop`
    /// pushes its key here — a plain TLS vec push that touches NO graph or
    /// runtime state — and [`drain_graveyard`] disposes the queued cells at a
    /// single well-defined point (the end of every
    /// [`crate::SignalRuntime::flush`]). This is what makes last-handle drop
    /// safe to run ANYWHERE, including inside a live graph borrow (payload
    /// overwrites, scope-teardown stashes): the drop itself cannot re-enter
    /// the graph, by construction.
    static GRAVEYARD: RefCell<Vec<Grave>> = const { RefCell::new(Vec::new()) };
}

/// One queued reclaim: the cell whose last handle dropped, plus — for a
/// [`crate::derived`] OUTPUT cell — the computation that PRODUCES it.
///
/// The producer back-link is what makes a derived's lifetime whole. A derived
/// is a PAIR (output cell + recompute computation) but only the cell has an
/// owning handle; the computation is registered against a scope, and the
/// default scope is never disposed. Reclaiming the cell alone therefore left
/// the computation running user code on every source write forever (writing
/// through a missing key, which `write_derived_memoized` silently skips) and
/// pinning the handles its closure captured — the exact leak-by-losing-track
/// class V2 retires. Carrying the key here lets the drain dispose BOTH halves
/// at the same well-defined point — and, since W4-WD-3, ATOMICALLY: both
/// slotmap entries are removed under one graph borrow before either stash is
/// dropped, so the payload's `Drop` (arbitrary user code, and free to pump a
/// `flush()`) can never catch the pair half-retired with a live recompute
/// pointing at a dead output cell. See [`crate::graph::dispose_derived_pair`].
#[derive(Clone, Copy)]
struct Grave {
    key: SignalKey,
    producer: Option<ComputationKey>,
}

/// Sole owner of one signal cell. Every [`Signal<T>`] handle shares it via
/// `Rc`; when the LAST handle drops, this token's `Drop` queues the cell for
/// reclaim on the [`GRAVEYARD`]. Between that push and the next drain the cell
/// is still present in the slotmap — a window NO user code can observe (reading
/// requires a handle, and the last one just dropped); only internal key-based
/// paths (flush, widget-dirty propagation) can touch it, and for those a
/// briefly-live cell is strictly safer than a missing key.
#[must_use = "Dropping the final signal token retires its derived producer; retain the owning signal for its lifetime"]
pub(crate) struct SignalToken {
    pub(crate) key: SignalKey,
    /// `Some` only for a `derived()` output cell: the recompute computation
    /// this cell is the output of. Reclaiming the cell disposes it too — see
    /// [`Grave`]. `None` for every ordinary signal.
    pub(crate) producer: Option<ComputationKey>,
}

impl Drop for SignalToken {
    #[cfg_attr(debug_assertions, inline(never))]
    fn drop(&mut self) {
        // TLS push ONLY — no graph access, no runtime access, nothing that can
        // re-enter a borrow. `try_with` guards thread teardown: at process
        // exit the TLS vec may already be destroyed, and the runtime is gone
        // with it, so dropping the key on the floor is correct there.
        let _ = GRAVEYARD.try_with(|g| {
            g.borrow_mut().push(Grave {
                key: self.key,
                producer: self.producer,
            })
        });
        // C-10 leak sentinel, reclaim half: this is the LAST owning handle, so
        // the cell stops counting as live at THIS instant — not at the later
        // drain. Tying the decrement to the token (rather than to
        // `dispose_signal_cell`) keeps it exactly 1:1 with the mint-side record
        // and keeps the count honest for a program that churns handles without
        // pumping a flush. Like the push above it is TLS-only, so it inherits
        // the "safe inside a live graph borrow" property this Drop is built on.
        // Debug-only; compiled out in release.
        #[cfg(debug_assertions)]
        crate::leak_sentinel::note_signal_reclaimed(self.key);
    }
}

/// Drain the graveyard: dispose every cell whose last handle dropped since the
/// previous drain. Loops until quiescent — disposing a cell drops its payload
/// AFTER the graph borrow releases, and that payload drop may itself release
/// the last handle to OTHER cells (a cascade), which lands in the next batch.
/// Called at the end of every [`crate::SignalRuntime::flush`]; tests call
/// [`crate::SignalRuntime::drain_graveyard`] directly for determinism.
///
/// **Unwind safety.** A disposed cell's payload `Drop` is arbitrary user code
/// and may panic. The in-flight batch has already been `mem::take`n OUT of the
/// [`GRAVEYARD`], and its keys' owning tokens are gone — so if the batch `Vec`
/// simply died with the unwinding frame, every key behind the panicking one
/// would be stranded FOREVER (nothing left in the world can re-queue them, and
/// their payloads' `Drop` impls would never run). [`BatchGuard`] therefore owns
/// the batch and re-queues its undisposed tail on unwind.
/// How many CONSECUTIVE reclaim rounds may fail to shrink the signal arena
/// before [`drain_graveyard`] defers the rest and reports.
///
/// # Why the meter counts NO-PROGRESS rounds and not rounds
///
/// A flat round cap is the obvious shape and it is wrong here, because it
/// cannot tell a runaway from a legitimately deep cascade. Both run many
/// rounds; only one of them is going anywhere.
///
/// * A **deep chain** — `adv_break_v2_wave2.rs::g8` builds twenty thousand
///   links, each cell's payload owning the next handle — disposes exactly one
///   cell per round and queues the next. The arena shrinks by one every round,
///   monotonically, and the whole cascade is finite. A flat cap would strand
///   the tail of it, which is precisely the "reclaims iteratively via the
///   graveyard" contract that pin exists to hold.
/// * A **self-renewing payload** — a `Drop` that mints and releases a
///   `Signal` — disposes one cell and mints one, so the arena is the SAME size
///   at the end of every round. It never terminates, and it never makes
///   progress. That is the discriminator, and it is exact.
///
/// So a round that strictly reduces the live-cell count resets the meter, and
/// only a run of rounds that reclaim nothing net trips it. The budget is small
/// on purpose (a genuine cascade never strikes even once), and it tolerates a
/// short run of no-op rounds — a re-queued already-disposed grave, or a payload
/// that mints one retained cell as it dies.
pub(crate) const GRAVEYARD_DRAIN_NO_PROGRESS_BUDGET: usize = 64;

/// Is the reclaim queue non-empty? Read by
/// [`crate::SignalRuntime::has_pending`] so a queued reclaim registers on the
/// framework's pending-work channel (W4-WD-2).
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn graveyard_is_nonempty() -> bool {
    GRAVEYARD
        .try_with(|g| !g.borrow().is_empty())
        .unwrap_or(false)
}

/// Dispose every cell queued on the reclaim graveyard, and keep going until
/// the queue is empty — a `Drop` running here may enqueue more.
///
/// Bounded: after [`GRAVEYARD_DRAIN_NO_PROGRESS_BUDGET`] consecutive rounds
/// that make no net progress against the live-cell count, the remaining graves
/// are DEFERRED — re-queued, reported through `log::error!`, and left visible
/// to [`crate::SignalRuntime::has_pending`] so the next drain resumes here. A
/// `Drop` that mints and releases signals forever therefore degrades into a
/// reported stall rather than a wedged thread (W4-WD-1/W4-WD-2).
///
/// A no-op once the thread's runtime is gone: at that point there is no arena
/// to remove anything from.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn drain_graveyard() {
    if !runtime_is_alive() {
        return;
    }
    let mut stalled = 0usize;
    let live_cells = || with_runtime(|rt| rt.graph().borrow().signals.len());
    loop {
        let batch: Vec<Grave> = GRAVEYARD.with(|g| std::mem::take(&mut *g.borrow_mut()));
        if batch.is_empty() {
            return;
        }
        // **W4-WD-1 — the reclaim loop is METERED.** Each round runs arbitrary
        // user payload `Drop` code outside the graph borrow, and any `Drop`
        // that mints and releases a `Signal` — an analytics ping, a farewell
        // animation, a teardown that rebuilds a scratch cell — re-queues a
        // grave as fast as this loop empties one. Unmetered, that wedged the
        // UI thread mid-`flush()` forever: no repaint, no input, no panic, no
        // log, where the identical mistake made from a derived/effect body
        // produces "cycle detected at computation …" and keeps the app alive.
        //
        // The bail is DEFERRING, not dropping. Every un-disposed grave stays
        // on the `GRAVEYARD`, and `SignalRuntime::has_pending()` now reports a
        // non-empty graveyard (W4-WD-2), so the host schedules another frame
        // and the next drain continues from here. A legitimately deep teardown
        // cascade therefore still completes — across frames, at
        // `GRAVEYARD_DRAIN_ROUND_BUDGET` rounds each — and only a genuinely
        // self-renewing one keeps being reported. That is the opposite of the
        // flush's round-budget bail, which force-quiesces by DROPPING the work
        // it could not reach; here the work is cells whose payloads must still
        // run their `Drop`, so losing them would trade a hang for a leak.
        //
        // It is `log::error!` in BOTH profiles rather than a debug `panic!`
        // (the cycle report's shape) because, unlike a cycle, a deep cascade is
        // not by itself a programming error — panicking a debug build over a
        // legitimate 2000-deep teardown would be the worse failure.
        if stalled >= GRAVEYARD_DRAIN_NO_PROGRESS_BUDGET {
            let deferred = batch.len() + GRAVEYARD.with(|g| g.borrow().len());
            GRAVEYARD.with(|g| {
                let mut g = g.borrow_mut();
                let tail = std::mem::take(&mut *g);
                *g = batch;
                g.extend(tail);
            });
            log::error!(
                "openapp-signals: graveyard drain made no net progress for \
                 {GRAVEYARD_DRAIN_NO_PROGRESS_BUDGET} consecutive rounds with \
                 {deferred} cell(s) still queued — a payload `Drop` is minting \
                 and releasing signals as fast as the reclaim loop empties them \
                 (per ARCH §4.3 runaway handling). The remaining cells are \
                 DEFERRED, not dropped: `has_pending()` stays true and the next \
                 flush resumes here. Find the `Drop` impl that allocates a \
                 `Signal`."
            );
            return;
        }
        let before = live_cells();
        let graph = with_runtime(|rt| rt.graph_handle());
        let mut guard = BatchGuard { batch, cursor: 0 };
        while let Some(grave) = guard.batch.get(guard.cursor).copied() {
            // The scope arg is diagnostic-only in `dispose_signal_cell` and
            // unused for the reclaim itself; the null key is fine here.
            //
            // `cursor` is NOT advanced past `grave` until the dispose returns:
            // the payload drop and the CLOSURE drop are each arbitrary user
            // code that can panic, so the in-flight entry must stay inside the
            // guard's re-queue range until it is fully retired. A re-queued
            // already-disposed entry is a safe no-op — `g.signals.remove(key)`
            // / `g.computations.remove(comp)` yield `None` and every scrub step
            // is a retain over a key nothing references any more.
            match grave.producer {
                // A derived is a PAIR: this cell is the OUTPUT of `comp`, and
                // the handle we just buried was the pair's only owner. Left
                // alive, `comp` would keep re-running the user's closure on
                // every source write (writing into a key that no longer
                // resolves — `write_derived_memoized`'s missing-cell skip
                // makes that invisible rather than harmless) and would keep
                // its captured dep handles alive forever when it is registered
                // under the never-disposed default scope.
                //
                // **W4-WD-3 — retired ATOMICALLY.** Both slotmap entries are
                // removed under ONE borrow before either stash is dropped, so
                // no user code — not the payload's `Drop`, not a `flush()` it
                // pumps — can ever observe the half-disposed pair (dead output
                // cell, live recompute) and run the recompute against it. See
                // `graph::dispose_derived_pair`. A `comp` already disposed by
                // its owning scope's teardown is a no-op remove, and slotmap
                // key versioning means a recycled slot can never be mistaken
                // for it.
                Some(comp) => dispose_derived_pair(&graph, grave.key, comp),
                None => dispose_signal_cell(&graph, grave.key, ScopeKey::default()),
            }
            guard.cursor += 1;
        }
        // Progress = the live-cell arena is strictly smaller than when this
        // round started. A deep cascade shrinks it by at least one every round
        // and never strikes; a self-renewing payload leaves it exactly where it
        // was and strikes every time. See
        // `GRAVEYARD_DRAIN_NO_PROGRESS_BUDGET`.
        if live_cells() < before {
            stalled = 0;
        } else {
            stalled += 1;
        }
    }
}

/// Owns the in-flight [`drain_graveyard`] batch so a panicking payload `Drop`
/// cannot strand the keys behind it. On unwind the undisposed tail (the
/// in-flight key included — see `drain_graveyard`) goes back on the
/// [`GRAVEYARD`], AHEAD of anything the unwinding drop cascade queued, so the
/// FIFO "queued earlier disposes earlier" order survives the panic. On the
/// normal path `cursor == batch.len()` and this drop is a no-op.
struct BatchGuard {
    batch: Vec<Grave>,
    cursor: usize,
}

impl Drop for BatchGuard {
    #[cfg_attr(debug_assertions, inline(never))]
    fn drop(&mut self) {
        let rest = match self.batch.get(self.cursor..) {
            Some([]) | None => return,
            Some(rest) => rest,
        };
        // `try_with` guards thread teardown, mirroring `SignalToken::drop`: at
        // process exit the TLS vec may already be gone, and with it the runtime
        // that would consume these keys.
        let _ = GRAVEYARD.try_with(|g| {
            g.borrow_mut().splice(0..0, rest.iter().copied());
        });
    }
}

impl<T: 'static> Signal<T> {
    /// Construct a fresh `Signal<T>` with `initial` as its starting value.
    ///
    /// **Scope resolution:**
    ///
    /// 1. If an explicit [`SignalScope`](crate::SignalScope) is active
    ///    (entered via [`SignalScope::run`](crate::SignalScope::run)),
    ///    the new signal is owned by that scope.
    /// 2. Otherwise, the new signal is owned by the **thread-local
    ///    default scope** — a single `SignalScope` lazily allocated on
    ///    first use and reused for every subsequent default-scope
    ///    `Signal::new` on the same thread. The default scope's
    ///    lifetime is the thread's lifetime (process-end on the main
    ///    thread); it is never disposed.
    ///
    /// There is no debug-build panic on "no active scope": the auto-scope
    /// guarantees a valid owning scope is
    /// always available. Existing scope-aware callers
    /// (`SignalScope::run(|| Signal::new(...))`) keep the explicit
    /// branch and continue to benefit from deterministic
    /// scope-drop disposal.
    ///
    /// **V2:** the cell's lifetime is the HANDLE's, not the scope's — the
    /// resolved scope is recorded for diagnostics/trace provenance only. The
    /// `T: Send` bound is the cycle-proof payload rule: every handle type in
    /// this crate is `!Send`, so a `Send` payload provably cannot own one —
    /// reference cycles through signal values are rejected at compile time.
    /// Payloads are DATA; reactive structure lives in the graph, never in
    /// values. For the rare deliberate shared-structure payload, see
    /// [`Signal::new_shared_payload`].
    ///
    /// ```compile_fail
    /// use openapp_signals::Signal;
    /// // A handle-bearing payload cannot form: Signal<T> is !Send, so the
    /// // T: Send bound rejects signal-in-signal at the call site. This is
    /// // the compile-time face of the no-payload-cycles rule.
    /// let inner = Signal::new(0_i32);
    /// let outer = Signal::new(Some(inner));
    /// ```
    #[track_caller]
    pub fn new(initial: T) -> Self
    where
        T: Send,
    {
        assert_main_thread();
        // Resolve the provenance scope once, **outside** any graph borrow,
        // because the default-scope allocation itself takes a
        // `borrow_mut` on the graph and would conflict.
        let scope = current_or_default_scope_key();
        let signal = Self::new_in_scope(initial, scope);
        // C-10 leak sentinel: record the mint site AGAINST THIS CELL'S KEY. A
        // default-scope mint is no longer immortal — the handle owns the cell —
        // so the sentinel's count is only truthful if the reclaim side can find
        // this site again; `SignalToken::drop` does exactly that via the key.
        // Debug-only; compiled out in release.
        #[cfg(debug_assertions)]
        crate::leak_sentinel::record_signal_mint(
            scope,
            signal.key(),
            ::core::panic::Location::caller(),
        );
        signal
    }

    /// Escape hatch: construct a **source** signal whose payload MAY contain
    /// `!Send` shared structure (`Rc`, other handles) — a value that
    /// transitively owns a handle to its own cell never reaches zero strong
    /// count and is never reclaimed. It is a separate, greppable spelling with
    /// a `#[track_caller]` mint-site record instead of the default, so the
    /// hazard is declared at the call site. Prefer [`Signal::new`] +
    /// ids/[`WeakSignal`] links.
    ///
    /// # It is NOT the only cell-minting path that can build such a payload
    ///
    /// A separate, greppable constructor cannot fence off payloads that can
    /// form a reference cycle:
    /// [`crate::derived_with_eq`] is bounded `T: Clone + 'static` — no `Send`,
    /// no [`crate::MemoEq`], no separate spelling — and allocates its output
    /// cell through the same `allocate_signal_cell`, so a derived's OUTPUT
    /// VALUE may be, and in that witness is, a struct owning a
    /// [`crate::ReadSignal`] to that very cell. Plain [`crate::derived`]
    /// reaches the same place with one hand-written `MemoEq`. The result is a
    /// permanently un-reclaimable derived UNIT — output cell, recompute, and
    /// every signal the closure captured — with no panic and nothing on the
    /// public surface that reports it.
    ///
    /// So an audit of `new_shared_payload` call sites is **exhaustive for
    /// SOURCE cells and for nothing else**. The derived path carries the same
    /// hazard, documented on [`crate::derived`] and [`crate::derived_with_eq`],
    /// whose remedy is the same: hold a [`crate::WeakReadSignal`] in any
    /// payload that must reach its own cell.
    ///
    /// # Scope of the greppability claim (do not read it wider)
    ///
    /// The claim that survives is about **payload-carried** cycles on the
    /// SOURCE path, and about nothing else. A computation CLOSURE owns what it captures just as a
    /// payload does, and [`crate::derived`] / [`crate::effect`] take
    /// `impl Fn + 'static` with no `Send` bound — so an ordinary `Rc` captured
    /// by a `derived`'s body, holding that same `derived`'s own handle, is an
    /// equally immortal cycle built entirely on the default path, with this
    /// function nowhere in the program. Grepping for `new_shared_payload`
    /// therefore bounds the payload shape and says nothing about the closure
    /// shape; both are enumerated in [`Signal`]'s "Reference cycles" section,
    /// and the closure shape is pinned by
    /// `tests/adv_break_v2.rs::g2_derived_closure_owning_its_own_handle_is_an_immortal_cycle`.
    #[track_caller]
    pub fn new_shared_payload(initial: T) -> Self {
        assert_main_thread();
        let scope = current_or_default_scope_key();
        let signal = Self::new_in_scope(initial, scope);
        #[cfg(debug_assertions)]
        crate::leak_sentinel::record_signal_mint(
            scope,
            signal.key(),
            ::core::panic::Location::caller(),
        );
        signal
    }

    /// Downgrade to a non-owning [`WeakSignal`]. The weak handle does not keep
    /// the cell alive; [`WeakSignal::upgrade`] returns `None` once the last
    /// owning handle has dropped. This is the sanctioned spelling for
    /// long-lived registries and for payload-adjacent back-references that
    /// must not extend a cell's lifetime.
    ///
    /// **Upgrading from inside a `derived` / `effect` body subscribes to the
    /// upgraded cell, and losing that dep FREEZES the subscriber.** When the
    /// target's last owning handle drops, the subscriber keeps the last value
    /// it computed, finally: it is not re-run, so the body's `None` branch is
    /// never published and no host wake is owed. That is the defined contract,
    /// not a gap — see [`derived`](crate::derived)'s "A tracked dep that is
    /// RECLAIMED freezes this derived" section for the reasoning and for what
    /// to do when a consumer genuinely must observe that the source went away.
    ///
    /// Like every `Signal<T>` method, main-thread only (lib.rs's "every public
    /// API entry point asserts `ThreadId` equality in debug builds").
    pub fn downgrade(&self) -> WeakSignal<T> {
        assert_main_thread();
        WeakSignal {
            token: Rc::downgrade(&self.token),
            scope: self.scope,
            _marker: PhantomData,
        }
    }

    /// Shared constructor body: insert the signal cell and wrap it in a fresh
    /// owning token. **V2:** the cell is NOT registered in `scope.signals` —
    /// no scope sweeps cells anymore; reclaim is exclusively last-handle-drop
    /// via the graveyard. `scope` is retained on the handle as provenance.
    ///
    /// `#[track_caller]` composes with the public constructors' own
    /// (`Signal::new` / `new_shared_payload`), so [`SignalCell::site`] records
    /// the **user's** mint line — the breadcrumb
    /// [`crate::graph::Graph::dropped_signal_panic`] surfaces after reclaim.
    #[track_caller]
    fn new_in_scope(initial: T, scope: ScopeKey) -> Self {
        // Taken at the top of the `#[track_caller]` body — NOT inside the
        // `with_runtime(|rt| …)` closure, into which `#[track_caller]` does
        // not propagate (the derived.rs:316 discipline).
        let site = ::core::panic::Location::caller();
        let key = with_runtime(|rt| {
            let graph = rt.graph();
            let mut g = graph.borrow_mut();
            g.signals.insert(SignalCell {
                value: Rc::new(initial),
                type_id: TypeId::of::<T>(),
                subscribers: Default::default(),
                producer: None,
                widget_subscribers: Vec::new(),
                dirty: false,
                site,
            })
        });
        Signal {
            // An ordinary signal has no producing computation — nothing but
            // the cell itself is reclaimed when the last handle drops.
            token: Rc::new(SignalToken {
                key,
                producer: None,
            }),
            scope,
            _marker: PhantomData,
        }
    }

    /// Read the current value. Subscribes the active computation
    /// (derived recompute or effect) AND, when called from inside a
    /// widget's `paint()` / `layout()` body, registers a
    /// `(widget_id, signal_id, field_tag)` edge in the bidirectional
    /// widget-subscription index.
    ///
    /// # Two independent tracking paths
    ///
    /// `Signal::get` fires TWO subscription hooks on every read:
    ///
    /// 1. **Computation-side (`Graph::record_read`).**
    ///    If a derived / effect computation is on the tracking stack,
    ///    the signal is added to that computation's dep set. No-op
    ///    otherwise. This is the computation-side reactive dependency tracking.
    /// 2. **Widget-side (`record_widget_read`).** If a widget's
    ///    `paint()` / `layout()` body is currently executing (i.e., the
    ///    widget-tracking stack is non-empty), a
    ///    `(widget_id, signal_id, field_tag)` edge is registered in
    ///    `Graph::widget_to_signals`. No-op otherwise.
    ///
    /// The two paths are independent: a derived computation reading a
    /// signal records only the computation-side edge; a widget body
    /// reading the same signal records only the widget-side edge; a
    /// derived computation invoked from INSIDE a widget body records
    /// both. Boundary tests
    /// `seam_signal_get_outside_widget_body_is_widget_side_noop` (BT-9)
    /// and the existing P1.* derived/effect tests pin each path
    /// independently.
    pub fn get(&self) -> T
    where
        T: Clone,
    {
        assert_main_thread();
        with_runtime(|rt| {
            // CLONE-REENTRANCY (C-1 / P2b): snapshot the payload's `Rc` under
            // the borrow and run the user's `Clone::clone` only AFTER the
            // borrow releases (see the block comment in `Signal::peek`). One
            // non-atomic refcount bump — no allocation, no extra payload
            // clone.
            let payload: Rc<dyn Any> = {
                let graph = rt.graph();
                let mut g = graph.borrow_mut();
                // Fail fast with an ACTIONABLE message (the for_each/dynamic
                // per-item-scope footgun) BEFORE `record_read` — which, under an
                // active tracking computation, would itself index the removed
                // `g.signals[self.key()]` and panic opaquely (graph.rs `record_read`).
                // Always-on (not `debug_assert`): the read already panics in
                // release, so this only upgrades the message. See
                // `Graph::guard_signal_alive`.
                g.guard_signal_alive(self.key(), self.scope, "Signal::get");
                // Subscribe the active computation, if any (derived/effect
                // dep-tracking — pre-P3.6 behavior, unchanged).
                g.record_read(self.key());
                // P3.6: register the widget-side edge if a widget body is
                // currently executing. No-op when the widget-tracking stack
                // is empty (bare `signal.get()` from non-widget contexts).
                record_widget_read(&mut g, self.key());
                let cell = &g.signals[self.key()];
                debug_assert_eq!(
                    cell.type_id,
                    TypeId::of::<T>(),
                    "openapp-signals: Signal type mismatch on get"
                );
                Rc::clone(&cell.value)
            };
            payload
                .downcast_ref::<T>()
                .expect("type-checked above")
                .clone()
        })
    }

    /// Read the current value without subscribing the active
    /// computation. Use when reading a signal for diagnostics or
    /// initial-value seeding inside an effect that should not depend
    /// on it.
    ///
    /// # `T::clone` runs OUTSIDE the graph borrow (C-1 / P2b)
    ///
    /// `Clone::clone` is USER code, and user code is allowed to touch signals.
    /// A `Clone` impl that audits reads (`counter.set(counter.peek() + 1)`),
    /// memoizes into a side signal, or merely `peek`s a configuration signal
    /// used to die on a bare `RefCell already borrowed` because the clone ran
    /// while `peek` still held the graph. It now runs against an `Rc` snapshot
    /// of the payload taken under a short borrow that is released first — the
    /// same C-1 "no user code under the borrow" discipline the payload-`Drop`
    /// stashes in [`Self::set`] / [`Self::update`] /
    /// `graph::dispose_signal_cell` already follow.
    ///
    /// Two consequences worth knowing:
    ///
    /// * The returned value is the payload **as of the read**. If the user
    ///   `Clone` writes this same signal, the write lands on the cell and is
    ///   visible to the *next* read; it does not retroactively change what
    ///   this `peek` returns.
    /// * If the user `Clone` drops the last handle to this signal (and drains
    ///   the graveyard), the snapshot keeps the payload alive for the duration
    ///   of the clone — a read can no longer observe a reclaimed payload.
    ///
    /// # DO NOT `peek` another DERIVED from inside a `derived` body
    ///
    /// This is the one genuinely unsafe use of `peek`, and it is unsafe in a
    /// way that hides.
    ///
    /// Recording no dependency is the whole point of `peek` — and a
    /// dependency edge is exactly what the flush's per-round Kahn ranking
    /// orders computations by. A `derived` that `peek`s another
    /// `derived` therefore gives the scheduler NO edge between them, and the
    /// rank falls back on slotmap slot order. Whether your body observes the
    /// producer's OLD value or its converged one is then decided by the
    /// **allocation history of the computations arena** — which slot each
    /// derived happened to be issued, including slots recycled from
    /// computations that were created and reclaimed earlier in the program.
    ///
    /// Two programs whose reactive graphs are identical, differing only in an
    /// unrelated derived minted and dropped beforehand, compute different
    /// values for the same node. And the wrong one is **cached**: nothing
    /// tracks the producer, so no later flush repairs it. There is no panic,
    /// no diagnostic, and no `has_pending()` signal — the value is simply
    /// wrong, forever, and moving an unrelated line changes it.
    ///
    /// Read the producer with [`Self::get`]. If the point was to avoid
    /// re-running on its changes, the dependency you are trying to suppress is
    /// real and the two values need to be in one derived, or split so the
    /// ordering is expressed rather than implied.
    ///
    /// `peek` remains correct and idiomatic everywhere the ordering question
    /// does not arise: inside an EFFECT body (effects run after the derived
    /// subgraph has settled, so there is nothing left to race), in an event
    /// handler, in a `Clone` impl, and for diagnostics.
    pub fn peek(&self) -> T
    where
        T: Clone,
    {
        assert_main_thread();
        with_runtime(|rt| {
            let payload: Rc<dyn Any> = {
                let graph = rt.graph();
                let g = graph.borrow();
                // Legible use-after-dispose panic instead of slotmap's opaque
                // "invalid SlotMap key used": `peek` is the classic footgun path
                // (a11y publish peeks a per-row signal minted inside a `for_each`
                // view closure). Single lookup — same cost as the bare index.
                let cell = g.signal_cell(self.key(), self.scope, "Signal::peek");
                debug_assert_eq!(
                    cell.type_id,
                    TypeId::of::<T>(),
                    "openapp-signals: Signal type mismatch on peek"
                );
                Rc::clone(&cell.value)
            };
            // Borrow released — NOW the user's `Clone::clone` may safely
            // re-enter the graph.
            payload
                .downcast_ref::<T>()
                .expect("type-checked above")
                .clone()
        })
    }

    /// **Framework-internal liveness probe — is this signal's backing cell still
    /// present (its owning reactive scope not yet torn down)?**
    ///
    /// `#[doc(hidden)]`: this is a plumbing seam for the SINGLE
    /// framework-internal self-scheduling site that must self-heal a
    /// disposed-scope target instead of crashing — the per-frame animation
    /// registry tick (`openapp_widget::animation`). A mid-flight `Animated<T>`
    /// whose owning `for_each`/`dynamic` row was torn down keeps its
    /// deferred-removal zombie (and its registry entry) alive for one frame; the
    /// tick calls `is_alive()` FIRST and, on `false`, skips the write + drops the
    /// entry rather than tripping [`Signal::set`]'s `dropped_signal_panic`.
    ///
    /// This is deliberately NOT a public non-panicking read/write escape hatch:
    /// the `dropped_signal_panic` diagnostic on the public `Signal` API is the
    /// load-bearing catch for genuine per-item-scope misuse and must keep firing.
    /// Do NOT reach for `is_alive()` to paper over a real use-after-dispose in app
    /// code — hoist the signal out of the transient scope instead.
    ///
    /// Like every `Signal<T>` method, main-thread only.
    #[doc(hidden)]
    pub fn is_alive(&self) -> bool {
        assert_main_thread();
        with_runtime(|rt| rt.graph().borrow().signal_is_alive(self.key()))
    }

    /// Write a new value WITHOUT emitting `signal::set`. The shared cell
    /// write + dirty-enqueue + widget-dirty propagation used by both the
    /// value-carrying [`Signal::set`] (the `T: Debug` inherent method) and
    /// the [`SignalSetFallback::set`] fallback. Kept bound-free so the
    /// fallback (non-`Debug` value types) reuses the identical write path.
    ///
    /// # Widget-dirty propagation
    ///
    /// After the cell write + `Graph::enqueue_write`, this calls
    /// `SignalRuntime::propagate_signal_write_to_widget_dirty`, which walks
    /// the signal-side `widget_subscribers` list and appends per-widget
    /// `(widget_id, strongest_tag)` entries to the thread-local
    /// `SignalRuntime::PENDING_WIDGET_DIRTY` queue. The per-window widget
    /// runtime drains this queue at the top of its frame and applies the
    /// dirty bits to its arena. Union-by-strongest
    /// semantics are resolved at propagation time (LayoutAffecting beats
    /// PaintOnly).
    pub(crate) fn set_write(&self, value: T) {
        with_runtime(|rt| {
            // DROP-REENTRANCY (C-1 / P2): the OLD payload is STASHED and dropped
            // only AFTER the `graph.borrow_mut()` below releases. If the payload
            // being overwritten owns graph-reaching state (an owning `Signal`
            // handle, a `SignalScope` or an `EffectHandle` stored in a Signal's
            // value) and this write is the last owner, dropping it in place
            // would re-enter
            // `graph.borrow_mut()` via `dispose_signal_cell` and panic
            // `BorrowMutError`. Same discipline `dispose_signal_cell`
            // (graph.rs) and `SignalScope::drop` already apply.
            let old_payload: Rc<dyn Any>;
            let source_value;
            {
                let graph = rt.graph();
                let mut g = graph.borrow_mut();
                // Legible use-after-dispose panic (the write path) instead of
                // slotmap's opaque index panic. See `Graph::guard_signal_alive`.
                g.guard_signal_alive(self.key(), self.scope, "Signal::set");
                {
                    let cell = &mut g.signals[self.key()];
                    debug_assert_eq!(
                        cell.type_id,
                        TypeId::of::<T>(),
                        "openapp-signals: Signal type mismatch on set"
                    );
                    old_payload = std::mem::replace(&mut cell.value, Rc::new(value));
                }
                g.enqueue_write(self.key());
                source_value = Rc::downgrade(&g.signals[self.key()].value);
            }
            // Borrow released — NOW the old payload's Drop may safely re-enter
            // the graph (e.g. a guard it owned reclaiming its own cell).
            drop(old_payload);
            // P3.7: append per-widget `(widget_id, strongest_tag)`
            // entries to the pending-dirty queue. Runs AFTER the
            // graph borrow above drops so the propagation walk takes
            // a fresh borrow (it reads `widget_subscribers` +
            // `widget_to_signals`). Per-widget union-by-strongest
            // resolution happens inside the propagation helper.
            rt.propagate_signal_write_to_widget_dirty(self.key(), source_value);
        });
    }

    /// Update the current value via a closure. Equivalent in observable
    /// effect to a `peek` + mutate + `set` sequence; the cell write +
    /// dirty enqueue happen in a single atomic step after the closure
    /// returns.
    ///
    /// # `where T: Clone` bound — re-entrancy safety
    ///
    /// **Defer user code.** Holding `graph.borrow_mut()` across the user
    /// closure invocation would make any `Signal<U>` method call from inside `f`
    /// (`.peek()` / `.get()` / `.set()` / `Signal::new(...)`) attempt
    /// a re-entrant borrow on the same `RefCell<Graph>` and panic
    /// with `BorrowError` (`"already mutably borrowed"`) or
    /// `BorrowMutError` (`"already borrowed"`). Instead `update`
    /// clone-reads the current value OUT of the graph borrow, runs the
    /// user closure on the LOCAL `T` outside any graph borrow, then
    /// re-acquires `borrow_mut()` to write back + enqueue the dirty
    /// mark. The user's closure is free to call any signal method —
    /// the framework guarantees zero re-entry against the outer
    /// `update` borrow.
    ///
    /// The `where T: Clone` bound is the cost of the safety. `Signal::peek`
    /// and `Signal::get` require `T: Clone` too, so any signal whose value
    /// can be read already has the bound.
    ///
    /// # Atomicity contract — write-back semantics
    ///
    /// User closure runs OUTSIDE the graph borrow on a CLONED value;
    /// the cell is written back atomically after the closure returns.
    /// If a concurrent `set`/`update` mutates the same cell from
    /// inside the closure (e.g., the user's closure on signal `A`
    /// calls `A.set(99)` mid-flight), the inner write is shadowed
    /// by `update`'s write-back of its local copy — **last write
    /// wins on `update` return**. This is the documented coalescing
    /// shape; user code that wants to observe a self-write during
    /// `update` should use `set` instead.
    ///
    /// **Panic safety — the write-back is the transaction, and it is the
    /// ONLY thing an unwind discards.** If the user closure panics, step 3
    /// never runs: nothing the closure did to its `&mut T` local reaches the
    /// cell, this call enqueues no dirty mark, and the panic propagates to
    /// the caller unchanged.
    /// One thing does escape the unwind by design: the `signal::set` trace
    /// event is emitted *before* the closure runs, following the "set fired →
    /// value changed" chronology, so a panicking `update` leaves an event in
    /// the stream with no value change behind it.
    ///
    /// What that does **not** buy is a rollback to the value the cell held
    /// when `update` was entered. The closure runs outside the graph borrow
    /// precisely so it may call any signal method, so a `set`/`update` it
    /// performed on THIS cell before panicking is its own, already-committed
    /// transaction — with dirty mark enqueued — and the unwind leaves it
    /// standing. The pre-update value survives exactly when the closure
    /// committed no write of its own:
    ///
    /// ```text
    /// s = 1;  s.update(|v| { *v = 99; s.set(7); panic!() });   // ⇒ s == 7
    /// s = 1;  s.update(|v| { *v = 99;           panic!() });   // ⇒ s == 1
    /// ```
    ///
    /// This is the atomicity rule above read in the other direction: the
    /// write-back shadows a nested self-write when it runs, and cannot
    /// shadow one when it does not. Writes the closure made to OTHER cells
    /// are equally unaffected — an `update` has never been a transaction over
    /// anything but its own write-back. Code that needs a panicking closure to
    /// leave the cell untouched must not self-write inside it.
    /// (`tests/adv_break_v2.rs::r7_*` pins all four arms — value, dirty
    /// enqueue and trace event, in both directions; the no-self-write arm
    /// is additionally pinned by
    /// `tests/harden_reentrancy-panic-safety_update_closure_panic_preserves_value.rs`
    /// and `tests/spec_reentrancy-panic_update_rollback_matrix.rs`.)
    ///
    /// **Dirty enqueue is unconditional — on the returning path.** Every
    /// `update` that returns normally enqueues the dirty mark, even when the
    /// closure was a no-op (matches the pre-fix observable). Cell-write-back
    /// is NOT byte-identical-skip — `enqueue_write` always fires + subscribers
    /// re-evaluate on the next flush. An `update` that unwinds enqueues
    /// nothing on its own behalf (a write its closure performed carries its
    /// own enqueue).
    ///
    /// # Widget-dirty propagation
    ///
    /// Same as [`Self::set`] — after the cell mutation + dirty-queue
    /// enqueue, this method invokes
    /// `SignalRuntime::propagate_signal_write_to_widget_dirty`
    /// to append `(widget_id, strongest_tag)` entries to the
    /// thread-local pending queue. The per-window widget runtime
    /// drains this queue at the top of its frame.
    ///
    /// # Regression witness
    ///
    /// The 8-test diagnostic + regression suite at
    /// `crates/openapp-signals/tests/seam_d2_l1_re_entrant_borrow_diagnostic.rs`
    /// pins the post-fix observable for each of the 5 historic panic
    /// patterns (A peek, B get, C `Signal::new`, D set, E effect-driven)
    /// plus 2 boundary witnesses + 1 regression replicating the
    /// `examples/todo/src/lib.rs:555` Clear Completed shape byte-for-byte.
    /// Reverting the clone-read-out pattern in this function flips all
    /// 6 mechanism-witness tests RED.
    #[track_caller]
    pub fn update<F: FnOnce(&mut T)>(&self, f: F)
    where
        // Unchanged from before P4.7.3 — `update` already required `Clone`
        // for the defer-user-code re-entrancy refactor (Class E #28). NO
        // `T: Debug` bound is added: the §15.3 value payload is "Debug *if
        // available*", and `update` does not specialize on `Debug` (it takes
        // a closure `F`, which does not fit the inherent-vs-trait
        // specialization shape `Signal::set` uses). `update` therefore emits
        // the `signal::set` event with the `signal` key + the caller site
        // (so it still appears in the Signal Backtrace, attributed to the
        // application call-site via `#[track_caller]`) but WITHOUT the
        // `prev`/`new` value payload. The witness-bearing value payload is
        // carried by the specialized `Signal::set`.
        T: Clone,
    {
        assert_main_thread();
        if crate::runtime::runtime_is_destroyed() {
            return;
        }
        // P4.7.3: capture the caller (see `Signal::set`) so the mirrored
        // `signal::set` event also attributes to the application call-site,
        // NOT the `signal.rs` macro expansion site.
        let caller = ::core::panic::Location::caller();
        // P1.5.2 / P4.7.3: same `signal::set` event as `Signal::set` — the
        // observable ("a write happened to this signal") is identical and
        // downstream subscribers cannot distinguish set-vs-update from the
        // trace stream alone. Emitted BEFORE the write (chronology "set fired
        // → value changed"). P4.4.5 / F9: `signal` is the §15.3 (Emit points) contract
        // spelling. Gated by the macro's own `is_active()` short-circuit, so
        // the no-subscriber cost stays one atomic load + branch.
        openapp_trace::event_at!(
            caller,
            "signal::set",
            "signal" => signal_key_to_u64(self.key()),
        );
        with_runtime(|rt| {
            // P3.5.13 step 1: clone the current value OUT of an
            // IMMUTABLE graph borrow that drops at end-of-block.
            //
            // CLONE-REENTRANCY (C-1 / P2b): the clone itself is user code, so
            // it runs against an `Rc` snapshot AFTER the borrow releases —
            // same discipline as `Signal::peek`.
            let mut local: T = {
                let payload: Rc<dyn Any> = {
                    let graph = rt.graph();
                    let g = graph.borrow();
                    // Legible use-after-dispose panic on the clone-read, which
                    // runs BEFORE the user closure `f` — so a stale `update` aborts
                    // with the actionable message and never invokes `f`.
                    let cell = g.signal_cell(self.key(), self.scope, "Signal::update");
                    debug_assert_eq!(
                        cell.type_id,
                        TypeId::of::<T>(),
                        "openapp-signals: Signal type mismatch on update"
                    );
                    Rc::clone(&cell.value)
                };
                payload
                    .downcast_ref::<T>()
                    .expect("type-checked above")
                    .clone()
            };
            // P3.5.13 step 2: run the user closure OUTSIDE any graph
            // borrow. The user is now free to call .peek() / .get() /
            // .set() / Signal::new() / etc. on ANY signal without
            // triggering RefCell re-entrancy against this update.
            f(&mut local);
            // P3.5.13 step 3: re-acquire borrow_mut + write back +
            // enqueue dirty. Atomic with respect to any subscriber
            // re-evaluation (those fire on the next flush, not here).
            //
            // DROP-REENTRANCY (C-1 / P2): stash the OLD payload and drop it only
            // after the borrow releases — a guard-holding value overwritten as
            // its last owner must not reclaim its cell while `g` is borrowed.
            // Same discipline as `Signal::set_write`.
            let old_payload: Rc<dyn Any>;
            let source_value;
            {
                let graph = rt.graph();
                let mut g = graph.borrow_mut();
                // Legible use-after-dispose panic on writeback too: the user
                // closure `f` may itself have dropped the owning scope (freeing
                // this cell) between the clone-read above and here.
                g.guard_signal_alive(self.key(), self.scope, "Signal::update");
                let cell = &mut g.signals[self.key()];
                debug_assert_eq!(
                    cell.type_id,
                    TypeId::of::<T>(),
                    "openapp-signals: Signal type mismatch on update writeback"
                );
                old_payload = std::mem::replace(&mut cell.value, Rc::new(local));
                g.enqueue_write(self.key());
                source_value = Rc::downgrade(&g.signals[self.key()].value);
            }
            drop(old_payload);
            // P3.7: append per-widget dirty entries AFTER the
            // borrow_mut drops. Same shape as Signal::set.
            rt.propagate_signal_write_to_widget_dirty(self.key(), source_value);
        });
    }
}

// ─── P4.7.3 — `Signal::set` with the §15.3 `prev`/`new` value payload ──────
//
// ## "Debug if available" via inherent-vs-trait specialization (stable Rust)
//
// §15.3 mandates `signal::set` carry `prev` (Debug *if available*) + `new`
// (Debug). Rendering a value's `Debug` requires `T: fmt::Debug`, but
// `Signal<T>` must stay usable for value types that are NOT `Debug` (e.g.
// `openapp_text::Caret`, `Animated<T: Lerp>`, the generic `T` of
// `RadioGroup`/`SegmentedControl`/`NumberField`/tree `NodeId`). Adding a
// blanket `T: Debug` bound to `set` would break all of those — an API
// regression. Stable Rust cannot conditionally use `Debug` INSIDE a fully
// generic `fn set<T>` (autoref specialization erases at the generic
// boundary), so the branch is moved to the CALL SITE via the classic
// inherent-method-beats-trait-method trick:
//
//   * the INHERENT `Signal::<T: Debug>::set` below wins wherever `T: Debug`
//     is provable at the call site (e.g. `Signal::<i32>::set` in widget
//     bodies / app code) → it emits the real `prev`/`new` value payload;
//   * the [`SignalSetFallback::set`] trait method is selected when `T: Debug`
//     is NOT provable (a non-`Debug` concrete type, OR a generic-`T` call
//     site such as `RadioGroup`'s `self.selected.set(..)`) → it emits the
//     `signal::set` event WITHOUT the value payload (the §15.3 "if
//     available" → not available path), still attributed to the caller.
//
// Both paths share the bound-free [`Signal::set_write`] for the actual cell
// write, so the write semantics are byte-identical. Downstream crates that
// `.set()` a non-`Debug` / generic-`T` signal must have `SignalSetFallback`
// in scope (re-exported from the crate root).

/// The handle's identity, `Signal(<id>)` with the number of
/// [`SignalId::as_u64`]: formatting reads no value and tracks nothing, and
/// needs nothing of `T`. It is what lets a value that carries a handle (an
/// `Option<Signal<T>>`, a struct with a handle field deriving `Debug`) be
/// written with the plain [`Signal::set`].
impl<T: 'static> ::core::fmt::Debug for Signal<T> {
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        write!(f, "Signal({})", SignalId(self.key()).as_u64())
    }
}

impl<T: 'static + ::core::fmt::Debug> Signal<T> {
    /// Write a new value and queue invalidation for the next
    /// [`SignalRuntime::flush`](crate::SignalRuntime::flush) — the
    /// **value-carrying** path (selected when `T: Debug`). Emits a
    /// `signal::set` event carrying the `prev` (value-before) and
    /// `new` (value-after) Debug payload that the DevTools Signal Backtrace
    /// pane renders, attributed to the **application call-site** via
    /// `#[track_caller]`. Subscribers run on the next flush, not
    /// synchronously.
    ///
    /// When `T` is not `Debug` (or the call site is fully generic over
    /// `T`), method resolution falls back to
    /// [`SignalSetFallback::set`], which performs the identical write but
    /// omits the value payload. See the module comment above this impl.
    ///
    /// # What a trace subscriber sees, and when
    ///
    /// The `signal::set` record is dispatched BEFORE the cell write (the
    /// "set fired → value changed" chronology) and with **no graph borrow
    /// held** — both the payload's `Debug::fmt` and `Subscriber::on_trace`
    /// are user code, which must not run under the graph borrow. Two consequences the
    /// caller can rely on:
    ///
    /// * a subscriber reads the PRE-write value of this cell (`prev`), and the
    ///   `prev` it is handed is an `Rc` snapshot, so nothing it does can make
    ///   that reference dangle;
    /// * a subscriber that WRITES this same cell from `on_trace` is
    ///   **shadowed** — its write lands first and this `set`'s write-back
    ///   overwrites it. That is the "last write wins" rule, identical to
    ///   [`Self::update`]'s closure. Writes it makes to OTHER cells stand
    ///   untouched, dirty marks included.
    ///
    /// **Both `set` paths behave identically here**, which is load-bearing:
    /// [`SignalSetFallback::set`] historically took no graph borrow at all
    /// while this one held it across the emit, so whether a payload happened
    /// to derive `Debug` changed the program's re-entrancy behaviour under an
    /// installed subscriber. Pinned by
    /// `tests/fix_w5w1_trace_dispatch_outside_the_graph_borrow.rs` and
    /// `tests/adv_break_v2_wave5_borrow_hoist.rs::g2`.
    #[track_caller]
    pub fn set(&self, value: T) {
        assert_main_thread();
        if crate::runtime::runtime_is_destroyed() {
            return;
        }
        // P4.7.3 (PLAN §8.5 #56): capture the CALLER's source location via
        // `#[track_caller]` + `Location::caller()` so the Signal Backtrace
        // attributes the write to the APPLICATION code that called `.set()`
        // ("who keeps writing this"), NOT the `signal.rs` macro expansion
        // site the plain `event!`'s `file!()`/`line!()` would synthesize.
        let caller = ::core::panic::Location::caller();
        // P1.5.2 / P4.7.3: emit `signal::set` per ARCH §15.2 + §15.3 + PLAN
        // §8.2 #1 / §8.5 #56. Emitted BEFORE the cell write so the chronology
        // reads "set fired → value changed → flush recomputes." `signal`
        // (P4.4.5 / F9 — §15.3 (Emit points)) carries the slotmap key as an opaque
        // `u64`.
        //
        // §15.1 BUDGET (D3): the entire `prev` typed-read + the `prev`/`new`
        // `&dyn fmt::Debug` coercion is guarded behind
        // `openapp_trace::is_active()` (the "capture-only-when-subscribed"
        // fork the INDEX U1 note sanctions), so the no-subscriber cost stays
        // one atomic load + branch (~3ns): NO graph read, NO Debug formatting
        // when no subscriber is installed. The explicit `as &dyn fmt::Debug`
        // coercion is the ONLY route into `FieldValue::Debug` (a concrete
        // `&T` selects the numeric/`Str` `From` impls — field.rs:113).
        if openapp_trace::is_active() {
            // D2: read the PRIOR value typed BEFORE the overwrite so `prev`
            // is the real before-value, not a re-peek that races the write.
            //
            // DEBUG-REENTRANCY (C-1 / P2): `Debug::fmt` is USER code and the
            // emit below formats it. The `&dyn Debug` therefore borrows from
            // an `Rc` SNAPSHOT of the payload rather than from the live cell,
            // so the graph borrow can be — and is — released before the
            // dispatch. A payload whose `Debug` impl peeks a signal (units,
            // locale, a redaction flag) used to kill every `.set()` on that
            // type the moment a trace subscriber was installed, i.e. the
            // failure appeared only under DevTools. Same discipline as the
            // payload `Clone` in `Signal::peek` and the memo `PartialEq` in
            // `write_derived_memoized`.
            with_runtime(|rt| {
                let payload: Rc<dyn Any> = {
                    let graph = rt.graph();
                    let g = graph.borrow();
                    // Legible use-after-dispose panic on the `prev` value read
                    // (trace-active path). `set_write` below re-guards the write.
                    let cell = g.signal_cell(self.key(), self.scope, "Signal::set");
                    debug_assert_eq!(
                        cell.type_id,
                        TypeId::of::<T>(),
                        "openapp-signals: Signal type mismatch on set (prev capture)"
                    );
                    Rc::clone(&cell.value)
                };
                let prev_typed: &T = payload.downcast_ref::<T>().expect("type-checked above");
                openapp_trace::event_at!(
                    caller,
                    "signal::set",
                    "signal" => signal_key_to_u64(self.key()),
                    "prev"   => prev_typed as &dyn ::core::fmt::Debug,
                    "new"    => &value as &dyn ::core::fmt::Debug,
                );
            });
        }
        self.set_write(value);
    }
}

/// Fallback `Signal::set` for value types that are **not** `Debug` (or for
/// fully generic-`T` call sites where `T: Debug` is not provable). Selected
/// by Rust method resolution only when the inherent
/// [`Signal::<T: Debug>::set`] does not apply (an inherent method always
/// beats a trait method when both are applicable). Performs the identical
/// cell write via `Signal::set_write` but emits the `signal::set` event
/// WITHOUT the `prev`/`new` value payload — the "Debug *if available*"
/// → not-available path. Still emits the `signal` key + `#[track_caller]`
/// caller site, so the write appears in the Signal Backtrace pane.
///
/// Must be in scope (it is re-exported from the crate root) at any
/// non-`Debug` / generic-`T` `.set()` call site.
///
/// **Semantically identical to the inherent `set` in every respect except the
/// value payload** — same write, same chronology (record before write), same
/// no-borrow-held dispatch, and the same shadowing of a subscriber write to
/// this cell. `T: Debug`-ness selects how much a trace subscriber is TOLD, and
/// nothing else; see [`Signal::<T: Debug>::set`](Signal::set) for the contract.
///
/// Sealed: [`Signal`] is its one implementor.
pub trait SignalSetFallback<T>: set_fallback_sealed::Sealed {
    /// See the trait docs.
    fn set(&self, value: T);
}

mod set_fallback_sealed {
    /// The seal of [`super::SignalSetFallback`].
    pub trait Sealed {}
    impl<T: 'static> Sealed for super::Signal<T> {}
}

impl<T: 'static> SignalSetFallback<T> for Signal<T> {
    #[track_caller]
    fn set(&self, value: T) {
        assert_main_thread();
        if crate::runtime::runtime_is_destroyed() {
            return;
        }
        let caller = ::core::panic::Location::caller();
        // Emit the `signal::set` event (signal key + caller site) WITHOUT
        // the value payload. Gated by the macro's own `is_active()`
        // short-circuit.
        openapp_trace::event_at!(
            caller,
            "signal::set",
            "signal" => signal_key_to_u64(self.key()),
        );
        self.set_write(value);
    }
}

/// Convert a [`SignalKey`] slotmap key to an opaque `u64` suitable for
/// the `signal_id` trace attribute.
///
/// `SignalKey` is `pub(crate)` opaque; the trace
/// event carries the slotmap key encoded via `slotmap::KeyData::as_ffi`,
/// which returns a stable `u64` round-trippable through `from_ffi`. User
/// code receives the `u64` through the trace stream but cannot
/// reconstruct a `Signal<T>` handle from it (the only constructor that
/// accepts a slotmap key is `pub(crate)`).
pub(crate) fn signal_key_to_u64(key: SignalKey) -> u64 {
    use slotmap::Key;
    key.data().as_ffi()
}

/// Internal: write a value into a derived signal *without* re-enqueueing
/// the dirty bit unless the value compared unequal. Used by the derived
/// recompute path so subscribers don't re-fire when the recomputation
/// produced an identical value (memoization).
///
/// # Widget-dirty propagation
///
/// On a value-changed write, this also invokes
/// [`crate::SignalRuntime::propagate_signal_write_to_widget_dirty`] —
/// derived signals that drive widget reads must propagate dirty bits
/// the same way `Signal::set` does. The memoization fast-path (no
/// value change) bypasses propagation correctly: with no change in
/// the derived's value, no subscribing widget needs to repaint.
///
/// # The memo comparison is TOTAL (finding P1)
///
/// `eq` is the caller-supplied comparison — [`MemoEq::memo_eq`](crate::MemoEq)
/// for [`crate::derived`], an arbitrary closure for
/// [`crate::derived_with_eq`]. It is deliberately NOT `PartialEq::eq`:
/// `PartialEq` does not promise reflexivity and `NaN != NaN`, so a `NaN`-valued
/// derived compared unequal to ITSELF on every recompute and re-notified every
/// subscriber on every no-op upstream write — memoization permanently defeated.
/// [`MemoEq`](crate::MemoEq) is reflexive by contract.
///
/// # `eq` runs OUTSIDE the graph borrow (C-1 / P2)
///
/// `eq` is USER code — a tolerance-aware comparison that reads the configured
/// epsilon from a signal is an entirely ordinary thing to write. It used to run
/// while this function held `graph.borrow_mut()`, so *any* graph access from
/// inside the comparison (even a `peek`) died on a bare `RefCell already
/// mutably borrowed`. The function now runs in three steps, mirroring the
/// clone-out/run-outside/write-back shape [`Signal::update`] uses:
///
/// 1. Under a short borrow, snapshot the old payload's `Rc` (one non-atomic
///    refcount bump — no allocation, no payload clone) and release.
/// 2. Compare OUTSIDE any borrow. The user's `eq` may freely read, write,
///    mint, or drop signals.
/// 3. Re-acquire the borrow and finalize. **The cell is re-validated, not
///    assumed:** the user's `eq` may have dropped the last handle to this
///    derived and drained the graveyard, so a `slotmap` lookup that now
///    misses (a freed *or* recycled-with-a-new-version slot) aborts the
///    write and reports "unchanged", exactly as the pre-existing
///    handle-already-dropped arm did.
///
/// **Write ordering if `eq` writes this same derived's output cell.** The
/// finalize step is the LAST write, so `write_derived_memoized` wins — the
/// same "last write wins" contract [`Signal::update`] documents for a
/// closure that writes its own signal mid-flight. Writing a derived's output
/// from inside its own memo comparison is pathological either way; the
/// contract is stated so the behavior is defined rather than accidental.
pub(crate) fn write_derived_memoized<T>(
    sig: SignalKey,
    new_value: T,
    eq: &dyn Fn(&T, &T) -> bool,
) -> bool
where
    T: Clone + 'static,
{
    with_runtime(|rt| {
        // STEP 1 — snapshot the old payload under a SHORT borrow.
        //
        // V2.1: the handle owns the derived as a UNIT, so cell and
        // computation retire at the same drain — the missing-cell arm is only
        // reachable in the window where the last handle dropped after this
        // recompute was already scheduled in the current round. Skipping is
        // correct: with no owning handle, no reader can exist, and the drain
        // is about to dispose this computation too.
        let old_snapshot: Rc<dyn Any> = {
            let graph = rt.graph();
            let g = graph.borrow();
            let Some(cell) = g.signals.get(sig) else {
                return false;
            };
            debug_assert_eq!(
                cell.type_id,
                TypeId::of::<T>(),
                "openapp-signals: derived signal type mismatch on write"
            );
            Rc::clone(&cell.value)
        };

        // STEP 2 — the memo comparison, with NO borrow held. `eq` is user
        // code (C-1 / P2): it may read, write, mint or drop signals.
        //
        // **W5-MEMO-3 / W6-INTERACT-1 — and it runs UNTRACKED.** A
        // tolerance-aware comparison that reads its epsilon from a signal is
        // an ordinary thing to write, and the C-1 fix above is what made it
        // possible. But the comparison runs INSIDE the derived's own
        // `run_computation` frame, so until this guard every signal `eq`
        // touched was recorded as a DEPENDENCY of the derived. Two harms, and
        // the second is the one nobody had connected:
        //
        // 1. The derived re-ran on writes to a signal its closure never reads.
        //    The dep set stopped describing the closure.
        // 2. `ComputationCell::deps` is exactly what the flush's Kahn ranking
        //    builds its edges from, so a comparison-only read injected a FALSE
        //    producer->consumer edge into the SCHEDULER. A fully acyclic
        //    12-node pipeline whose rows consulted a pipeline aggregate as an
        //    adaptive epsilon was rank-inverted into a re-run loop, reported as
        //    a CYCLE, and left a wrong value behind — with no `Signal::set` in
        //    any closure and not one `effect` in the graph.
        //
        // The comparison is not part of the derived's definition — it is how
        // the runtime decides whether to publish — so it must not be able to
        // rewrite the graph the runtime is scheduling. `UntrackedGuard` is the
        // crate's existing barrier for exactly this ("reads here belong to NO
        // computation"), and it is RAII, so a panicking `eq` cannot strand it.
        //
        // Writes made by `eq` are deliberately NOT suppressed: the guard
        // suspends dependency ATTRIBUTION only. `eq` writing a signal remains
        // the documented "last write wins" pathology described below, not a
        // silent scheduling corruption.
        let unchanged = {
            let graph = rt.graph_handle();
            let _untracked = crate::graph::UntrackedGuard::enter(&graph);
            let old = old_snapshot
                .downcast_ref::<T>()
                .expect("type-checked above");
            eq(old, &new_value)
        };
        // Release the snapshot the instant the comparison is done, so the
        // cell is the payload's sole owner again and step 3's `drop(old_payload)`
        // runs the OLD value's `Drop` at exactly the moment it ran before this
        // refactor — outside the borrow, right after the write-back.
        drop(old_snapshot);
        if unchanged {
            // Memo hit: nothing is written, so nothing is stashed. Both
            // `new_value` and the snapshot drop here — already outside any
            // borrow, so a payload `Drop` that reclaims its own cell is safe.
            return false;
        }

        // STEP 3 — finalize under a re-taken borrow.
        //
        // DROP-REENTRANCY (C-1 / P2): STASH the OLD payload and drop it only
        // AFTER the `graph.borrow_mut()` below releases. If the derived's OLD
        // output value owns graph-reaching state (an owning `Signal` handle, a
        // `SignalScope` or an `EffectHandle` stored inside the payload) and this
        // write is its last owner, dropping it in place would re-enter
        // `graph.borrow_mut()` via `dispose_signal_cell` and panic
        // `BorrowMutError`. Same discipline `Signal::set_write` /
        // `Signal::update` / `dispose_signal_cell` already apply.
        let old_payload: Rc<dyn Any>;
        let source_value;
        {
            let graph = rt.graph();
            let mut g = graph.borrow_mut();
            {
                // RE-VALIDATION: `eq` ran with the borrow released, so the
                // cell may be gone (last handle dropped + graveyard drained
                // from inside the comparison). `SignalKey` is a VERSIONED
                // slotmap key, so this lookup also rejects a slot that was
                // freed and reissued to a different signal — it cannot alias.
                let Some(cell) = g.signals.get_mut(sig) else {
                    return false;
                };
                old_payload = std::mem::replace(&mut cell.value, Rc::new(new_value));
            }
            g.enqueue_write(sig);
            source_value = Rc::downgrade(&g.signals[sig].value);
        }
        // Borrow released — NOW the old payload's Drop may safely re-enter the
        // graph (e.g. a guard it owned reclaiming its own cell).
        drop(old_payload);
        rt.propagate_signal_write_to_widget_dirty(sig, source_value);
        true
    })
}

/// Internal: construct a [`ReadSignal<T>`](crate::ReadSignal) from a raw
/// [`SignalKey`]. Used by [`crate::derived`] to hand the user a handle to the
/// derived's output signal.
///
/// **Read-only by return type (finding N2).** A derived's output cell is
/// written ONLY by its own recompute; a writable handle let user code inject a
/// value that then STUCK (the recompute runs only on a dirty dep) and
/// propagated downstream as if derived. `derived` therefore mints a
/// `ReadSignal<T>` here, never a `Signal<T>` — there is no other constructor
/// that could turn this key back into a writable handle.
///
/// `producer` is the computation this cell is the OUTPUT of. It is what makes
/// the returned handle own the WHOLE derived — cell *and* recompute — so the
/// last-handle drop retires both halves together (see [`Grave`]). Passing
/// `None` here would resurrect the pre-V2.1 zombie-recompute leak: an
/// unreachable computation still executing user code on every source write and
/// pinning its captured deps.
pub(crate) fn read_signal_from_raw<T: 'static>(
    id: SignalKey,
    scope: ScopeKey,
    producer: Option<ComputationKey>,
) -> crate::ReadSignal<T> {
    // V2: minting from a raw key creates THE owning token for that cell. The
    // single caller is `derived()` handing the user its output handle — the
    // returned handle is the output cell's sole owner (the computation writes
    // through the raw key and deliberately does not co-own; see
    // `write_derived_memoized`'s missing-cell skip).
    crate::ReadSignal {
        token: Rc::new(SignalToken { key: id, producer }),
        scope,
        _marker: PhantomData,
    }
}

/// Non-owning observer handle — `Rc::downgrade` of a [`Signal<T>`]'s token.
/// Holds the cell's key without extending its lifetime; [`Self::upgrade`]
/// yields an owning handle only while at least one owning handle survives
/// elsewhere. The sanctioned shape for long-lived registries and cross-links
/// that must not keep cells alive (the v1 leak class this crate's V2 redesign
/// retired).
pub struct WeakSignal<T: 'static> {
    token: std::rc::Weak<SignalToken>,
    scope: ScopeKey,
    _marker: PhantomData<*const T>,
}

impl<T: 'static> Clone for WeakSignal<T> {
    fn clone(&self) -> Self {
        WeakSignal {
            token: self.token.clone(),
            scope: self.scope,
            _marker: PhantomData,
        }
    }
}

impl<T: 'static> WeakSignal<T> {
    /// Attempt to recover an owning handle. `None` once the last owning
    /// [`Signal<T>`] has dropped (the cell is reclaimed or queued for reclaim).
    ///
    /// Main-thread only. The guard is on THIS method and not merely on the
    /// `Signal<T>` it hands back: the `None` path returns without touching any
    /// guarded method at all, so a foreign-thread `upgrade` on a dead handle
    /// would otherwise be entirely unpoliced.
    pub fn upgrade(&self) -> Option<Signal<T>> {
        assert_main_thread();
        self.token.upgrade().map(|token| Signal {
            token,
            scope: self.scope,
            _marker: PhantomData,
        })
    }
}

#[cfg(test)]
impl<T: 'static> Signal<T> {
    /// Crate-private accessor: return the slotmap key of the scope that
    /// owns this signal. Exposed for the unit tests at the
    /// bottom of `runtime.rs` to confirm scope ownership.
    pub(crate) fn scope_key(&self) -> ScopeKey {
        self.scope
    }

    /// Crate-private accessor: return the slotmap key of this signal in
    /// the runtime registry. Used by the Q40 widget-subscription unit
    /// tests (which manually wire `WidgetId` → `SignalKey` edges).
    pub(crate) fn signal_key(&self) -> SignalKey {
        self.key()
    }
}

impl<T: 'static> Signal<T> {
    /// Returns this signal's stable identity as an opaque [`SignalId`].
    ///
    /// Two `Signal<T>` handles that reference the SAME underlying signal
    /// cell (e.g. a handle and its clone, or two reads of
    /// the same returned signal from a producer like
    /// `openapp_style::theme_from_path`) return equal `SignalId`s. Two
    /// handles allocated by separate [`Signal::new`] calls return
    /// distinct `SignalId`s.
    ///
    /// # Why this exists (load-bearing call site)
    ///
    /// **Hot-reload signal-scope preservation.** The
    /// `openapp_style::theme_from_path` contract pins that reloads call
    /// `signal.set(new_theme)` on the SAME signal — they do NOT
    /// allocate a fresh `Signal::new` per reload. Subscribers attached
    /// pre-reload must keep firing post-reload. The corresponding seam
    /// test
    /// (`crates/openapp-style/tests/misc_3/seam_hot_reload_signal_scope_preserved.rs`)
    /// asserts `signal.id() == signal_id_before` after several
    /// reloads — a literal identity check that side-channel evidence
    /// (subscriber count, value sequence) cannot provide as strongly.
    ///
    /// Generally useful any time a consumer needs to assert "I'm
    /// talking to the same signal cell" across producer-side handoffs
    /// (cache invalidation, observability event correlation, etc.).
    ///
    /// # Thread affinity
    ///
    /// Like every public `Signal<T>` method this asserts main-thread
    /// affinity in debug builds. The returned `SignalId` is `Copy +
    /// Send + Sync` (it carries a slotmap-key u64 internally), but
    /// using one to compare against a fresh-from-`Signal::id()` lookup
    /// from a non-main thread is undefined — the signal cell itself
    /// remains main-thread-pinned.
    ///
    /// # Non-allocating
    ///
    /// This is a pure handle-side read — no runtime borrow, no graph
    /// lookup. Cheaper than [`Signal::peek`].
    pub fn id(&self) -> SignalId {
        assert_main_thread();
        SignalId(self.key())
    }

    /// Test-support accessor: return this signal's opaque `u64` key data
    /// (the slotmap key encoded via [`slotmap::KeyData::as_ffi`]).
    ///
    /// This
    /// exists so ship-gate tests can partition `signal::set` trace events
    /// by user-named signal -- e.g. assert "exactly TOTAL_CLICKS
    /// `signal::set` events targeting `count`" rather than the looser
    /// `>= TOTAL_CLICKS` lower bound (which also counts internal Button
    /// cells). The returned `u64` is the same encoding
    /// the trace stream carries (see `signal_key_to_u64`); it is opaque
    /// and cannot reconstruct a `Signal<T>` handle.
    ///
    /// Gated behind `#[cfg(any(test, feature = "__test-support"))]` so it
    /// adds no stable public surface (the `__test-support` exemption).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn id_for_test_support(&self) -> u64 {
        self.id().as_u64()
    }
}

/// Q40 trampoline: insert a fresh signal cell into the registry. Used by
/// [`crate::derived`] to allocate the output cell before the first
/// recomputation runs. Returns the slotmap key of the new cell.
///
/// **Leak-sentinel parity (N3).** A `derived()` output cell is a real,
/// user-owned signal cell — it is the thing the returned handle owns — so it
/// records its mint site with the C-10 sentinel exactly like
/// [`Signal::new`] does. Without this the by-site diagnostic was structurally
/// blind to every default-scope `derived`, i.e. blind to the whole class of
/// derived cells leaked by losing track of their handles. The decrement side
/// needs no counterpart: [`SignalToken::drop`] already calls
/// `note_signal_reclaimed` for *every* cell it buries, `derived` outputs
/// included, so the increment here is 1:1 with it.
///
/// `#[track_caller]` composes with `derived`'s, so the recorded
/// [`Location`](core::panic::Location) is the **user's** `derived(..)` call
/// site — not this line and not `derived`'s body.
#[track_caller]
pub(crate) fn allocate_signal_cell<T: 'static + Clone>(initial: T, scope: ScopeKey) -> SignalKey {
    // V2: no scope registration — the cell's owner is the token that
    // `signal_from_raw` wraps around this key (derived's returned handle).
    // `scope` is provenance for the sentinel's default-scope filter only.
    //
    // The mint site is taken HERE (top of the `#[track_caller]` body, before
    // the closure — the derived.rs:316 discipline) and stored on the cell:
    // `#[track_caller]` composes with `derived`'s, so it names the user's
    // `derived(..)` call, feeding the same post-reclaim breadcrumb as
    // `Signal::new` (see `SignalCell::site`).
    let site = ::core::panic::Location::caller();
    let key = with_runtime(|rt| {
        let graph = rt.graph();
        let mut g = graph.borrow_mut();
        g.signals.insert(SignalCell {
            value: Rc::new(initial),
            type_id: TypeId::of::<T>(),
            subscribers: Default::default(),
            producer: None,
            widget_subscribers: Vec::new(),
            dirty: false,
            site,
        })
    });
    // Recorded AFTER the graph borrow above released: `record_signal_mint`
    // reads `default_scope` through the runtime, so it must not nest.
    // Debug-only; compiled out in release.
    #[cfg(debug_assertions)]
    crate::leak_sentinel::record_signal_mint(scope, key, ::core::panic::Location::caller());
    #[cfg(not(debug_assertions))]
    let _ = scope;
    key
}

impl<T: Clone + PartialEq + 'static> Signal<T> {
    /// Publish `value` only when it differs from the current value.
    ///
    /// Returns whether this call published a write. Equality runs outside graph
    /// borrows. An equal value creates no dirty work and emits no write event.
    /// Existing [`Self::set`] retains its unconditional notification semantics.
    #[track_caller]
    pub fn set_if_changed(&self, value: T) -> bool {
        // Thread-affinity guard as the FIRST executable statement, matching
        // every sibling mutation entry point (`set`/`update`) — ARCH §4.3 /
        // §13.4. `peek()`/`SignalSetFallback::set` below also assert, but the
        // explicit guard keeps the contract robust regardless of the body
        // shape (spec_2 thread-affinity gate).
        assert_main_thread();
        if crate::runtime::runtime_is_destroyed() {
            return false;
        }
        if self.peek() == value {
            return false;
        }
        SignalSetFallback::set(self, value);
        true
    }

    /// Mutate a snapshot and publish only an effective change.
    ///
    /// The closure runs without graph borrows. A panic performs no write-back;
    /// writes the closure itself made to signals remain intact. If the closure
    /// leaves its snapshot unchanged, a nested write to this signal is preserved.
    /// A changed snapshot replaces nested writes, as with [`Self::update`], unless
    /// the current value already equals that snapshot. Returns whether this call
    /// published its own write. Existing `update` semantics are unchanged.
    #[track_caller]
    pub fn update_if_changed(&self, update: impl FnOnce(&mut T)) -> bool {
        // Thread-affinity guard as the FIRST executable statement (see
        // `set_if_changed` — ARCH §4.3 / §13.4, spec_2 thread-affinity gate).
        assert_main_thread();
        if crate::runtime::runtime_is_destroyed() {
            return false;
        }
        let before = self.peek();
        let mut next = before.clone();
        update(&mut next);
        if next == before {
            return false;
        }
        self.set_if_changed(next)
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Mint-site breadcrumb witnesses (support-desk B1 residual).
//
// In-crate (not `tests/`) DELIBERATELY: the panic under test fires only on a
// stale-KEY path — under V2 a live handle keeps its cell alive, so no public
// handle can observe a reclaimed cell. The witness therefore drives the REAL
// production sequence (mint → last-handle drop → graveyard `drain_graveyard`
// → `guard_signal_alive` on the retained key) through the crate-private seam,
// exactly the sequence a widget reverse-edge / computation dep replays live.
// ─────────────────────────────────────────────────────────────────────────
#[cfg(test)]
mod mint_site_breadcrumb_tests {
    use super::*;
    use crate::runtime::tests::on_main;
    use crate::SignalScope;

    /// Reclaim `s`'s cell through the production graveyard path — and tear
    /// down its owning scope, the faithful footgun sequence — then return the
    /// panic message `guard_signal_alive` raises for its (now stale) key.
    fn reclaimed_read_panic_message<T: 'static>(s: Signal<T>, owner: SignalScope) -> String {
        let key = s.key();
        let scope = s.scope;
        drop(s); // last handle → token Drop queues the cell on the graveyard
        drop(owner); // scope teardown → the torn-down diagnostic arm
        drain_graveyard(); // production reclaim (removes the cell + tombstones the site)
        let err = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            with_runtime(|rt| {
                let graph = rt.graph();
                let g = graph.borrow();
                g.guard_signal_alive(key, scope, "Signal::get");
            })
        }))
        .expect_err("guard_signal_alive must panic on a reclaimed key");
        match err.downcast::<String>() {
            Ok(s) => *s,
            Err(err) => err
                .downcast::<&'static str>()
                .map(|s| s.to_string())
                .expect("panic payload is a formatted String or &str"),
        }
    }

    /// THE breadcrumb witness: the torn-down-scope panic names the exact
    /// `Signal::new(...)` mint line — file, line, and column — so the
    /// developer is pointed at the closure-minted signal instead of at a
    /// far-away a11y/paint read. RED before the `SignalCell::site` +
    /// tombstone-ring plumbing (the message ended at the class-level fix
    /// text); GREEN with it.
    #[test]
    fn reclaimed_read_panic_names_the_mint_site() {
        on_main(|| {
            let owner = SignalScope::new();
            let mint_line = line!() + 1; // the `Signal::new` line below
            let s = owner.run(|| Signal::new(7_i32));
            let msg = reclaimed_read_panic_message(s, owner);
            // The pre-existing class-level diagnostic is intact (pinned wording)…
            assert!(
                msg.contains("owning reactive scope was already torn down"),
                "class-level diagnostic lost: {msg}"
            );
            // …and now carries the per-instance mint site.
            let expected_site = format!("{}:{mint_line}:", file!());
            assert!(
                msg.contains("This signal was minted at"),
                "breadcrumb sentence missing: {msg}"
            );
            assert!(
                msg.contains(&expected_site),
                "breadcrumb does not name the mint site {expected_site}: {msg}"
            );
        });
    }

    /// Two victims, two DISTINCT breadcrumbs: the tombstone ring resolves by
    /// key (slotmap-versioned, alias-free), so each stale key names ITS OWN
    /// mint line — never its neighbor's.
    #[test]
    fn breadcrumb_is_per_key_not_last_reclaimed() {
        on_main(|| {
            let owner = SignalScope::new();
            let line_a = line!() + 1;
            let a = owner.run(|| Signal::new(1_i32));
            let line_b = line!() + 1;
            let b = owner.run(|| Signal::new(2_i32));
            let key_a = a.key();
            let scope_a = a.scope;
            // Reclaim BOTH (b last) + tear the scope down, then panic on a's
            // key: a hit must name a's line even though b's tombstone is newer.
            drop(a);
            drop(b);
            drop(owner);
            drain_graveyard();
            let err = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                with_runtime(|rt| {
                    let graph = rt.graph();
                    let g = graph.borrow();
                    g.guard_signal_alive(key_a, scope_a, "Signal::peek");
                })
            }))
            .expect_err("stale key must panic");
            let msg = err
                .downcast::<String>()
                .map(|s| *s)
                .expect("formatted String payload");
            assert!(
                msg.contains(&format!("{}:{line_a}:", file!())),
                "expected a's mint line {line_a}: {msg}"
            );
            assert!(
                !msg.contains(&format!("{}:{line_b}:", file!())),
                "must not name b's mint line {line_b}: {msg}"
            );
        });
    }

    /// Eviction degrades GRACEFULLY: a victim older than
    /// [`crate::graph::RECLAIMED_MINT_SITE_CAP`] reclaims falls back to the
    /// class-level message — present, actionable, and WITHOUT a wrong (or
    /// panicking) site line.
    #[test]
    fn evicted_tombstone_falls_back_to_class_level_message() {
        on_main(|| {
            let owner = SignalScope::new();
            let victim = owner.run(|| Signal::new(0_i32));
            let key = victim.key();
            let scope = victim.scope;
            drop(victim);
            drop(owner);
            drain_graveyard();
            // Push the victim's tombstone out of the bounded ring.
            for i in 0..(crate::graph::RECLAIMED_MINT_SITE_CAP + 8) {
                let filler = Signal::new(i as i64);
                drop(filler);
            }
            drain_graveyard();
            let err = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                with_runtime(|rt| {
                    let graph = rt.graph();
                    let g = graph.borrow();
                    g.guard_signal_alive(key, scope, "Signal::get");
                })
            }))
            .expect_err("stale key must still panic after eviction");
            let msg = err
                .downcast::<String>()
                .map(|s| *s)
                .expect("formatted String payload");
            assert!(
                msg.contains("owning reactive scope was already torn down"),
                "class-level diagnostic lost after eviction: {msg}"
            );
            assert!(
                !msg.contains("This signal was minted at"),
                "evicted key must not fabricate a mint site: {msg}"
            );
        });
    }
}
