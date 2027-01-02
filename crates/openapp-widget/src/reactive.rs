//! The INTERNAL reactive-rebuild seam (reactive subtree swapping). This module
//! realizes the three `openapp-widget` substrate
//! pieces that make the "rebuild phase" real:
//!
//!   1. [`Rebuildable`] — the trait a reactive node (`Dynamic`/`ForEach`)
//!      impls so the Step-5 rebuild drain can find it (via the
//!      [`crate::WidgetInternals::as_rebuildable`] first-class reader) and ask it to
//!      rebuild its subtree on a keying change.
//!   2. [`RebuildCtx`] — the borrow-confined context that is the ONLY place a
//!      rebuild may mutate the arena.
//!
//! The third piece — the per-`Runtime` `reactive_rebuild_queue` field — lives on
//! the `Runtime` struct (runtime.rs), as does the Step-5 `drain_reactive_rebuilds`
//! that constructs a [`RebuildCtx`].
//!
//! INTERNAL / undocumented: these symbols are NOT re-exported
//! from the umbrella prelude — `dynamic`/`for_each` (the public surface)
//! are. They are `pub` only so a future `openapp-widgets`-crate reactive node
//! could impl [`Rebuildable`] (it crosses no foreign-type boundary), but stay
//! prelude-excluded.

use crate::{PaintCtx, Renderable, Runtime, Widget};

// phase5.2 p5-2-4 (Card C): the `Resource` core kicks its fetch off via the
// Card-A `spawn_local` handle and rides the worker→main `main_thread_post`
// marshal pipe — the reference spawners' drive ticks ride the SAME FIFO queue
// `main_thread_post` posts onto, so a `spawn_local` future's awaits resume on
// the main thread at the per-frame `try_drain_main_thread_queue` drain. The
// backing `Signal<Loadable<T, E>>` is `!Send` (main-thread-pinned), so the
// guarded completion write lives INSIDE the `!Send` `spawn_local` future (which
// is polled only on the main thread) rather than in a `Send` `main_thread_post`
// closure that cannot capture it. The crate edge already exists
// (`widget/Cargo.toml:100`, `default-features = false`); this adds ZERO new dep
// edges.
use openapp_async::{spawn_local, CancelHandle, LocalBoxFuture};

use openapp_geo::{Size, WidgetId};
use openapp_signals::{effect, guarded_effect, EffectHandle, ReadSignal, Signal, SignalScope};

// phase5.2 p5-2-4 (Card C): the `Resource` completion writes a fully-generic
// `Signal<Loadable<T, E>>` whose payload is NOT provably `Debug` (the eager
// ctor does not bound `T`/`E: Debug`), so the value-carrying inherent
// `Signal::<T: Debug>::set` does not apply — the generic-`T` fallback trait
// `SignalSetFallback::set` is selected (signal.rs:556) and must be in scope.
use openapp_signals::SignalSetFallback;

// phase6.1 p61-08 (B2b): `persist_signal` marries `Signal` to the on-disk
// `Preferences` KV store (p61-07). The crate edge already exists
// (`widget/Cargo.toml:110` → openapp-platform-services); this adds ZERO new dep
// edge — `openapp-widget` reads services from ABOVE (no `platform → services`
// edge, which is the B3 layering trap, not this card's).
use openapp_platform_services::Preferences;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

/// The INTERNAL reactive-rebuild seam (piece 1). A widget is a
/// reactive node — eligible for the Step-5 `drain_reactive_rebuilds` pass — iff
/// it impls this. `Dynamic`/`ForEach` impl it; everything else does
/// not (and [`crate::WidgetInternals::as_rebuildable`] returns `None` for them by
/// default).
///
/// [`Widget`] supertrait: a reactive node IS-A widget and additionally
/// rebuildable, so the drain can hold it as a `&dyn Widget` and reach the
/// `&dyn Rebuildable` view via [`crate::WidgetInternals::as_rebuildable`] (each node's
/// `Some(self)` override does the `&Self` → `&dyn Rebuildable` coercion — a
/// `&dyn Widget` cannot be language-upcast to this SUBtrait directly).
///
/// INTERNAL/undocumented: not re-exported from the umbrella
/// prelude; `dynamic`/`for_each` are the public surface.
///
/// Framework plumbing, not app API: [`RebuildCtx`] has no public constructor
/// or method, so only this workspace's reactive nodes implement it.
#[doc(hidden)]
pub trait Rebuildable: Widget {
    /// Rebuild this node's subtree on a keying change. `&self` because the node
    /// is interior-mutable (its `child_ids`/`last_key` are `RefCell`/`Cell`);
    /// the ONLY arena-mutation handle is the `&mut RebuildCtx`. See the
    /// [`RebuildCtx`] borrow contract (G1) for the build→flip→teardown statement
    /// sequencing the impl MUST follow.
    fn rebuild(&self, ctx: &mut RebuildCtx);

    /// Install the node-owned keying trigger with the owning window's
    /// `reactive_rebuild_queue` (reactive-swap-prod-fix, Option A).
    ///
    /// Called ONCE at insert — [`crate::WidgetArena::insert_dyn`] reads the
    /// ambient [`crate::reactive_queue::current_reactive_queue`] and, if a queue
    /// is on the stack, discovers this node via the already-first-class
    /// `as_rebuildable()` and calls this. Each impl forwards to the node's
    /// inherent `finalize(queue)` (kept unchanged; idempotent — it drops any
    /// prior trigger before re-installing). This is the ONLY new method anywhere
    /// in the fix, and it lives on the 3-impl `Rebuildable` trait — NOT on
    /// `Widget`, and it is NOT a `__`-prefixed hook.
    fn install_reactive_trigger(&self, queue: Rc<RefCell<Vec<WidgetId>>>);
}

/// The borrow-confined rebuild context — the ONLY
/// place a rebuild may mutate the arena.
///
/// # Construction
///
/// Constructible ONLY inside `Runtime::drain_reactive_rebuilds`. The
/// `rt` field is private to this module and the constructor ([`RebuildCtx::new`])
/// is `pub(crate)`, reachable only from the drain, so a rebuild from
/// `paint`/`layout`/dispatch is a COMPILE-TIME impossibility, not a runtime
/// discipline. The behavioral proof is a `trybuild` compile-fail test.
///
/// # Borrow contract (BINDING on every [`Rebuildable::rebuild`] impl)
///
/// `Runtime::remove_widget` is `&mut self` (runtime.rs ~:8137), **NOT** `&self`.
/// Run the three arena-mutating steps as **SEPARATE statements, never
/// interleaved**:
///
///   1. `let (new_id, _) = ctx.rt.arena_mut().insert_dyn(new_child);`
///      — build + insert the new subtree FIRST; the `&mut WidgetArena`
///      reborrow returned by `arena_mut()` ENDS here (statement boundary).
///   2. atomic flip of `child_ids`
///      `+ ctx.rt.arena_mut().record_parent_links_for(self_id);`
///      — its own statement; the arena reborrow is released after it.
///   3. `ctx.rt.remove_widget(old_id);`
///      — a SEPARATE statement (deferred teardown). Because `remove_widget` is
///      `&mut self`, it reborrows `ctx.rt` mutably for `&mut Runtime`, so it
///      CANNOT share step 1's `arena_mut()` reborrow. Build + insert first,
///      release the arena reborrow, THEN remove.
///
/// Both `arena_mut()` and `remove_widget` reborrow `ctx.rt` mutably; the borrow
/// checker forbids holding both at once. The mechanism is **build + insert first
/// (release the arena reborrow), then a separate `remove_widget` statement** —
/// never `ctx.rt.arena_mut()…` with a `remove_widget` call nested inside the same
/// expression.
#[doc(hidden)]
pub struct RebuildCtx<'a> {
    /// The mutable `Runtime` borrow — the only handle through which a rebuild may
    /// reach the arena (`rt.arena_mut()`) and the deferred-teardown path
    /// (`rt.remove_widget(id)`). Private to this module so the type is opaque:
    /// reactive-node impls reach it through the `pub(crate)` accessor
    /// [`RebuildCtx::rt`] (added below), never the raw field.
    // Read only by `rt()` (dead in a release build with no `Rebuildable` node).
    #[allow(dead_code)]
    rt: &'a mut Runtime,
    /// The drain's same-pass `removed_roots` accumulator. A
    /// reactive node's `rebuild` body records each OLD subtree root it tears down
    /// here (via [`RebuildCtx::note_removed_root`]) so the drain's nested-orphan
    /// descendant-skip (G2) sees it for subsequent queued targets in the SAME
    /// pass. Borrowed from the drain loop's local `Vec` so the record is visible
    /// to the drain immediately after `rebuild` returns.
    // Read only by `note_removed_root()` (dead in a release build, as above).
    #[allow(dead_code)]
    removed_roots: &'a mut Vec<WidgetId>,
}

impl<'a> RebuildCtx<'a> {
    /// Construct the context. `pub(crate)` so ONLY the Step-5 drain can
    /// mint one — the structural confinement that makes a mid-dispatch / in-paint
    /// rebuild a compile-time impossibility.
    ///
    /// `removed_roots` is the drain's same-pass accumulator (step (c)); the node's
    /// `rebuild` body records the OLD roots it tore down into it via
    /// [`Self::note_removed_root`].
    pub(crate) fn new(rt: &'a mut Runtime, removed_roots: &'a mut Vec<WidgetId>) -> Self {
        Self { rt, removed_roots }
    }

    /// The `&mut Runtime` reach-through — the rebuild body's single handle to the
    /// arena (`ctx.rt().arena_mut()`) and the deferred-teardown path
    /// (`ctx.rt().remove_widget(id)`). `pub(crate)`: reachable only from the same
    /// crate's reactive-node impls (`Dynamic`/`ForEach`, and the
    /// test `RebuildProbe`), never from a foreign crate, preserving the
    /// structural confinement.
    ///
    /// # Borrow contract (G1 — BINDING)
    ///
    /// Both `ctx.rt().arena_mut()` (for `insert_dyn`) and `ctx.rt().remove_widget`
    /// reborrow `rt` mutably. Run them as SEPARATE statements — build + `insert_dyn`
    /// FIRST (releasing the `arena_mut()` reborrow at the statement boundary), THEN
    /// a separate `ctx.rt().remove_widget(old)`. Never interleave them inside one
    /// `arena_mut()` expression (`remove_widget` is `&mut self`).
    // Reached only from reactive-node `rebuild` bodies: the p5-3-05 `RebuildProbe`
    // (__test-support) and the p5-3-06/09 `Dynamic`/`ForEach` nodes. In a release
    // build with neither, no widget impls `Rebuildable`, so the drain never calls
    // a `rebuild` that reaches this — hence dead there.
    #[allow(dead_code)]
    pub(crate) fn rt(&mut self) -> &mut Runtime {
        self.rt
    }

    /// Record `old_root` as torn down EARLIER in this Step-5 pass so the drain's
    /// descendant-skip drops any queued INNER reactive node that
    /// is a descendant of `old_root`. A reactive node's `rebuild` body calls this
    /// for each old subtree root it `remove_widget`'s.
    // Dead in a release build with no `Rebuildable` node (see `rt` above).
    #[allow(dead_code)]
    pub(crate) fn note_removed_root(&mut self, old_root: WidgetId) {
        self.removed_roots.push(old_root);
    }
}

// ═════════════════════════════════════════════════════════════════════════════
// phase5.3 p5-3-06 — `Dynamic<K>`: the single-child heterogeneous type-switch
// (`Show` / `match` / the five-state async panel). The FIRST public reactive node.
// ═════════════════════════════════════════════════════════════════════════════

/// A single-child reactive **type-switch** node: it watches a keying signal via
/// `track`, and whenever the projected key `K` CHANGES (`PartialEq`) it tears
/// down its current child subtree and builds a brand-new one from `build`.
///
/// Construct via [`dynamic`] (re-exported from
/// the umbrella prelude); do not name `Dynamic` directly in app code beyond the
/// return type.
///
/// # RESET-on-key-change
///
/// A key change mints brand-new [`WidgetId`]s and a FRESH child
/// [`SignalScope`]; the previous subtree's transient widget state (an unfocused
/// scroll position, an in-progress text edit, hover/pressed pseudo-state) is
/// DISCARDED — the swap is a reset, not a patch. State that must SURVIVE a
/// type-switch lives in a [`Signal`] declared OUTSIDE the `build` closure (so it
/// is owned by an enclosing scope, not the per-build child scope that drops on
/// each swap). An equal-key write is a no-op (the change-guard below): the
/// existing subtree + all its signal state are preserved untouched.
///
/// # The Clone/PartialEq wall — why generic over `K`, not `Box<dyn Any>`
///
/// `Box<dyn Widget>` is neither `Clone` nor `PartialEq`, so `Dynamic` cannot key
/// on the produced WIDGET. The resolution splits the reactive **key
/// read** (`track`) from the **widget build** (`build`): only the small
/// user-chosen key `K` ever crosses the rebuild/equality boundary. The produced
/// widget is built once, boxed, handed to [`crate::WidgetArena::insert_dyn`]
/// immediately, and thereafter referenced ONLY by its minted [`WidgetId`] — it
/// never crosses an equality boundary. The arena slot is the single type-erasure
/// point (`K` → `Box<dyn Widget>`); a `Box<dyn Any>` layout could not compile a
/// `PartialEq` change-guard (you cannot compare two `dyn Any`), which is exactly
/// why `Dynamic` keeps `K` concrete.
///
/// # Lifecycle wiring (the three substrate seams this rides)
///
///   - [`Widget::register_children`] mints the INITIAL subtree synchronously
///     (it has the `&mut WidgetArena` `insert_dyn` needs); the trigger effect is
///     NOT installed here because the per-`Runtime` `reactive_rebuild_queue` it
///     captures is not reachable from the arena-only hook.
///   - `mount` binds the one identity publication for deferred readers.
///   - [`Self::finalize`] — called once by the app/runtime AFTER insert +
///     `set_root` with a clone of the window's `reactive_rebuild_queue` — installs
///     the node-owned `trigger` effect (the [`Runtime::subscribe_theme`]
///     `Rc`-capture idiom). The trigger reads `track()` (subscribing the effect
///     to the key signal(s)) and, on a `PartialEq` change vs `last_key`, pushes
///     `self_id` onto the captured queue clone — recording intent ONLY (no arena
///     touch, because it fires inside `SignalRuntime::flush()` where an arena
///     mutation is illegal). The actual swap runs later in the Step-5 drain via
///     [`Rebuildable::rebuild`], where `&mut Runtime` is reachable.
///
/// The trigger effect is created with [`openapp_signals::root_effect`] (the scope-ownership escape hatch) so an
/// enclosing transient build scope's drop can NEVER sweep it — it lives for the
/// node's WHOLE life (held in `self.trigger`) and is disposed by the node's own
/// `Drop` (the `EffectHandle` drop). The child subtree's OWN EFFECTS are
/// scope-owned-by-default under `child_scope`, so dropping that scope on a
/// swap sweeps them structurally — `Dynamic` therefore holds NO `child_effects`
/// / `child_interceptors` `Vec`. Its signals
/// and deriveds are NOT scope-owned: they are handle-
/// owned and ride the built subtree, retiring on the graveyard drain once the
/// swap's deferred `remove_widget` drops the widget that held them.
///
/// # Sizing — a bare `dynamic(..)` is layout-TRANSPARENT (pass-through)
///
/// `Dynamic` contributes a
/// [`FillContainer`](crate::TaffyStyleContribution::FillContainer) with
/// `pass_through: true` (sizing-ssot S1): the reconciler DERIVES the wrapper's
/// main-axis `flex_grow` from its BUILT child, per physical axis — a
/// hug-natural child (a `Text`, a `Button`, a bare leaf) makes the wrapper HUG
/// its content; a fill-intent child (a `container()`, a `ScrollArea`, anything
/// declaring `.fill()`/`.flex_grow(>0)`) makes it FILL the parent's free
/// extent (fills-width ⇔ the child grows in the wrapper's inner `Row`;
/// fills-height ⇔ the child cross-stretches; a declared definite child extent
/// defeats fill). The intent is re-resolved every reconcile pass, so a runtime
/// hug↔fill child swap restyles the wrapper. Measured: a
/// `dynamic(source, (), |_, _| text(..))` beside a fixed 100px leaf in a 600px `Row`
/// commits its CONTENT width — not the ~500px remainder the pre-S1 grow-1
/// default stole.
///
/// `Dynamic` is [`Sizable`](crate::Sizable) (the same adoption `Container`/`Row`
/// have): the declared [`LayoutStyle`](crate::LayoutStyle) composes OVER the derived
/// pass-through base via the reconciler's flex overlay, so an explicit intent
/// still wins — no `container()` wrapper:
///
/// (Needs the `openapp` umbrella crate, which this crate cannot depend on; the same example compiles as a doctest in `openapp` — see `_reactive_examples_doctest_anchor` in crates/openapp/src/lib.rs.)
/// ```ignore
/// use openapp::prelude::*;
/// let key = Signal::new(0i32);
/// // Force the wrapper to hug even around a fill-intent child. (`Signal<T>` is
/// // an owning handle, not `Copy`, so each `move` closure takes its own clone.)
/// let _pinned = dynamic(key.clone(), (), |_, _| container()).flex_grow(0.0);
/// // …or give it a definite extent (CSZ-1 also zeroes its grow):
/// let _sized  = dynamic(key.clone(), (), |_, _| container()).width(Dimension::Px(200.0));
/// // …or force it to span the parent on both axes regardless of child:
/// let _filled = dynamic(key, (), |_, _| container()).fill();
/// ```
///
/// Declared `.fill()` / `.hug()` / `.flex_grow(..)` / extents always beat the
/// derived base (the overlay is `Some`-gated over it).
// The `Box<dyn Fn(&K) -> Box<dyn Widget>>` build closure (the card-specified
// erased-build shape) is a `clippy::type_complexity` hit; allow it here as the
// crate already does for the sibling arena/runtime erased-closure registries
// (`arena.rs:38` module-level allow, `runtime.rs:8968` targeted allow). A `type`
// alias would not simplify the public-facing constructor signatures.
#[allow(clippy::type_complexity)]
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct Dynamic<K> {
    /// Reads the keying signal(s) and yields the current key VALUE. `Rc` so the
    /// `trigger` effect (a `'static` closure) can share it — the effect reads
    /// `track()` to subscribe to the key signal(s), and the node reads it in
    /// `register_children` / `rebuild` for the build + change-guard.
    track: Rc<dyn Fn() -> K>,
    /// Builds the child subtree from the key, erased to `Box<dyn Widget>` at
    /// construction (the last point the concrete `W` is named — the arena slot is
    /// the single erasure point). Owned by the node; only `rebuild` /
    /// `register_children` call it (both `&self`-reachable), so it need not be
    /// `Rc`-shared into the effect.
    build: Box<dyn Fn(&K) -> Box<dyn Widget>>,
    /// Mount-bound identity for deferred rebuilds; each firing reads its current
    /// read-only publication, cleared on severance and rebound on remount.
    self_id: crate::IdPublication,
    /// The current child subtree's id(s) — a single element for `dynamic` (the
    /// `Vec` shape mirrors the retained-mode container exemplar `Column` so the
    /// `children()` / `forget_child` plumbing is identical, and so `for_each`
    /// can reuse the same field shape). What [`Widget::children`]
    /// returns; after the atomic flip on a swap it returns ONLY the new id.
    child_ids: RefCell<Vec<WidgetId>>,
    /// The last key the current subtree was built from — the `PartialEq`
    /// change-guard. `Rc<RefCell<…>>` so the `trigger` effect can compare against
    /// it (equal key ⇒ no enqueue ⇒ no rebuild ⇒ no thrash). Updated by `rebuild`
    /// (and seeded by `register_children`) — NEVER by the trigger effect.
    last_key: Rc<RefCell<Option<K>>>,
    /// The current build's reactive disposal unit. Every `effect` the `build`
    /// closure creates is owned by THIS scope (scope-owned by default);
    /// dropping it on a swap sweeps them structurally. The build's
    /// `Signal::new` / `derived` cells are NOT scope-owned
    /// — they ride their handles and retire when the built subtree that
    /// holds them is dropped. `None` only between `new()` and the first build.
    child_scope: RefCell<Option<SignalScope>>,
    /// The node-owned keying effect — installed once in [`Self::finalize`], held
    /// for the node's WHOLE life, disposed by the node's own `Drop`. Created via
    /// [`openapp_signals::root_effect`] so a transient build scope's drop cannot sweep it.
    trigger: RefCell<Option<EffectHandle>>,
    /// **The `Sizable` sizing carrier.** The declared margin + definite
    /// width/height + min/max clamps + flex overrides, surfaced to the connected
    /// layout tree through the [`Widget::layout_style`] delegate
    /// (`Sizable::into_layout_style(self)`) and composed by the reconciler OVER
    /// this node's `FillContainer` family default. Default
    /// ([`LayoutStyle::default`](crate::LayoutStyle) — every `Option` `None`) contributes
    /// nothing → byte-identical to the pre-C1 bare-`FillContainer` layout. The 6
    /// size builders + the 4 flex-child builders come from the [`Sizable`] trait
    /// defaults over this field.
    sizing: crate::LayoutStyle,
}

impl<K> Dynamic<K>
where
    K: PartialEq + Clone + 'static,
{
    /// Construct an un-inserted `Dynamic`. The public [`dynamic`] constructor
    /// wraps the source and retained state in `track` / `build`
    /// and erase the produced widget `W` to `Box<dyn Widget>` here.
    #[allow(clippy::type_complexity)] // erased build-closure shape (see struct)
    fn new(track: Rc<dyn Fn() -> K>, build: Box<dyn Fn(&K) -> Box<dyn Widget>>) -> Self {
        Self {
            track,
            build,
            self_id: crate::IdPublication::new(),
            child_ids: RefCell::new(Vec::new()),
            last_key: Rc::new(RefCell::new(None)),
            child_scope: RefCell::new(None),
            trigger: RefCell::new(None),
            // C1: default `LayoutStyle` (every `Option` `None`) contributes nothing —
            // byte-identical layout to every pre-C1 `dynamic(..)`.
            sizing: crate::LayoutStyle::default(),
        }
    }

    /// Install the node-owned `trigger` effect, capturing a clone of the owning
    /// window's `reactive_rebuild_queue` (the [`Runtime::subscribe_theme`]
    /// `Rc`-capture idiom). Call ONCE, AFTER this node is inserted into the arena
    /// and `set_root` (or its parent's `insert_dyn`) has run — so `self_id` is
    /// already bound and the initial child already minted by
    /// [`Self::register_children`].
    ///
    /// Obtain `queue` from the window's `Runtime` (the production app mounts a
    /// reactive root through this seam; the `reactive_rebuild_queue` is a
    /// per-window `Rc<RefCell<Vec<WidgetId>>>`). `&self`-only — the caller passes
    /// the clone, so the `Runtime` borrow is released before this call.
    ///
    /// The trigger fires inside `SignalRuntime::flush()` every time a key signal
    /// `track()` reads changes: it re-reads `track()` (subscribing on the first,
    /// registration run), and on a `PartialEq` change vs `last_key` pushes
    /// `self_id` onto the captured queue. It records intent ONLY — the swap runs
    /// in the Step-5 drain. Idempotent: a second call re-installs (the old
    /// `EffectHandle` drops first, disposing the prior effect).
    #[doc(hidden)]
    pub fn finalize(&self, queue: Rc<RefCell<Vec<WidgetId>>>) {
        let track = Rc::clone(&self.track);
        let last_key = Rc::clone(&self.last_key);
        crate::reactive_mount::install_key_change_trigger(
            &self.trigger,
            move || {
                // Track every read; rebuild owns the authoritative key update.
                let projected = (track)();
                let prior = last_key.borrow();
                prior.as_ref() != Some(&projected)
            },
            self.self_id.read_only(),
            queue,
        );
    }

    /// Build one child subtree under a FRESH child scope and return
    /// `(new_scope, new_id)`. The scope owns every `effect` the `build` closure
    /// creates, so dropping it later sweeps them; the closure's
    /// `Signal`/`derived` cells are handle-owned instead
    /// and retire with the subtree that holds their handles. Held as a
    /// VALUE so a panic mid-`build()` unwinds through its `Drop`.
    ///
    /// **AMBIENT-CX form — the `rebuild` path.**
    /// The arena is sourced from [`crate::build_arena::current_build_arena`]
    /// (the 5th TLS scope, installed by `dispatch_rebuild`'s scope nest) instead
    /// of a threaded `&mut WidgetArena`, and **no arena borrow is held across
    /// `(self.build)(key)`** — drain-to-local: an ambient-model leaf that
    /// self-inserts inside the build closure takes its own fresh scoped
    /// `borrow_mut()`; the top child is then inserted through ONE scoped borrow
    /// after the closure returns. `Rebuildable::rebuild` has exactly one
    /// production call site — inside `dispatch_rebuild`'s 5-sibling nest
    /// (`runtime.rs`; `RebuildCtx::new` is `pub(crate)`, the B3 proof) — so the
    /// ambient scope is always live here.
    ///
    /// The INITIAL mint (the `register_children` realize hook) must NOT use this
    /// form: the hook fires inside `WidgetArena::insert_dyn` while the funnel
    /// caller's `RefCell` guard is live (the handle is
    /// present but not borrowable); it uses [`Self::mint_child_in_funnel`].
    ///
    /// The child's parent link is re-stamped by the caller (the node is
    /// DETACHED during a `rebuild`, so a self-`children()` read would miss it —
    /// see `rebuild`).
    fn build_child(&self, key: &K) -> (SignalScope, WidgetId) {
        crate::reactive_mount::mint_in_ambient_arena(|| (self.build)(key))
    }

    /// [`Self::build_child`]'s IN-FUNNEL twin for the INITIAL mint (the
    /// `register_children` realize hook). The hook fires inside
    /// [`crate::WidgetArena::insert_dyn`] while the funnel caller's `RefCell`
    /// guard is live, so the ambient handle is present but
    /// NOT borrowable — the mint goes through the funnel's own passed-down
    /// `&mut WidgetArena` (the coexistence bridge). Leaves built by
    /// `(self.build)(key)` observe `try_borrow_mut()` fail and take the
    /// value-box fallback, which THIS insert's funnel recursion drains —
    /// panic-free by construction.
    fn mint_child_in_funnel(
        &self,
        arena: &mut crate::WidgetArena,
        key: &K,
    ) -> (SignalScope, WidgetId) {
        crate::reactive_mount::mint_in_funnel(arena, || (self.build)(key))
    }
}

/// The two required [`crate::Sizable`] accessors over `Dynamic`'s
/// single `sizing` field. The 6 size builders (`width`/`height`/`min_width`/
/// `min_height`/`max_width`/`max_height`), the 4 flex-child builders
/// (`flex_grow`/`flex_shrink`/`align_self`/`fill`), and the `into_layout_style`
/// runtime read point are the trait DEFAULTS — `Dynamic` inherits them, so they
/// are NOT re-declared inherently here. Unbounded on `K` (the accessors touch
/// only `self.sizing`), so `dynamic(..).flex_grow(0.0)` chains off the
/// `Dynamic<K>` the `dynamic` constructor returns.
impl<K> crate::Sizable for Dynamic<K> {
    fn sizing(&self) -> &crate::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut crate::LayoutStyle {
        &mut self.sizing
    }
}

impl<K> Renderable for Dynamic<K>
where
    K: PartialEq + Clone + 'static,
{
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // No own paint — the runtime's `paint_subtree` recursion paints the single
        // child via the arena `children()` traversal (a transparent wrapper).
    }
}

impl<K> Widget for Dynamic<K>
where
    K: PartialEq + Clone + 'static,
{
    fn style_properties(&self) -> Option<&crate::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Dynamic"
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        // The current subtree's id(s) — what shadow-reconcile, `rebuild_tab_ring`,
        // `parent_of`, and `remove_widget_now`'s recursive walk all read. After
        // the atomic flip on a swap this returns ONLY the new id.
        out.extend(self.child_ids.borrow().iter().copied());
    }

    /// A single-child FILL wrapper (mirrors `Container`): the child keeps its
    /// intrinsic size at this node's origin; the node fills the slot its own
    /// parent assigns. Zero padding — `Dynamic` is a transparent geometry
    /// pass-through.
    fn taffy_style_contribution(&self) -> Option<crate::TaffyStyleContribution> {
        Some(crate::TaffyStyleContribution::FillContainer {
            border: openapp_geo::Insets::ZERO,
            padding: openapp_geo::Insets::default(),
            padding_start: 0.0,
            padding_end: 0.0,
            full_bleed_child: false,
            // Transparent geometry pass-through — no `.align()` builder; keep
            // the pre-amendment `Start`/`Start` (top-left) child anchor.
            // sizing-ssot-21 (S2): conservative `Some(TopLeft)` — the anchored
            // regime, byte-identical to pre-21 (S1 decoupling: the wrapper is
            // layout-TRANSPARENT via pass_through, never a `None`-regime fill).
            align: Some(openapp_geo::Alignment::TopLeft),
            // sizing-ssot-01 (S1): `Dynamic` is a TRANSPARENT reactive
            // wrapper — its fill intent derives from its built child
            // (resolver lands in sizing-ssot-02; inert until then).
            pass_through: true,
        })
    }

    /// Contribute this `Dynamic`'s [`crate::LayoutStyle`] (margin +
    /// definite width/height + min/max clamps + flex overrides) to the connected
    /// layout tree by DELEGATING through [`crate::Sizable::into_layout_style`]
    /// (`*self.sizing()`). Re-uses the EXISTING [`Widget::layout_style`] hook —
    /// zero new runtime-dispatched trait methods. The reconciler composes this
    /// declared `LayoutStyle` OVER the `FillContainer` family default emitted by
    /// [`Self::taffy_style_contribution`] (the `resolve_child_sizing` W1b
    /// overlay route), so `.flex_grow(0.0)` / `.width(..)` / `.align_self(..)` /
    /// `.fill()` pin the node directly. A default `LayoutStyle` (every `Option`
    /// `None`) contributes nothing → byte-identical to the pre-C1 bare
    /// `FillContainer`.
    fn layout_style(&self) -> crate::LayoutStyle {
        crate::Sizable::into_layout_style(self)
    }

    fn register_children(&mut self, arena: &mut crate::WidgetArena) {
        // Mint the INITIAL subtree (mirrors `Column`/`Container`'s drain step).
        // Read the initial key in a TRANSIENT (un-tracked) read: there is no
        // active computation here, so `track()` subscribes NOTHING — only the
        // `trigger` effect (installed later in `finalize`) subscribes the key
        // signal. Build under a fresh `child_scope`, insert, record the id +
        // seed `last_key`.
        let key = (self.track)();
        let (scope, child_id) = self.mint_child_in_funnel(arena, &key);
        *self.child_ids.borrow_mut() = vec![child_id];
        *self.last_key.borrow_mut() = Some(key);
        *self.child_scope.borrow_mut() = Some(scope);
        // NB: the trigger effect is NOT installed here — `reactive_rebuild_queue`
        // lives on the `Runtime`, unreachable from this arena-only hook. The app
        // installs it via `finalize(queue)` after insert + `set_root`.
        //
        // The child's parent link is stamped by `insert_dyn`'s own
        // `record_parent_links_for(self_id)` tail at the END of THIS `Dynamic`'s
        // insertion (the node IS resident then, and `children()` returns the new
        // id) — so no direct `record_parent_link` is needed at finalize-time.
    }

    fn forget_child(&mut self, id: WidgetId) {
        // Order-preserving retain (the `Column`/`Container` `forget_child`
        // protocol) so `WidgetArena::remove`'s parent-prune keeps `child_ids` in
        // lockstep with the slotmap.
        self.child_ids.borrow_mut().retain(|x| *x != id);
    }

    fn mount(&self, mount: &crate::MountCtx<'_>) {
        crate::widget_internals::register_widget_probes::<Self>();
        mount.publish_id(&self.self_id);
    }
}

impl<K> crate::widget_internals::WidgetProbes for Dynamic<K>
where
    K: PartialEq + Clone + 'static,
{
    /// Opt IN to the Step-5 rebuild drain: `Dynamic` IS a reactive node, so the
    /// drain's `as_rebuildable()`-discovery (`dispatch_rebuild`) must find it.
    fn as_rebuildable(&self) -> Option<&dyn Rebuildable> {
        Some(self)
    }
}

impl<K> Rebuildable for Dynamic<K>
where
    K: PartialEq + Clone + 'static,
{
    fn rebuild(&self, ctx: &mut RebuildCtx) {
        // ── 1. CHANGE-GUARD (authoritative). Re-run `track()` in a transient
        //    read; `PartialEq` vs `last_key`. EQUAL ⇒ STOP (no rebuild — defends
        //    B7). DIFFERENT ⇒ store the new key, continue. ────────────────────
        let new_key = (self.track)();
        {
            let lk = self.last_key.borrow();
            if lk.as_ref() == Some(&new_key) {
                return;
            }
        }

        // ── 2. BUILD-NEW under a fresh child scope. `build_child` holds the new
        //    scope as a VALUE across the `build()` call so a panic mid-build
        //    unwinds through its `Drop`. ─────────────────────────────────────
        // p7-3-05a (ADR §7.2): `build_child` sources the arena from the ambient
        // build-arena cx (installed by `dispatch_rebuild`'s scope nest) and
        // holds NO arena borrow across the user build closure — an
        // ambient-model leaf self-inserting inside `(self.build)(key)` takes
        // its own fresh scoped `borrow_mut()`; the top child's insert is one
        // scoped borrow after the closure returns (the RebuildCtx G1
        // separate-statements discipline, now borrow-free during the build).
        let (new_scope, new_id) = self.build_child(&new_key);

        // ── 3. ATOMIC FLIP. Snapshot the old id(s), then install the new id —
        //    from this instant `children()`/`paint()` return ONLY the new id; the
        //    old subtree is invisible to all traversal though its arena slots
        //    survive one more frame (the deferred-removal two-clock window, safe
        //    by construction since the old ids are absent from `children()`). ───
        let old_ids: Vec<WidgetId> = std::mem::take(&mut *self.child_ids.borrow_mut());
        *self.child_ids.borrow_mut() = vec![new_id];
        *self.last_key.borrow_mut() = Some(new_key);

        // ── 3b. RE-STAMP the parent link. `insert_dyn` stamped only `new_id`'s
        //    OWN children; this node is NOT re-inserted, so `parent_of[new_id]` is
        //    orphaned unless stamped here. During `dispatch_rebuild` the node is
        //    DETACHED from its slot (a placeholder occupies it), so a
        //    `record_parent_links_for(self_id)` self-read would see the
        //    placeholder's EMPTY children — therefore stamp the link DIRECTLY
        //    (`record_parent_link(child, self_id)`), the proven `RebuildProbe`
        //    path. Without it, `arena.remove(new_id)` later finds
        //    `parent_of == None`, SKIPS `forget_child`, and `child_ids`
        //    monotonically retains dead ids. ──────────────────────────────────
        if let Some(self_id) = self.self_id.read_only().peek() {
            ctx.rt().arena_mut().record_parent_link(new_id, self_id);
        }

        // ── 3c. SETTLE FOCUS + IME (phase5.3 p5-3-08, D4 + D5). BEFORE the
        //    deferred `remove_widget` loop below, while the OLD subtree is STILL
        //    live in the arena (removal is deferred — G2 deferred-teardown
        //    liveness): if the focused widget is inside the dying subtree,
        //    synthesize a SYNCHRONOUS `FocusLost` to its still-resolvable id via
        //    the normal dispatch path (commit-on-blur runs = D4; the
        //    `dispatch_event_inner` FocusLost arm drives `drive_ime_disabled` =
        //    D5), then clear focus; a co-located defensive reset settles any
        //    torn-down-but-unfocused composing token back to Idle. This MUST run
        //    before `remove_widget` (which defers teardown), so the id resolves. ─
        ctx.rt().settle_focus_and_ime_for_teardown(&old_ids);

        // ── 4. TEARDOWN-OLD (G1: SEPARATE statements after the build's
        //    `arena_mut()` reborrow released — `remove_widget` is `&mut self`,
        //    never interleaved with the build's reborrow). Deferred removal frees
        //    the arena/Taffy/AX/subscription slots at the next tick's top; record
        //    each old root so the drain's same-pass descendant-skip (G2) sees it
        //    for subsequent queued targets. ─────────────────────────────────────
        for old_id in old_ids {
            ctx.rt().remove_widget(old_id);
            ctx.note_removed_root(old_id);
        }

        // ── 5. DROP the old child scope. Replacing it with the new scope runs the
        //    old value's `Drop` at the assignment — `SignalScope::drop` sweeps the
        //    old build's EFFECTS (D1 mechanism (C)) and scrubs `dirty_signals` so
        //    the next flush is quiescent. The old build's signals + deriveds are
        //    handle-owned (ARCH §4.3): step 4's `remove_widget` is what drops the
        //    widgets holding them, and the graveyard drain retires them.
        //    NO hand-rolled `child_effects`/`child_interceptors` drop — D1 makes
        //    the scope drop sweep effects structurally. ─────────────────────────
        *self.child_scope.borrow_mut() = Some(new_scope);

        // ── 6. FORCE LAYOUT (§2.3 step 6). For `dynamic` a fresh `new_dirty`
        //    child is always minted, so the skip gate (the `layout_dirty` union)
        //    trips anyway; marking this node's layout dirty is belt-and-suspenders
        //    here. (The ancestor walk + the pure-removal force-layout become
        //    load-bearing only for `for_each`'s pure-removal case, p5-3-09 — there
        //    is no production ancestor-walk helper reachable from this crate-module
        //    so the single-node mark, the proven `RebuildProbe` shape, suffices
        //    for `dynamic`'s always-mints-a-child path.) ──────────────────────
        if let Some(self_id) = self.self_id.read_only().peek() {
            ctx.rt()
                .arena_mut()
                .with_dirty_bits(self_id, |b| b.mark_layout());
        }
    }

    /// reactive-swap-prod-fix: forward to the inherent `finalize`
    /// (unchanged; idempotent). The `insert_dyn` install reader calls this when a
    /// reactive-rebuild queue is on the ambient scope stack.
    fn install_reactive_trigger(&self, queue: Rc<RefCell<Vec<WidgetId>>>) {
        self.finalize(queue);
    }
}

/// A keyed branch with explicitly retained state.
///
/// `source` accepts a `Signal`, `ReadSignal`, or a reference to either. Use
/// `derived(...)` for a computed key (or `derived_with_eq` for custom equality).
/// Computed sources evaluate when created, before mount; keep their calculations
/// pure. An equal key preserves the current branch. A changed key retires the old
/// branch and its scope, then builds a fresh branch. Reads inside `build` do
/// not become additional rebuild keys.
///
/// `state` moves into the node once and is borrowed by every build. It survives
/// key changes and is released with the node. Pass `()` when no retained state
/// is needed. Signals created inside `build` belong to that branch and reset
/// when it is replaced; create drafts outside the builder to retain them.
///
/// ```ignore
/// use openapp::prelude::*;
/// let selected = Signal::new(false);
/// let draft = Signal::new(String::new());
/// let view = dynamic(selected, draft, |editing, draft| {
///     if *editing {
///         text_field_bound(draft.clone()).build().into_boxed_widget()
///     } else {
///         text("Select a document").into_boxed_widget()
///     }
/// });
/// ```
///
/// # ⚠️ State minted INSIDE `build` is RE-MINTED (silently reset) every rebuild
///
/// `build` runs afresh on every key change, so a `Signal::new(..)` /
/// `derived(..)` written inside it produces a **brand-new cell each time**: the
/// previous one goes when the old branch drops the last handle to it, and every
/// edit the user made to it is gone. Nothing panics and nothing warns; the
/// value simply snaps back to its initial each time the key flips. This is the
/// single most common `dynamic` mistake.
///
/// It is a `dynamic` rule, NOT a global one: unlike [`for_each`], which
/// preserves rows by key, `dynamic` resets on every key change. `for_each` is
/// PRESERVE-by-key and never re-runs `view` for a surviving row, so minting
/// per-row state inside `view` is sanctioned there (see its "Per-row state"
/// section); `dynamic` re-runs `build` every time.
///
/// For state that must OUTLIVE rebuilds (an editable field's buffer, a dirty
/// flag, a per-view scroll offset), pass it as `state`: it is created once by
/// the caller, owned by the node, and handed to `build` by reference, so the
/// once/per-rebuild split is syntactic rather than something to remember. An
/// [`effect`](openapp_signals::effect) minted inside `build` is swept with the
/// branch's scope; signals and deriveds are owned by their handles.
///
/// # Seeding per key change — the sanctioned idiom
///
/// Writing the new key's values into `state` at the TOP of `build` is the
/// intended usage, and it is safe:
///
/// * [`Signal::set`](openapp_signals::Signal::set) writes the cell
///   **immediately**; only subscriber notification is deferred to the next
///   flush. A `.get()` / `.peek()` later in the same `build`, and the widgets
///   `build` returns, observe the **seeded** value.
/// * The rebuild runs in the `drain_reactive_rebuilds` pass, after
///   `flush_signals` has returned, so the seed is an ordinary write: it
///   re-enters no flush, and a key flip builds exactly once (the `last_key`
///   change-guard sees to that).
///
/// ```ignore
/// use openapp::prelude::*;
/// struct Editor { draft: Signal<String>, dirty: Signal<bool> }
/// let selected = Signal::new(0_usize);
/// let view = dynamic(
///     selected,
///     Editor { draft: Signal::new(String::new()), dirty: Signal::new(false) },
///     |&idx: &usize, s: &Editor| {
///         s.draft.set(format!("record {idx}")); // seed
///         s.dirty.set(false);
///         text_field_bound(s.draft.clone()).build()
///     },
/// );
/// ```
///
/// ## ⚠️ The freshness boundary: DIRECT reads are fresh, the GRAPH lags inside the rebuild
///
/// The seed lands after the frame's own flush, so anything that reaches the
/// value through the reactive GRAPH, rather than by reading the seeded cell,
/// is only scheduled to recompute. The bounded pre-paint round settles it
/// before the rebuild frame paints, but `build` itself and the first layout
/// pass of the new branch still see the previous key's value. Measured on this
/// tree (seed `k * 10`, node-lifetime `derived` = `value * 2`, key flipped
/// `0 → 5`):
///
/// | read | in `build` | first layout pass | next frame |
/// |------|------------|-------------------|------------|
/// | seeded `Signal` read directly | `50` ✅ fresh | `50` ✅ fresh | `50` |
/// | node-lifetime `derived` over the seeded signal | `0` ⚠️ STALE | `0` ⚠️ STALE, then `100` before paint | `100` |
/// | `derived` minted INSIDE `build` | `100` ✅ fresh | `100` ✅ fresh | `100` |
///
/// The next frame adds no correction or layout work. So a decision made in
/// `build`, or in a size computation of the new branch, from a node-lifetime
/// `derived` over seeded state uses the previous key's value. An existing
/// [`effect`](openapp_signals::effect) over a seeded signal likewise re-runs at
/// the next flush, not inside `build`. When a projection must be correct
/// inside the rebuild, take a fresh route: read the seeded [`Signal`]
/// directly, compute it in `build` from the key, or mint the `derived` INSIDE
/// `build` (a fresh registration computes eagerly). Re-minting a pure
/// projection per rebuild is fine; the re-mint hazard above is about STATE.
///
/// The immediacy and this boundary are pinned by
/// `crates/openapp-widget/tests/behav_1/behav_b1_dynamic_with_state.rs` (arms 3 and 3b);
/// 3b fails if any cell of the table drifts.
///
/// The one shape to avoid: seeding a signal that `source` itself READS. That
/// is a self-edge: the write re-fires the trigger, which projects a new key,
/// which rebuilds and seeds again, one extra build per frame off ZERO user
/// input. Measured, not merely reasoned: arm 5 of the same file mounts such a
/// node once and it builds for the key sequence `[0, 1, 2, 3]` before halting,
/// and it halts ONLY because that arm's seed projection has a fixpoint (the
/// equal re-write still re-fires the trigger, but the `last_key` change-guard
/// skips the rebuild). A projection with no fixpoint has no brake and rebuilds
/// every frame for the life of the node. Keep the keying signal and the seeded
/// state disjoint.
///
/// # Lifetime
///
/// `state` drops when the node's build closure drops, i.e. when the `Dynamic`
/// node is removed from the arena. Its [`Signal`] handles drop with it and the
/// cells retire on the next graveyard drain (handle ownership), so moving
/// state in does not leak it (arm 4 of the same file).
///
/// # Sizing and caching
///
/// The branch is layout-transparent; explicit sizing on [`Dynamic`] overrides
/// the child's derived sizing intent. This operation does not cache branches:
/// returning to an earlier key builds a new branch using the retained state,
/// unlike [`for_each`], which preserves rows while their keys remain present.
pub fn dynamic<K, S, W>(
    source: impl Into<ReadSignal<K>>,
    state: S,
    build: impl Fn(&K, &S) -> W + 'static,
) -> Dynamic<K>
where
    K: PartialEq + Clone + 'static,
    S: 'static,
    W: Widget + 'static,
{
    let source = source.into();
    Dynamic::new(
        Rc::new(move || source.get()),
        Box::new(move |key| build(key, &state).into_boxed_widget()),
    )
}

// ═════════════════════════════════════════════════════════════════════════════
// `popup_when` — a focus-scoped modal bound to a `Signal<bool>`, openable from a
// COMMAND (menu item / keyboard shortcut / any signal flip) with NO triggering
// widget and NO `EventCtx`.
// ═════════════════════════════════════════════════════════════════════════════

// w4-01: PopupWhen and its one Runtime-owned controller share a private home.
// The public reactive module path remains stable through this re-export.
pub use crate::signal_mounted_popup::{popup_when, PopupWhen};

// ═════════════════════════════════════════════════════════════════════════════
// phase5.8 p58-09 — `CrossFade<K>`: a single-child reactive type-switch that, on
// a key swap, keeps TWO child subtrees alive SIMULTANEOUSLY (the outgoing one
// fading out, the incoming one fading in) and DEFERS teardown of the outgoing
// subtree until the fade completes. A sibling of `Dynamic<K>` (`:241`) that
// REUSES Dynamic's lifecycle PRIMITIVES (`build_child`'s per-child `SignalScope`
// mint, the deferred `queue_drop`→drain→`remove_widget_now` teardown) but does
// NOT inherit Dynamic's EAGER ATOMIC FLIP — there is no `mem::take` to a single
// id (`reactive.rs:503-504`) and no same-frame `remove_widget(outgoing)`
// (`:539-540`). That eager flip is precisely what leaves NO coexistence window;
// CrossFade's unique correct shape is: reuse the primitives, hold two slots,
// defer the outgoing drop until `is_animating() == false`.
//
// SCOPE (p58-09 only): this card lands the node-lifecycle SKELETON — two child
// slots, the key-swap detector that promotes incoming → outgoing and builds a
// fresh incoming under a new scope, the dual-slot `children()` override (BOTH ids
// during a fade, ONLY the incoming after), and the completion observer that
// queues rebuild to request normal deferred removal of the outgoing subtree. The
// per-subtree `push_layer` OPACITY composite + reduce-motion routing are p58-10;
// the hit-test-inert outgoing subtree is p58-11; the umbrella/widgets public
// re-exports are p58-09b. The two `Animated<f32>` fade tracks are DECLARED here
// (the `out_track`/`in_track` slots) and seeded/`animate_to`'d on swap, but the
// pixel-compositing interpolation is p58-10's deliverable.
// ═════════════════════════════════════════════════════════════════════════════

/// A single-child reactive **cross-fade** node: on a `PartialEq` key change it
/// keeps the OUTGOING child subtree resident while a fresh INCOMING subtree
/// fades in, then DEFERS teardown of the outgoing subtree until the fade
/// completes.
///
/// Construct via the free fns [`crossfade`] / [`crossfade_from`]; do not name
/// `CrossFade` directly in app code beyond the return type.
///
/// # Why a NEW node and not a `Dynamic` flag
///
/// [`Dynamic`] does an EAGER ATOMIC FLIP on a key change: it `mem::take`s
/// `child_ids`, installs ONLY the new id, and `remove_widget`s the old subtree
/// the SAME frame. It therefore STRUCTURALLY CANNOT hold two subtrees
/// alive across a fade — there is no coexistence window. `CrossFade` keeps BOTH
/// the incoming and outgoing ids in [`Widget::children`] while the fade is in
/// flight and requests normal deferred removal from rebuild only once
/// `is_animating() == false`, so the runtime's next-tick drop drain
/// (discovered via the `children()` walk) frees the outgoing subtree's arena / Taffy / AX / signal-SUBSCRIPTION /
/// shadow slots. (Subscription EDGES, not signal CELLS — a cell is handle-owned
/// and retires on the graveyard drain; see the contract below.)
///
/// # Leak-immune contract (DO NOT "simplify" into Dynamic's eager flip)
///
/// Two slots are alive DURING the fade; the outgoing slot is `queue_drop`'d (and
/// its per-subtree [`SignalScope`] dropped) ONLY on completion. Under V2
/// lifetimes that pair is TWO mechanisms, not one: the scope drop
/// sweeps the outgoing build's **effects** (effects have no mandatory
/// handle-side owner), and the `queue_drop` teardown drops the outgoing widgets,
/// which drops the **signal / derived handles** they hold — retiring those cells
/// on the next graveyard drain. Collapsing this to a single id + same-frame
/// `remove_widget` (the Dynamic shape) re-introduces the no-coexistence-window
/// gap (`behav_p58_crossfade_outgoing_dropped_after_fade.rs` Assertion 1) and the
/// per-swap signal/Taffy/shadow leak (`behav_p58_crossfade_no_leak_through_swaps`
/// Guards 2-4).
#[allow(clippy::type_complexity)]
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct CrossFade<K> {
    /// Reads the keying signal(s) and yields the current key VALUE. `Rc` so the
    /// `trigger` effect (a `'static` closure) can share it — the effect reads
    /// `track()` to subscribe to the key signal(s), and the node reads it in
    /// `register_children` / `rebuild` for the build + change-guard. (The
    /// `Dynamic::track` shape.)
    track: Rc<dyn Fn() -> K>,
    /// Builds a child subtree from the key, erased to `Box<dyn Widget>` at
    /// construction (the single type-erasure point; the `Dynamic::build` shape).
    build: Box<dyn Fn(&K) -> Box<dyn Widget>>,
    /// Mount-bound identity for deferred rebuilds; each firing reads its current
    /// read-only publication, cleared on severance and rebound on remount.
    self_id: crate::IdPublication,
    /// The CURRENTLY-VISIBLE (incoming) child subtree's id — the one fading IN
    /// after a swap, or the steady-state child between swaps. `children()`
    /// always returns this id.
    incoming_id: Signal<Option<WidgetId>>,
    /// The JUST-SWAPPED-AWAY (outgoing) child subtree's id — kept resident in
    /// `children()` WHILE the fade is in flight so the deferred teardown can
    /// reach its slots, then `queue_drop`'d + cleared on completion. `None`
    /// between swaps. This is the coexistence slot a plain `Dynamic` lacks.
    outgoing_id: RefCell<Option<WidgetId>>,
    /// The incoming subtree's per-build reactive disposal unit (the `build_child`
    /// `SignalScope`). Dropped when this subtree later becomes the outgoing one
    /// and its fade completes.
    incoming_scope: RefCell<Option<SignalScope>>,
    /// The outgoing subtree's per-build reactive disposal unit. DROPPED on fade
    /// completion (assign `None`) — `SignalScope::drop` sweeps the outgoing
    /// build's EFFECTS (the `effect_count()` leak lever — the
    /// [`Dynamic::rebuild`] child-scope-replacement idiom); its signals +
    /// deriveds are handle-owned and retire with the outgoing
    /// widgets the fade-completion `remove_widget` drops. `None` between swaps.
    outgoing_scope: RefCell<Option<SignalScope>>,
    /// The last key the current incoming subtree was built from — the
    /// `PartialEq` change-guard (the `Dynamic::last_key` / `disclosure_group.rs`
    /// `prior_expanded` idiom). `Rc<RefCell<…>>` so the `trigger` effect can
    /// compare against it (equal key ⇒ no enqueue ⇒ no swap). Updated by
    /// `rebuild` (and seeded by `register_children`) — NEVER by the trigger.
    prior_key: Rc<RefCell<Option<K>>>,
    /// The OUTGOING fade track (1.0 → 0.0). Lazily seeded on a swap (the
    /// `disclosure_group.rs` `ensure_animated`/`animate_to` shape). `Animated<f32>`
    /// is non-Clone + Drop-deregister. Its Rc is shared only with the per-swap
    /// completion observer, which is released before the slot on retirement.
    out_track: RefCell<Option<Rc<crate::Animated<f32>>>>,
    /// The INCOMING fade track (0.0 → 1.0). Same storage discipline as
    /// `out_track`. The node `is_animating()` while EITHER track is in flight.
    in_track: RefCell<Option<crate::Animated<f32>>>,
    /// The motion scale of the cascade this node sits in,
    /// stamped on the layout pass (`layout_style_resolved`): a swap fades over
    /// its `CrossFade` role. Reduce motion arrives as the `instant` scale.
    motion: std::cell::Cell<openapp_style::MotionScale>,
    /// Per-swap disposal scope the two fade tracks are minted inside. Replaced
    /// each swap; seeded by `register_children` for the initial steady-state
    /// `in_track`; `None` only pre-insert.
    ///
    /// **REDUNDANT AT HEAD — do not build on it, do not extend it.** This slot
    /// was introduced (hunt712 C6 + the p58 per-swap track leak) under V1
    /// lifetimes, where a scope's drop was *the only* path that freed a signal
    /// cell, so a track minted outside one orphaned its `Signal<f32>` in the
    /// never-disposed ambient scope. V2 inverted that: a scope
    /// sweeps EFFECTS and nothing else — `Signal::new_in_scope` no longer
    /// registers the cell at all, and `ScopeCell::signals` is dead — while an
    /// [`Animated<T>`](crate::Animated) OWNS its `Signal<T>` handle, so replacing an
    /// `out_track`/`in_track` slot (or dropping this node) already retires the
    /// spent track's cell on the next graveyard drain. `animated()` creates no
    /// effect, so this scope now sweeps nothing.
    ///
    /// Kept, not deleted, because removing it is a behavior-bearing change
    /// (tracked as `docs/architectural_debt.md` Entry 13).
    /// Measured, not assumed — minting BOTH the seed and the per-swap pair
    /// entirely outside this scope leaves `behav_hunt712_crossfade_seed_scope`
    /// (all three arms) and `soak_crossfade_swap_no_slot_leak` GREEN.
    track_scope: RefCell<Option<SignalScope>>,
    /// The node-owned keying effect — installed once in [`Self::finalize`], held
    /// for the node's WHOLE life, disposed by the node's own `Drop`. Created via
    /// [`openapp_signals::root_effect`] so a transient build scope's drop cannot sweep it. (The
    /// `Dynamic::trigger` shape.)
    trigger: RefCell<Option<EffectHandle>>,
    /// One per-swap observer of the actual outgoing track's completion. It
    /// only enqueues this node; rebuild owns retirement even when a zero-size
    /// host is culled from paint. Dropped with the spent outgoing track.
    completion_trigger: RefCell<Option<EffectHandle>>,
    /// The owning Runtime's existing rebuild queue, captured at finalize and
    /// reused by the completion observer. No separate completion queue.
    rebuild_queue: RefCell<Option<Rc<RefCell<Vec<WidgetId>>>>>,
}

impl<K> CrossFade<K>
where
    K: PartialEq + Clone + 'static,
{
    /// Construct an un-inserted `CrossFade`. The free fns [`crossfade`] /
    /// [`crossfade_from`] are the public entry points; they wrap `track` /
    /// `build` and erase the produced widget `W` to `Box<dyn Widget>` here.
    #[allow(clippy::type_complexity)] // erased build-closure shape (see struct)
    fn new(track: Rc<dyn Fn() -> K>, build: Box<dyn Fn(&K) -> Box<dyn Widget>>) -> Self {
        Self {
            track,
            build,
            self_id: crate::IdPublication::new(),
            incoming_id: Signal::new(None),
            outgoing_id: RefCell::new(None),
            incoming_scope: RefCell::new(None),
            outgoing_scope: RefCell::new(None),
            prior_key: Rc::new(RefCell::new(None)),
            out_track: RefCell::new(None),
            in_track: RefCell::new(None),
            motion: std::cell::Cell::new(openapp_style::MotionScale::baseline()),
            track_scope: RefCell::new(None),
            trigger: RefCell::new(None),
            completion_trigger: RefCell::new(None),
            rebuild_queue: RefCell::new(None),
        }
    }

    /// Install the node-owned `trigger` effect, capturing a clone of the owning
    /// window's `reactive_rebuild_queue` (the [`Dynamic::finalize`] idiom). Call
    /// ONCE, AFTER this node is inserted into the arena and `set_root` (or its
    /// parent's `insert_dyn`) has run — so `self_id` is bound and the initial
    /// child already minted by [`Self::register_children`].
    ///
    /// The trigger fires inside `SignalRuntime::flush()` every time a key signal
    /// `track()` reads changes: it re-reads `track()` (subscribing on the first,
    /// registration run), and on a `PartialEq` change vs `prior_key` pushes
    /// `self_id` onto the captured queue. It records intent ONLY — the swap runs
    /// in the Step-5 drain via [`Rebuildable::rebuild`].
    #[doc(hidden)]
    pub fn finalize(&self, queue: Rc<RefCell<Vec<WidgetId>>>) {
        // Fade completion reuses the same queue outside the ambient rebuild scope.
        *self.rebuild_queue.borrow_mut() = Some(Rc::clone(&queue));
        let track = Rc::clone(&self.track);
        let prior_key = Rc::clone(&self.prior_key);
        crate::reactive_mount::install_key_change_trigger(
            &self.trigger,
            move || {
                // Track every read; rebuild owns the authoritative key update.
                let projected = (track)();
                let prior = prior_key.borrow();
                prior.as_ref() != Some(&projected)
            },
            self.self_id.read_only(),
            queue,
        );
    }

    /// Build one child subtree under a FRESH child scope and return
    /// `(new_scope, new_id)` — the EXACT [`Dynamic::build_child`] primitive shape
    /// (mint under a fresh [`SignalScope`], insert, return `(scope, id)`).
    /// REUSING this is what makes CrossFade leak-immune. Under V2 lifetimes
    /// the reclaim is TWO mechanisms the primitive shape wires
    /// together: every swap's **effects** are owned by this droppable scope, and
    /// every swap's **signals + deriveds** are owned by the handles the built
    /// widgets hold, so the deferred `remove_widget` is what retires them.
    /// (Build CrossFade ON the Dynamic primitives or every swap leaks — that
    /// still holds; only the mechanism split in two.)
    ///
    /// **AMBIENT-CX form — the `rebuild` path.**
    /// Sources the arena from [`crate::build_arena::current_build_arena`] (the
    /// 5th TLS scope, installed by `dispatch_rebuild`'s scope nest); **no arena
    /// borrow is held across `(self.build)(key)`** — see the
    /// [`Dynamic::build_child`] twin for the full contract. The INITIAL mint
    /// (the realize hook, which fires under the funnel caller's live `RefCell`
    /// guard) uses [`Self::mint_child_in_funnel`].
    fn build_child(&self, key: &K) -> (SignalScope, WidgetId) {
        crate::reactive_mount::mint_in_ambient_arena(|| (self.build)(key))
    }

    /// [`Self::build_child`]'s IN-FUNNEL twin for the INITIAL mint (the
    /// `register_children` realize hook) — the coexistence bridge:
    /// the hook fires inside [`crate::WidgetArena::insert_dyn`] under the
    /// funnel caller's live `RefCell` guard, so the mint
    /// goes through the funnel's own passed-down `&mut WidgetArena`; leaves
    /// take the value-box fallback this insert's recursion drains. See the
    /// [`Dynamic::mint_child_in_funnel`] twin.
    fn mint_child_in_funnel(
        &self,
        arena: &mut crate::WidgetArena,
        key: &K,
    ) -> (SignalScope, WidgetId) {
        crate::reactive_mount::mint_in_funnel(arena, || (self.build)(key))
    }

    /// `true` while the cross-fade transition that keeps TWO subtrees alive is in
    /// progress — i.e. while the OUTGOING fade track (1.0 → 0.0) is in flight.
    /// children() retains both owned identities until rebuild retires the
    /// completed outgoing resources after this becomes false.
    ///
    /// Keyed on the OUTGOING track specifically: the outgoing subtree's residency
    /// + teardown — the contract this method governs — ends when the outgoing has
    /// faded OUT, independent of the incoming fade-IN (which continues
    /// cosmetically). In steady state (no outgoing, no swap in flight)
    /// there is no outgoing track ⇒ `false`.
    fn is_animating(&self) -> bool {
        self.out_track
            .borrow()
            .as_ref()
            .map(|t| t.is_animating())
            .unwrap_or(false)
    }

    /// Retire only a completed outgoing subtree, before the key-equality
    /// guard. Equal keys still need this lifecycle work. Logical focus/IME and
    /// popup-host retirement already happened at swap time.
    fn retire_completed_outgoing(&self, ctx: &mut RebuildCtx) {
        if self.is_animating() {
            return;
        }
        let outgoing = self.outgoing_id.borrow_mut().take();
        // External arena removal may already have cleared the child ID through
        // forget_child. Completion still owns this observer, scope and track.
        let completion = self.completion_trigger.borrow_mut().take();
        drop(completion);
        if let Some(id) = outgoing {
            ctx.rt().remove_widget(id);
            ctx.note_removed_root(id);
            if let Some(self_id) = self.self_id.read_only().peek() {
                ctx.rt()
                    .arena_mut()
                    .with_dirty_bits(self_id, |bits| bits.mark_layout());
            }
        }
        *self.outgoing_scope.borrow_mut() = None;
        *self.out_track.borrow_mut() = None;
    }

    /// Test-support: drive the OUTGOING fade track directly (the harness's
    /// stand-in for the production [`crate::Runtime::advance_animations`] tick —
    /// `Runtime::tick` does NOT advance animations, so the behavioral witness
    /// drives the node's own track here). `snap_to` sets `elapsed == duration`
    /// ⇒ `is_animating()` flips `false`, so the completion observer queues a
    /// rebuild that requests deferred removal. Returns `false` if no swap has seeded
    /// the track yet. (`behav_p58_crossfade_outgoing_dropped_after_fade.rs`.)
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn __snap_outgoing_track_to_for_test(&self, value: f32) -> bool {
        if let Some(t) = self.out_track.borrow().as_ref() {
            t.snap_to(value);
            true
        } else {
            false
        }
    }

    /// Test-support: set BOTH fade tracks to specific mid-fade VALUES WITHOUT
    /// completing them (the harness's stand-in for a production
    /// [`crate::Runtime::advance_animations`] tick that lands the fade partway).
    ///
    /// `Runtime::tick` does NOT advance the in-`rebuild`-minted tracks (they are
    /// created outside an animation scope during the Step-5 drain, so the
    /// per-window registry never ticks them), so the composite seam drives the
    /// node's track VALUES here. It writes each track's wrapped `Signal<f32>`
    /// directly (`Animated::value_cell_for_test().set`), which moves the VALUE the per-subtree
    /// `child_group_opacity` composite reads WITHOUT touching `elapsed` — so
    /// `is_animating()` stays `true` and BOTH subtrees remain coexistent in
    /// `children()` (a genuine mid-fade frame). Returns `false` if no swap has
    /// seeded the tracks yet. (`behav_p58_crossfade_both_subtrees_composite_pixel.rs`.)
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn __set_track_values_for_test(&self, outgoing: f32, incoming: f32) -> bool {
        let out_set = if let Some(t) = self.out_track.borrow().as_ref() {
            t.value_cell_for_test().set(outgoing);
            true
        } else {
            false
        };
        let in_set = if let Some(t) = self.in_track.borrow().as_ref() {
            t.value_cell_for_test().set(incoming);
            true
        } else {
            false
        };
        out_set && in_set
    }

    /// Test-support: whether EITHER fade track is in flight — the node-agnostic
    /// `is_animating()` observable the behavioral witness reads (the same value
    /// the completion observer and rebuild retirement consult).
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn __is_animating_for_test(&self) -> bool {
        self.is_animating()
    }

    /// Test-support: READ the two live fade-track VALUES — `(outgoing,
    /// incoming)` — straight off each track's wrapped `Signal<f32>`
    /// (`Animated::value_signal().get()`), the SAME value the per-subtree
    /// `child_group_opacity` composite reads. `None` for a track that no
    /// swap has seeded yet (no outgoing in steady state).
    ///
    /// This is the READ counterpart to [`Self::__set_track_values_for_test`]:
    /// it observes the REAL interpolated track value AFTER the real
    /// driver ([`crate::Runtime::advance_animations`], reached via
    /// `HeadlessHarness::advance`) has ticked it — so a harness witness
    /// can assert the explicit-delta step landed the fade at its expected
    /// fraction WITHOUT touching the values itself. (Reads, never writes —
    /// the real-observable contract: the value reflects the genuine
    /// `Animated<f32>` interpolation, not a test-poked signal.)
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn __track_values_for_test(&self) -> (Option<f32>, Option<f32>) {
        let out = self
            .out_track
            .borrow()
            .as_ref()
            .map(|t| t.value_signal().get());
        let inc = self
            .in_track
            .borrow()
            .as_ref()
            .map(|t| t.value_signal().get());
        (out, inc)
    }
}

impl<K> Renderable for CrossFade<K>
where
    K: PartialEq + Clone + 'static,
{
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Visual invalidation still tracks both opacity values. Completion is
        // observed independently: a zero-size host need never enter paint.
        if let Some(t) = self.out_track.borrow().as_ref() {
            let _ = t.value_signal().get();
        }
        if let Some(t) = self.in_track.borrow().as_ref() {
            let _ = t.value_signal().get();
        }
        // The runtime paints the children through their normal opacity layers.
    }
}

impl<K> Widget for CrossFade<K>
where
    K: PartialEq + Clone + 'static,
{
    fn style_properties(&self) -> Option<&crate::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "CrossFade"
    }

    /// Stamp the cascade's motion scale for the next swap.
    fn layout_style_resolved(&self, cascade: &openapp_style::ComputedStyle) -> crate::LayoutStyle {
        self.motion.set(cascade.motion);
        self.layout_style().resolve_spacing(&cascade.spacing)
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        // The INCOMING (currently-visible) id FIRST — so the witness's
        // `swap_node_child_id` (`.children().first()`) reads the live child, and
        // a post-swap read returns the NEW incoming, not the dying outgoing.
        if let Some(in_id) = self.incoming_id.peek() {
            out.push(in_id);
        }
        // children() is ownership, not visibility. Keep the outgoing subtree
        // reachable even after its alpha reaches zero, until rebuild clears its
        // slot and queues removal. Ancestor-first teardown can skip this node's
        // queued rebuild and must still discover every subtree it owns.
        if let Some(out_id) = *self.outgoing_id.borrow() {
            out.push(out_id);
        }
    }

    /// Hit-test EXCLUDES the fading-OUT subtree in EVERY window, so a pointer
    /// landing on content that is fading away (or has already faded out but is
    /// still pending its deferred teardown) never resolves into it — no hover /
    /// cursor / capture-phase consumer sees the outgoing id. `children()` still
    /// returns the owned outgoing id until deferred retirement
    /// (`remove_widget_now` walks `children()`); only the hit-test path drops it.
    ///
    /// The outgoing subtree is NEVER hit-testable. Gating its inclusion on
    /// `!is_animating()` (the prior shape) re-admitted it in the window AFTER the
    /// fade COMPLETES (`is_animating() == false`) but BEFORE completion rebuild
    /// removes and clears `outgoing_id`: in that window the outgoing slot is still `Some`, so the
    /// gate pushed it and the invisible, eligible-for-teardown subtree became
    /// hit-testable again. The fading-out subtree is visually below 1.0 opacity
    /// (or fully gone) and on its way out in EVERY window, so it is hit-test-inert
    /// throughout.
    fn mapping(&self) -> crate::Mapping {
        crate::Mapping::new().hit_children(
            crate::MappingValue::<Option<WidgetId>>::from(self.incoming_id.clone())
                .map(|id| id.into_iter().collect()),
        )
    }

    /// A cross-fade's two tracks OVERLAP in one box (that is the whole
    /// point of the structural shape below), so the floor under it is the
    /// larger of them on each axis.
    fn content_floor(&self) -> Option<crate::ContentFloor> {
        // Both tracks while the fade runs, the incoming one after.
        let mut ids = Vec::new();
        self.children(&mut ids);
        Some(crate::ContentFloor::overlay(ids))
    }
    /// **A layout-transparent wrapper.** The contribution is the
    /// transparent pass-through (`FillContainer { pass_through: true }`): the
    /// layout styles the INCOMING child (listed first by [`Self::children`]) as
    /// if it sat on this node's parent line, this node takes that child's
    /// flex-item style, and the child fills it — the cross-fade IS its child's
    /// box. While a fade runs the OUTGOING child is an overlay at the same box
    /// (`position: Absolute`, inset 0), so the two overlap and never tile.
    /// `None` before any child is registered.
    fn taffy_style_contribution(&self) -> Option<crate::TaffyStyleContribution> {
        if self.incoming_id.peek().is_none() {
            // Heat 3 / U5-1 c — empty (no incoming and no outgoing child), it
            // fills the box its parent gives it. A lone outgoing child keeps
            // `None`: a plain node over its one child.
            return self
                .outgoing_id
                .borrow()
                .is_none()
                .then_some(crate::TaffyStyleContribution::IntrinsicFill);
        }
        Some(crate::TaffyStyleContribution::FillContainer {
            border: openapp_geo::Insets::ZERO,
            padding: openapp_geo::Insets::default(),
            padding_start: 0.0,
            padding_end: 0.0,
            full_bleed_child: false,
            align: Some(openapp_geo::Alignment::TopLeft),
            pass_through: true,
        })
    }

    fn register_children(&mut self, arena: &mut crate::WidgetArena) {
        // Mint the INITIAL (incoming) subtree under a fresh scope (the
        // `Dynamic::register_children` shape). Read the initial key in a
        // TRANSIENT (un-tracked) read — the `trigger` effect (installed later in
        // `finalize`) is what subscribes the key signal.
        let key = (self.track)();
        let (scope, child_id) = self.mint_child_in_funnel(arena, &key);
        self.incoming_id.set_if_changed(Some(child_id));
        *self.incoming_scope.borrow_mut() = Some(scope);
        *self.prior_key.borrow_mut() = Some(key);
        // Seed the incoming track fully faded-IN (1.0, NOT animating) — the
        // steady-state visible child. No outgoing track until the first swap.
        // The seed is minted inside a node-owned `SignalScope` stored in the
        // SAME `track_scope` slot `rebuild` replaces per swap. That scope is
        // REDUNDANT at HEAD (see the `track_scope` field doc + debt Entry 13):
        // under V2 lifetimes a scope sweeps EFFECTS only, and `animated()`
        // creates none — the seed's `Signal<f32>` cell is owned by the
        // `Animated<f32>` handle in `in_track`, so it retires when the first
        // swap overwrites that slot, or when this node's fields drop at
        // teardown. The V1 orphan this scope was added to prevent (hunt712 C6:
        // a bare `animated()` binding the cell to the never-disposed ambient
        // scope) is unrepresentable now that no mint registers a cell with any
        // scope. Kept only so the removal is one reviewable change.
        // (The animation REGISTRY is an independent thread-local — see the
        // rebuild step-4 note — and is irrelevant here anyway: the seed is
        // minted at its target value, NOT animating.)
        let seed_scope = SignalScope::new();
        let seed = seed_scope.run(|| crate::motion_animated(1.0_f32));
        *self.in_track.borrow_mut() = Some(seed);
        *self.track_scope.borrow_mut() = Some(seed_scope);
        // The trigger effect is NOT installed here — `reactive_rebuild_queue`
        // lives on the `Runtime`, unreachable from this arena-only hook. The app
        // installs it via `finalize(queue)` after insert + `set_root`.
    }

    fn forget_child(&mut self, id: WidgetId) {
        // Keep both slots in lockstep with the slotmap when `WidgetArena::remove`'s
        // parent-prune calls back (the `Dynamic::forget_child` protocol). Clearing
        // the slot here is belt-and-suspenders: completion rebuild already clears
        // `outgoing_id` when it issues the `queue_drop`.
        if self.incoming_id.peek() == Some(id) {
            self.incoming_id.set_if_changed(None);
        }
        if *self.outgoing_id.borrow() == Some(id) {
            *self.outgoing_id.borrow_mut() = None;
        }
    }

    fn mount(&self, mount: &crate::MountCtx<'_>) {
        crate::widget_internals::register_widget_probes::<Self>();
        mount.publish_id(&self.self_id);
    }
}

impl<K> crate::widget_internals::WidgetProbes for CrossFade<K>
where
    K: PartialEq + Clone + 'static,
{
    /// The per-subtree cross-fade OPACITY composite.
    ///
    /// Returns the group opacity at which `paint_subtree` must composite each of
    /// the two coexisting child subtrees: the INCOMING child at the incoming
    /// track value (0.0 → 1.0) and the OUTGOING child at the outgoing track
    /// value (1.0 → 0.0), each read live off its own `Animated<f32>`
    /// (`value().get()`). So the two subtrees fade at their OWN animated
    /// opacities INDEPENDENTLY — a genuine cross-fade, not two copies of one
    /// shared opacity. The runtime CLAMPS the raw value to `[0.0, 1.0]` and
    /// gates `< 1.0` before bracketing (the cascade does not clamp opacity),
    /// reusing the `push_layer`/`pop_layer` group primitive — CrossFade
    /// re-derives NO composite path of its own.
    ///
    /// `None` for any id that is neither slot (defensive — `children()` only
    /// ever surfaces the incoming and, mid-fade, the outgoing).
    fn child_group_opacity(&self, child: WidgetId) -> Option<f32> {
        if self.incoming_id.peek() == Some(child) {
            return self
                .in_track
                .borrow()
                .as_ref()
                .map(|t| t.value_signal().get());
        }
        if *self.outgoing_id.borrow() == Some(child) {
            return self
                .out_track
                .borrow()
                .as_ref()
                .map(|t| t.value_signal().get());
        }
        None
    }
    /// Opt IN to the Step-5 rebuild drain: `CrossFade` IS a reactive node, so the
    /// drain's `as_rebuildable()`-discovery must find it.
    fn as_rebuildable(&self) -> Option<&dyn Rebuildable> {
        Some(self)
    }
}

impl<K> Rebuildable for CrossFade<K>
where
    K: PartialEq + Clone + 'static,
{
    // ── CrossFade vs Dynamic (DO NOT "simplify" into the eager flip). ──────────
    // `Dynamic::rebuild` (`reactive.rs:480`) does an EAGER ATOMIC FLIP: it
    // `mem::take`s `child_ids` to the new id (`:503-504`) and `remove_widget`s
    // the old subtree the SAME frame (`:539-540`). CrossFade MUST NOT: it
    // PROMOTES the prior incoming → outgoing (keeping it live in `children()`),
    // builds a fresh incoming, and DEFERS outgoing removal until the completion
    // observer queues rebuild (when `is_animating()==false`). That deferral IS
    // the coexistence window — collapsing it back to Dynamic's flip re-REDs
    // `behav_p58_crossfade_outgoing_dropped_after_fade.rs` Assertion 1 and
    // `behav_p58_crossfade_no_leak_through_swaps` Guards 2-4. (INDEX card p58-09.)
    fn rebuild(&self, ctx: &mut RebuildCtx) {
        self.retire_completed_outgoing(ctx);
        // Re-read the live key after completion. A mid-fade key write cannot
        // promote yet; the completion observer always queues another rebuild,
        // which consumes the freshest key without a second pending-key cache.
        let new_key = (self.track)();
        if self.prior_key.borrow().as_ref() == Some(&new_key) || self.is_animating() {
            return;
        }

        // ── 2. BUILD-NEW INCOMING under a fresh child scope FIRST (G1: the
        //    build + insert complete BEFORE any `&mut self` `remove_widget`). ─
        // p7-3-05a (ADR §7.2): `build_child` sources the arena from the ambient
        // build-arena cx (installed by `dispatch_rebuild`'s scope nest) and
        // holds NO arena borrow across the user build closure — the top
        // child's insert is one scoped borrow after the closure returns (see
        // the `Dynamic::rebuild` step-2 twin note).
        let (new_scope, new_id) = self.build_child(&new_key);

        // ── 3. PROMOTE prior incoming → outgoing; install the fresh incoming.
        //    NO `mem::take`-to-single-id, NO same-frame `remove_widget` — both
        //    ids stay live; the outgoing is torn down only on fade completion
        //    (or, under reduce-motion, the SAME settle window — see step 4). ───
        let prior_incoming = {
            let previous = self.incoming_id.peek();
            self.incoming_id.set_if_changed(None);
            previous
        };
        let prior_scope = self.incoming_scope.borrow_mut().take();
        *self.outgoing_id.borrow_mut() = prior_incoming;
        *self.outgoing_scope.borrow_mut() = prior_scope;
        self.incoming_id.set_if_changed(Some(new_id));
        *self.incoming_scope.borrow_mut() = Some(new_scope);
        *self.prior_key.borrow_mut() = Some(new_key);

        // ── 3b. RE-STAMP the parent link (the `Dynamic::rebuild` step-3b
        //    rationale): `insert_dyn` stamped only `new_id`'s OWN children; this
        //    node is NOT re-inserted, so stamp `parent_of[new_id]` directly or
        //    `arena.remove(new_id)` later finds no parent + skips `forget_child`. ─
        if let Some(self_id) = self.self_id.read_only().peek() {
            ctx.rt().arena_mut().record_parent_link(new_id, self_id);
        }

        // ── 3c. SETTLE FOCUS + IME (Card TD-teardown-ime-settle-foreach-crossfade
        //    #7 — the SAME mechanism `Dynamic::rebuild` step 3c runs, covering
        //    BOTH the reduce-motion instant-swap AND the fade teardown paths). The
        //    prior incoming is now the OUTGOING subtree being torn down (instantly
        //    via `remove_widget(outgoing)` below under reduce-motion, or deferred
        //    to completion rebuild on the fade path). Run the settle HERE,
        //    at swap time — BEFORE the reduce-motion branch so ONE call covers both
        //    paths — while the outgoing subtree is STILL live in the arena (removal
        //    is deferred either way) and, crucially, while its reactive
        //    `SignalScope` is still alive: if the focused widget is inside the
        //    outgoing subtree, synthesize a synchronous `FocusLost` to its
        //    still-resolvable id (commit-on-blur = D4; `drive_ime_disabled` cancels
        //    the in-flight preedit = D5), then clear focus; a co-located defensive
        //    reset settles any torn-down-but-unfocused composing token back to
        //    `Idle`. WITHOUT this, swapping AWAY from a focused, COMPOSING subtree
        //    stranded the `ImeStateMachine` in `Composing` and leaked its preedit
        //    into the process-global platform IME facade. Settling only at
        //    completion would leave the outgoing host active during the fade;
        //    preserve the same swap-time retirement boundary as Dynamic.

        let outgoing_id = *self.outgoing_id.borrow();
        if let Some(outgoing_id) = outgoing_id {
            ctx.rt().settle_focus_and_ime_for_teardown(&[outgoing_id]);
        }

        // ── 4. SEED THE FADE TRACKS + reduce-motion swap routing (p58-10). ───
        //
        //    Seed the OUTGOING track at 1.0 and the INCOMING track at 0.0 (the
        //    `disclosure_group.rs` `ensure_animated`/`animate_to` shape). Both
        //    tracks are `Animated<f32>` — non-Clone with a Drop-deregister
        //    (`animation.rs:452-458/537-551`), so they live OWNED in their
        //    `RefCell<Option<>>` slots and are NEVER moved out by value.
        //    Both tracks are minted inside a FRESH per-swap `SignalScope`. That
        //    scope is REDUNDANT at HEAD (see the `track_scope` field doc + debt
        //    Entry 13): under V2 lifetimes a scope sweeps EFFECTS only, and
        //    `animated()` creates none, so what actually frees the PRIOR swap's
        //    two `Signal<f32>` cells is the `out_track`/`in_track` reassignment
        //    below dropping the prior `Animated<f32>` handles. The V1 leak this
        //    was added to prevent (`animated()` → `Signal::new` running outside
        //    `build_child`'s per-subtree scope and binding to the never-disposed
        //    default scope → +2 cells per swap) is unrepresentable now that no
        //    mint registers a cell with any scope. The animation REGISTRY
        //    (`with_animation_scope`, wrapped around the rebuild drain) is an
        //    INDEPENDENT thread-local from the signals scope stack, so nesting
        //    this `SignalScope::run` inside it still lets `animated()` capture a
        //    live registry handle — the tracks tick + complete identically.
        let track_scope = SignalScope::new();
        let (out, inc) = track_scope.run(|| {
            let out = crate::motion_animated(1.0_f32);
            let inc = crate::motion_animated(0.0_f32);
            (out, inc)
        });
        *self.out_track.borrow_mut() = Some(Rc::new(out));
        *self.in_track.borrow_mut() = Some(inc);
        // Replace the per-swap scope LAST. What actually retires the PRIOR
        // swap's two `Signal<f32>` cells is the `out_track` / `in_track`
        // reassignment ABOVE: it drops the prior `Animated<f32>` values
        // (registry-deregister in `Drop for Animated`), and each of those owned
        // the last handle to its cell, so the pair goes on the next graveyard
        // drain. The prior scope dropping HERE sweeps nothing — `animated()`
        // creates no effect — and is kept only until debt Entry 13 removes the
        // slot; the ordering is preserved so that removal is a pure deletion.
        // (The tracks ARE spent by now: the `is_animating()` change-guard at the
        // top of `rebuild` early-returns while a fade is in flight.)
        // `SignalScope::drop` borrows the signals graph but NOT this node's
        // `RefCell`s, so there is no re-entrant double-borrow here.
        *self.track_scope.borrow_mut() = Some(track_scope);

        // Card `w3-25` — the fade's timing is the `CrossFade` role of the
        // stamped scale. A zero duration (the `instant` step: reduce motion
        // collapses the scale in `Theme::adapted_for_accessibility`, the ONE
        // place) takes the instant path below. The engine's fallback gate
        // (`animation::current_reduce_motion`, a `.peek()`, no subscription)
        // takes it too: a runtime with no theme ingest (`no_theme()`, a bare
        // `Runtime`) keeps the baseline scale, and `animate_to` would snap the
        // tracks anyway — so the swap owes the same-window drop then as well.
        let fade = openapp_style::defaults::motion(
            &self.motion.get(),
            openapp_style::defaults::MotionRole::CrossFade,
        );

        if fade.0.is_zero() || crate::animation::current_reduce_motion() {
            // ── INSTANT path: no fade frames. Snap the incoming track to 1.0
            //    and the outgoing to 0.0 (so `is_animating()` is FALSE
            //    immediately after the swap) AND `queue_drop` the outgoing the
            //    SAME settle window. The same-window drop is LOAD-BEARING and is
            //    NOT something `Animated::animate_to`'s internal reduce-motion
            //    snap (`animation.rs:498-501`) can do: a track snap collapses
            //    the VISUAL but never frees the outgoing arena slot. Only an
            //    explicit `remove_widget(outgoing)` (the deferred-drop enqueue,
            //    `runtime.rs:9531` — the SAME `drop_queue` `PaintCtx::queue_drop`
            //    pushes into) tears the outgoing subtree down. ─────────────────
            if let Some(t) = self.in_track.borrow().as_ref() {
                t.snap_to(1.0);
            }
            if let Some(t) = self.out_track.borrow().as_ref() {
                t.snap_to(0.0);
            }
            self.retire_completed_outgoing(ctx);
        } else {
            // ── FADE path: restart BOTH tracks (outgoing 1.0 → 0.0, incoming
            //    0.0 → 1.0). `is_animating()` is now `true`, so `children()`
            //    surfaces BOTH ids until the completion observer queues their
            //    normal rebuild-owned retirement. ───────────────────────────
            if let Some(t) = self.out_track.borrow().as_ref() {
                t.animate_to_with(0.0, fade);
            }
            if let Some(t) = self.in_track.borrow().as_ref() {
                t.animate_to_with(1.0, fade);
            }
            let outgoing = self
                .out_track
                .borrow()
                .as_ref()
                .cloned()
                .expect("a fading CrossFade has its outgoing track");
            let queue = self
                .rebuild_queue
                .borrow()
                .as_ref()
                .cloned()
                .expect("a mounted CrossFade owns its rebuild queue");
            crate::reactive_mount::install_key_change_trigger(
                &self.completion_trigger,
                move || {
                    let _ = outgoing.value_signal().get();
                    !outgoing.is_animating()
                },
                self.self_id.read_only(),
                queue,
            );
        }

        // ── 5. FORCE LAYOUT/PAINT (the `Dynamic::rebuild` step-6 shape). A fresh
        //    incoming child is always minted, so the layout skip-gate trips
        //    anyway; `mark_layout` cascades to paint (`dirty.rs:165`) so both
        //    current subtrees enter the normal visual pass. ─────────────────
        if let Some(self_id) = self.self_id.read_only().peek() {
            ctx.rt()
                .arena_mut()
                .with_dirty_bits(self_id, |b| b.mark_layout());
        }
    }

    /// reactive-swap-prod-fix: forward to the inherent `finalize`
    /// (unchanged; idempotent).
    fn install_reactive_trigger(&self, queue: Rc<RefCell<Vec<WidgetId>>>) {
        self.finalize(queue);
    }
}

/// Build a [`CrossFade`] reactive node — the headline cross-fade builder
/// (mirrors [`dynamic`]). `key` reads the keying value (the reactive read);
/// `build` turns a key into a subtree. On a `PartialEq` key change the prior
/// subtree fades OUT (kept resident) while a fresh subtree fades IN, and the
/// outgoing subtree is torn down only once the fade completes.
///
/// Returns the keyed node `CrossFade<K>` (generic over the change-guard `K` —
/// the `-> Dynamic<K>` precedent), NOT an erased `Box<dyn Widget>`.
///
/// (Needs the `openapp` umbrella crate, which this crate cannot depend on; the same example compiles as a doctest in `openapp` — see `_reactive_examples_doctest_anchor` in crates/openapp/src/lib.rs.)
/// ```ignore
/// use openapp::prelude::*;
///
/// #[derive(Clone, PartialEq)]
/// enum Tab { Home, Settings }
///
/// let tab = Signal::new(Tab::Home);
/// let _view = crossfade(
///     move || tab.get(),
///     |t: &Tab| match t {
///         Tab::Home => container(),
///         Tab::Settings => container(),
///     },
/// );
/// ```
pub fn crossfade<K, W>(
    key: impl Fn() -> K + 'static,
    build: impl Fn(&K) -> W + 'static,
) -> CrossFade<K>
where
    K: PartialEq + Clone + 'static,
    W: Widget + 'static,
{
    // Erase the produced `W` to `Box<dyn Widget>` HERE — the single erasure point.
    CrossFade::new(
        Rc::new(key),
        Box::new(move |k| build(k).into_boxed_widget()),
    )
}

/// Ergonomic overload of [`crossfade`] keyed directly on a signal ([`Signal`]
/// or [`ReadSignal`]) — the headline `crossfade(signal)` ask. Exact sugar over `crossfade(move ||
/// signal.get(), build)`. On a `PartialEq` change the prior subtree fades out
/// (kept resident) while a fresh subtree fades in; the outgoing subtree is torn
/// down only once the fade completes (see [`crossfade`] / [`CrossFade`]).
///
/// (Needs the `openapp` umbrella crate, which this crate cannot depend on; the same example compiles as a doctest in `openapp` — see `_reactive_examples_doctest_anchor` in crates/openapp/src/lib.rs.)
/// ```ignore
/// use openapp::prelude::*;
///
/// #[derive(Clone, PartialEq)]
/// enum Tab { Home, Settings }
///
/// let tab = Signal::new(Tab::Home);
/// let _view = crossfade_from(tab, |t: &Tab| match t {
///     Tab::Home => container(),
///     Tab::Settings => container(),
/// });
/// ```
pub fn crossfade_from<K, W>(
    signal: impl Into<ReadSignal<K>>,
    build: impl Fn(&K) -> W + 'static,
) -> CrossFade<K>
where
    K: PartialEq + Clone + 'static,
    W: Widget + 'static,
{
    let signal = signal.into();
    crossfade(move || signal.get(), build)
}

// ═════════════════════════════════════════════════════════════════════════════
// phase5.3 p5-3-09 — `ForEach<K>`: the keyed reactive LIST (rich per-item
// composition). The SECOND public reactive node — PRESERVE-by-key (the opposite
// default to `Dynamic`'s RESET-on-key-change). Container plumbing mirrors the
// shipped `Column` exemplar field-for-field (`crates/openapp-widgets/src/
// column.rs`); only the child-id SOURCE differs — the ONE keyed mounted cache
// (`reactive_mount::KeyedMounts`) instead of `Column`'s static inline buffer.
// ═════════════════════════════════════════════════════════════════════════════

// w6-05b2-i: the per-key subtree entry and the keyed diff moved to
// `crate::reactive_mount` (`SubtreeEntry`, `KeyedMounts`) — ONE keyed mounted
// cache for ForEach and an item host's band rows.
use crate::reactive_mount::{KeyedMounts, MountSink, SubtreeEntry};

/// A keyed reactive **list** node: it watches a collection signal via the
/// `trigger` effect, projects each item to a key `K`, and on a key-SEQUENCE
/// change reconciles its rows by a keyed diff — surviving keys reuse their cached
/// subtree UNTOUCHED (state preserved), added keys mint fresh subtrees, removed
/// keys are torn down, and a pure reorder is a `child_ids` permutation with ZERO
/// mints / ZERO `remove_widget`s.
///
/// Construct via the free fn [`for_each`] (re-exported from the umbrella prelude);
/// do not name `ForEach` directly in app code beyond the return type.
///
/// # PRESERVE-by-key — the opposite default to [`Dynamic`]
///
/// A surviving key reuses its [`SubtreeEntry`] untouched, so its `WidgetId` +
/// child [`SignalScope`] + transient widget state all SURVIVE the rebuild. This
/// is the explicit ordered-cache contract, NOT id reuse (minted ids are
/// monotonic, never reused). A payload-only write that does not change the key
/// sequence is an EMPTY diff (zero churn) — which is why `for_each` keys on the
/// small user-chosen `K`, never on the whole item `T` (the "State-is-key" footgun
/// that rebuilds the whole list on any field change).
///
/// # The Eq/Hash wall — why generic over `K`, not `Box<dyn Any>`
///
/// `Box<dyn Widget>` is neither `Eq` nor `Hash`, so `ForEach` cannot key on the
/// produced widget. The resolution splits the reactive **key
/// projection** (`key`) from the **per-item build** (`view`): only the small
/// user-chosen key `K` ever crosses the diff/equality boundary. Each produced
/// widget is built once, boxed, handed to [`crate::WidgetArena::insert_dyn`]
/// immediately, and thereafter referenced ONLY by its minted [`WidgetId`]. A
/// `Box<dyn Any>` layout could not compile the `Eq + Hash` change-guard (you
/// cannot hash/compare two `dyn Any`) — which is exactly why `K` stays concrete.
///
/// # Reorder = pure permutation
///
/// A reorder of the key sequence (`[A,B,C] → [C,A,B]`) is a reordering of the
/// `child_ids` `Vec` ONLY: 0 mints, 0 `remove_widget`s. The connected
/// [`crate::shadow::ShadowTree`] reconcile picks up the new [`Self::children`]
/// order for free.
///
/// # Duplicate key ⇒ `debug_assert!` + keep-first
///
/// A duplicate key is a user error; `for_each` `debug_assert!`s in
/// debug + keep-first in release (it NEVER panics in release on user data — the
/// second occurrence of a key is skipped so the diff/cache stays 1:1). Index-as-
/// key destroys + rebuilds on every reorder — pass a STABLE per-item key.
///
/// # Lifecycle wiring (the substrate seams this rides — same as [`Dynamic`])
///
///   - [`Widget::register_children`] mints the INITIAL rows synchronously (it
///     has the `&mut WidgetArena` `insert_dyn` needs); the trigger effect is NOT
///     installed here (the per-`Runtime` `reactive_rebuild_queue` it captures is
///     unreachable from the arena-only hook).
///   - `mount` binds the one identity publication for deferred readers.
///   - [`Self::finalize`] — called once AFTER insert + `set_root` with a clone of
///     the window's `reactive_rebuild_queue` — installs the node-owned `trigger`
///     effect (the [`Runtime::subscribe_theme`] `Rc`-capture idiom). The trigger
///     reads `items()`+`key()` (subscribing to the collection signal) and, on a
///     projected key-SEQUENCE change vs `live_keys`, pushes `self_id` onto the
///     queue — recording intent ONLY (the swap runs in the Step-5 drain).
///
/// The trigger is created with [`openapp_signals::root_effect`] (the scope-ownership escape hatch) so an enclosing
/// transient build scope's drop can NEVER sweep it — it lives for the node's
/// WHOLE life. Each row's OWN effects are scope-owned under its [`SubtreeEntry`]
/// scope, so `ForEach` holds NO node-level `child_effects` `Vec`.
// The boxed erased closures (`Box<dyn Fn() -> Vec<(K, RowBuilder)>>` etc.) are a
// `clippy::type_complexity` hit; allow it here exactly as `Dynamic` does (the
// crate already allows the sibling erased-closure registries — arena.rs/runtime.rs
// module/targeted allows). A `type` alias would not simplify the public-facing
// `for_each` signature the SOURCE-PRESENCE witness pins.
//
// `T`-ERASURE (why no `T` generic on the node): the public `for_each<T, I, K, W>`
// is generic over the item type `T` and the per-item widget `W`, but `ForEach<K>`
// is generic over the KEY ONLY (the witness pins `-> ForEach<K>`). The two node-
// facing closures below erase `T`/`W` at the `for_each` boundary:
//   - `project` yields the key SEQUENCE alone (`Vec<K>`) — no `T` in the type;
//     the trigger's change-guard + the diff read it.
//   - `make_rows` yields, per item, its key paired with a DEFERRED builder thunk
//     (`Box<dyn FnOnce() -> Box<dyn Widget>>`) that captured the item by value —
//     so the item `T` is sealed inside the thunk, never in the node's type. The
//     thunk is invoked ONLY for an ADDED key (surviving keys' thunks are dropped
//     unused — PRESERVE-by-key never re-runs `view` for a surviving row).
#[allow(clippy::type_complexity)]
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct ForEach<K> {
    /// Projects the current key SEQUENCE (dup-key guarded — keep-first) WITHOUT
    /// building any widget. `Rc` so the `trigger` effect (a `'static` closure) can
    /// share it: the effect reads it to subscribe to the collection signal + get
    /// the sequence it compares against `live_keys`. The node also reads it in the
    /// effect-side guard; the diff itself reads the heavier `make_rows`.
    project: Rc<dyn Fn() -> Vec<K>>,
    /// Projects the current `(key, deferred-row-builder)` sequence (dup-key
    /// guarded — keep-first). Each builder thunk captured its item by value, so
    /// the diff invokes ONLY the added keys' thunks (PRESERVE-by-key never
    /// re-builds a surviving row). NOT `Rc`-shared into the effect (only the
    /// `&self`-reachable `register_children` / `rebuild` call it).
    make_rows: Box<dyn Fn() -> Vec<(K, Box<dyn FnOnce() -> Box<dyn Widget>>)>>,
    /// Mount-bound identity for deferred rebuilds; each firing reads its current
    /// read-only publication, cleared on severance and rebound on remount.
    self_id: crate::IdPublication,
    /// The keyed mounted rows (the ONE keyed cache): the
    /// ordered ids `children()` returns, the key baseline the trigger compares
    /// against, and the per-key subtrees — PRESERVE-by-key lives there.
    rows: KeyedMounts<K>,
    /// The node-owned keying effect — installed once in [`Self::finalize`], held
    /// for the node's WHOLE life, disposed by the node's own `Drop`. Created via
    /// [`openapp_signals::root_effect`] so a transient build scope's drop cannot sweep it.
    trigger: RefCell<Option<EffectHandle>>,
}

impl<K> ForEach<K>
where
    K: Eq + std::hash::Hash + Clone + 'static,
{
    /// Construct an un-inserted `ForEach` from the two erased node-facing closures
    /// the free fn [`for_each`] composed (`project` = key sequence only; `make_rows`
    /// = key + deferred per-item builder). The per-item produced widget `W` and the
    /// item type `T` are already erased inside those closures.
    #[allow(clippy::type_complexity)] // erased closures (see struct)
    fn new(
        project: Rc<dyn Fn() -> Vec<K>>,
        make_rows: Box<dyn Fn() -> Vec<(K, Box<dyn FnOnce() -> Box<dyn Widget>>)>>,
    ) -> Self {
        Self {
            project,
            make_rows,
            self_id: crate::IdPublication::new(),
            rows: KeyedMounts::new(),
            trigger: RefCell::new(None),
        }
    }

    /// Install the node-owned `trigger` effect, capturing a clone of the owning
    /// window's `reactive_rebuild_queue` (the [`Runtime::subscribe_theme`]
    /// `Rc`-capture idiom). Call ONCE, AFTER this node is inserted + `set_root` —
    /// so `self_id` is bound and the initial rows already minted by
    /// [`Self::register_children`].
    ///
    /// The trigger fires inside `SignalRuntime::flush()` every time a collection
    /// signal the `project()` read touches changes: it re-projects the key SEQUENCE
    /// (subscribing on the registration run) and, on a change vs `live_keys`, pushes
    /// `self_id` onto the captured queue. It records intent ONLY — the keyed diff
    /// runs in the Step-5 drain. Idempotent: a second call re-installs (the old
    /// `EffectHandle` drops first, disposing the prior effect). `&self`-only — the
    /// caller passes the clone, so the `Runtime` borrow is released before this call.
    #[doc(hidden)]
    pub fn finalize(&self, queue: Rc<RefCell<Vec<WidgetId>>>) {
        let project = Rc::clone(&self.project);
        let live_keys = self.rows.live_keys();
        crate::reactive_mount::install_key_change_trigger(
            &self.trigger,
            move || {
                // Track every read; rebuild owns the authoritative key update.
                let projected: Vec<K> = (project)();
                let prior = live_keys.borrow();
                *prior != projected
            },
            self.self_id.read_only(),
            queue,
        );
    }
}

/// ForEach's INITIAL rows mint through the realize funnel's own arena (the
/// hook fires under the funnel caller's live borrow).
struct FunnelRows<'a> {
    arena: &'a mut crate::WidgetArena,
}

impl MountSink<Box<dyn FnOnce() -> Box<dyn Widget>>> for FunnelRows<'_> {
    fn mint(&mut self, builder: Box<dyn FnOnce() -> Box<dyn Widget>>) -> Option<SubtreeEntry> {
        let (scope, id) = crate::reactive_mount::mint_in_funnel(self.arena, builder);
        Some(SubtreeEntry { id, scope })
    }
    fn retire(&mut self, _ids: &[WidgetId]) {
        // The initial realize has no mounted rows to retire.
    }
}

/// ForEach's rebuild rows mint through the ambient build arena and retire
/// through the runtime (see `Rebuildable::rebuild`).
struct RebuildRows<'c, 'a> {
    ctx: &'c mut RebuildCtx<'a>,
    self_id: Option<WidgetId>,
}

impl MountSink<Box<dyn FnOnce() -> Box<dyn Widget>>> for RebuildRows<'_, '_> {
    fn mint(&mut self, builder: Box<dyn FnOnce() -> Box<dyn Widget>>) -> Option<SubtreeEntry> {
        let (scope, id) = crate::reactive_mount::mint_in_ambient_arena(builder);
        if let Some(sid) = self.self_id {
            self.ctx.rt().arena_mut().record_parent_link(id, sid);
        }
        Some(SubtreeEntry { id, scope })
    }
    fn retire(&mut self, ids: &[WidgetId]) {
        self.ctx.rt().settle_focus_and_ime_for_teardown(ids);
        for &id in ids {
            self.ctx.rt().remove_widget(id);
            self.ctx.note_removed_root(id);
        }
    }
}

impl<K> Renderable for ForEach<K>
where
    K: Eq + std::hash::Hash + Clone + 'static,
{
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // No own paint — the runtime's `paint_subtree` recursion paints each row
        // via the arena `children()` traversal (a transparent container).
    }
}

impl<K> Widget for ForEach<K>
where
    K: Eq + std::hash::Hash + Clone + 'static,
{
    fn style_properties(&self) -> Option<&crate::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ForEach"
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        // The ordered row ids in key order (what shadow-reconcile,
        // `rebuild_tab_ring`, `parent_of`, and `remove_widget_now`'s recursive
        // walk all read). The reorder case rewrote ONLY this buffer.
        self.rows.children(out);
    }

    /// A vertical flex container — mirrors `Column::taffy_style_contribution` with
    /// `axis: Column`, `Start`-aligned, no gap/padding (a transparent list
    /// container; the rows themselves carry their own spacing). The connected
    /// shadow tree stacks the rows top-to-bottom.
    fn taffy_style_contribution(&self) -> Option<crate::TaffyStyleContribution> {
        Some(crate::TaffyStyleContribution::FlexContainer {
            axis: crate::FlexDirection::Column,
            gap: 0.0,
            padding: openapp_geo::Insets::default(),
            align: crate::AlignItems::Start,
            justify: crate::JustifyContent::Start,
        })
    }

    fn register_children(&mut self, arena: &mut crate::WidgetArena) {
        // Mint the INITIAL rows (mirrors `Column`'s drain step, but keyed). Run
        // `make_rows()` in a TRANSIENT (un-tracked) read — there is no active
        // computation here, so the read subscribes NOTHING; only the `trigger`
        // effect (installed later in `finalize`) subscribes the collection signal.
        // Build each row under its own fresh `SignalScope`, insert, populate the
        // cache + `child_ids` + seed `live_keys` in projection order. `make_rows`
        // already applied the keep-first dup guard, so the rows are 1:1 with keys.
        let rows = (self.make_rows)();
        self.rows.reconcile(rows, &mut FunnelRows { arena });
        // NB: the trigger effect is NOT installed here — `reactive_rebuild_queue`
        // lives on the `Runtime`, unreachable from this arena-only hook. The app
        // installs it via `finalize(queue)` after insert + `set_root`. Each row's
        // parent link is stamped by `insert_dyn`'s own `record_parent_links_for`
        // tail at the END of THIS `ForEach`'s insertion (the node IS resident then
        // and `children()` returns the row ids).
    }

    fn forget_child(&mut self, id: WidgetId) {
        // Order-preserving retain (the `Column` `forget_child` protocol) so
        // `WidgetArena::remove`'s parent-prune keeps `child_ids` in lockstep with
        // the slotmap.
        self.rows.forget(id);
    }

    fn mount(&self, mount: &crate::MountCtx<'_>) {
        crate::widget_internals::register_widget_probes::<Self>();
        mount.publish_id(&self.self_id);
    }
}

impl<K> crate::widget_internals::WidgetProbes for ForEach<K>
where
    K: Eq + std::hash::Hash + Clone + 'static,
{
    /// Opt IN to the Step-5 rebuild drain: `ForEach` IS a reactive node, so the
    /// drain's `as_rebuildable()`-discovery (`dispatch_rebuild`) must find it.
    fn as_rebuildable(&self) -> Option<&dyn Rebuildable> {
        Some(self)
    }
}

impl<K> Rebuildable for ForEach<K>
where
    K: Eq + std::hash::Hash + Clone + 'static,
{
    fn rebuild(&self, ctx: &mut RebuildCtx) {
        // The keyed diff is `KeyedMounts::reconcile` (card `w6-05b2-i`; the
        // steps below were this body's): re-run `make_rows()` (keep-first dup
        // guard inside) and diff against the mounted keys —
        //  1. an unchanged key sequence STOPS (a payload-only write: zero churn);
        //  2. ADD first (G1): each added key's builder runs under a fresh
        //     `SignalScope` through the ambient build arena (no arena borrow
        //     across the thunk, p7-3-05a), and its parent link is re-stamped
        //     DIRECTLY (this node is DETACHED during `dispatch_rebuild`); a
        //     surviving key's builder is dropped unused (PRESERVE-by-key);
        //  3. SETTLE FOCUS + IME for the leaving rows while they and their
        //     scopes are still alive (TD-teardown-ime-settle #6), then queue
        //     each one's deferred `remove_widget` and note it as a removed root
        //     (the drain's same-pass descendant-skip, G2); dropping the entry
        //     sweeps the row's EFFECTS, its handle-owned cells retire with the
        //     row widget;
        //  4. the ordered id list and key baseline become the new sequence (a
        //     pure permutation rewrites ONLY these).
        let rows = (self.make_rows)();
        let self_id = self.self_id.read_only().peek();
        if !self.rows.reconcile(rows, &mut RebuildRows { ctx, self_id }) {
            return;
        }
        // FORCE LAYOUT-DIRTY on this node (PLAN §2.3 step 6). LOAD-BEARING for
        // the PURE-REMOVAL case: nothing else flips the layout-dirty union the
        // skip gate reads, so the vacated pixels would not be re-laid-out.
        if let Some(sid) = self_id {
            ctx.rt()
                .arena_mut()
                .with_dirty_bits(sid, |b| b.mark_layout());
        }
    }

    /// reactive-swap-prod-fix: forward to the inherent `finalize`
    /// (unchanged; idempotent).
    fn install_reactive_trigger(&self, queue: Rc<RefCell<Vec<WidgetId>>>) {
        self.finalize(queue);
    }
}

/// Keyed reactive **list** (rich per-item composition). PRESERVE-by-key: each
/// item is a REAL interactive sub-widget-tree minted as actual arena
/// [`WidgetId`]s, and a surviving key keeps its subtree (and all its transient
/// state) UNTOUCHED across a collection change — the opposite default to
/// [`dynamic`]'s RESET-on-key-change.
///
/// - `items` is the reactive read of the collection (e.g. a `Signal<Vec<T>>`'s
///   `.get()`); the node subscribes to it through its trigger effect.
/// - `key` projects each item to its identity `K` (the per-item change-guard) —
///   pass a STABLE key (index-as-key destroys + rebuilds on every reorder).
/// - `view` builds one item's subtree (`&T` to match the documented
///   `item_template` shape).
///
/// A reorder of the key sequence is a pure `child_ids` permutation (0 mints, 0
/// removals); an insert mints exactly the new rows; a removal tears down exactly
/// the vacated rows; a payload-only write (the key sequence unchanged) is a no-op.
/// A duplicate key trips a `debug_assert!` in debug + is kept-first in release.
///
/// # Per-row state — minting inside `view` is SANCTIONED
///
/// PRESERVE-by-key makes `for_each` the one reactive node where minting state
/// inside the build closure is the INTENDED shape rather than a footgun. A
/// surviving key reuses its cached `SubtreeEntry` untouched and its per-item
/// builder thunk is DROPPED unused (`ForEach::rebuild` step 2), so **`view` is
/// never re-run for a surviving row** — and a payload-only write that leaves the
/// key sequence unchanged does not even reach the diff (the change-guard returns
/// before any row is touched). A `Signal::new(..)` / `derived(..)` written
/// inside `view` is therefore **minted ONCE PER KEY, not once per rebuild**, and
/// it persists for as long as that key stays in the collection — through
/// inserts, removals elsewhere and reorders alike.
///
/// It does not persist alone. The whole row rides its key: the row's
/// [`WidgetId`], its child [`SignalScope`] (hence every `effect` the `view`
/// closure created), and its transient widget state — a focused `TextField`'s
/// caret + content, hover/pressed pseudo-state — all survive the rebuild
/// untouched, because the diff simply never touches a surviving entry.
///
/// Reclaim needs no bookkeeping. When the key leaves the collection the diff
/// `remove_widget`s that row, the row widget drops the handles it carries, and
/// the cells retire on the next graveyard drain (handle ownership).
/// A `derived` handed straight to the row's own widget therefore retires exactly
/// when the row does — which is why the shape below is the recommended one.
///
/// (Needs the `openapp` umbrella crate, which this crate cannot depend on; the same example compiles as a doctest in `openapp` — see `_reactive_examples_doctest_anchor` in crates/openapp/src/lib.rs.)
/// ```ignore
/// use openapp::prelude::*;
///
/// #[derive(Clone)]
/// struct RowItem { id: u64 }
///
/// let rows = Signal::new(vec![RowItem { id: 1 }, RowItem { id: 2 }]);
///
/// // ✓ SANCTIONED — `expanded` is this ROW's state, minted once for key `r.id`.
/// //   `view` is not re-run while the key survives, so the row keeps whatever
/// //   the user did to it across every later collection change.
/// let _list = for_each(
///     move || rows.get(),
///     |r: &RowItem| r.id,
///     |_r: &RowItem| {
///         let expanded = Signal::new(false);
///         selectable_row(container()).selected(expanded)
///     },
/// );
/// ```
///
/// This is the exact OPPOSITE of [`dynamic`], whose `build`
/// DOES re-run on every key change: there the same statement mints a fresh cell
/// each rebuild and the user's edits vanish silently, which is what
/// the retained state argument of [`dynamic`] addresses. The rule is
/// per-node, not global — "never mint a signal in a view closure" is false here.
///
/// ## The one caveat — key EXIT then RE-ENTRY is a fresh row
///
/// Per-row state rides the KEY's residency, not the item's lifetime. Filtering a
/// row out and back in — or any remove-then-re-add — is a removal followed by an
/// addition, so `view` runs again and mints a BRAND-NEW cell: the row returns at
/// its initial value with no warning. (The same goes for the whole list if the
/// `ForEach` node itself is torn down, e.g. it sits inside a [`dynamic`] that
/// rebuilds.) State that must survive ABSENCE — a checked flag, a draft edit,
/// anything a user would be surprised to lose when a filter hides the row —
/// belongs on the ITEM's data or on app state, with `view` only READING it: the
/// `examples/todo` `TodoItem.done` pattern, spelled out under RESET below.
///
/// A corollary of the same "never re-run": a value read EAGERLY out of `&T` in
/// `view` is **frozen at build time**. `make_rows` runs in a transient
/// (un-tracked) read and a surviving row keeps the widget it was first built
/// with, so `text(t.title.get())` renders the title as of that row's first build
/// forever. To track payload changes the row must READ reactively — a
/// [`Signal`] carried on the item, or a `derived` over the collection.
///
/// # Per-item reactive state — what the per-item scope does and does not own
///
/// `view` runs inside a **transient per-item
/// [`SignalScope`](openapp_signals::SignalScope)**: each row's subtree is built
/// under a fresh scope that is DISPOSED when that row is REMOVED (a rebuild that
/// KEEPS the key leaves the entry, and therefore the scope, untouched — see
/// "Per-row state" above). Under V2 lifetimes that disposal sweeps
/// the row's
/// **effects, and only its effects**. Signal cells and `derived` units are owned
/// by their HANDLES, so:
///
/// * A `Signal::new(...)` / `derived(...)` minted inside `view` **survives** the
///   next diff for as long as a handle is held, and a `derived` keeps
///   recomputing (its closure owns clones of the signals it reads). Handing one
///   straight to the row widget — the shape below — is SAFE, and it is what
///   makes a per-row derived retire exactly when the row does.
/// * The row's `effect`s are swept by the scope drop, because an effect has no
///   mandatory handle-side owner.
///
/// This is the inverse of the retired V1 rule (`8a19219ef`). V1 swept the cells
/// with the scope, so a row-minted signal read later — at a11y publish, paint,
/// or layout — panicked. **That panic is not what this shape produces at HEAD**;
/// the hazards that remain are RESET and LEAK:
///
/// 1. **RESET.** A row that is REMOVED (or a `dynamic` key change) tears its
///    subtree down, so anything minted per-row starts over on the next build.
///    State that must SURVIVE the item's removal + re-add belongs on the item's
///    data or on app state — the `examples/todo` `TodoItem.done` pattern:
///
///    (Needs the `openapp` umbrella crate, which this crate cannot depend on; the same example compiles as a doctest in `openapp` — see `_reactive_examples_doctest_anchor` in crates/openapp/src/lib.rs.)
///    ```ignore
///    use openapp::prelude::*;
///
///    #[derive(Clone)]
///    struct RowItem { id: u64 }
///
///    let rows = Signal::new(vec![RowItem { id: 1 }]);
///    let sel = Signal::new(Some(1_u64));
///
///    // ✓ FINE at HEAD — the derived rides the row widget, so it lives exactly
///    //   as long as the row: the diff's teardown drops the row, which drops
///    //   the handle, which retires the derived. (Under V1 this leaked a frozen
///    //   cell.)
///    let _list = for_each(
///        move || rows.get(),
///        |r: &RowItem| r.id,
///        move |r: &RowItem| {
///            // HOIST THE CAPTURES. `view` is an `Fn`, and `Signal<T>` is an
///            // owning handle with NO `Copy` impl — reading `sel` straight out
///            // of the inner `move` closure is E0507. Copy the id out of the
///            // borrowed item for the same reason in reverse: a `move` closure
///            // that captured `r` would borrow `&RowItem` and could not be
///            // `'static` (E0521).
///            let id = r.id;
///            let sel = sel.clone();
///            selectable_row(container()).selected(derived(move || sel.get() == Some(id)))
///        },
///    );
///    ```
///
///    (Needs the `openapp` umbrella crate, which this crate cannot depend on; the same example compiles as a doctest in `openapp` — see `_reactive_examples_doctest_anchor` in crates/openapp/src/lib.rs.)
///    ```ignore
///    use openapp::prelude::*;
///
///    // ✓ ALSO GOOD, and the choice when the state must SURVIVE a remove/re-add:
///    //   the row OWNS its reactive cell; the view only READS it (cloning the
///    //   handle — `Signal<T>` is not `Copy`).
///    #[derive(Clone)]
///    struct RowItem { id: u64, selected: Signal<bool> }
///
///    // NOTE the constructor. `Signal::new` bounds its payload `T: Send`
///    // exactly so a value cannot own a handle, and `Signal<T>` is `!Send` — so
///    // a collection signal whose ITEMS carry cells does not typecheck through
///    // `Signal::new`. `Signal::new_shared_payload` is the one greppable
///    // spelling that permits it (and the one that accepts the payload-carried
///    // cycle risk); this is the `examples/todo` `TodoItem.done` shape.
///    let rows = Signal::new_shared_payload(
///        vec![RowItem { id: 1, selected: Signal::new(false) }],
///    );
///    let _list = for_each(
///        move || rows.get(),
///        |r: &RowItem| r.id,
///        |r: &RowItem| selectable_row(container()).selected(r.selected.clone()),
///    );
///    ```
///
/// 2. **LEAK.** Nothing sweeps a `derived` — only its last handle dropping
///    retires it. A per-row handle stashed in state that OUTLIVES the row (a
///    long-lived registry, a captured closure, app state) makes that row's
///    derived immortal: it keeps recomputing on every upstream write for the
///    life of the process. Hold a
///    [`WeakReadSignal`](openapp_signals::WeakReadSignal) in any registry that
///    must not extend a row's reactive lifetime.
///
/// The same model applies to every reactive node that builds under a per-build
/// child scope: [`dynamic`], `crossfade`, `show`, `suspend`. For a `dynamic`
/// whose control state must survive the swap, its `state` argument makes the
/// once/per-rebuild split syntactic.
///
/// Consumes a `openapp-signals` `Signal<Vec<T>>` / iterator ONLY — it does NOT
/// bridge `VecModel` / `Subscription` (the two reactivity channels stay
/// distinct; the `openapp-model` channel belongs to the
/// `VirtualList`/`ListView`/`TableView` widgets built ON this substrate). `ForEach`
/// is CAPPED at small/bounded N (each item is N real arena widgets; a 10k-item
/// `for_each` is a documented perf cliff, not a correctness bug).
///
/// (Needs the `openapp` umbrella crate, which this crate cannot depend on; the same example compiles as a doctest in `openapp` — see `_reactive_examples_doctest_anchor` in crates/openapp/src/lib.rs.)
/// ```ignore
/// use openapp::prelude::*;
///
/// #[derive(Clone)]
/// struct Todo { id: u64, text: String }
///
/// let todos = Signal::new(vec![Todo { id: 1, text: "buy milk".into() }]);
/// let _list = for_each(
///     move || todos.get(),
///     |t: &Todo| t.id,
///     |_t: &Todo| container(),
/// );
/// ```
// The two composed node-facing closures (`project` / `make_rows`) carry the
// erased `Rc<dyn Fn() -> Vec<K>>` / `Box<dyn Fn() -> Vec<(K, Box<dyn FnOnce()
// -> Box<dyn Widget>>)>>` types — a `clippy::type_complexity` hit on their local
// `let` annotations, allowed here for the same reason the struct + `Dynamic`'s
// builder allow it (a `type` alias would not simplify the witness-pinned public
// `for_each` signature, and the locals' types must be spelled to drive erasure).
#[allow(clippy::type_complexity)]
pub fn for_each<T, I, K, W>(
    items: impl Fn() -> I + 'static,
    key: impl Fn(&T) -> K + 'static,
    view: impl Fn(&T) -> W + 'static,
) -> ForEach<K>
where
    // `T: 'static` is REQUIRED (beyond the witness-pinned bounds): each per-item
    // builder thunk MOVES its item `T` by value and is boxed into a `'static`
    // `Box<dyn FnOnce() -> Box<dyn Widget>>`, so `T` may not borrow shorter-lived
    // data. It is additive to the spec'd where-clause — the SOURCE-PRESENCE witness
    // pins `I: IntoIterator<Item = T>` / `K: Eq + std::hash::Hash + Clone + 'static`
    // / `W: Widget + 'static` as fragments, all still present verbatim below.
    T: 'static,
    I: IntoIterator<Item = T>,
    K: Eq + std::hash::Hash + Clone + 'static,
    W: Widget + 'static,
{
    // `T`/`I`/`W` are erased HERE into the two node-facing closures (`ForEach<K>`
    // is key-only). `items` + `key` are shared between BOTH closures (`project`
    // reads them for the change-guard; `make_rows` reads them for the diff), so
    // wrap them in `Rc` and clone a handle into each. `view` is needed only by
    // `make_rows` (it builds widgets), so it rides an `Rc` captured there.
    let items = Rc::new(items);
    let key = Rc::new(key);
    let view = Rc::new(view);

    // `project` — the key SEQUENCE only (no widget built), with keep-first dup
    // dedup. Used by the trigger's change-guard + (re-)read at the top of the
    // diff. `I` collapses to a transient iterate; `T` is consumed item-by-item and
    // never stored, so neither leaks into the closure's type.
    let project: Rc<dyn Fn() -> Vec<K>> = {
        let items = Rc::clone(&items);
        let key = Rc::clone(&key);
        Rc::new(move || {
            let mut seen: std::collections::HashSet<K> = std::collections::HashSet::new();
            let mut ks: Vec<K> = Vec::new();
            for item in items().into_iter() {
                let k = key(&item);
                let is_new = seen.insert(k.clone());
                debug_assert!(
                    is_new,
                    "for_each: duplicate key in the item sequence — keys MUST be unique \
                     (keep-first in release; index-as-key is the usual cause — pass a STABLE \
                     per-item key). PLAN §5.1."
                );
                if is_new {
                    ks.push(k);
                }
                // else: keep-first — skip the duplicate occurrence (release path).
            }
            ks
        })
    };

    // `make_rows` — the key + a DEFERRED per-item builder thunk, same keep-first
    // dedup. Each thunk OWNS its item `T` (moved in) + a clone of the `view` `Rc`,
    // and erases `W` → `Box<dyn Widget>` when invoked. The diff invokes only the
    // ADDED keys' thunks (surviving keys' thunks are dropped unused), so `view`
    // never re-runs for a preserved row. `T`/`W` are both sealed inside the thunk.
    let make_rows: Box<dyn Fn() -> Vec<(K, Box<dyn FnOnce() -> Box<dyn Widget>>)>> = {
        let items = Rc::clone(&items);
        let key = Rc::clone(&key);
        Box::new(move || {
            let mut seen: std::collections::HashSet<K> = std::collections::HashSet::new();
            let mut out: Vec<(K, Box<dyn FnOnce() -> Box<dyn Widget>>)> = Vec::new();
            for item in items().into_iter() {
                let k = key(&item);
                let is_new = seen.insert(k.clone());
                debug_assert!(
                    is_new,
                    "for_each: duplicate key in the item sequence — keys MUST be unique \
                     (keep-first in release; index-as-key is the usual cause — pass a STABLE \
                     per-item key). PLAN §5.1."
                );
                if is_new {
                    let view = Rc::clone(&view);
                    let builder: Box<dyn FnOnce() -> Box<dyn Widget>> =
                        Box::new(move || view(&item).into_boxed_widget());
                    out.push((k, builder));
                }
                // else: keep-first — skip the duplicate occurrence (release path).
            }
            out
        })
    };

    ForEach::new(project, make_rows)
}

// ═════════════════════════════════════════════════════════════════════════════
// phase5.3 p5-3-12 — `show` / `suspend`: thin async/Suspense SUGAR over `dynamic`
// (the Leptos `<Show>` / `<Suspense>` shapes). Each is a `dynamic` keyed on a
// `bool` discriminant — NO new arena node, NO new `Rebuildable` impl, NO new
// lifecycle machinery. They ride the Phase-0/1 lifecycle (atomic swap, scope-
// swept disposal, no-leak, focus/IME teardown) UNCHANGED, so they RETURN the
// exact `Dynamic<bool>` node `dynamic` ships (the `Dynamic<bool>` return type is
// the load-bearing proof of thinness — a bespoke node would not satisfy it).
// ═════════════════════════════════════════════════════════════════════════════

/// The false-branch placeholder for [`show`]: a real arena leaf that paints
/// NOTHING and registers NO children. PRIVATE (module-local) — it is NOT a new
/// public widget type and never crosses the API boundary.
///
/// Why a module-local placeholder rather than a reused `openapp-widgets` leaf
/// (e.g. `Spacer`): `reactive.rs` is PRODUCTION code in `openapp-widget`, and
/// `openapp-widgets` (where `Spacer`/`Column`/… live) DEPENDS ON `openapp-widget`
/// — so a production use of `Spacer` here would be a build CYCLE. No production
/// zero-content leaf is reachable from this crate, so the minimal correct
/// realization mirrors the in-crate [`crate::Renderable`]-no-op exemplar
/// (`arena.rs`'s detach placeholder): a tiny private `EmptyShow` leaf. It
/// registers no children, so a `show` whose `cond` reads false renders a real
/// childless arena node — and the swap-out / swap-in path (the atomic
/// flip + deferred teardown) is the SAME as any other `dynamic` (it exercises the
/// force-layout-dirty path the pure-removal-style empty subtree needs).
struct EmptyShow;

impl Renderable for EmptyShow {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Paints nothing — the false branch is visually empty.
    }
}

impl Widget for EmptyShow {
    // Heat 3 / U5-1 c — a hidden `show` arm has no size.
    fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
        Some(crate::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&crate::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "EmptyShow"
    }
    // No `children()` override (default is empty) and no `register_children`
    // (no inline children to drain) — a genuine childless leaf.
}

/// PRIVATE type-erasure host for a `show`/`suspend` branch. [`dynamic`]'s build
/// closure is `Fn(&K, &S) -> W` for ONE concrete `W: Widget`, but `show`/`suspend`
/// each have TWO branches of DIFFERENT concrete types (`then()` vs [`EmptyShow`];
/// `loading()` vs `ready(&v)`). They unify by being boxed to `Box<dyn Widget>`
/// and wrapped in this single concrete host — the SAME pattern the B6 pixel
/// witness (`BoxedHost`) and [`Dynamic`] itself (its FillContainer pass-through)
/// use. NOT a new public widget type: it never crosses the API boundary (it is
/// the necessary erasure adapter `dynamic`'s mono-type build-closure shape
/// requires, not a surface addition). It is a transparent single-child FILL
/// wrapper — the arena registers the inner box as its one child, and the
/// runtime's `paint_subtree` recursion paints it.
struct ReactiveBranch {
    /// The wrapped branch widget, taken into the arena by `register_children`.
    inner: RefCell<Option<Box<dyn Widget>>>,
    /// The inner box's arena id after registration (the single child id).
    child: RefCell<Vec<WidgetId>>,
}

impl ReactiveBranch {
    fn new(inner: Box<dyn Widget>) -> Self {
        Self {
            inner: RefCell::new(Some(inner)),
            child: RefCell::new(Vec::new()),
        }
    }
}

impl Renderable for ReactiveBranch {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // No own paint — `paint_subtree` recursion paints the inner child.
    }
}

impl Widget for ReactiveBranch {
    fn style_properties(&self) -> Option<&crate::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ReactiveBranch"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.child.borrow().iter().copied());
    }
    /// A single-child FILL wrapper (mirrors `Dynamic::taffy_style_contribution`): the child
    /// fills this node's box, zero padding — a transparent geometry pass-through.
    fn taffy_style_contribution(&self) -> Option<crate::TaffyStyleContribution> {
        Some(crate::TaffyStyleContribution::FillContainer {
            border: openapp_geo::Insets::ZERO,
            padding: openapp_geo::Insets::default(),
            padding_start: 0.0,
            padding_end: 0.0,
            full_bleed_child: false,
            // Transparent geometry pass-through — no `.align()` builder; keep
            // the pre-amendment `Start`/`Start` (top-left) child anchor.
            // sizing-ssot-21 (S2): conservative `Some(TopLeft)` — the anchored
            // regime, byte-identical to pre-21 (S1 decoupling: the wrapper is
            // layout-TRANSPARENT via pass_through, never a `None`-regime fill).
            align: Some(openapp_geo::Alignment::TopLeft),
            // sizing-ssot-01 (S1): `ReactiveBranch` (`show`/`suspend`/
            // `loadable`) is a TRANSPARENT reactive wrapper — its fill intent
            // derives from its built child (resolver lands in sizing-ssot-02;
            // inert until then).
            pass_through: true,
        })
    }
    fn register_children(&mut self, arena: &mut crate::WidgetArena) {
        // Drain the wrapped box into the arena as the single child (the
        // `BoxedHost`/`Container` `register_children` idiom). phase7.3
        // `p7-3-05a`: this realize hook runs under the ambient build cx per the
        // caveat-3 contract (ADR §7.5/§10.2) — it fires inside `insert_dyn`
        // while the funnel caller's `RefCell` guard is live, so the insert
        // rides the funnel's own passed-down `&mut WidgetArena` (never a TLS
        // re-borrow); the box was already built, so no build closure runs here.
        if let Some(inner) = self.inner.borrow_mut().take() {
            let (id, _h) = arena.insert_dyn(inner);
            self.child.borrow_mut().push(id);
        }
    }
    fn forget_child(&mut self, id: WidgetId) {
        // Order-preserving retain (the `Container`/`Column` protocol) so the
        // arena's parent-prune keeps `child` in lockstep with the slotmap.
        self.child.borrow_mut().retain(|x| *x != id);
    }
}

/// Conditional rendering — render `then` when the condition reads true, an
/// empty placeholder when false. **Thin SUGAR over [`dynamic`] keyed on the `bool`**:
/// the change-guard is `bool: PartialEq` (a stable-true / stable-false read never
/// rebuilds — the [`Dynamic`] `last_key` guard fires for free).
///
/// # RESET-on-toggle
///
/// Toggling `false → true` mints a FRESH `then` subtree; the previous `then`'s
/// transient widget state (an in-progress edit, scroll position, hover/pressed
/// pseudo-state) is DISCARDED — this is [`dynamic`]'s RESET-on-key-change
/// semantics inherited verbatim. State that must SURVIVE a toggle
/// lives in a [`Signal`] declared OUTSIDE the `then` closure (so it is owned by an
/// enclosing scope, not the per-build child scope that drops on each swap),
/// exactly as for [`dynamic`].
///
/// Returns the exact [`Dynamic<bool>`](Dynamic) node `dynamic` ships — `show` adds
/// no new node type, so the whole swap lifecycle applies UNCHANGED.
///
/// (Needs the `openapp` umbrella crate, which this crate cannot depend on; the same example compiles as a doctest in `openapp` — see `_reactive_examples_doctest_anchor` in crates/openapp/src/lib.rs.)
/// ```ignore
/// use openapp::prelude::*;
///
/// let visible = Signal::new(true);
/// let _view = show(move || visible.get(), || container());
/// ```
// `#[rustfmt::skip]` on the signature ONLY: the SOURCE-PRESENCE witness
// (`spec_red_p5_3_suspend_show_api.rs`) pins the MULTI-LINE (one-param-per-line,
// trailing-comma) signature form — the same shape `dynamic`/`for_each` carry —
// but `show`'s single-line form happens to fit in 100 cols, so default rustfmt
// would collapse it and the witness's `pub fn show<W>( cond: …, … , ) ->
// Dynamic<bool>` substring would no longer match. Skipping fmt here keeps the
// canonical multi-line surface stable (the body below is normally formatted).
#[rustfmt::skip]
pub fn show<W>(
    cond: impl Fn() -> bool + 'static,
    then: impl Fn() -> W + 'static,
) -> Dynamic<bool>
where
    W: Widget + 'static,
{
    // Reduce to `dynamic`: the key IS the bool condition; the build renders `then`
    // when true, an empty placeholder when false. `dynamic`'s build closure is
    // `Fn(&K, &S) -> W2` for ONE concrete `W2: Widget`; the two arms have DIFFERENT
    // concrete types (`W` vs `EmptyShow`), so they box to `Box<dyn Widget>` and
    // unify in the single concrete `ReactiveBranch` host (the erasure adapter
    // `dynamic`'s mono-type build-closure shape requires).
    dynamic(
        // The condition becomes an explicit computed source.
        openapp_signals::derived(cond), (),
        move |&visible: &bool, _| -> ReactiveBranch {
            if visible {
                ReactiveBranch::new(then().into_boxed_widget())
            } else {
                ReactiveBranch::new(EmptyShow.into_boxed_widget())
            }
        },
    )
}

/// The payload [`suspend`] keys on — an async value that is either
/// still `Loading` or has resolved to `Ready(value)`. Re-exported from the
/// umbrella prelude so an app can construct a `Signal<SuspenseState<T>>` to drive
/// [`suspend`].
///
/// `Clone` is derived (gated on `T: Clone`) because [`suspend`] reads the state
/// out of the signal via [`Signal::get`], which clones; `PartialEq` (gated on
/// `T: PartialEq`) is derived for parity with the `suspend` where-bound and so an
/// app can compare states; `Debug` (gated on `T: Debug`) so a
/// `Signal<SuspenseState<T>>` write takes the value-carrying `Signal::set` path
/// (the DevTools Signal Backtrace payload). NONE of these is the `suspend`
/// change-guard KEY — `suspend` keys on the resolved-ness `bool`
/// (`matches!(state.get(), Ready(_))`), NOT the payload `T`.
#[derive(Clone, PartialEq, Debug)]
pub enum SuspenseState<T> {
    /// The async value has not resolved yet — `suspend` renders `loading`.
    Loading,
    /// The async value resolved to `value` — `suspend` renders `ready(&value)`.
    Ready(T),
}

/// Loading placeholder — render `loading` until `state` resolves to `Ready(v)`,
/// then `ready(&v)`. **Thin SUGAR over [`dynamic`] keyed on the resolved-ness
/// `bool`** (`matches!(state.get(), SuspenseState::Ready(_))`), NOT the payload
/// `T`.
///
/// # Keys on the resolved-`bool`, NOT the payload `T`
///
/// The deliberate design constraint: a payload-carrying key would rebuild the
/// `ready` subtree on EVERY field change of `T` (the state-as-key footgun).
/// Keying on the resolved-`bool` rebuilds EXACTLY ONCE at the
/// `Loading → Ready` transition; further `Ready(v')` writes that keep the `bool`
/// true do NOT rebuild — the `ready` subtree's OWN reactive bindings repaint it in
/// place. `T: Clone + PartialEq` is required only so the `build` closure can read
/// the resolved value OUT of the signal and so the surface composes with the
/// key/build split — NOT because `T` is the change-guard key. State that must
/// survive across the `Loading → Ready` transition lives in a [`Signal`] OUTSIDE
/// the `ready` closure.
///
/// # RESET-on-resolve
///
/// The `Loading → Ready` transition mints a fresh `ready` subtree (the previous
/// `loading` subtree's transient state is discarded) — [`dynamic`]'s
/// RESET-on-key-change semantics inherited verbatim.
///
/// Returns the exact [`Dynamic<bool>`](Dynamic) node `dynamic` ships.
///
/// (Needs the `openapp` umbrella crate, which this crate cannot depend on; the same example compiles as a doctest in `openapp` — see `_reactive_examples_doctest_anchor` in crates/openapp/src/lib.rs.)
/// ```ignore
/// use openapp::prelude::*;
///
/// #[derive(Clone, PartialEq)]
/// struct Profile {
///     name: String,
/// }
///
/// let state = Signal::new(SuspenseState::<Profile>::Loading);
/// let _view = suspend(state, || container(), |_p: &Profile| container());
/// ```
pub fn suspend<T, L, R>(
    state: impl Into<ReadSignal<SuspenseState<T>>>,
    loading: impl Fn() -> L + 'static,
    ready: impl Fn(&T) -> R + 'static,
) -> Dynamic<bool>
where
    T: Clone + PartialEq + 'static,
    L: Widget + 'static,
    R: Widget + 'static,
{
    let state: ReadSignal<SuspenseState<T>> = state.into();
    // Reduce to `dynamic`: the KEY is the resolved-ness bool (NOT the payload `T`
    // — PLAN §1.1 "do NOT ship State-is-key"); the BUILD re-reads `state` and
    // renders `loading()` while `Loading`, `ready(&v)` once `Ready(v)`. The two
    // arms have different concrete types (`L` vs `R`), so they unify to
    // `Box<dyn Widget>` here; `dynamic` erases that to its slot.
    dynamic(
        // `track`: project to the resolved-ness bool. Reads `state.get()` — this
        // subscribes the node's `trigger` effect to `state`, so a `SuspenseState`
        // write wakes the swap on the next flush. Keying on the bool means a
        // `Ready(v) → Ready(v')` write keeps the key `true` (no rebuild).
        openapp_signals::derived({
            let state = state.clone();
            move || matches!(state.get(), SuspenseState::Ready(_))
        }),
        (),
        move |&resolved: &bool, _| -> ReactiveBranch {
            // Re-read `state` for the value. Guard on BOTH the freshly-read state
            // AND the keyed `resolved` bool so a `build` that races a key edge
            // still renders the branch the key committed to. Both arms box to
            // `Box<dyn Widget>` and unify in the single `ReactiveBranch` host
            // (`dynamic`'s build closure is mono-type `Fn(&K, &S) -> W`).
            match state.get() {
                SuspenseState::Ready(v) if resolved => {
                    ReactiveBranch::new(ready(&v).into_boxed_widget())
                }
                _ => ReactiveBranch::new(loading().into_boxed_widget()),
            }
        },
    )
}

/// A five-state async-data primitive: the *value* side of async, the
/// generalisation of the render-only [`SuspenseState<T>`](SuspenseState). Unlike
/// `SuspenseState` (which keys on a resolved `bool`), `Loadable` carries the
/// resolved value `Ready(T)` AND the error `Failed(E)`, adds an `Idle`
/// (not-yet-started) state and a `Reloading(T)` state that keeps the prior value
/// while a refresh runs — so each of the five states is its own rendered subtree.
///
/// It is the payload the five-arm [`loadable`] render sugar keys on, and the type
/// a [`ScopedResource`](crate::ScopedResource) publishes through its `state()` signal.
///
/// `Clone` is derived (gated on the payloads being `Clone`) because [`loadable`]
/// reads the state out of the signal via [`Signal::get`], which clones; `PartialEq`
/// is derived for parity with the `loadable` where-bound and so an app can compare
/// states; `Debug` so a `Signal<Loadable<T, E>>` write takes the value-carrying
/// [`Signal::set`] path (the DevTools Signal Backtrace payload). NONE of these is
/// the [`loadable`] change-guard KEY — `loadable` keys on the DISCRIMINANT, NOT the
/// payloads (the same discipline [`suspend`] documents).
#[derive(Clone, PartialEq, Debug)]
pub enum Loadable<T, E> {
    /// The fetch has not been kicked off yet — `loadable` renders `idle`.
    Idle,
    /// A fetch is in flight; no value/error resolved yet — `loadable` renders
    /// `loading`.
    Loading,
    /// A refresh is in flight, carrying the PRIOR good value — `loadable` renders
    /// `reloading(&value)` (stale-while-revalidate). Unlike [`Loading`](Self::Loading)
    /// it does NOT blank the old data: [`refresh_keep_prior`](crate::ScopedResource::refresh_keep_prior)
    /// transitions `Ready(T) → Reloading(T) → Ready(new)` so the last-good value stays
    /// observable while the refresh runs.
    Reloading(T),
    /// The fetch resolved to a value — `loadable` renders `ready(&value)`.
    Ready(T),
    /// The fetch resolved to an error — `loadable` renders `failed(&error)`.
    Failed(E),
}

impl<T, E> Loadable<T, E> {
    /// Project to the five-way discriminant key the [`loadable`] sugar swaps on.
    /// A small `Copy + PartialEq` `u8` (0=Idle / 1=Loading / 2=Ready / 3=Failed /
    /// 4=Reloading) — keying on the DISCRIMINANT (not the payload) rebuilds the
    /// subtree exactly once per state transition; a `Ready(v) → Ready(v')` write
    /// that keeps the discriminant `Ready` does NOT rebuild.
    ///
    /// `Reloading` is appended as discriminant `4` so the existing `0..=3`
    /// numbering (which any external matcher already keys on) is UNCHANGED — only
    /// a new `4` is added.
    fn phase(&self) -> u8 {
        match self {
            Loadable::Idle => 0,
            Loadable::Loading => 1,
            Loadable::Ready(_) => 2,
            Loadable::Failed(_) => 3,
            Loadable::Reloading(_) => 4,
        }
    }
}

/// Render `idle`/`loading`/`reloading(&v)`/`ready(&v)`/`failed(&e)` per the current
/// [`Loadable`] discriminant — the five-arm generalisation of [`suspend`]. **Thin
/// SUGAR over [`dynamic`] keyed on the five-way discriminant**, NOT the payloads
/// `T`/`E`, so a [`Signal::set`] flip across any of the five states re-expresses the
/// rendered subtree TYPE.
///
/// # The `reloading` arm (stale-while-revalidate)
///
/// The `reloading: impl Fn(&T) -> RL` closure renders the [`Reloading(T)`](Loadable::Reloading)
/// state — the PRIOR good value carried while a refresh is in flight (set by
/// [`refresh_keep_prior`](crate::ScopedResource::refresh_keep_prior)). It takes the prior value
/// `&T` (the SAME shape as `ready`) precisely so the app composes `ready(data)` plus
/// a veil overlay in one expression — e.g. `stack().child(view(data)).child(veil())`
/// using the z-layered `Stack` container. The framework supplies the prior payload
/// and the slot; the app composes the overlay (this keeps `loadable` a primitive — a
/// render multiplexer — not a styled component). Without this arm, a fresh
/// `Reloading(v)` write would fall through to `idle` and the old content would
/// vanish (the OPPOSITE of stale-while-revalidate).
///
/// # Keys on the five-way discriminant, NOT the payloads
///
/// A payload-carrying key would rebuild the `ready`/`reloading`/`failed` subtree on
/// EVERY field change of `T`/`E` (the state-as-key footgun [`suspend`] documents). Keying on the discriminant rebuilds EXACTLY ONCE per state
/// transition; further `Ready(v')` (or `Reloading(v')`) writes that keep the
/// discriminant do NOT rebuild — the arm's OWN reactive bindings repaint it in place.
/// `T: Clone + PartialEq` / `E: Clone + PartialEq` are required only so the `build`
/// closure can read the resolved value/error OUT of the signal — NOT because they
/// are the change-guard key. State that must survive a transition lives in a
/// [`Signal`] OUTSIDE the per-arm closures.
///
/// # RESET-on-transition
///
/// Each discriminant transition mints a fresh subtree (the previous arm's transient
/// state is discarded) — [`dynamic`]'s RESET-on-key-change semantics inherited
/// verbatim.
///
/// Returns the [`Dynamic<u8>`](Dynamic) node `dynamic` ships, keyed on the
/// discriminant — `loadable` adds no new node type, so the entire swap lifecycle
/// applies UNCHANGED.
///
/// (Needs the `openapp` umbrella crate, which this crate cannot depend on; the same example compiles as a doctest in `openapp` — see `_reactive_examples_doctest_anchor` in crates/openapp/src/lib.rs.)
/// ```ignore
/// use openapp::prelude::*;
///
/// #[derive(Clone, PartialEq)]
/// struct Profile {
///     name: String,
/// }
///
/// let state = Signal::new(Loadable::<Profile, String>::Idle);
/// let _view = loadable(
///     state,
///     || container(),
///     || container(),
///     |_p: &Profile| container(), // reloading: render the prior value (+ veil)
///     |_p: &Profile| container(),
///     |_e: &String| container(),
/// );
/// ```
pub fn loadable<T, E, I, L, RL, R, F>(
    state: impl Into<ReadSignal<Loadable<T, E>>>,
    idle: impl Fn() -> I + 'static,
    loading: impl Fn() -> L + 'static,
    reloading: impl Fn(&T) -> RL + 'static,
    ready: impl Fn(&T) -> R + 'static,
    failed: impl Fn(&E) -> F + 'static,
) -> Dynamic<u8>
where
    T: Clone + PartialEq + 'static,
    E: Clone + PartialEq + 'static,
    I: Widget + 'static,
    L: Widget + 'static,
    RL: Widget + 'static,
    R: Widget + 'static,
    F: Widget + 'static,
{
    let state: ReadSignal<Loadable<T, E>> = state.into();
    // Reduce to `dynamic`: the KEY is the five-way discriminant `u8` (NOT the
    // payloads `T`/`E` — PLAN §1.1 "do NOT ship State-is-key"); the BUILD re-reads
    // `state` and renders the arm the discriminant committed to. The five arms have
    // different concrete types (`I`/`L`/`RL`/`R`/`F`), so they unify to
    // `Box<dyn Widget>` here; `dynamic` erases that to its slot via the single
    // `ReactiveBranch` host.
    dynamic(
        // `track`: project to the five-way discriminant. Reads `state.get()` — this
        // subscribes the node's `trigger` effect to `state`, so a `Loadable` write
        // wakes the swap on the next flush. Keying on the discriminant means a
        // `Ready(v) → Ready(v')` write keeps the key `2` (no rebuild); a
        // `Reloading(v) → Reloading(v')` write keeps the key `4` (the `reloading`
        // subtree's own reactive bindings repaint in place — no rebuild).
        openapp_signals::derived({
            let state = state.clone();
            move || state.get().phase()
        }),
        (),
        move |&phase: &u8, _| -> ReactiveBranch {
            // Re-read `state` for the payload. Guard on BOTH the freshly-read state
            // AND the keyed `phase` discriminant so a `build` that races a key edge
            // still renders the arm the key committed to (mirrors `suspend`'s
            // `if resolved` guard). Each arm boxes to `Box<dyn Widget>` and unifies
            // in the single `ReactiveBranch` host (`dynamic`'s build closure is the
            // mono-type `Fn(&K, &S) -> W`).
            //
            // The `Reloading(v)` arm (discriminant `4`) renders the PRIOR good value
            // `&v` — the app composes `ready(data)` plus a veil overlay
            // (stale-while-revalidate; DECISIONS.md §D-B1). It is ordered BEFORE the
            // `_ => idle()` wildcard so a fresh `Reloading(v)` write renders the
            // prior value rather than silently falling through to `idle` (which would
            // make the old content vanish — the OPPOSITE of SWR).
            match state.get() {
                Loadable::Ready(v) if phase == 2 => {
                    ReactiveBranch::new(ready(&v).into_boxed_widget())
                }
                Loadable::Failed(e) if phase == 3 => {
                    ReactiveBranch::new(failed(&e).into_boxed_widget())
                }
                Loadable::Loading if phase == 1 => {
                    ReactiveBranch::new(loading().into_boxed_widget())
                }
                Loadable::Reloading(v) if phase == 4 => {
                    ReactiveBranch::new(reloading(&v).into_boxed_widget())
                }
                _ => ReactiveBranch::new(idle().into_boxed_widget()),
            }
        },
    )
}

// Private fetch driver. Public reads always register an explicit scope owner.
#[must_use = "Register the driver with an OwnedResource guard so scope disposal retires its work"]
pub(crate) struct ResourceDriver<T, E>
where
    T: Send + 'static,
    E: Send + 'static,
{
    owner: openapp_signals::ScopeContext,
    fetcher: Rc<dyn Fn() -> LocalBoxFuture<'static, Loadable<T, E>>>,
    state: Signal<Loadable<T, E>>,
    generation: Rc<Cell<u64>>,
    handle: Rc<RefCell<Option<CancelHandle>>>,
    alive: Rc<Cell<bool>>,
    effect_handle: RefCell<Option<EffectHandle>>,
    latest: Signal<Option<T>>,
    loading: Signal<bool>,
    phase: Signal<crate::TaskPhase>,
}

impl<T, E> ResourceDriver<T, E>
where
    T: Send + 'static,
    E: Send + 'static,
{
    pub fn new_tracked(
        fetcher: impl Fn() -> LocalBoxFuture<'static, Loadable<T, E>> + 'static,
    ) -> Self
    where
        T: Clone,
    {
        let fetcher: Rc<dyn Fn() -> LocalBoxFuture<'static, Loadable<T, E>>> = Rc::new(fetcher);
        let resource = ResourceDriver {
            owner: openapp_signals::ScopeContext::current()
                .expect("read driver requires explicit owner"),
            fetcher,
            state: Signal::new(Loadable::Loading),
            generation: Rc::new(Cell::new(0)),
            handle: Rc::new(RefCell::new(None)),
            alive: Rc::new(Cell::new(true)),
            effect_handle: RefCell::new(None),
            latest: Signal::new(None),
            loading: Signal::new(true),
            phase: Signal::new(crate::TaskPhase::Running),
        };

        let fetcher = Rc::clone(&resource.fetcher);
        let generation = Rc::clone(&resource.generation);
        let handle = Rc::clone(&resource.handle);
        let alive = Rc::clone(&resource.alive);
        let state = resource.state.clone();
        let latest = resource.latest.clone();
        let loading = resource.loading.clone();
        let phase = resource.phase.clone();

        let effect_handle = guarded_effect(move || {
            Self::spawn_fetch_into(
                &fetcher,
                &generation,
                state.clone(),
                &handle,
                &alive,
                latest.clone(),
                loading.clone(),
                phase.clone(),
                /* bump */ true,
            );
        });
        *resource.effect_handle.borrow_mut() = Some(effect_handle);
        resource
    }

    pub fn phase(&self) -> ReadSignal<crate::TaskPhase> {
        self.phase.read_only()
    }

    pub fn refetch(&self)
    where
        T: Clone,
    {
        if !self.alive.get() {
            return;
        }
        self.generation.set(self.generation.get() + 1);
        self.state.set(Loadable::Loading);
        self.loading.set(true);
        self.spawn_fetch();
    }

    pub fn latest_signal(&self) -> ReadSignal<Option<T>> {
        self.latest.read_only()
    }

    pub fn state_signal(&self) -> ReadSignal<Loadable<T, E>> {
        self.state.read_only()
    }

    pub fn loading_signal(&self) -> ReadSignal<bool> {
        self.loading.read_only()
    }

    pub fn refetch_keep_prior(&self)
    where
        T: Clone,
        E: Clone,
    {
        if !self.alive.get() {
            return;
        }
        Self::mark_reloading(&self.generation, &self.state, &self.loading);
        self.spawn_fetch();
    }

    /// Start a new request generation that keeps the last good value visible:
    /// `Ready(v)` / `Reloading(v)` become `Reloading(v)`, anything else `Loading`.
    fn mark_reloading(
        generation: &Cell<u64>,
        state: &Signal<Loadable<T, E>>,
        loading: &Signal<bool>,
    ) where
        T: Clone,
        E: Clone,
    {
        generation.set(generation.get() + 1);
        match state.get() {
            Loadable::Ready(v) | Loadable::Reloading(v) => {
                state.set(Loadable::Reloading(v));
            }
            _ => {
                state.set(Loadable::Loading);
            }
        }
        loading.set(true);
    }

    pub fn auto_refresh(&self, period: Option<Duration>) -> crate::timer::IntervalHandle
    where
        T: Clone,
        E: Clone,
    {
        let owner = self.owner.clone();
        let fetcher = Rc::clone(&self.fetcher);
        let generation = Rc::clone(&self.generation);
        let handle_slot = Rc::clone(&self.handle);
        let alive = Rc::clone(&self.alive);
        let state = self.state.clone();
        let latest = self.latest.clone();
        let loading = self.loading.clone();
        let phase = self.phase.clone();

        let h = crate::timer::interval_while(
            period.unwrap_or_else(|| Duration::from_secs(1)),
            move || {
                if !alive.get() {
                    return false;
                }
                // A fetch slower than the period keeps running: starting another
                // would cancel it, and no fetch would ever finish.
                if loading.peek() {
                    return true;
                }
                // A periodic refresh keeps the prior value visible
                // (stale-while-revalidate), exactly as `refetch_keep_prior`.
                owner.try_run(|| {
                    Self::mark_reloading(&generation, &state, &loading);
                    Self::spawn_fetch_into(
                        &fetcher,
                        &generation,
                        state.clone(),
                        &handle_slot,
                        &alive,
                        latest.clone(),
                        loading.clone(),
                        phase.clone(),
                        /* bump */ false,
                    )
                });
                true
            },
        );
        if period.is_none() {
            h.set_period(None);
        }
        h
    }

    fn spawn_fetch(&self)
    where
        T: Clone,
    {
        Self::spawn_fetch_into(
            &self.fetcher,
            &self.generation,
            self.state.clone(),
            &self.handle,
            &self.alive,
            self.latest.clone(),
            self.loading.clone(),
            self.phase.clone(),
            /* bump */ false,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_fetch_into(
        fetcher: &Rc<dyn Fn() -> LocalBoxFuture<'static, Loadable<T, E>>>,
        generation: &Rc<Cell<u64>>,
        state: Signal<Loadable<T, E>>,
        handle: &Rc<RefCell<Option<CancelHandle>>>,
        alive: &Rc<Cell<bool>>,
        latest: Signal<Option<T>>,
        loading: Signal<bool>,
        phase: Signal<crate::TaskPhase>,
        bump: bool,
    ) where
        T: Clone,
    {
        if !alive.get() {
            return;
        }
        if let Some(previous) = handle.borrow_mut().take() {
            previous.cancel();
        }
        if bump {
            generation.set(generation.get() + 1);
            state.set(Loadable::Loading);
            loading.set(true);
        }
        let born = generation.get();
        let generation_for_completion = Rc::clone(generation);
        let alive_for_completion = Rc::clone(alive);
        phase.set(crate::TaskPhase::Running);
        let guard = ReadRunGuard {
            alive: alive.clone(),
            generation: generation.clone(),
            born,
            loading: loading.clone(),
            phase: phase.clone(),
        };
        let fut = fetcher();
        let new_handle = spawn_local(async move {
            let _guard = guard;
            if !alive_for_completion.get() || born != generation_for_completion.get() {
                return;
            }
            let resolved = fut.await;
            if !alive_for_completion.get() {
                return; // disposed → drop the result, no write lands
            }
            if born == generation_for_completion.get() {
                if let Loadable::Ready(v) = &resolved {
                    latest.set(Some(v.clone()));
                }
                phase.set(if matches!(resolved, Loadable::Ready(_)) {
                    crate::TaskPhase::Succeeded
                } else {
                    crate::TaskPhase::Failed
                });
                loading.set(false);
                state.set(resolved);
            }
        });
        *handle.borrow_mut() = Some(new_handle);
    }

    pub(crate) fn retire(&self) {
        abort_resource_fetch(&self.alive, &self.handle);
        self.loading.set(false);
        self.phase.set(crate::TaskPhase::Retired);
    }
}

impl<T, E> Drop for ResourceDriver<T, E>
where
    T: Send + 'static,
    E: Send + 'static,
{
    fn drop(&mut self) {
        abort_resource_fetch(&self.alive, &self.handle);
        self.loading.set(false);
        self.phase.set(crate::TaskPhase::Retired);
    }
}

fn abort_resource_fetch(alive: &Rc<Cell<bool>>, handle: &Rc<RefCell<Option<CancelHandle>>>) {
    alive.set(false);
    if let Some(h) = handle.borrow_mut().take() {
        h.cancel();
    }
}

struct ReadRunGuard {
    alive: Rc<Cell<bool>>,
    generation: Rc<Cell<u64>>,
    born: u64,
    loading: Signal<bool>,
    phase: Signal<crate::TaskPhase>,
}
impl Drop for ReadRunGuard {
    fn drop(&mut self) {
        if self.alive.get() && self.generation.get() == self.born && self.loading.peek() {
            self.loading.set(false);
            self.phase.set(crate::TaskPhase::Interrupted);
        }
    }
}

// ═════════════════════════════════════════════════════════════════════════════
// phase5.3 p5-3-05 — the throwaway `RebuildProbe` (the Phase-0 DoD harness node).
//
// NOT a public API: gated `#[cfg(any(test, feature = "__test-support"))]` so it
// compiles only for the crate's own tests + downstream `__test-support` consumers,
// never the release surface. It is the minimal `Rebuildable` node the SA32
// no-leak / trace-order / nested-orphan / stale-write behavioral witnesses (B1,
// B2, B4, B5) drive — built to make EVERY SA32 registry column MOVE on a swap so
// a leak in any one of them is detectable:
//
//   - arena / `widget_to_node` / live-Taffy / shadow-Taffy : it mints ONE child
//     widget per build and tears the old one down through the real drain.
//   - signal / derived / effect CELL counts : its `build` creates exactly ONE
//     `Signal` + ONE `derived` + ONE `effect`, and — THIS IS THE POINT — each of
//     the three is retired by a DIFFERENT owner under V2 lifetimes (ARCH §4.3),
//     which is why the probe has to park two handles in its `ChildBundle`
//     instead of letting one scope drop sweep everything:
//       * the `effect` is SCOPE-owned (the guard-less `effect` hands it to its scope),
//         so the per-build `SignalScope` drop disposes it (D1 mechanism-C sweep);
//       * the `derived` is HANDLE-owned (F-B, `8a19219ef`) — NO scope sweeps it;
//         its `ReadSignal` rides `ChildBundle::_derived_out` and the bundle drop
//         is what retires the pair on the graveyard drain;
//       * the `Signal` is HANDLE-owned too, retired by `ChildBundle::signal`
//         (plus the effect closure's captured clone dying with the effect).
//     See `ChildBundle`'s "who retires what" rustdoc — it is the SSOT for this,
//     and `build_one`'s body repeats it at the mint site. Writing the derived as
//     a throwaway `let _d = derived(…)` inside the build closure (the V1 shape,
//     when the scope did own the recompute) drops its handle at the end of the
//     build and makes every consumer's `derived_count()` column VACUOUS.
//     The `effect_count()` column is load-bearing — a leaked, inert effect cell
//     is invisible to flush/edge-count witnesses; only the per-kind cell count
//     catches it.
//   - interception entries : it registers ONE interceptor per build (node-held
//     handle) and disposes it on teardown. The interception column is the OTHER
//     load-bearing one — an interceptor dangle is invisible to the arena/widget/
//     cell counts (PLAN §3.1 / R4).
//   - Q40 widget-subscription EDGES : it subscribes `self_id` to the build's
//     `Signal` (a real `(widget, signal)` edge). Under V2 the OLD edge is freed
//     when the old build's signal CELL is reclaimed — the bundle's handle drop
//     queues the cell, and the graveyard drain's `dispose_signal_cell`
//     (graph.rs) scrubs that one `(widget, signal)` pair out of
//     `widget_to_signals`. NOT by the scope drop: `ScopeCell::signals` is dead in
//     V2 (nothing registers a signal into a scope — scope.rs says so at the
//     `g.signals.remove` loop), so `SignalScope::drop`'s `unregister_widget`
//     trampoline iterates an empty list and unregisters nobody.
//
// The probe deliberately re-stamps the new child's parent link via the DIRECT
// `record_parent_link(child, self_id)` (NOT `record_parent_links_for(self_id)`):
// during `dispatch_rebuild` the probe is DETACHED from its slot (a placeholder
// occupies it so the slot/id/parent_of survive without aliasing `&mut Runtime`),
// so a self-`children()` read would see the placeholder's empty list.
//
// ── D2 stale-write contract, V2 form (BINDING; the B5 witness pins it) ───────
//
// A `Signal<T>` is an OWNING handle and no scope owns a signal cell, so holding the handle is what
// keeps the cell alive. A "stale" write through a still-held handle SUCCEEDS
// against the ORIGINAL cell — the one that handle owns, which is a DIFFERENT
// cell from any live successor's. The contract is the anti-corruption
// half: the write must never reach a LIVE SUCCESSOR's cell. Cells are only
// reclaimed once their LAST handle drops, and SlotMap keys are versioned, so a
// recycled index can never be aliased by a surviving handle. The B5 witness
// (`behav_p5_3_stale_write_fail_clean.rs`) pins exactly that: the stale `.set`
// succeeds into its own cell AND leaves the live successor's value untouched
// after 40 further swaps have churned the SlotMap.
//
// The weak-capture guidance therefore SOFTENS but does not vanish. Production
// code that captures a subtree-owned `Signal` into a closure which may OUTLIVE
// the subtree (a worker-thread `main_thread_post` closure, an external
// timer/channel — the R2 residual) no longer risks a panic or corruption, but it
// does keep the cell ALIVE for as long as the closure lives (a strong capture is
// a retention), and its writes land somewhere nothing is watching. Prefer
// [`WeakSignal`](openapp_signals::WeakSignal) + an explicit `upgrade()` for that
// shape (`openapp_signals::WeakSignal`, `upgrade() -> Option<Signal<T>>`): it
// drops the retention and gives the caller a truthful liveness answer.
// ═════════════════════════════════════════════════════════════════════════════

#[cfg(any(test, feature = "__test-support"))]
pub use probe::{RebuildProbe, RebuildProbeChild};

#[cfg(any(test, feature = "__test-support"))]
mod probe {
    use super::{RebuildCtx, Rebuildable};
    use crate::{EventFilter, InterceptorHandle, PaintCtx, Renderable, Runtime, Widget};
    use openapp_geo::{Size, WidgetId};

    use openapp_signals::{
        derived, effect, FieldTag, ReadSignal, Signal, SignalRuntime, SignalScope,
    };
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    /// The leaf child the probe mints per build. A plain no-op widget — its only
    /// job is to occupy an arena slot + Taffy node so the arena/widget/Taffy/
    /// shadow columns move on a swap.
    pub struct RebuildProbeChild;

    impl Renderable for RebuildProbeChild {
        fn paint(
            &self,
            _ctx: &mut PaintCtx<'_>,
            _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }

    impl Widget for RebuildProbeChild {
        fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
            Some(crate::IntrinsicSize::new(Size {
                width: 1.0,
                height: 1.0,
            }))
        }
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }

        fn type_name(&self) -> &'static str {
            "RebuildProbeChild"
        }
    }

    /// One per-build bundle of tracked resources: the child widget id, the
    /// build's `SignalScope`, the build's keying signal, the build's derived
    /// handle, and the interceptor handle.
    ///
    /// **Who retires what** (the bundle is the unit of
    /// per-build ownership, and DROPPING THE WHOLE BUNDLE is what returns every
    /// reactive column to baseline):
    ///
    /// * `scope` drop disposes the build's **effect** — and ONLY the effect.
    ///   It does NOT touch this build's signal, derived, or
    ///   Q40 edge: `ScopeCell::signals` is dead in V2, so the scope-drop
    ///   `unregister_widget` trampoline iterates an empty list.
    /// * `_derived_out` drop retires the build's **derived** — output cell *and*
    ///   recompute, together, on the graveyard drain. No scope sweeps a derived
    ///   (F-B); this field is the derived's entire lifetime.
    /// * `signal` drop (plus the effect closure's captured clone dying with the
    ///   effect) retires the build's **signal cell** the same handle-owned way —
    ///   and THAT reclaim is also what frees the **Q40 edge** `self_id` holds on
    ///   `signal`: the graveyard drain's `dispose_signal_cell` scrubs the one
    ///   `(widget, signal)` pair out of `widget_to_signals` (a single-signal
    ///   scrub, not a wholesale `unregister_widget`).
    struct ChildBundle {
        child_id: WidgetId,
        scope: SignalScope,
        signal: Signal<u64>,
        /// The build's `derived` handle — see the type-level note. Parked here
        /// (rather than dropped at the end of `build_one`) so the derived's
        /// lifetime is the BUILD's, which is what makes every consumer's
        /// `derived_count()` no-leak column non-vacuous.
        _derived_out: ReadSignal<u64>,
        interceptor: InterceptorHandle,
    }

    /// The throwaway reactive node. Holds its mutable state behind `Cell`/`RefCell`
    /// (a reactive node is interior-mutable — its `Rebuildable::rebuild` is `&self`).
    pub struct RebuildProbe {
        /// Mount-bound identity for deferred rebuilds, cleared on severance.
        self_id: crate::IdPublication,
        /// The current build's resource bundle. `None` between `new()` and the
        /// initial `finalize_after_insert` (the first build).
        current: RefCell<Option<ChildBundle>>,
        /// Monotonic build counter — distinct per swap (a distinct "key").
        build_no: Cell<u64>,
        /// A clone of the owning `Runtime`'s `reactive_rebuild_queue` (the
        /// `subscribe_theme` Rc-capture idiom). `request_swap` pushes `self_id`
        /// onto it so the next tick's Step-5 drain reaches this node.
        queue: RefCell<Option<Rc<RefCell<Vec<WidgetId>>>>>,
        /// Test knob: if set, the NEXT `rebuild` performs a PURE-REMOVAL swap
        /// (tear the old child down, mint NO replacement) — exercises the
        /// force-layout path so the nothing-dirty skip gate cannot swallow
        /// the swap (R6). Auto-clears after firing.
        pure_removal_next: Cell<bool>,
        /// Test knob (B5): if set, the NEXT build's `effect` captures the PREVIOUS
        /// build's (about-to-be-dropped) `Signal` and writes to it — a stale write
        /// against a scope dropped in the same step. Auto-clears after firing.
        arm_stale_write: Cell<bool>,
        /// B5 scratch: the previous build's signal, stashed so the test can drive
        /// a stale `.set()` against it AFTER its owning scope dropped.
        stale_signal: RefCell<Option<Signal<u64>>>,
        /// B4 (nested-orphan): when set, the NEXT build mints an INNER
        /// [`RebuildProbe`] as its child (instead of a leaf [`RebuildProbeChild`]),
        /// captures the inner's queue clone, and enqueues the inner's own initial
        /// build. The harness reads back the inner's id via `last_inner_child_id`
        /// to enqueue BOTH outer + inner in the same frame and assert the
        /// descendant-skip fires. `None` ⇒ leaf child (the default B1/B2/B5 shape).
        nest_inner_queue: RefCell<Option<Rc<RefCell<Vec<WidgetId>>>>>,
        /// B4 scratch: the id of the inner `RebuildProbe` minted by the last
        /// nested build (so the harness can enqueue it + assert its baseline).
        last_inner_child_id: Cell<Option<WidgetId>>,
    }

    impl Default for RebuildProbe {
        fn default() -> Self {
            Self::new()
        }
    }

    impl RebuildProbe {
        /// Construct a fresh, un-inserted probe. Insert it via
        /// `arena_mut().insert_dyn(Box::new(probe))`, `set_root`, then call
        /// `Self::finalize_after_insert` to build the initial child + cells.
        pub fn new() -> Self {
            Self {
                self_id: crate::IdPublication::new(),
                current: RefCell::new(None),
                build_no: Cell::new(0),
                queue: RefCell::new(None),
                pure_removal_next: Cell::new(false),
                arm_stale_write: Cell::new(false),
                stale_signal: RefCell::new(None),
                nest_inner_queue: RefCell::new(None),
                last_inner_child_id: Cell::new(None),
            }
        }

        /// B4 — configure this probe so its NEXT build mints an INNER
        /// [`RebuildProbe`] child (capturing `inner_queue` so the inner can be
        /// enqueued for its own rebuild). Pass the SAME `reactive_rebuild_queue`
        /// clone the outer uses (one window, one queue). Read the minted inner's
        /// id via [`Self::last_inner_child_id`].
        pub fn set_nested_inner_queue(&self, inner_queue: Rc<RefCell<Vec<WidgetId>>>) {
            *self.nest_inner_queue.borrow_mut() = Some(inner_queue);
        }

        /// B4 — the id of the INNER `RebuildProbe` minted by the most recent
        /// nested build (so the harness can enqueue it + assert it stays at
        /// baseline after the outer tears it down).
        pub fn last_inner_child_id(&self) -> Option<WidgetId> {
            self.last_inner_child_id.get()
        }

        /// B4 — stop nesting: the NEXT build mints a plain LEAF child again. The
        /// harness clears this before the outer's tear-down swap so that swap does
        /// not mint ANOTHER inner probe (which would re-enqueue + churn the
        /// effect/arena baselines), keeping the descendant-skip assertion clean.
        pub fn clear_nested_inner(&self) {
            *self.nest_inner_queue.borrow_mut() = None;
        }

        /// The probe's canonical id once inserted (the harness uses it for the Q40
        /// / arena / bounds assertions).
        pub fn id(&self) -> Option<WidgetId> {
            self.self_id.read_only().peek()
        }

        /// The current child's id (the harness asserts the post-swap subtree
        /// renders / the old id is gone).
        pub fn current_child_id(&self) -> Option<WidgetId> {
            self.current.borrow().as_ref().map(|b| b.child_id)
        }

        /// The current build's LIVE signal (B5: the harness reads its value to
        /// prove a stale write into a REUSED SlotMap slot never aliased the live
        /// successor).
        pub fn current_signal(&self) -> Option<ReadSignal<u64>> {
            self.current.borrow().as_ref().map(|b| b.signal.read_only())
        }

        /// Arm the NEXT `rebuild` to be a PURE-REMOVAL swap (no replacement child).
        pub fn arm_pure_removal(&self) {
            self.pure_removal_next.set(true);
        }

        /// Arm the NEXT build's effect to perform a stale write against the
        /// previous build's about-to-be-dropped signal (B5).
        pub fn arm_stale_write(&self) {
            self.arm_stale_write.set(true);
        }

        /// The previous build's signal (B5), stashed after its scope dropped —
        /// READ-ONLY; [`Self::set_stale_signal_for_test`] is the write.
        pub fn stale_signal_for_test(&self) -> Option<ReadSignal<u64>> {
            self.stale_signal.borrow().as_ref().map(Signal::read_only)
        }

        /// Write `value` through the stashed previous build's signal AFTER its
        /// scope dropped (B5: the write must land in the handle's own cell,
        /// never a reused slot). Returns whether a stale signal was stashed.
        pub fn set_stale_signal_for_test(&self, value: u64) -> bool {
            match self.stale_signal.borrow().as_ref() {
                Some(signal) => {
                    signal.set(value);
                    true
                }
                None => false,
            }
        }

        /// Drive a swap: push `self_id` onto the captured queue so the NEXT tick's
        /// Step-5 drain rebuilds this node. (In production a node's trigger effect
        /// does this on a keying signal change during `flush_signals`; the harness
        /// drives it directly for determinism.) `&self`-only — no `&mut Runtime`,
        /// so the harness drives it under a plain shared arena borrow.
        pub fn request_swap(&self) {
            let id = self
                .self_id
                .read_only()
                .peek()
                .expect("probe must be inserted first");
            if let Some(q) = self.queue.borrow().as_ref() {
                q.borrow_mut().push(id);
            }
        }

        /// One-time setup after the probe is inserted + `set_root`: capture the
        /// `reactive_rebuild_queue` clone (the `subscribe_theme` Rc-capture idiom)
        /// and enqueue the INITIAL build. `&self`-only — the harness passes the
        /// clone (obtained via `rt.reactive_rebuild_queue_clone_for_test()`) so the
        /// `rt` borrow is released before this call. The first build itself runs in
        /// the NEXT tick's Step-5 drain via the SAME `rebuild` path as every later
        /// swap (with `current == None` ⇒ no teardown), so the pre-swap BASELINE
        /// (sampled after that first build settles) already holds one of every tracked
        /// resource — a clean steady-state for the N-swap no-leak comparison.
        pub fn capture_queue_and_request_initial_build(&self, queue: Rc<RefCell<Vec<WidgetId>>>) {
            *self.queue.borrow_mut() = Some(queue);
            self.request_swap();
        }

        /// Build ONE child bundle (or none, for a pure-removal swap): a fresh
        /// `SignalScope` owning the build's **effect** — and only the effect —
        /// plus a `Signal` and a `derived` whose HANDLES are parked in the
        /// returned `ChildBundle` (no scope owns a
        /// signal or a derived; see `ChildBundle`'s "who retires what" and the
        /// three-owner note in this function's body). Also: a child widget
        /// inserted + parent-linked, and an interceptor registered. The Q40
        /// `self_id → signal` subscription is NOT made here — `subscribe_q40`
        /// makes it after the old bundle's teardown. Returns `None` for a
        /// pure-removal build.
        fn build_one(
            &self,
            rt: &mut Runtime,
            pure_removal: bool,
            arm_stale: bool,
        ) -> Option<ChildBundle> {
            if pure_removal {
                return None;
            }
            let self_id = self
                .self_id
                .read_only()
                .peek()
                .expect("probe id must be set");
            self.build_no.set(self.build_no.get() + 1);
            // `arm_stale` only governs whether teardown STASHES this build's
            // about-to-be-dropped signal for the B5 controlled stale-write — it
            // does NOT make the effect write a stale signal itself. Under V2
            // (see the D2 note above) such a write no longer PANICS: it succeeds
            // into the OLD build's own cell. For a witness that is worse, not
            // better — an unannounced write from inside a later tick's flush
            // would be indistinguishable from the controlled one and would make
            // the B5 observable ambiguous about which handle wrote what. The
            // stale write is therefore driven explicitly by the B5 test, and
            // only there.
            let _ = arm_stale;

            // The build's reactive cells. THREE DIFFERENT OWNERS, one per kind —
            // this is the V2 lifetime model (ARCH §4.3), not an accident:
            //
            // * `effect`  — SCOPE-owned. The per-build `SignalScope` in the
            //   bundle is its sole owner (the guard-less `effect` below hands it over),
            //   so `SignalScope::drop` at teardown is what disposes it.
            // * `derived` — HANDLE-owned (F-B, `8a19219ef`). A derived is a UNIT
            //   (output cell + recompute) owned by its `ReadSignal`; NO scope
            //   sweeps it. The handle therefore has to be RETURNED from the
            //   `scope.run` and parked in the `ChildBundle`, so the bundle's drop
            //   at teardown is what retires it. Binding it to `let _d = …` inside
            //   the closure (which is what this did before the F-B fix, back when
            //   the scope owned the recompute) drops the handle at the end of the
            //   BUILD: the pair retires immediately, `derived_count()` never rises
            //   above baseline, and every consumer's `derived` no-leak column goes
            //   VACUOUS — the leak it is meant to detect can no longer be
            //   expressed. Holding it here restores the premise AND makes the
            //   column load-bearing again against the real HEAD risk: a teardown
            //   that fails to drop a subtree-held derived handle.
            // * `signal`  — HANDLE-owned as well; the cell outlives this closure
            //   because both the returned handle and the effect's captured clone
            //   own it.
            let scope = SignalScope::new();
            let (signal, derived_out): (Signal<u64>, ReadSignal<u64>) = scope.run(|| {
                let s = Signal::new(0u64);
                // One derived off the signal (moves derived_count). The
                // per-closure binding is a cheap handle clone.
                let s_for_derived = s.clone();
                let d = derived(move || s_for_derived.get().wrapping_add(1));
                // One effect (moves effect_count), guard-less so ONLY the per-build
                // SCOPE owns it (see
                // `harden_scope-lifecycle_effect_scope_owned_default_and_root_escape.rs`).
                // A guarded handle dropped here would EAGERLY dispose the effect,
                // masking the D1 scope-sweep; with no guard `SignalScope::drop` is
                // the SOLE disposer — exactly the case the D1 sweep must catch.
                // This makes B1's `effect_count` column load-bearing: revert
                // p5-3-02's `Effect`-kind sweep and the guard-less effect LEAKS.
                let s_for_effect = s.clone();
                effect(move || {
                    // Track our own signal so the effect has a real dep.
                    let _ = s_for_effect.get();
                });
                (s, d)
            });

            // Mint the child widget (moves arena/widget_to_node/Taffy/shadow).
            // B4: if a nested-inner queue is configured, the child is an INNER
            // `RebuildProbe` (which gets its own queue clone + enqueues its initial
            // build) instead of a leaf; otherwise a plain leaf child.
            let inner_queue = self.nest_inner_queue.borrow().clone();
            let child_id = if let Some(iq) = inner_queue {
                let (inner_id, _h) = rt.arena_mut().insert_dyn(Box::new(RebuildProbe::new()));
                // Capture the inner's queue + enqueue its initial build so the
                // inner mints its OWN child next drain (a real nested subtree).
                if let Some(inner) = rt
                    .arena()
                    .get(inner_id)
                    .and_then(|w| (w as &dyn ::std::any::Any).downcast_ref::<RebuildProbe>())
                {
                    inner.capture_queue_and_request_initial_build(iq);
                }
                self.last_inner_child_id.set(Some(inner_id));
                inner_id
            } else {
                let (leaf_id, _h) = rt.arena_mut().insert_dyn(Box::new(RebuildProbeChild));
                leaf_id
            };
            // Re-stamp the child's parent link DIRECTLY (the probe is detached
            // during rebuild, so a `record_parent_links_for(self_id)` self-read
            // would miss it). At finalize-time the probe IS resident, but using the
            // direct path uniformly keeps finalize + rebuild identical.
            rt.arena_mut().record_parent_link(child_id, self_id);

            // Register an interceptor (moves the interception column).
            let interceptor = rt.register_interceptor(
                crate::WidgetHandle::<dyn Widget>::from_id(self_id),
                EventFilter::All,
            );

            // NB: the Q40 `self_id → signal` subscription is NOT made here. It is
            // made by `subscribe_q40` AFTER the OLD bundle's teardown. Under V1
            // this ORDER was mandatory: dropping the old build's `SignalScope`
            // called `SignalRuntime::unregister_widget(self_id)`, wiping ALL of
            // `self_id`'s edges, so a pre-teardown subscribe had its fresh edge
            // nuked. At HEAD that call is inert (`ScopeCell::signals` is dead in
            // V2, so the trampoline's widget list is always empty) and the old
            // edge is instead scrubbed one-pair-at-a-time by
            // `dispose_signal_cell` when the old signal's cell is reclaimed —
            // which by construction cannot touch the NEW signal's edge. The
            // teardown-then-subscribe order is kept anyway: it is the order that
            // is correct under both models, and it costs nothing.

            Some(ChildBundle {
                child_id,
                scope,
                signal,
                _derived_out: derived_out,
                interceptor,
            })
        }

        /// Subscribe the Q40 `self_id → bundle.signal` edge. Called AFTER any old
        /// bundle's teardown — the order V1's wholesale
        /// `unregister_widget(self_id)` at scope drop REQUIRED, and which stays
        /// correct at HEAD where the old edge is retired by the old signal
        /// cell's single-pair scrub instead (see `build_one`'s NB).
        fn subscribe_q40(&self, bundle: &ChildBundle) {
            let self_id = self
                .self_id
                .read_only()
                .peek()
                .expect("probe id must be set");
            SignalRuntime::subscribe_widget(self_id, &bundle.signal, FieldTag::PaintOnly);
        }

        /// Tear down one child bundle: dispose the interceptor, `remove_widget` the
        /// child (deferred teardown frees the child's arena/Taffy slots next
        /// frame), and DROP the bundle — the scope drop sweeps the EFFECT
        /// synchronously, while the `_derived_out` / `signal` HANDLE drops queue
        /// their cells on the reclaim graveyard for the next drain, which is also
        /// where this build's Q40 edge is scrubbed (see `ChildBundle`'s "who
        /// retires what").
        /// Records the child root into the drain's `removed_roots` (G2). For B5,
        /// stashes the bundle's signal so the test can stale-write it after its
        /// scope dropped.
        fn teardown(&self, ctx: &mut RebuildCtx, bundle: ChildBundle, stash_for_stale: bool) {
            // Dispose the interceptor (interception column → baseline).
            ctx.rt().unregister_interceptor(bundle.interceptor);
            // Deferred-remove the child subtree (G1: a SEPARATE statement, after the
            // build's `arena_mut()` reborrow released). Record it as a removed root.
            ctx.rt().remove_widget(bundle.child_id);
            ctx.note_removed_root(bundle.child_id);
            if stash_for_stale {
                // Move the OWNING handle out of the bundle — a V2 `Signal<T>` is
                // an owning `Rc` handle, NOT `Copy`, so keeping it here is what
                // keeps the cell alive past this teardown for the B5 stale write.
                *self.stale_signal.borrow_mut() = Some(bundle.signal);
            }
            // Drop the scope LAST — it sweeps the EFFECT, and nothing else (V2:
            // no scope owns a signal or a derived). The bundle's remaining HANDLE
            // fields (`_derived_out`, and `signal` when it was not stashed above)
            // drop at the end of this function and queue their cells on the
            // graveyard for the next drain; that drain is what retires the
            // derived pair and scrubs the Q40 edge.
            drop(bundle.scope);
        }
    }

    impl Renderable for RebuildProbe {
        fn paint(
            &self,
            _ctx: &mut PaintCtx<'_>,
            _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }

    impl Widget for RebuildProbe {
        // Heat 3 / U5-1 c — the zero door its b1-era default `layout` answered.
        fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
            Some(crate::IntrinsicSize::new(Default::default()))
        }
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }

        fn type_name(&self) -> &'static str {
            "RebuildProbe"
        }
        fn children(&self, out: &mut Vec<WidgetId>) {
            if let Some(b) = self.current.borrow().as_ref() {
                out.push(b.child_id);
            }
        }

        fn mount(&self, mount: &crate::MountCtx<'_>) {
            crate::widget_internals::register_widget_probes::<Self>();
            mount.publish_id(&self.self_id);
        }
    }

    impl crate::widget_internals::WidgetProbes for RebuildProbe {
        /// Opt IN to the Step-5 rebuild drain: the probe IS a reactive node, so
        /// the drain's `as_rebuildable()`-discovery (`dispatch_rebuild`)
        /// must find it. (`Dynamic`/`ForEach` override this identically;
        /// the default is `None`.)
        fn as_rebuildable(&self) -> Option<&dyn Rebuildable> {
            Some(self)
        }
    }

    impl Rebuildable for RebuildProbe {
        fn rebuild(&self, ctx: &mut RebuildCtx) {
            let pure_removal = self.pure_removal_next.replace(false);
            let arm_stale = self.arm_stale_write.replace(false);

            // BUILD-NEW first (G1: the build's `insert_dyn` reborrow of
            // `arena_mut()` completes + releases inside `build_one`). Snapshot the
            // OLD bundle out before swapping in the new one.
            let new_bundle = self.build_one(ctx.rt(), pure_removal, arm_stale);
            let old_bundle = self.current.borrow_mut().take();

            // ATOMIC FLIP: `children()` now reports the new child (or none). Done by
            // installing the new bundle.
            *self.current.borrow_mut() = new_bundle;

            // TEARDOWN-OLD (G1: a SEPARATE statement sequence; `remove_widget` is
            // `&mut self`, never interleaved with the build's `arena_mut()`).
            if let Some(old) = old_bundle {
                self.teardown(ctx, old, /* stash_for_stale = */ arm_stale);
            }

            // Q40 LAST: subscribe `self_id → new_signal` AFTER the old teardown so
            // the old-scope drop's `unregister_widget(self_id)` (which wipes EVERY
            // edge of `self_id`) cannot clobber the new edge. (A pure-removal swap
            // has no new bundle ⇒ no edge, correctly.)
            if let Some(new) = self.current.borrow().as_ref() {
                self.subscribe_q40(new);
            }

            // FORCE LAYOUT (§2.3 step 6 / R6): mandatory for the pure-removal case
            // so the nothing-dirty skip gate cannot swallow the swap. A minted new
            // child already trips the gate via `new_dirty`, but force it uniformly.
            if let Some(self_id) = self.self_id.read_only().peek() {
                ctx.rt().arena_mut().mark_layout_dirty_for_test(self_id);
            }
        }

        /// reactive-swap-prod-fix: the throwaway probe is driven MANUALLY by
        /// its own harness (`capture_queue_and_request_initial_build` + explicit
        /// `request_swap`), never via the insert-time auto-install. A no-op here
        /// keeps the insert-time install reader from double-enqueuing the probe's
        /// initial build were a probe ever inserted inside a queue scope. (The
        /// probe's tests insert OUTSIDE any scope, so this is never reached in
        /// practice — `current_reactive_queue()` is `None` there.)
        fn install_reactive_trigger(&self, _queue: Rc<RefCell<Vec<WidgetId>>>) {}
    }
}

// ═════════════════════════════════════════════════════════════════════════
// persist_signal — the killer Preferences primitive (B2b / DECISIONS §D-B2,
// card p61-08)
// ═════════════════════════════════════════════════════════════════════════
//
// `persist_signal<T>(key, &signal)` binds an APP-OWNED `Signal<T>` to on-disk
// `Preferences` (services): its value is LOADED from the store when an entry
// exists and its `.set()` writes are DEBOUNCED-flushed back, so an app's
// "units" / "refresh interval" / "last location" become two lines each.
//
// `openapp-widget` is the correct home crate (DECISIONS §Crate-layering line 36):
// it OWNS `Signal` (re-exported from `openapp-signals`) AND already depends on
// `openapp-platform-services` where `Preferences` lives (`Cargo.toml:110`), so it
// marries the two from ABOVE — ZERO new dependency edge, no `platform → services`
// edge (that is the B3 layering trap, p61-10's, not this card's).
//
// The mechanism reuses the existing substrate end-to-end:
//   - `Signal::new` / `Signal::get` (the owning, non-`Copy` V2 handle) + the
//     deferred-flush
//     `Signal::set` contract (subscribers run on the next signal-graph flush, not
//     synchronously — signal.rs:539) is the natural coalescing seam;
//   - `effect` (`openapp_signals::effect`) subscribes the signal so every `.set()`
//     schedules exactly one effect re-run on the next flush;
//   - the B4 `timeout` (p61-05, `crate::timer::timeout`) gives the debounce: the
//     effect drops the prior pending one-shot and arms a fresh one each change, so
//     a rapid `.set()` burst collapses to ONE on-disk write carrying the LAST
//     value (the same cancel-and-replace shape `crate::timer::debounce` uses);
//   - `Preferences::load(app_id).get_str/get_bytes` seeds the value and
//     `set_str/set_bytes` flushes it atomically (C3 `write_file` temp+rename), so
//     a flush never leaves a torn file.

// ═════════════════════════════════════════════════════════════════════════
// persist_signal's late-bind adopter (lifecycle-sweep A3 / card L4)
// ═════════════════════════════════════════════════════════════════════════

/// The `persist_signal` adopter of the shared late-bind primitive
/// ([`crate::late_bind`]). Its "registry" is the ambient app id primed by
/// [`set_current_app_id`] / [`with_app_id`]; a `persist_signal` built before
/// the id exists is QUEUED here and armed at the next prime, exactly as
/// `interval()` / `animated()` queue against the timer / animation registries.
///
/// `Live = ()`: there is nothing to unregister — the flush bridge the arm
/// installs is scope-owned (a guard-less `effect(..)`), and cancellation of a
/// signal dropped before the prime rides entirely on the `WeakSignal` the arm
/// closure holds. So the arm always returns `Some(())` for a live signal, and
/// [`crate::late_bind::teardown`](crate::late_bind::LateBind::teardown) is a
/// no-op.
pub(crate) struct PersistBind;

thread_local! {
    /// Per-thread queue of persisted signals built before any app id was primed.
    /// Drained (and armed) by the next [`set_current_app_id`] / [`with_app_id`].
    static PENDING_PERSISTS: RefCell<crate::late_bind::PendingQueue<PersistBind>> =
        const { RefCell::new(crate::late_bind::PendingQueue::new()) };
}

impl crate::late_bind::LateBind for PersistBind {
    type Reg = Rc<str>;
    type Live = ();

    fn try_with_queue<R>(
        f: impl FnOnce(&mut crate::late_bind::PendingQueue<Self>) -> R,
    ) -> Option<R> {
        // The thread-local is named only in the non-generic fn below
        // (tests/misc_12/conf_tls_outside_hot_patches.rs).
        #[cfg_attr(debug_assertions, inline(never))]
        fn with_queue(f: &mut dyn FnMut(&mut crate::late_bind::PendingQueue<PersistBind>)) {
            let _ = PENDING_PERSISTS.try_with(|q| f(&mut q.borrow_mut()));
        }
        let mut f = Some(f);
        let mut out = None;
        with_queue(&mut |q| {
            out = Some((Option::take(&mut f)
                .expect("with_queue runs its closure once"))(
                q
            ))
        });
        out
    }

    fn teardown(_live: Self::Live) {}
}

/// Prime the ambient app id that [`persist_signal`] persists under.
///
/// Set this ONCE at runtime install (the natural slot is
/// [`crate::WidgetApp::with_app_id`], which calls this) BEFORE any body builder
/// that calls [`persist_signal`] runs. The id is interned into an `Rc<str>` so
/// every `persist_signal` clones a cheap pointer rather than the string.
///
/// Last-write-wins (a second call replaces the prior id). Idempotent.
///
/// # Errors
/// An id outside the portable application-id grammar is refused; the prior id
/// stays installed.
pub fn set_current_app_id(app_id: &str) -> Result<(), openapp_platform::PlatformError> {
    install_app_identity(Rc::from(app_id))
}

#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn install_app_identity(id: Rc<str>) -> Result<(), openapp_platform::PlatformError> {
    openapp_platform_services::app_identity::replace(Some(std::sync::Arc::from(id.as_ref())))?;
    // Drain site (card L4): arm every `persist_signal` that was built before an
    // app id existed. The queue-then-arm discipline the timer/animation
    // registries use, applied to the app-id registry (lifecycle-sweep A3).
    crate::late_bind::drain_pending_into::<PersistBind>(&id);
    Ok(())
}

/// Run `f` with `app_id` primed as the ambient app id, restoring the prior id on
/// return/panic (RAII). The scoped counterpart of [`set_current_app_id`] — used
/// where the prime must NOT leak past a bounded region (e.g. a test, or a
/// per-window body factory that should not bleed its id into the next window).
///
/// # Errors
/// An id outside the portable application-id grammar is refused before `f` runs.
pub fn with_app_id<R>(
    app_id: &str,
    f: impl FnOnce() -> R,
) -> Result<R, openapp_platform::PlatformError> {
    let id: Rc<str> = Rc::from(app_id);
    let prior =
        openapp_platform_services::app_identity::replace(Some(std::sync::Arc::from(id.as_ref())))?;
    struct Restore(Option<std::sync::Arc<str>>);
    impl Drop for Restore {
        #[cfg_attr(debug_assertions, inline(never))]
        fn drop(&mut self) {
            // The prior id was admitted by this same door; restoring it cannot fail.
            let prior = self.0.take();
            let _admitted = openapp_platform_services::app_identity::replace(prior);
        }
    }
    let _g = Restore(prior);
    // Drain site (card L4): same queue-then-arm as `set_current_app_id`. A
    // persist_signal queued before this scope arms under `id` and stays bound
    // to it (an app-lifetime bridge), which is what the first prime to reach it
    // means.
    crate::late_bind::drain_pending_into::<PersistBind>(&id);
    Ok(f())
}

/// Read the ambient app id primed by [`set_current_app_id`] / [`with_app_id`], if
/// any. `None` outside any install (a bare unit test, or an app that never opted
/// in) — [`persist_signal`] then degrades to an in-memory-only signal.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn current_app_id() -> Option<Rc<str>> {
    openapp_platform_services::app_identity::current().map(|id| Rc::from(id.as_ref()))
}

/// The debounce delay a [`persist_signal`]'s `.set()` coalesces over before a
/// disk flush. A short settle (long enough to fold a typing burst / a slider drag
/// into one write, short enough that a value survives an imminent quit). Rapid
/// `.set()`s inside this window collapse to ONE atomic write carrying the last
/// value.
const PERSISTED_SIGNAL_FLUSH_DELAY: Duration = Duration::from_millis(250);

/// One persisted signal's not-yet-written disk write (the latest value).
type PendingPersistSlot = RefCell<Option<Box<dyn FnOnce()>>>;
type PendingPersistWrite = Rc<PendingPersistSlot>;

thread_local! {
    /// Every live persist bridge's pending-write slot, so a window close or quit
    /// can run the writes the debounce has not run yet.
    static PENDING_PERSIST_WRITES: RefCell<Vec<std::rc::Weak<PendingPersistSlot>>> =
        const { RefCell::new(Vec::new()) };
}

#[cfg_attr(debug_assertions, inline(never))]
fn register_pending_persist(slot: &PendingPersistWrite) {
    PENDING_PERSIST_WRITES.with(|slots| {
        let mut slots = slots.borrow_mut();
        slots.retain(|weak| weak.strong_count() > 0);
        slots.push(Rc::downgrade(slot));
    });
}

/// Run `slot`'s pending write, if any (taken first, so it runs once).
fn run_pending_persist_write(slot: &PendingPersistWrite) {
    let write = slot.borrow_mut().take();
    if let Some(write) = write {
        write();
    }
}

/// Runs a bridge's pending write when the bridge is disposed.
struct FlushOnDrop(PendingPersistWrite);
impl Drop for FlushOnDrop {
    fn drop(&mut self) {
        run_pending_persist_write(&self.0);
    }
}

/// Write every persisted signal's pending change to disk now, without waiting
/// for its debounce. The app runs this on every window close (the user's, the
/// app's own, a committed quit), so the last change before quit is not lost.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn flush_pending_persists() {
    let slots: Vec<PendingPersistWrite> = PENDING_PERSIST_WRITES.with(|slots| {
        let mut slots = slots.borrow_mut();
        slots.retain(|weak| weak.strong_count() > 0);
        slots.iter().filter_map(std::rc::Weak::upgrade).collect()
    });
    for slot in &slots {
        run_pending_persist_write(slot);
    }
}

/// An app-defined value encoded through one of the framework's sealed codecs.
/// The associated type selects the existing on-disk encoding at compile time.
/// Enums use `Record = String` with stable variant names, never discriminants.
/// Return `None` from `decode` for unknown names or invalid records; the supplied
/// [`persist_signal`] default is then used. No Preferences access or derive is
/// required in the app codec.
///
/// User-implementable: required `Record`, `encode`, `decode`; every other item has a default.
pub trait PersistEncode: Sized {
    /// The framework codec carrying this value (String, bool, i64, u64 or f64).
    type Record: PersistValue;
    /// Encode the value to its established storage representation.
    fn encode(&self) -> Self::Record;
    /// Decode a stored record, gracefully rejecting invalid values.
    fn decode(record: Self::Record) -> Option<Self>;
}

/// The sealed value bound accepted by [`persist_signal`]. Built-in codecs
/// remain framework-owned and byte-compatible. App values enter through the
/// blanket [`PersistEncode`] bridge instead of implementing storage access.
pub trait PersistValue: Sized + persist_value_sealed::Sealed {
    /// Decode this value out of `prefs` under `key`, or `None` if absent /
    /// undecodable (graceful — never panics on corrupt on-disk data, so a bad
    /// entry falls back to the caller's `default`).
    fn persist_load(prefs: &Preferences, key: &str) -> Option<Self>;
    /// Encode + store this value into `prefs` under `key` (which atomic-flushes).
    fn persist_store(&self, prefs: &mut Preferences, key: &str);
}

mod persist_value_sealed {
    pub trait Sealed {}
    impl Sealed for String {}
    impl Sealed for bool {}
    impl Sealed for i64 {}
    impl Sealed for u64 {}
    impl Sealed for f64 {}
    // The storage vocabulary is closed even though app values gain the
    // PersistValue blanket impl: Record cannot be another app codec or Self.
    pub trait BuiltinRecord: Sealed {}
    impl BuiltinRecord for String {}
    impl BuiltinRecord for bool {}
    impl BuiltinRecord for i64 {}
    impl BuiltinRecord for u64 {}
    impl BuiltinRecord for f64 {}
    impl<T: super::PersistEncode> Sealed for T where T::Record: BuiltinRecord {}
}

impl<T: PersistEncode> PersistValue for T
where
    T::Record: persist_value_sealed::BuiltinRecord,
{
    fn persist_load(prefs: &Preferences, key: &str) -> Option<Self> {
        T::Record::persist_load(prefs, key).and_then(T::decode)
    }
    fn persist_store(&self, prefs: &mut Preferences, key: &str) {
        self.encode().persist_store(prefs, key);
    }
}

impl PersistValue for String {
    fn persist_load(prefs: &Preferences, key: &str) -> Option<Self> {
        prefs.get_str(key)
    }
    fn persist_store(&self, prefs: &mut Preferences, key: &str) {
        prefs.set_str(key, self);
    }
}

impl PersistValue for bool {
    fn persist_load(prefs: &Preferences, key: &str) -> Option<Self> {
        match prefs.get_bytes(key)?.as_slice() {
            [0] => Some(false),
            [1] => Some(true),
            _ => None,
        }
    }
    fn persist_store(&self, prefs: &mut Preferences, key: &str) {
        prefs.set_bytes(key, &[u8::from(*self)]);
    }
}

/// Implement [`PersistValue`] for a fixed-layout numeric via its little-endian
/// byte representation through the `Preferences` byte layer. A stored value whose
/// length does not match `size_of::<$t>()` decodes to `None` (graceful — a foreign
/// / corrupt entry falls back to `default`).
macro_rules! persist_value_for_numeric {
    ($($t:ty),+ $(,)?) => {$(
        impl PersistValue for $t {
            fn persist_load(prefs: &Preferences, key: &str) -> Option<Self> {
                let bytes = prefs.get_bytes(key)?;
                let arr: [u8; std::mem::size_of::<$t>()] = bytes.as_slice().try_into().ok()?;
                Some(<$t>::from_le_bytes(arr))
            }
            fn persist_store(&self, prefs: &mut Preferences, key: &str) {
                prefs.set_bytes(key, &self.to_le_bytes());
            }
        }
    )+};
}

persist_value_for_numeric!(i64, u64, f64);

// Optional app values with stable textual codecs retain their own value cell.
impl<T: PersistEncode<Record = String>> PersistEncode for Option<T> {
    type Record = String;
    fn encode(&self) -> String {
        match self {
            Some(value) => format!("some:{}", value.encode()),
            None => "none".to_owned(),
        }
    }
    fn decode(record: String) -> Option<Self> {
        if record == "none" {
            Some(None)
        } else {
            T::decode(record.strip_prefix("some:")?.to_owned()).map(Some)
        }
    }
}

// Widget bindings use f32/u32 and packed Color; their records still use only
// the five frozen storage encodings. Reject records outside the value domain.
impl PersistEncode for f32 {
    type Record = f64;
    fn encode(&self) -> f64 {
        f64::from(*self)
    }
    fn decode(record: f64) -> Option<Self> {
        (record.is_finite() && record.abs() <= f64::from(f32::MAX)).then_some(record as f32)
    }
}
impl PersistEncode for u32 {
    type Record = u64;
    fn encode(&self) -> u64 {
        u64::from(*self)
    }
    fn decode(record: u64) -> Option<Self> {
        record.try_into().ok()
    }
}
impl PersistEncode for openapp_paint::Color {
    type Record = u64;
    fn encode(&self) -> u64 {
        u64::from(self.to_rgba_u32())
    }
    fn decode(record: u64) -> Option<Self> {
        u32::try_from(record).ok().map(Self::from_rgba_u32)
    }
}
// Calendar preferences use civil components, rejecting foreign/invalid dates.
// Heat 2 / U6-1: the date is the civil family's, so its codec lives with the
// trait (the orphan rule).
impl PersistEncode for openapp_civil::CalendarDate {
    type Record = String;
    fn encode(&self) -> String {
        format!("{}/{}/{}", self.year, self.month, self.day)
    }
    fn decode(record: String) -> Option<Self> {
        let mut parts = record.split('/');
        let raw = Self {
            year: parts.next()?.parse().ok()?,
            month: parts.next()?.parse().ok()?,
            day: parts.next()?.parse().ok()?,
        };
        if parts.next().is_some() || raw != Self::from_ymd(raw.year, raw.month, raw.day) {
            None
        } else {
            Some(raw)
        }
    }
}

/// Wire the debounced load+flush bridge onto an already-constructed persisted
/// `Signal`, under a known `app_id`. Extracted so BOTH the primed
/// path (called inside the body-builder scope) and the deferred-arm path
/// (called from `set_current_app_id` / `with_app_id` when the signal was built
/// before the id was primed) share ONE wiring — the primed path is byte-for-byte
/// the pre-L4 code.
///
/// Captures the per-runtime timer registry at CALL time: inside a body-builder
/// scope that is `Some(..)`; at a drain site (no timer scope active) it is
/// `None`, and the bridge's `timeout()` then rides the timer registry's own
/// queue-then-arm, arming on the first `with_timer_scope`.
///
/// `stored` says that the store already has an entry for the key. The first write
/// then waits for a change: the entry is either the value just loaded, or one
/// this build cannot decode, which only a change may replace.
#[allow(private_bounds)]
fn install_persist_bridge<T>(sig: &Signal<T>, app_id: Rc<str>, key_owned: String, stored: bool)
where
    T: PersistValue + Clone + Send + 'static,
{
    // Capture the per-runtime timer registry NOW. The flush effect RE-RUNS during
    // `SignalRuntime::flush` (frame step 4), which is NOT wrapped in a timer
    // scope, so a bare `timeout()` inside it would orphan — we re-push this
    // captured registry around the `timeout()` arm. Same shape as
    // `crate::timer::debounce`.
    let captured_registry = crate::timer::current_timer_registry();

    // The held pending flush one-shot, cancel-and-replaced on each change so a
    // burst leaves exactly ONE armed flush.
    let pending: Rc<RefCell<Option<crate::timer::TimerHandle>>> = Rc::new(RefCell::new(None));
    let pending_for_effect = Rc::clone(&pending);
    // The latest value's not-yet-written disk write. The debounce one-shot runs
    // it; so do a window close or quit (`flush_pending_persists`) and the
    // bridge's own disposal (`FlushOnDrop`), so a change made inside the
    // debounce, or while the window's timers are paused, still reaches disk.
    let write_slot: PendingPersistWrite = Rc::new(RefCell::new(None));
    register_pending_persist(&write_slot);
    let flush_on_drop = FlushOnDrop(Rc::clone(&write_slot));

    // (2) SUBSCRIBE via `effect`: reading `sig.get()` subscribes the effect, so
    //     every `.set()` re-runs this body on the next flush. (3) DEBOUNCED FLUSH:
    //     drop the prior pending flush, then arm a fresh one whose fire writes the
    //     LATEST value back to disk.
    //
    // `effect` (NOT `root_effect`): home the flush bridge in the CURRENTLY-ACTIVE
    // scope — the same scope the caller built `sig` under, and therefore the scope
    // whose lifetime tracks the caller's. (`sig` itself is NOT scope-owned: under
    // V2 lifetimes, ARCH §4.3, a signal cell rides its HANDLES, so it lives as long
    // as the caller keeps the returned `Signal`.) This is the exact
    // `crate::timer::debounce` idiom (timer.rs BUG #06 fix), and two facts make it
    // both leak-safe AND correct:
    //   * Built under a long-lived runtime scope (the production path —
    //     `Runtime::scope_run` installs the per-window `SignalScope` that lives for
    //     the window's lifetime), the bridge lives exactly as long as that runtime,
    //     so the returned `Signal` keeps persisting for the whole window life.
    //   * Built inside a TRANSIENT per-build scope (a preference-bound field
    //     rebuilt on navigation), the bridge is swept by that scope's `Drop` — at
    //     the same rebuild that drops the widget holding `sig`, so the bridge and
    //     the cell it feeds retire together.
    //   * Built at a DRAIN site (the deferred-arm path), it homes in the scope the
    //     `persist_signal` call was made in (re-entered for the arm), or, for a
    //     call made outside every scope, in the never-disposed default scope: an
    //     app-lifetime binding.
    // The first run (registration) subscribes, and arms a flush of the app's
    // current value when the store has no entry yet.
    let wait_for_change = Cell::new(stored);
    effect({
        let sig = sig.clone();
        move || {
            // The bridge's disposal (scope sweep) runs the pending write.
            let _ = &flush_on_drop;
            // READ → subscribe. Cloned out so the deferred flush owns the value.
            let latest = sig.get();
            if wait_for_change.replace(false) {
                return;
            }

            // Cancel the prior pending flush (drop disarms it) BEFORE arming the fresh
            // one — so a burst leaves exactly one armed flush.
            *pending_for_effect.borrow_mut() = None;

            let app_id = Rc::clone(&app_id);
            let key = key_owned.clone();
            // Re-load (the on-disk store may have other keys) then store the
            // latest value through the atomic flush. A store this build cannot
            // read is the app's to reset, never the framework's to overwrite.
            *write_slot.borrow_mut() = Some(Box::new(move || match Preferences::load(&app_id) {
                Ok(mut prefs) => latest.persist_store(&mut prefs, &key),
                Err(e) => {
                    log::warn!("persisted signal {key:?} not saved: {e}");
                    #[cfg(debug_assertions)]
                    eprintln!("[openapp] persisted signal: {key:?} not saved: {e}");
                }
            }));
            let slot = Rc::clone(&write_slot);
            let arm = move || {
                crate::timer::timeout(PERSISTED_SIGNAL_FLUSH_DELAY, move || {
                    run_pending_persist_write(&slot);
                })
            };
            // Arm under the captured registry's scope so the one-shot registers with
            // the runtime that ticks it (flush has no timer scope). With no registry
            // the one-shot QUEUES against the timer registry (card C1) and arms on
            // the first `with_timer_scope` — how the deferred-arm path reaches a
            // live runtime.
            let handle = match captured_registry.as_ref() {
                Some(registry) => crate::timer::with_timer_scope(registry, arm),
                None => arm(),
            };
            *pending_for_effect.borrow_mut() = Some(handle);
        }
    });
    // The guard-less `effect` leaves the currently-active `SignalScope` as the
    // SOLE owner of the bridge (`crate::timer::debounce` idiom): it ends with the
    // scope the caller built `sig` under, never earlier through a dropped guard.
}

/// Seed `signal` from the entry stored under `key`, if this build can decode it,
/// and return whether there is an entry at all.
#[allow(private_bounds)]
fn load_persisted<T: PersistValue + Clone + Send + 'static>(
    app_id: &str,
    key: &str,
    signal: &Signal<T>,
) -> bool {
    let Ok(prefs) = Preferences::load(app_id) else {
        return false;
    };
    if let Some(loaded) = T::persist_load(&prefs, key) {
        signal.set(loaded);
    }
    prefs.get_bytes(key).is_some()
}

/// A `Signal<T>` married to on-disk [`Preferences`]: it LOADS its initial value
/// from the persisted store on construction (or `default` when no entry exists /
/// the entry is undecodable), and DEBOUNCED-flushes every `.set()` back to disk so
/// rapid writes coalesce to one atomic write carrying the last value.
///
/// An app's persisted "units" / "refresh interval" / "last location" each
/// become one line:
///
/// (Needs the `openapp` umbrella crate, which this crate cannot depend on; the same example compiles as a doctest in `openapp` — see `_reactive_examples_doctest_anchor` in crates/openapp/src/lib.rs.)
/// ```ignore
/// use openapp::prelude::*;
/// // The ambient app id is primed by `WidgetApp::with_app_id("com.example.weather")`.
/// let units = Signal::new("C".to_string()); // the app owns its signal
/// persist_signal("units", &units);              // seeded from disk, saved on change
/// units.set("F".to_string()); // debounced-flushed to disk; survives the next launch.
/// ```
///
/// # Transparent persistence
///
/// The APP owns the signal and passes it in; its value before the call is the
/// default. It reads/writes/subscribes like any signal; the persistence is
/// transparent: `.set()` schedules a coalesced disk flush and the initial value
/// came from disk when an entry exists.
///
/// # Which types persist
///
/// `T` is any [`PersistValue`]: the built-in [`String`], [`bool`], `i64`,
/// `u64` and `f64`, and every type that implements [`PersistEncode`] by
/// mapping itself to one of those. The framework ships `PersistEncode` for
/// `f32`, `u32`, `Option<T>` (of a string-encoded `T`), `Color`,
/// `CalendarDate` and `Appearance`; an app implements it for its own enums
/// and settings types.
///
/// # Where the app id comes from
///
/// The signature carries no app id: it comes from the ambient app id
/// ([`set_current_app_id`] / [`crate::WidgetApp::with_app_id`]) — the same
/// thread-local idiom the timer scope and signal scope use. When no app id is
/// set yet, the signal stays in memory and the persistence is armed when an id
/// is installed (its stored value then loads); an app that never sets one
/// never writes to disk (no panic, no bogus path). A call made inside a scope
/// (a window body, a rebuilt subtree) stays owned by that scope: if the scope is
/// gone when the id arrives, the persistence is cancelled; a call made outside
/// every scope persists for the app's lifetime.
///
/// # Coalescing (debounce, not per-`.set()`)
///
/// The change subscription rides an [`effect`]; on each change it drops the prior
/// pending flush [`crate::timer::TimerHandle`] and arms a fresh
/// [`crate::timer::timeout`] (a 250 ms settle), so a burst
/// of N writes arms-and-cancels N−1 times and only the LAST survives to flush — one
/// burst → one disk write. The flush
/// re-loads `Preferences` and stores the latest value through the store's
/// atomic temp+rename writer, so a flush never leaves a torn file.
///
/// A change still inside the debounce is not lost: closing a window (any close,
/// a quit included) writes every pending change at once, and so does the end of
/// the scope that owns the persistence. ([`persist_with`] differs at scope end:
/// it runs the application's own writer, so it writes nothing once its scope is
/// gone.) A store that cannot be written is reported through `log` and, in a
/// debug build, on stderr.
///
/// `T: PersistValue` is sealed: framework primitives retain their established
/// bytes, while app types implement [`PersistEncode`] over a built-in Record.
/// Failed record decoding uses the supplied default, as for corrupt primitives;
/// the stored entry stays on disk until the signal changes, so a value a newer
/// version of the app saved survives a run of this one.
// The app owns its signal; its value before the call is the default.
#[allow(private_bounds)]
pub fn persist_signal<T>(key: &str, signal: &Signal<T>)
where
    T: PersistValue + Clone + Send + 'static,
{
    let app_id = current_app_id();

    // (1) LOAD: seed from the persisted entry, else keep the app's value. A
    //     missing entry or an undecodable value both leave it (never a panic).
    //     With no app id primed the signal stays in-memory-only: skip the load.
    let stored = app_id
        .as_deref()
        .is_some_and(|id| load_persisted(id, key, signal));
    let sig = signal;

    // Wire persistence. When the app id is primed (the production ordering —
    // `WidgetApp::with_app_id` runs before any body builder), wire the load+flush
    // bridge now. When it is NOT primed yet (the build-then-configure ordering
    // that silently killed the autosave `interval()` before card C1), QUEUE the
    // wiring and arm it on the next `set_current_app_id` / `with_app_id` — the
    // exact queue-then-arm discipline the timer/animation registries use
    // (lifecycle-sweep A3, fixed via the shared `crate::late_bind` primitive).
    match app_id {
        Some(app_id) => install_persist_bridge(sig, app_id, key.to_owned(), stored),
        None => {
            // The queue holds only a `WeakSignal`: dropping the app's `Signal`
            // before the prime leaves a dead upgrade the drain skips, so the
            // wiring is cancelled (the "dropped-before-registry never fires"
            // contract, here "never persists").
            let weak = sig.downgrade();
            let key_owned = key.to_owned();
            // The scope the call was made in (a window body, a rebuild closure):
            // the bridge installs under it when the id arrives, and is cancelled
            // if that scope is gone by then. Only a call made outside every scope
            // binds for the app's lifetime.
            let owner = openapp_signals::ScopeContext::current();
            let _binding =
                crate::late_bind::arm_or_queue::<PersistBind>(None, move |app_id: &Rc<str>| {
                    // Dropped before the prime → dead Weak → cancelled.
                    let sig = weak.upgrade()?;
                    let install = || {
                        // Reseed from disk IF an entry exists — the load the pre-prime
                        // construction could not do (there was no id to load from).
                        // A MISSING entry leaves the caller's current value untouched,
                        // so a value `set()` before the prime still reaches disk via
                        // the bridge (the RED-test ordering). When an entry DOES exist
                        // the store is the source of truth on load, matching the
                        // primed path where `Signal::new(seed)` loads from disk first.
                        let stored = load_persisted(app_id, &key_owned, &sig);
                        // Arm the bridge. At the drain site (`set_current_app_id` /
                        // `with_app_id`) no timer scope is active, so the debounce
                        // `timeout()` inside the bridge QUEUES against the timer
                        // registry and arms on the first `with_timer_scope` — the C1
                        // fix composing with this one. The bridge homes in the
                        // caller's scope (re-entered through `try_run`), or, for a
                        // call made outside every scope, in the never-disposed
                        // default scope: an app-lifetime binding.
                        install_persist_bridge(&sig, Rc::clone(app_id), key_owned.clone(), stored);
                    };
                    match &owner {
                        // A retired calling scope cancels the binding.
                        Some(owner) => owner.try_run(install),
                        None => {
                            install();
                            Some(())
                        }
                    }
                });
        }
    }
}

#[cfg(test)]
#[path = "reactive_crossfade_tests.rs"]
mod crossfade_completion_tests;

/// Why a persistence write did not commit; see [`PersistError::kind`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PersistErrorKind {
    /// The scope that registered the binding was retired; nothing more is written.
    Retired,
    /// The value could not be encoded for storage.
    Encode,
    /// The store could not be read or the write did not reach the disk.
    Storage,
    /// Another writer replaced the stored value with one this writer refuses to overwrite.
    Conflict,
    /// The application's own writer refused the value.
    Rejected,
}
/// Why a persistence write did not commit. [`kind`](Self::kind) says why;
/// [`Display`](std::fmt::Display) gives the cause as text. Returned by
/// [`PersistenceBinding::flush`] and by the writer handed to [`persist_with`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersistError {
    kind: PersistErrorKind,
    message: String,
}
impl PersistError {
    /// An error of `kind` carrying `message`: the door an application's writer
    /// reports its failure through.
    pub fn new(kind: PersistErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }
    /// Why the write did not commit.
    pub const fn kind(&self) -> PersistErrorKind {
        self.kind
    }
    /// The cause, as text.
    pub fn message(&self) -> &str {
        &self.message
    }
}
impl std::fmt::Display for PersistError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for PersistError {}

/// Observation and explicit flush for one scope-owned debounced persistence bridge.
///
/// A change is written when its debounce runs out, when [`Self::flush`] is
/// called, or when any window of the app closes (the user's close, the app's
/// own, a committed quit) — the same close-time rule as [`persist_signal`], so
/// a change made inside the debounce still reaches disk at quit.
///
/// The end of the registering scope is the one place the two differ.
/// [`persist_signal`] writes its pending change when its scope ends; this
/// binding does not, because its writer is the application's own code and is
/// never run for a retired owner. Once the registering scope is retired,
/// nothing more is written: a change still inside the debounce is dropped,
/// every later flush (debounce, close-time, explicit) refuses with
/// [`PersistErrorKind::Retired`] and reports it on [`Self::error_signal`], and
/// dropping the binding performs no IO. Call [`Self::flush`] before the scope
/// ends, and before approving shutdown when the app must see a write failure.
#[derive(Clone)]
pub struct PersistenceBinding {
    flush: Rc<dyn Fn() -> Result<(), PersistError>>,
    pending: ReadSignal<bool>,
    error: ReadSignal<Option<PersistError>>,
}
impl PersistenceBinding {
    /// Persist the latest value immediately, refreshing derived sources first.
    /// Preparation uses the existing derived-only pass; effects and events remain
    /// queued for normal delivery. Call from an event or shutdown boundary, not
    /// from a derived computation (which must remain pure).
    pub fn flush(&self) -> Result<(), PersistError> {
        (self.flush)()
    }
    /// Whether the latest observed write has not committed successfully.
    pub fn pending_signal(&self) -> ReadSignal<bool> {
        self.pending.clone()
    }
    /// Last failed commit; cleared by a successful retry. A flush refused
    /// because the owner retired is a failed commit of kind
    /// [`PersistErrorKind::Retired`].
    pub fn error_signal(&self) -> ReadSignal<Option<PersistError>> {
        self.error.clone()
    }
}
/// Debounce a read-only application projection using the existing persistence timer.
/// The callback reports commit failure; the source remains the only pending-value store.
/// The registering scope owns the effect/timer, independently of retained handles.
/// A change still inside the debounce is written when a window closes or the
/// app quits, as for [`persist_signal`]. Unlike [`persist_signal`], the end of
/// the registering scope writes nothing: flush before the scope ends. See
/// [`PersistenceBinding`].
pub fn persist_with<T: Clone + 'static>(
    source: ReadSignal<T>,
    write: impl Fn(T) -> Result<(), PersistError> + 'static,
) -> PersistenceBinding {
    let registry = crate::timer::current_timer_registry();
    let timer = Rc::new(RefCell::new(None::<crate::timer::TimerHandle>));
    let pending = Signal::new(true);
    let error = Signal::new(None::<PersistError>);
    let owner = openapp_signals::ScopeContext::current();
    // The armed change's not-yet-written write, shared with `persist_signal`'s
    // close-time flush: a window close or quit runs it at once.
    let write_slot: PendingPersistWrite = Rc::new(RefCell::new(None));
    register_pending_persist(&write_slot);
    let flush: Rc<dyn Fn() -> Result<(), PersistError>> = Rc::new({
        let source = source.clone();
        let timer = timer.clone();
        let pending = pending.clone();
        let error = error.clone();
        let write_slot = Rc::clone(&write_slot);
        move || {
            // Any flush (debounce, explicit, close) settles the armed change.
            write_slot.borrow_mut().take();
            // A refused flush is a failed commit like any other: it is published
            // on the error signal, so the debounce and close-time flushes, which
            // have no caller to return it to, do not lose a change silently.
            let retired = || {
                let refused =
                    PersistError::new(PersistErrorKind::Retired, "persistence owner retired");
                error.set(Some(refused.clone()));
                Err(refused)
            };
            if owner.as_ref().is_some_and(|o| !o.is_live()) {
                return retired();
            }
            openapp_signals::SignalRuntime::settle_derived();
            // Preparation may execute application derivations; recheck ownership
            // before invoking an external writer.
            if owner.as_ref().is_some_and(|o| o.try_run(|| ()).is_none()) {
                return retired();
            }
            timer.borrow_mut().take();
            let result = write(source.peek());
            pending.set(result.is_err());
            error.set(result.as_ref().err().cloned());
            result
        }
    });
    effect({
        let pending = pending.clone();
        let flush = flush.clone();
        let write_slot = Rc::clone(&write_slot);
        move || {
            let _ = source.get();
            pending.set(true);
            timer.borrow_mut().take();
            let weak = Rc::downgrade(&flush);
            let for_timer = weak.clone();
            let arm = move || {
                crate::timer::timeout(PERSISTED_SIGNAL_FLUSH_DELAY, move || {
                    if let Some(flush) = for_timer.upgrade() {
                        let _ = flush();
                    }
                })
            };
            let handle = match registry.as_ref() {
                Some(registry) => crate::timer::with_timer_scope(registry, arm),
                None => arm(),
            };
            *timer.borrow_mut() = Some(handle);
            *write_slot.borrow_mut() = Some(Box::new(move || {
                if let Some(flush) = weak.upgrade() {
                    let _ = flush();
                }
            }));
        }
    });
    PersistenceBinding {
        flush,
        pending: pending.read_only(),
        error: error.read_only(),
    }
}
