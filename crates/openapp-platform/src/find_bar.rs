//! [`FindBarController`] — programmatic FindBar visibility API.
//!
//! The controller is the user-facing handle
//! returned by [`crate::WindowHandle::find_bar`]; user code drives the
//! per-window FindBar overlay from menu items, toolbar buttons, or
//! custom keyboard shortcuts without bypassing the framework.
//!
//! # Architecture
//!
//! The controller is a thin wrapper around two per-window
//! [`openapp_signals::Signal`] handles plus a deferred-command queue:
//!
//! - `visible: Signal<bool>` — canonical FindBar visibility for the
//!   bound window. Set by both the controller's `show`/`hide`/`toggle`
//!   methods AND the runtime's existing Cmd+F dispatcher (which now
//!   routes through the same controller-internal toggle path per AC 8).
//! - `search_text: Signal<String>` — the search query, both directions.
//!   Writes: user code calls `search_text_signal().set(...)` and a platform-side
//!   reconcile effect turns each write into a
//!   `FindBarCommand::SetSearchText` that the runtime drains onto the
//!   live bar's `set_search_query`. Reads: the runtime mirrors the LIVE
//!   query (typing / IME / paste / undo, via its dispatch tail) and the
//!   dismiss-park (`""`) back into this facade via
//!   [`mirror_find_bar_search_text_facade`], so `.get()` faithfully
//!   tracks the query no matter which side last moved it. A pending
//!   programmatic write always wins over a mirror (yield rule), and
//!   mirror writes never echo back into `set_search_query`.
//! - `command_queue: Rc<RefCell<Vec<FindBarCommand>>>` — deferred
//!   commands the runtime drains at the start of each
//!   `Runtime::dispatch_event` tick. Writers: the controller's
//!   `show`/`hide`/`toggle` (`Show`/`Hide`) and the search-text reconcile
//!   effect (`SetSearchText`); the runtime routes them to
//!   `surface_find_bar` / `dismiss_find_bar` / `set_search_query` (the
//!   existing internal paths).
//!
//! # Cross-crate plumbing
//!
//! `WindowHandle` lives in `openapp-platform`; `Runtime` (which owns
//! the `Option<Box<dyn FindBarOverlay>>` slot) lives in
//! `openapp-widget`. The controller's per-window state lives in a
//! thread-local registry `FIND_BAR_STATES` keyed by [`crate::WindowId`].
//! Both the runtime (writer of the visible signal + drainer of the
//! command queue) and the controller (writer of the queue + reader of
//! the signals) reach the same state via the registry.
//!
//! The runtime registers per-window state during `Runtime::new` via
//! [`register_find_bar_state`]. When the runtime drops, the registry
//! entry is removed via [`unregister_find_bar_state`], dropping the
//! shared `Rc`s and severing controllers gracefully (operations
//! become no-ops).

#![deny(unsafe_code)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use openapp_signals::{guarded_root_effect, EffectHandle, ReadSignal, Signal};

use crate::two_way_facade::TwoWayFacade;
use crate::window::WindowId;

// ─────────────────────────────────────────────────────────────────────────
// FindScope — the ⌘F search reach (relocated to the config layer, Card C5)
// ─────────────────────────────────────────────────────────────────────────

/// The reach of a single ⌘F search.
///
/// Selects WHICH findable widgets a `FindBar` recompute searches:
///
/// - [`FindScope::Page`] (the framework **default**): every findable widget
///   reachable from the window root, walked in document order, is searched and
///   its matches aggregated into one page-wide counter; `find_next` /
///   `find_previous` cross widget boundaries with wraparound, and the
///   single-current-match highlight moves between widgets. The find bar's own
///   popup subtree (the embedded search / replace fields) is excluded BY
///   CONSTRUCTION — the find-bar body popup is not a window-root descendant, so
///   the root-anchored walk never reaches it (and the embedded fields are
///   excluded from find besides). Replace + Replace-All stay scoped to the
///   CURRENT match's widget; there is no page-wide replace-all.
/// - [`FindScope::FocusedTarget`]: the pre-C3 semantics EXACTLY — only the
///   single bound target (the focused findable widget) is searched. Opt-in for
///   an app that wants ⌘F confined to the focused field.
///
/// # Layering
///
/// The enum lives in `openapp-platform` (the per-window config layer, alongside
/// [`crate::WindowConfig`] and [`FindBarController`]) so an app can name it in
/// the app-facing scope config ([`FindBarController::set_scope`] /
/// [`FindBarController::scope_signal`]). `openapp-widget`, `openapp-text`,
/// `openapp-widgets`, and the `openapp` umbrella RE-EXPORT it at their crate
/// roots, so every existing `openapp_widget::FindScope` / `openapp::FindScope`
/// import path names this one type. A typed
/// `FindBarController::set_scope(FindScope)` needs the enum at this layer:
/// `openapp-platform` sits BELOW `openapp-widget`.
///
/// # `#[non_exhaustive]`
///
/// Future scopes (e.g. a `Selection`-scoped find) append without a breaking
/// change; downstream `match` arms keep a catch-all.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum FindScope {
    /// Search only the single bound target (the focused findable widget) — the
    /// pre-C3 behavior, preserved exactly.
    FocusedTarget,
    /// Search every findable widget reachable from the window root in document
    /// order, aggregating a page-wide counter + cross-widget navigation. The
    /// framework default (see [`FindScope::default`]).
    Page,
}

impl FindScope {
    /// Whether the find bar searches every findable widget on the page
    /// ([`Self::Page`], the default) rather than only the bound focused
    /// target ([`Self::FocusedTarget`]).
    pub fn is_page_wide(self) -> bool {
        match self {
            Self::Page => true,
            Self::FocusedTarget => false,
        }
    }
}

impl Default for FindScope {
    /// The framework default is [`FindScope::Page`]: ⌘F searches the
    /// whole page unless the app opts into [`FindScope::FocusedTarget`].
    fn default() -> Self {
        FindScope::Page
    }
}

// ─────────────────────────────────────────────────────────────────────────
// FindBarCommand — deferred command vocabulary
// ─────────────────────────────────────────────────────────────────────────

/// Deferred command pushed by [`FindBarController`] methods, drained
/// by the per-window `Runtime` at the start of `dispatch_event`.
///
/// `Show` / `Hide` map to the runtime's existing
/// `surface_find_bar` / `dismiss_find_bar` paths; `SetSearchText` maps
/// to `Runtime::set_search_query` on the live bar. The deferred-command
/// pattern keeps the controller `&self`-only (no `&mut Runtime` reach
/// from `WindowHandle` — which is impossible across the
/// `openapp-platform` ↔ `openapp-widget` crate boundary).
///
/// Not `Copy`: the `SetSearchText` payload is an owned `String`.
///
/// `#[non_exhaustive]` (campaign doctrine, findable-v2 council): this is a
/// GROWING command vocabulary (`SetSearchText`, then `SetScope` were both
/// appended post-v0) — matchers outside `openapp-platform` must carry a
/// wildcard arm so the next append is not a breaking change.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum FindBarCommand {
    /// Configure the existing matcher without surfacing a closed bar.
    SetOptions(FindOptions),
    /// Advance an open bar, with the same semantics as Cmd+G.
    Next,
    /// Move back in an open bar, with the same semantics as Shift+Cmd+G.
    Previous,
    /// Surface the FindBar overlay (the runtime's `surface_find_bar`
    /// path).
    Show,
    /// Dismiss the FindBar overlay (the runtime's `dismiss_find_bar`
    /// path).
    Hide,
    /// Surface the FindBar overlay in **find** mode (row 1 only).
    ///
    /// Unlike [`FindBarCommand::Show`] — which surfaces a fresh bar but
    /// leaves an already-open bar's mode untouched — `ShowFind` also
    /// FORCES find mode: the runtime toggles an already-open replace-mode
    /// bar back to find mode. Enqueued by [`FindBarController::show_find`].
    /// The runtime routes it to `surface_find_bar` (fresh, find-mode) or, if
    /// a bar is already open in replace mode, `toggle_replace_mode` back to
    /// find (findable-v2 G111).
    ShowFind,
    /// Surface the FindBar overlay in **replace** mode (row 1 + the replace
    /// row 2).
    ///
    /// The programmatic counterpart of the runtime's ⌥⌘F chord (which is
    /// RESERVED by the runtime — see [`FindBarController::show_replace`]).
    /// Enqueued by [`FindBarController::show_replace`]. The runtime surfaces
    /// a fresh bar first if none is mounted, then ensures replace mode is
    /// visible via `toggle_replace_mode` (idempotent: an already-replace bar
    /// is left in replace mode). A fresh bar is always find-mode, so the
    /// drain toggles it exactly once (findable-v2 G111).
    ShowReplace,
    /// Drive the LIVE search query (the runtime's `set_search_query`
    /// path on the mounted bar). Enqueued by the platform-side
    /// facade→queue reconcile effect whenever user code writes the
    /// handle returned by [`FindBarController::search_text_signal`]. The
    /// runtime surfaces a bar first if none is mounted and the query is
    /// non-empty, so a programmatic "find this" is never a silent
    /// no-op.
    SetSearchText(String),
    /// Set the ⌘F search [`FindScope`]. Enqueued by
    /// the platform-side scope facade→queue reconcile effect whenever user
    /// code writes [`FindBarController::set_scope`] /
    /// [`FindBarController::scope_signal`]`().set(...)`. The runtime applies it to
    /// the LIVE bar when one is mounted (a mid-search scope change); it does
    /// NOT surface a bar (scope is configuration, not a "find this"
    /// request). The durable platform facade persists the value, so a scope
    /// set BEFORE the first ⌘F still takes effect — the runtime reads it via
    /// [`find_bar_scope_for`] when it surfaces a fresh bar.
    SetScope(FindScope),
}

// ─────────────────────────────────────────────────────────────────────────
// FindBarState — per-window shared state
// ─────────────────────────────────────────────────────────────────────────

/// Validation of the current native query, independent of its match count.
/// Unknown custom grammars remain Unavailable; zero-width-only valid patterns
/// remain Ready while the existing matcher refuses zero-width replacements.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum FindQueryStatus {
    /// No live bar/provider supports an authoritative status.
    #[default]
    Unavailable,
    /// A live bar has an empty query draft.
    Empty,
    /// The native grammar accepts the pattern, including a valid zero-match query.
    Ready,
    /// A syntax error, with the engine's original byte range when available.
    Invalid {
        /// Native diagnostic; applications need not parse this text.
        message: String,
        /// Original UTF-8 pattern byte range.
        span: Option<std::ops::Range<usize>>,
    },
    /// The native parser reports an unclosed/EOF construct while editing.
    Incomplete {
        /// Native diagnostic, retaining the user's original draft.
        message: String,
        /// Original UTF-8 pattern byte range.
        span: Option<std::ops::Range<usize>>,
    },
    /// The existing compiled-program resource limit rejected the pattern.
    Limited {
        /// Existing compiler byte limit; never increased by validation.
        limit: usize,
    },
}
impl FindQueryStatus {
    /// True only when the native engine rejected this query.
    pub fn is_error(&self) -> bool {
        matches!(
            self,
            Self::Invalid { .. } | Self::Incomplete { .. } | Self::Limited { .. }
        )
    }
    /// Native syntax diagnostic; resource limits remain separately typed.
    pub fn message(&self) -> Option<&str> {
        match self {
            Self::Invalid { message, .. } | Self::Incomplete { message, .. } => Some(message),
            _ => None,
        }
    }
}
openapp_geo::reflexive_eq!(FindQueryStatus);

/// Per-window FindBar state shared between [`FindBarController`] (in
/// the platform layer) and `openapp_widget::Runtime` (in the widget
/// layer). Held inside an `Rc` in the `FIND_BAR_STATES` thread-local
/// registry.
///
/// # Stale-safe handouts
///
/// The runtime allocates its `visible` / `search_text` signals INSIDE
/// its per-window `SignalScope`; when the window closes the runtime
/// drops and the scope disposes those cells out of the global slotmap,
/// so any handle a reader stashed (e.g. the `derived` label the
/// `window.rs` example builds) would panic on the next read. To honor
/// the `window.rs:787` "operations never panic on a stale handle"
/// contract, this state keeps a pair of platform-owned **facade**
/// signals (`visible` / `search_text`) allocated in the **default
/// scope** (which is never disposed — it lives for the thread's
/// lifetime). The facades are what [`FindBarController`] hands out and
/// writes; they survive the runtime drop holding the identity value
/// (`false` / `""`) parked by [`unregister_find_bar_state`], so stashed
/// reads gracefully observe the documented default instead of panicking.
///
/// The runtime still owns its scope-bound source signals and drives
/// them on the Cmd+F path (`surface_find_bar` / `dismiss_find_bar`);
/// the [`bridge`](Self::bridge) effect mirrors those runtime-side writes
/// onto the facade so `is_visible()` reflects every visibility change
/// regardless of which path triggered it. The controller's own
/// `show`/`hide`/`toggle` write BOTH the facade (so reads are correct
/// synchronously, before any flush or command drain) AND the
/// scope-bound source (so the runtime's view stays in lockstep and the
/// bridge never clobbers a controller-set facade on a later flush).
pub(crate) struct FindBarState {
    /// Platform-owned, default-scope visibility facade. Writers: the
    /// controller's `show`/`hide`/`toggle` methods AND the
    /// [`bridge`](Self::bridge) effect mirroring the runtime's
    /// scope-bound source. Readers: user code via
    /// [`FindBarController::visible_signal`]. Survives runtime drop (parked
    /// at `false` by [`unregister_find_bar_state`]).
    pub(crate) visible: Signal<bool>,
    /// Platform-owned, default-scope search-text facade — the two-way
    /// query view, expressed on the reusable [`TwoWayFacade`] primitive.
    /// Writers: user code via
    /// [`FindBarController::search_text_signal`]`().set(...)` (programmatic query,
    /// reconciled OUTBOUND into a [`FindBarCommand::SetSearchText`]) AND the
    /// runtime's live-query mirror ([`mirror_find_bar_search_text_facade`] →
    /// [`TwoWayFacade::mirror`] — typing/IME/paste/undo + the dismiss-park).
    /// Readers: user code via `search_text_signal().get()`. The primitive owns the
    /// reconcile effect + the `last_reconciled` echo guard (yield rule +
    /// echo-freedom). Survives runtime drop (parked at `""` via
    /// [`TwoWayFacade::park`]).
    pub(crate) search_text: TwoWayFacade<String>,
    /// Platform-owned, default-scope ⌘F **scope** facade — the second
    /// [`TwoWayFacade`] consumer. Writers: user code
    /// via [`FindBarController::set_scope`] / [`FindBarController::scope_signal`]`()
    /// .set(...)`, reconciled OUTBOUND into a [`FindBarCommand::SetScope`]
    /// the runtime applies to the mounted bar. Readers: user code via
    /// `scope().get()` AND the runtime via [`find_bar_scope_for`] (the
    /// on-surface read that re-applies the durable config to a fresh bar).
    /// Uses ONLY the outbound direction — no live engine path moves the
    /// scope, so [`TwoWayFacade::mirror`] is never called for it. Survives
    /// runtime drop (parked at [`FindScope::default`]).
    pub(crate) scope: TwoWayFacade<FindScope>,
    pub(crate) options: TwoWayFacade<FindOptions>,
    pub(crate) query_status: Signal<FindQueryStatus>,
    /// The runtime's scope-bound visibility source signal (the handle
    /// the runtime's `surface_find_bar` / `dismiss_find_bar` set). The
    /// controller writes this IN ADDITION to the facade so the runtime's
    /// view and the bridge stay consistent. NOT handed to user code (it
    /// is disposed when the runtime's scope drops); reads of THIS handle
    /// after the runtime drops would panic, which is exactly why the
    /// stale-safe handout is the facade, not this.
    pub(crate) source_visible: Signal<bool>,
    /// Deferred-command queue. Writers: the controller's
    /// `show`/`hide`/`toggle` methods. Drained by the runtime at the
    /// start of `dispatch_event`.
    pub(crate) command_queue: Rc<RefCell<Vec<FindBarCommand>>>,
    /// Default-scope effect bridging the runtime's scope-bound
    /// **visibility** source onto the `visible` facade (so Cmd+F and other
    /// runtime-side `surface_find_bar` / `dismiss_find_bar` writes surface
    /// through `is_visible()`). Dropped by [`unregister_find_bar_state`]
    /// BEFORE the runtime's scope disposes the source cell, so the bridge
    /// never re-runs against a disposed signal.
    ///
    /// It does NOT mirror the search-text source: that source is inert (the
    /// live query lives in the arena-mounted bar), and a search
    /// arm here would clobber a user-set `search_text_signal()` facade back to
    /// `""` whenever visibility toggled. The search facade is instead
    /// driven directly by the user and reconciled onto the live bar by the
    /// [`search_text`](Self::search_text_signal) facade's own reconcile effect
    /// (owned inside the [`TwoWayFacade`]).
    ///
    /// `RefCell<Option<…>>` so `unregister_find_bar_state` can take +
    /// drop the handle while the entry is still in the registry map.
    pub(crate) bridge: RefCell<Option<EffectHandle>>,
}

thread_local! {
    /// Per-thread, per-window FindBar state registry. Populated by the
    /// runtime in `Runtime::new` via [`register_find_bar_state`];
    /// looked up by [`crate::WindowHandle::find_bar`] to mint
    /// controllers bound to the per-window state.
    ///
    /// The map stores `Rc<FindBarState>`. Controllers hold only a
    /// [`WindowId`] and re-resolve this map on every call,
    /// so a controller minted before the runtime registers state still
    /// drives it once registration happens, and gracefully no-ops once
    /// the runtime drops and [`unregister_find_bar_state`] removes the
    /// map entry (the re-resolution then returns `None`).
    pub(crate) static FIND_BAR_STATES: RefCell<HashMap<WindowId, Rc<FindBarState>>> =
        RefCell::new(HashMap::new());
}

/// Register a per-window [`FindBarState`] with the platform-side
/// registry. Called by `openapp_widget::Runtime::new` immediately after
/// the runtime allocates its per-window signals.
///
/// Idempotent in shape: re-registering for the same `window_id`
/// replaces the prior entry (the runtime is single-instance per
/// window; re-registration only happens in __test-support paths that
/// re-construct a runtime for the same id).
///
/// `#[doc(hidden)]` — this is a cross-crate plumbing seam, not a
/// user-facing API. The canonical user surface is
/// [`FindBarController`] returned by [`crate::WindowHandle::find_bar`].
#[doc(hidden)]
#[cfg_attr(debug_assertions, inline(never))]
pub fn register_find_bar_state(
    window_id: WindowId,
    visible: Signal<bool>,
    search_text: Signal<String>,
) -> Rc<RefCell<Vec<FindBarCommand>>> {
    let queue: Rc<RefCell<Vec<FindBarCommand>>> = Rc::new(RefCell::new(Vec::new()));

    // Ledger #5: allocate the handed-out facades in the DEFAULT scope
    // (no `SignalScope::run` is active here — `Runtime::new` registers
    // AFTER its `scope.run(...)` closure returns), so they outlive the
    // runtime's per-window scope and never panic on a stale read. Seed
    // them from the runtime's source signals so reads are correct from
    // the very first tick.
    let visible_facade = Signal::new(visible.peek());

    // Bridge: mirror every runtime-side write of the scope-bound source
    // signals onto the facades. This effect must OUTLIVE the runtime's
    // per-window scope (the facades it drives are parked at identity by
    // `unregister_find_bar_state` at window-close — the bridge handle is
    // dropped there explicitly, NOT swept by the per-window scope). It
    // subscribes to `visible` / `search_text`; it re-runs on each flush
    // after a runtime-side `surface_find_bar` / `dismiss_find_bar` (Cmd+F
    // path) so `is_visible()` / `search_text_signal()` reflect those changes. The
    // controller's own `show`/`hide`/`toggle` write BOTH facade and source
    // (synchronously), so controller-driven reads never wait on a flush AND
    // the bridge can never clobber a controller-set facade (source already
    // matches).
    //
    // **P5.3-02 (D1) — `root_effect()` makes the outlives-the-per-window-scope
    // intent EXPLICIT.** Under scope-owned-by-default a plain `effect()` would
    // home in whatever scope is active at this call. Today none is active
    // (`Runtime::new` registers AFTER its `scope.run(...)` closure returns),
    // so a plain `effect()` would still land in the default scope — but
    // `root_effect()` pins that intent robustly regardless of caller scope and
    // documents that this bridge is owned by the explicit handle (dropped at
    // `unregister_find_bar_state`), not by any droppable scope.
    let bridge = guarded_root_effect({
        let visible = visible.clone();
        let visible_facade = visible_facade.clone();
        move || {
            let v = visible.get();
            if visible_facade.peek() != v {
                visible_facade.set(v);
            }
        }
    });

    // Reconcile: a programmatic write to the handed-out search-text facade
    // (`FindBarController::search_text_signal().set(...)`) must DRIVE the live find.
    // The controller lives in the platform layer and cannot reach
    // `&mut Runtime`, so — exactly like `show`/`hide`/`toggle` — the write is
    // turned into a deferred command the runtime drains onto the live bar. The
    // [`TwoWayFacade`] owns the reconcile effect (seeded from the source so the
    // mandatory first run + same-value re-sets enqueue nothing) and the echo
    // guard; here we only supply the enqueue sink.
    let search_queue = queue.clone();
    let search_text = TwoWayFacade::new(search_text.peek(), move |cur: String| {
        search_queue
            .borrow_mut()
            .push(FindBarCommand::SetSearchText(cur));
    });

    // Scope config (Card C5): the SECOND `TwoWayFacade` consumer. Seeded at the
    // framework default (`FindScope::Page`) so the seed run enqueues nothing; a
    // real `set_scope` / `scope().set(...)` reconciles OUTBOUND into a
    // `SetScope` the runtime applies to the mounted bar. Purely outbound — no
    // live engine path moves the scope, so its `mirror` is never called.
    let scope_queue = queue.clone();
    let scope = TwoWayFacade::new(FindScope::default(), move |cur: FindScope| {
        scope_queue.borrow_mut().push(FindBarCommand::SetScope(cur));
    });

    let options_queue = queue.clone();
    let options = TwoWayFacade::new(FindOptions::default(), move |value| {
        options_queue
            .borrow_mut()
            .push(FindBarCommand::SetOptions(value));
    });
    let state = Rc::new(FindBarState {
        visible: visible_facade,
        search_text,
        scope,
        options,
        query_status: Signal::new(FindQueryStatus::Unavailable),
        source_visible: visible,
        command_queue: queue.clone(),
        bridge: RefCell::new(Some(bridge)),
    });
    FIND_BAR_STATES.with(|cell| {
        cell.borrow_mut().insert(window_id, state);
    });
    queue
}

/// Remove the per-window [`FindBarState`] from the platform-side
/// registry. Called by `Runtime::Drop`. Outstanding controllers
/// re-resolve to `None` after this returns and gracefully no-op; the
/// handed-out facade signals are parked at their identity value so
/// stashed reads observe the documented default, never panic.
///
/// `#[doc(hidden)]` — cross-crate plumbing seam.
#[doc(hidden)]
#[cfg_attr(debug_assertions, inline(never))]
pub fn unregister_find_bar_state(window_id: WindowId) {
    // Remove the entry first (taking ownership of the `Rc`), THEN — with
    // the registry borrow released — park the facades at their identity
    // value and drop the bridge effect. Doing the park/drop outside the
    // `FIND_BAR_STATES` borrow keeps us re-entrancy-safe (the facade
    // writes never touch this registry, but the bridge drop runs
    // `dispose_computation`, so we avoid holding the borrow across it).
    let removed = FIND_BAR_STATES.with(|cell| cell.borrow_mut().remove(&window_id));
    if let Some(state) = removed {
        // Ledger #5: drop ALL default-scope effects BEFORE the runtime's
        // `SignalScope` disposes the source cells (this `unregister` runs
        // inside `Runtime::drop` ahead of the scope drop), so no effect
        // re-runs against a disposed signal. Each [`TwoWayFacade::park`] drops
        // its own reconcile effect FIRST (so the identity park write cannot
        // re-enqueue a spurious command), then settles the facade + echo guard
        // at the documented identity value. Doing this for `search_text`
        // (identity `""`) and `scope` (identity `FindScope::default()`) leaves
        // a stashed `search_text_signal()` / `scope()` handle reading its default
        // gracefully instead of panicking on the disposed source.
        state.search_text.park(String::new());
        state.scope.park(FindScope::default());
        state.options.park(FindOptions::default());
        state
            .query_status
            .set_if_changed(FindQueryStatus::Unavailable);
        // The visibility bridge is a plain source→facade mirror (no reconcile
        // queue); drop it, then park the visibility facade at `false`.
        state.bridge.borrow_mut().take();
        if state.visible.peek() {
            state.visible.set(false);
        }
    }
}

/// Look up the per-window [`FindBarState`] by id. Returns `None` if
/// no runtime has registered state for the given window (happens for
/// __test-support `WindowHandle`s that never bound a runtime).
///
/// Crate-private: the only consumer is [`FindBarController::new`] in
/// the same module. The state shape itself is `pub(crate)` for
/// the same reason.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn find_bar_state_for(window_id: WindowId) -> Option<Rc<FindBarState>> {
    FIND_BAR_STATES.with(|cell| cell.borrow().get(&window_id).cloned())
}

/// The current, durable ⌘F [`FindScope`] configured for `window_id`, or
/// `None` when no runtime has registered state for the window.
///
/// The runtime reads this from `surface_find_bar` to re-apply the
/// app-configured scope to a freshly-surfaced bar — a fresh bar is minted per
/// ⌘F (blank-on-reopen, Pitfall 15), so a scope set once (even before the first
/// ⌘F) must be re-applied on every surface rather than resetting to the
/// default. Reads the durable default-scope facade (the SSOT
/// [`FindBarController::set_scope`] / [`FindBarController::scope_signal`] writes), so
/// it survives dismiss/resurface and is correct regardless of whether a
/// `SetScope` command has drained yet.
///
/// `#[doc(hidden)]` — cross-crate plumbing seam; the user surface is
/// [`FindBarController::scope_signal`].
#[doc(hidden)]
#[cfg_attr(debug_assertions, inline(never))]
pub fn find_bar_scope_for(window_id: WindowId) -> Option<FindScope> {
    FIND_BAR_STATES.with(|cell| {
        cell.borrow()
            .get(&window_id)
            .map(|state| state.scope.peek())
    })
}

/// Set the per-window FindBar visibility **facade** (the default-scope
/// signal handed out by [`FindBarController::visible_signal`]) eagerly.
///
/// The runtime's Cmd+F / Esc path (`surface_find_bar` / `dismiss_find_bar`)
/// writes its scope-bound SOURCE signal, which the [`bridge`](FindBarState::bridge)
/// effect mirrors onto the facade only on the next signal flush. Because
/// `Runtime::dispatch_event` does NOT flush, a synchronous
/// `is_visible().get()` taken immediately after a Cmd+F / Esc would observe
/// the stale facade. The runtime calls this alongside its source write so
/// the facade tracks the source synchronously — matching
/// [`FindBarController`]'s own write-BOTH contract (`show`/`hide`/`toggle`).
/// Writing both keeps `source == facade`, so the bridge never clobbers a
/// runtime-set facade on a later flush.
///
/// No-op when no runtime has registered state for `window_id` (e.g. a
/// __test-support window, or after the window closed).
///
/// `#[doc(hidden)]` — cross-crate plumbing seam, mirror of
/// [`register_find_bar_state`]. The user surface is [`FindBarController`].
#[doc(hidden)]
#[cfg_attr(debug_assertions, inline(never))]
pub fn set_find_bar_visible_facade(window_id: WindowId, visible: bool) {
    FIND_BAR_STATES.with(|cell| {
        if let Some(state) = cell.borrow().get(&window_id) {
            // Peek-guard the write: a same-value `set` is a redundant
            // dirty-mark (mirrors the bridge's own guard).
            if state.visible.peek() != visible {
                state.visible.set(visible);
            }
        }
    });
}

/// Mirror the bar's LIVE search query into the per-window search-text
/// **facade** (the handle handed out by [`FindBarController::search_text_signal`])
/// — the search-text analog of [`set_find_bar_visible_facade`].
///
/// The runtime calls this from its `dispatch_event` tail (right after the
/// per-event `recompute_if_query_changed` compare, while a bar is
/// surfaced) with the bar's current query, and from `dismiss_find_bar`
/// with `""` (the live query is gone; the bar reopens blank per Pitfall
/// 15). One call site per direction catches EVERY live mutation path —
/// typing, IME, paste, undo — without enumerating dispatch arms.
///
/// # Yield rule (pending programmatic writes win)
///
/// `search_text != last_reconciled` means user code wrote the facade and
/// the reconcile effect has not yet turned that into a
/// [`FindBarCommand::SetSearchText`] (the canonical case: a `.set(...)`
/// inside a click handler, i.e. DURING the very dispatch whose tail runs
/// this mirror — the live query is still the old value). The pending
/// programmatic value OWNS the next reconcile; mirroring the stale live
/// query over it would silently swallow the user's write — the exact
/// error-prone-design class this API was rebuilt to eliminate. So the
/// mirror yields.
///
/// # Echo-freedom
///
/// A mirror write syncs `last_reconciled` alongside the facade, so the
/// reconcile effect's next run observes `cur == last` and enqueues
/// nothing: live typing NEVER round-trips back into `set_search_query`
/// (which would redundantly recompute and reset the current match index).
///
/// No-op when no runtime has registered state for `window_id`.
///
/// `#[doc(hidden)]` — cross-crate plumbing seam; the user surface is
/// [`FindBarController::search_text_signal`].
#[doc(hidden)]
#[cfg_attr(debug_assertions, inline(never))]
pub fn mirror_find_bar_search_text_facade(window_id: WindowId, live: &str) {
    FIND_BAR_STATES.with(|cell| {
        if let Some(state) = cell.borrow().get(&window_id) {
            // The [`TwoWayFacade`] encapsulates the yield rule (a pending
            // programmatic write wins), the same-value skip, and echo-freedom
            // (sync the guard before the facade write) — findable-v2 Card C5.
            state.search_text.mirror(live.to_string());
        }
    });
}

/// Publish the arena-owned bar's derived query status to its read-only facade.
#[doc(hidden)]
#[cfg_attr(debug_assertions, inline(never))]
pub fn mirror_find_bar_query_status(window_id: WindowId, status: FindQueryStatus) {
    let state = FIND_BAR_STATES.with(|states| states.borrow().get(&window_id).cloned());
    if let Some(state) = state {
        state.query_status.set_if_changed(status);
    }
}

// ─────────────────────────────────────────────────────────────────────────
// FindBarController — user-facing programmatic API
// ─────────────────────────────────────────────────────────────────────────

/// Programmatic FindBar visibility controller. Returned by
/// [`crate::WindowHandle::find_bar`].
///
/// Core surface: `show` / `hide` / `toggle` plus the read-only
/// `visible_signal` -> `ReadSignal<bool>` / `search_text_signal` ->
/// `ReadSignal<String>` handles.
///
/// # Examples
///
/// ```ignore
/// use openapp::*;
/// // From a button's click event, with a captured `WindowHandle`:
/// let find = button("Find...");
/// find.clicked().listen(move |_| window_handle.find_bar().show());
///
/// // Status-bar reactive label:
/// let visible = window_handle.find_bar().visible_signal();
/// text(derived(move || if visible.get() { "Find: open" } else { "" }.to_string()));
/// ```
///
/// # Lifetime + cheap-to-clone
///
/// `FindBarController` is `Clone` — it holds only the [`WindowId`] and
/// re-resolves the per-window state through the `FIND_BAR_STATES`
/// registry on every method call (see below). Outstanding
/// controllers gracefully no-op when the bound runtime has dropped (the
/// registry entry is gone); operations never panic on a stale handle.
///
/// # Per-call registry resolution
///
/// The controller deliberately stores NO cached reference to the
/// per-window state. An earlier design snapshotted a `Weak<FindBarState>`
/// at construction; a controller minted from `WindowHandle::open(...)`
/// BEFORE the window's runtime materialized on the next event-loop tick
/// captured `Weak::default()` — a weak that can never `upgrade()` — and
/// `show`/`hide`/`toggle` no-op'd FOREVER, even after the runtime
/// registered its state. Resolving `find_bar_state_for` per call (like
/// every other `WindowHandle` method re-resolves the runtime registry —
/// `focus`/`set_title`/`request_redraw`/`set_cursor_icon`/
/// `set_ime_cursor_area`) makes the controller recover the moment the
/// window materializes, honoring `WindowHandle::open`'s
/// no-op-only-UNTIL-materialization contract.
///
/// `Copy`: the controller is only a window id (the state is re-resolved per
/// call), so a closure can capture it without a clone.
#[derive(Clone, Copy)]
pub struct FindBarController {
    /// The window this controller drives. The per-window state is
    /// re-resolved from `FIND_BAR_STATES` on every method call, so a
    /// controller minted before the window's runtime
    /// registered its state recovers automatically once it does, and
    /// gracefully no-ops once the runtime drops and unregisters.
    window_id: WindowId,
}

impl FindBarController {
    /// Construct a controller for `window_id`.
    ///
    /// Cheap and infallible: the controller stores only the id and
    /// re-resolves the per-window state from `FIND_BAR_STATES` on every
    /// method call. A controller minted before the window's
    /// runtime has registered state (e.g. immediately after
    /// `WindowHandle::open`, before the next event-loop tick
    /// materializes the window) gracefully no-ops UNTIL registration,
    /// then drives the registered state — it is never permanently
    /// severed.
    ///
    /// Crate-private: the canonical entry point is
    /// [`crate::WindowHandle::find_bar`].
    pub(crate) fn new(window_id: WindowId) -> Self {
        Self { window_id }
    }

    /// Re-resolve the per-window [`FindBarState`] from the registry.
    ///
    /// Called on every `show`/`hide`/`toggle`/`is_visible`/
    /// `search_text` so the controller binds to the CURRENT registered
    /// state at call time, not a construction-time snapshot. Returns
    /// `None` when no runtime is registered for the window (minted
    /// pre-materialization, or post-runtime-drop) — callers gracefully
    /// no-op / fall back to the identity value.
    fn resolve(&self) -> Option<Rc<FindBarState>> {
        find_bar_state_for(self.window_id)
    }

    /// Construct a controller for `window_id` without first holding a
    /// [`crate::WindowHandle`].
    ///
    /// This is the production-public counterpart to
    /// [`crate::WindowHandle::find_bar`] for code that holds no
    /// `WindowHandle`. Example apps frequently want to drive the
    /// per-window FindBar from a button handler attached to a widget
    /// that is part of the main window's body — but the user never
    /// holds a [`crate::WindowHandle`] for [`WindowId::MAIN`] (winit
    /// owns that window's creation). `for_window(WindowId::MAIN)`
    /// closes the gap by minting a controller bound to a known
    /// window id.
    ///
    /// Behaviour matches [`crate::WindowHandle::find_bar`]: if no
    /// runtime has registered state for `window_id` (e.g. before
    /// `App::window_created` fires for the main window — typically
    /// only inside very early test paths) operations gracefully no-op
    /// rather than panic.
    pub fn for_window(window_id: WindowId) -> Self {
        Self::new(window_id)
    }

    /// The window this controller drives.
    pub fn window_id(&self) -> WindowId {
        self.window_id
    }

    /// Surface the FindBar overlay on the bound window. If already
    /// visible, no-op (the runtime's `surface_find_bar` path is
    /// idempotent — see Pitfall 15 in `openapp-widgets::find_bar`'s
    /// rustdoc).
    ///
    /// Writes `true` to the visibility signal and pushes
    /// [`FindBarCommand::Show`] onto the per-window deferred-command
    /// queue. The runtime drains the queue at the start of its next
    /// `dispatch_event` tick and routes `Show` to
    /// `Runtime::surface_find_bar`. The signal write is eager so
    /// callers reading `is_visible().get()` immediately after `show()`
    /// observe the new value (write-now / observe-next-frame for
    /// derived-signal subscribers).
    pub fn show(&self) {
        if let Some(state) = self.resolve() {
            // Write BOTH the handed-out facade (so `is_visible()` reads
            // `true` synchronously) AND the runtime's scope-bound source
            // (so the runtime's view stays in lockstep and the bridge
            // effect can never clobber the facade on a later flush).
            state.visible.set(true);
            state.source_visible.set(true);
            state.command_queue.borrow_mut().push(FindBarCommand::Show);
        }
    }

    /// Dismiss the FindBar overlay. If not visible, no-op.
    pub fn hide(&self) {
        if let Some(state) = self.resolve() {
            state.visible.set(false);
            state.source_visible.set(false);
            state.command_queue.borrow_mut().push(FindBarCommand::Hide);
        }
    }

    /// Surface the FindBar in **find** mode (row 1 only), forcing find mode
    /// even if a bar is already open in replace mode.
    ///
    /// The find-mode counterpart of [`Self::show_replace`]. Distinct from
    /// [`Self::show`]: `show` surfaces a fresh bar but leaves an already-open
    /// bar's mode untouched, whereas `show_find` guarantees the bar ends in
    /// find mode (the runtime toggles an open replace-mode bar back to find).
    /// Use it for a menu row like *Edit ▸ Find…* that must land in find mode.
    ///
    /// Writes `true` to the visibility facade eagerly (so `is_visible().get()`
    /// reads `true` synchronously) and pushes [`FindBarCommand::ShowFind`]
    /// onto the deferred-command queue.
    ///
    /// # Trap: commands drain on the next DISPATCHED EVENT, not on a tick
    ///
    /// See [`Self::show_replace`] — the identical drain-timing trap applies to
    /// every queued command (`show` / `hide` / `toggle` / `show_find` /
    /// `show_replace`).
    pub fn show_find(&self) {
        if let Some(state) = self.resolve() {
            state.visible.set(true);
            state.source_visible.set(true);
            state
                .command_queue
                .borrow_mut()
                .push(FindBarCommand::ShowFind);
        }
    }

    /// Surface the FindBar in **replace** mode (row 1 + the replace row 2).
    ///
    /// The programmatic door to replace mode. Before G111 the ONLY way into
    /// replace mode was the bar's own disclosure chevron or the runtime's ⌥⌘F
    /// chord — a menu row (*Edit ▸ Find and Replace…*) that called
    /// [`Self::show`] opened the bar in FIND mode, and the consumer could not
    /// bind ⌥⌘F itself because that chord is RESERVED (see below). `show_replace`
    /// closes that gap: it surfaces the bar and reveals the replace row in one
    /// call, idempotently (an already-replace bar is left in replace mode).
    ///
    /// Writes `true` to the visibility facade eagerly and pushes
    /// [`FindBarCommand::ShowReplace`] onto the deferred-command queue.
    ///
    /// # Reserved chords: ⌘F and ⌥⌘F belong to the runtime
    ///
    /// The runtime binds two find-bar surface chords in its key dispatcher
    /// (`openapp_widget`'s `Runtime::dispatch_event`): **⌘F** surfaces (and
    /// toggles) the bar in find mode, and **⌥⌘F** surfaces it in replace mode
    /// (the "surface-then-reveal" path). Both are intercepted BEFORE the
    /// focused widget sees them, so an app that also bound ⌥⌘F to its own
    /// *Find and Replace…* action would SHADOW the runtime's binding (double
    /// handling / order-dependent surprises). Drive replace mode through
    /// `show_replace()` instead, and give the menu row a NON-reserved
    /// accelerator (or none).
    ///
    /// # Trap 1: commands drain on the next DISPATCHED EVENT, not on a tick
    ///
    /// `show_replace` (like every controller method) only ENQUEUES a command;
    /// the runtime drains the queue at the START of its next
    /// `dispatch_event`, NOT on a paint/idle tick. In a
    /// `HeadlessHarness` a bare `tick()`
    /// advances zero time and dispatches no event, so it does NOT drain — the
    /// bar stays unsurfaced after any number of ticks. A neutral dispatched
    /// event does drain it: one `MouseMove` (which never dismisses the bar and
    /// never mutates the query) surfaces the replace-mode bar. In a live app
    /// the next real user/OS event drains it, so this is invisible in
    /// production; it only bites headless tests that `tick()` and expect the
    /// bar to appear.
    ///
    /// # Trap 2: `replace_all` reads the CURRENT match — cold it returns 0
    ///
    /// Surfacing replace mode does not by itself give Replace-All anything to
    /// act on. The bar's `replace_all` resolves its target OWNER from the
    /// *current match*, so calling it before a query has resolved a current
    /// match is a no-op that returns `0` — set a query (and let it resolve a
    /// match) first. Note also that a page-scoped find resolves owners through
    /// each widget's `register_findable`; a widget that overrides only
    /// `as_findable` (as `RichDocArea` does today) is searchable but its
    /// matches are synthesized without a registered owner, so `replace_all`
    /// against it resolves nothing and returns `0`. Closing that is a
    /// held-file follow-on (`RichDocArea::register_findable`, tracked as the
    /// G111 replace-owner follow-on).
    pub fn show_replace(&self) {
        if let Some(state) = self.resolve() {
            state.visible.set(true);
            state.source_visible.set(true);
            state
                .command_queue
                .borrow_mut()
                .push(FindBarCommand::ShowReplace);
        }
    }

    /// Toggle visibility. Equivalent to
    /// `if is_visible.get() { hide() } else { show() }`.
    pub fn toggle(&self) {
        if let Some(state) = self.resolve() {
            if state.visible.get() {
                state.visible.set(false);
                state.source_visible.set(false);
                state.command_queue.borrow_mut().push(FindBarCommand::Hide);
            } else {
                state.visible.set(true);
                state.source_visible.set(true);
                state.command_queue.borrow_mut().push(FindBarCommand::Show);
            }
        }
    }

    /// Reactive visibility handle. Subscribers observe updates on the
    /// next frame's signal-flush (write-now /
    /// observe-next-frame).
    ///
    /// Returns a fresh `false` if no runtime is bound —
    /// keeps the surface usable from test contexts that haven't booted
    /// a runtime. Read-only: the runtime decides visibility.
    pub fn visible_signal(&self) -> ReadSignal<bool> {
        // Return a co-owning `.clone()` of the FACADE handle (ledger
        // #5): it keeps the cell alive across the runtime drop holding
        // `false`, so a stashed `derived` label never reads a dead cell
        // on a post-close read.
        if let Some(state) = self.resolve() {
            state.visible.read_only()
        } else {
            // No runtime — return a fresh false-valued signal. The
            // caller's read sees `false`. Test-
            // contexts that hold a `WindowHandle` minted via
            // `empty_window_handle_for_test_support` land here.
            Signal::new(false).read_only()
        }
    }

    /// Reactive search-text observation of the find bar's query. Reading it
    /// (`.get()` / `.peek()`) observes the CURRENT query no matter how it
    /// last changed (programmatic set, live typing, IME, paste, undo — and
    /// `""` once the bar is dismissed). Read-only (two-way BY
    /// METHOD) — [`Self::set_search_text`] drives the live find.
    ///
    /// A [`Self::set_search_text`] is applied with write-now / observe-next-frame timing:
    /// the platform-side reconcile effect turns it into a
    /// deferred [`FindBarCommand::SetSearchText`] that the runtime drains
    /// onto the mounted bar's `set_search_query` on its next
    /// `dispatch_event`. If no bar is mounted and the query is non-empty,
    /// the runtime surfaces one first (a programmatic "find this" is never
    /// a silent no-op); an empty query on a hidden bar is a no-op.
    ///
    /// ```ignore
    /// // Search the focused document for "TODO" from a menu action:
    /// window_handle.find_bar().set_search_text("TODO".to_string());
    /// ```
    ///
    /// Returns a fresh `""` if no runtime is bound (a
    /// __test-support window, or after the window closed) — reads observe
    /// `""`, never panicking.
    pub fn search_text_signal(&self) -> ReadSignal<String> {
        // The returned handle is the default-scope FACADE: it survives the
        // runtime drop holding `""`, so a stashed read never panics on a
        // disposed scope cell.
        if let Some(state) = self.resolve() {
            state.search_text.signal().read_only()
        } else {
            Signal::new(String::new()).read_only()
        }
    }

    /// Drive the live find with `text` (the write door of the
    /// two-way query). Write-now /
    /// observe-next-frame, as [`Self::search_text_signal`] describes; a graceful
    /// no-op when no runtime is bound.
    pub fn set_search_text(&self, text: String) {
        if let Some(state) = self.resolve() {
            state.search_text.signal().set(text);
        }
    }

    /// Reactive ⌘F **scope** observation — the search reach.
    /// Reading it (`.get()` / `.peek()`) observes the current
    /// [`FindScope`]. Read-only (two-way BY METHOD) —
    /// [`Self::set_scope`] drives the live find scope.
    ///
    /// Modeled on [`Self::search_text_signal`]: a [`Self::set_scope`] is applied with write-now /
    /// observe-next-frame timing — the platform-side reconcile
    /// effect turns it into a deferred [`FindBarCommand::SetScope`] that the
    /// runtime drains. The runtime applies it to the mounted bar (a mid-search
    /// scope change) and re-reads the durable facade on every ⌘F surface (via
    /// `find_bar_scope_for`), so a scope configured once — even BEFORE the
    /// first ⌘F — persists across the fresh-bar-per-⌘F lifecycle. Setting the
    /// scope never surfaces a bar (it is configuration, not a "find this").
    ///
    /// ```ignore
    /// // Confine ⌘F to the focused field for this window (app config):
    /// window_handle.find_bar().set_scope(FindScope::FocusedTarget);
    /// ```
    ///
    /// Returns a fresh `FindScope::Page` if no runtime is
    /// bound (a __test-support window, or after the window closed) — reads
    /// observe the default, never panicking.
    pub fn scope_signal(&self) -> ReadSignal<FindScope> {
        // The default-scope FACADE (like `search_text`): survives the runtime
        // drop holding `FindScope::default()`, so a stashed read never panics.
        if let Some(state) = self.resolve() {
            state.scope.signal().read_only()
        } else {
            Signal::new(FindScope::default()).read_only()
        }
    }

    /// Read-only status from the actual live native bar. Dismissal/window death
    /// parks Unavailable; invalid syntax is distinct from a valid zero-match query.
    pub fn query_status_signal(&self) -> ReadSignal<FindQueryStatus> {
        self.resolve().map_or_else(
            || Signal::new(FindQueryStatus::Unavailable).read_only(),
            |state| state.query_status.read_only(),
        )
    }

    /// Current per-window matcher options, retained across dismiss/resurface.
    pub fn options_signal(&self) -> ReadSignal<FindOptions> {
        self.resolve().map_or_else(
            || Signal::new(FindOptions::default()).read_only(),
            |state| state.options.signal().read_only(),
        )
    }
    /// Set matcher options. Applies to an open bar on the next command drain;
    /// a closed bar retains the configuration until it is surfaced.
    pub fn set_options(&self, options: FindOptions) {
        if let Some(state) = self.resolve() {
            state.options.signal().set(options);
        }
    }
    /// Advance the existing open bar. Does not open a closed bar.
    pub fn next(&self) {
        if let Some(state) = self.resolve() {
            state.command_queue.borrow_mut().push(FindBarCommand::Next);
        }
    }
    /// Move backward in the existing open bar. Does not open a closed bar.
    pub fn previous(&self) {
        if let Some(state) = self.resolve() {
            state
                .command_queue
                .borrow_mut()
                .push(FindBarCommand::Previous);
        }
    }
    /// Set the durable per-window search reach. Does not surface a closed bar.
    /// The reactive facade routes this through the existing native command queue.
    pub fn set_scope(&self, scope: FindScope) {
        if let Some(state) = self.resolve() {
            state.scope.signal().set(scope);
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Tests
// ─────────────────────────────────────────────────────────────────────────

// ─────────────────────────────────────────────────────────────────────────
// Singleton-worker harness for inline tests
// ─────────────────────────────────────────────────────────────────────────
//
// `openapp-signals` pins its [`SignalRuntime`] to the first thread that
// touches it (per ARCH §4.3 thread affinity). Cargo runs unit tests in
// parallel by default, which races the affinity capture. The
// singleton-worker pattern (mirrored from
// `crates/openapp-widget/src/runtime.rs::tests_support`) routes every
// signal-touching inline test through one shared worker so the
// affinity check sees a stable thread.
//
// Crate-private; only the inline `tests` module below uses it.
#[cfg(test)]
pub(crate) mod tests_support {

    /// Run `f` on the singleton worker thread and return its result.
    pub(crate) use openapp_test_worker::on_main;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::find_bar::tests_support::on_main;
    use openapp_signals::SignalRuntime;

    /// Test fixture: register fresh per-window state for `id`, returning
    /// the controller + the registered command-queue handle.
    pub(super) fn register_test_state(
        id: WindowId,
    ) -> (FindBarController, Rc<RefCell<Vec<FindBarCommand>>>) {
        let visible = Signal::new(false);
        let search_text: Signal<String> = Signal::new(String::new());
        let queue = register_find_bar_state(id, visible, search_text);
        let controller = FindBarController::new(id);
        (controller, queue)
    }

    #[test]
    fn find_bar_controller_show_sets_visible_true() {
        // P1.8.5 AC 11 — `show` writes `true` to the visibility signal.
        on_main(|| {
            let id = WindowId::MAIN;
            let (controller, _queue) = register_test_state(id);
            let visible = controller.visible_signal();
            assert!(!visible.get(), "fresh controller starts hidden");
            controller.show();
            assert!(visible.get(), "show() set visible=true");
            unregister_find_bar_state(id);
        });
    }

    #[test]
    fn find_bar_controller_hide_sets_visible_false() {
        // P1.8.5 AC 11 — `hide` writes `false` to the visibility signal.
        on_main(|| {
            let id = WindowId::from_raw(std::num::NonZeroU64::new(11).unwrap());
            let (controller, _queue) = register_test_state(id);
            controller.show();
            assert!(controller.visible_signal().get());
            controller.hide();
            assert!(
                !controller.visible_signal().get(),
                "hide() set visible=false"
            );
            unregister_find_bar_state(id);
        });
    }

    #[test]
    fn find_bar_controller_toggle_flips_visibility() {
        // P1.8.5 AC 11 — `toggle` flips the signal each invocation.
        on_main(|| {
            let id = WindowId::from_raw(std::num::NonZeroU64::new(12).unwrap());
            let (controller, _queue) = register_test_state(id);
            let visible = controller.visible_signal();
            assert!(!visible.get(), "fresh controller is hidden");
            controller.toggle();
            assert!(visible.get(), "first toggle shows");
            controller.toggle();
            assert!(!visible.get(), "second toggle hides");
            controller.toggle();
            assert!(visible.get(), "third toggle shows again");
            unregister_find_bar_state(id);
        });
    }

    #[test]
    fn find_bar_controller_show_pushes_show_command() {
        // P1.8.5 AC 8 — `show` pushes `Show` onto the deferred-command
        // queue (drained by `Runtime::dispatch_event`).
        on_main(|| {
            let id = WindowId::from_raw(std::num::NonZeroU64::new(13).unwrap());
            let (controller, queue) = register_test_state(id);
            controller.show();
            let cmds = queue.borrow();
            assert_eq!(cmds.as_slice(), &[FindBarCommand::Show]);
            drop(cmds);
            unregister_find_bar_state(id);
        });
    }

    #[test]
    fn find_bar_controller_show_replace_pushes_show_replace_command() {
        // G111 — `show_replace` enqueues `ShowReplace` (the runtime drains it
        // onto `surface_find_bar` + `toggle_replace_mode`) AND flips the
        // visibility facade eagerly (write-now / observe-next-frame).
        on_main(|| {
            let id = WindowId::from_raw(std::num::NonZeroU64::new(120).unwrap());
            let (controller, queue) = register_test_state(id);
            let visible = controller.visible_signal();
            assert!(!visible.get(), "fresh controller starts hidden");
            controller.show_replace();
            assert!(visible.get(), "show_replace() sets visible=true eagerly");
            assert_eq!(
                queue.borrow().as_slice(),
                &[FindBarCommand::ShowReplace],
                "show_replace() enqueues exactly one ShowReplace command",
            );
            unregister_find_bar_state(id);
        });
    }

    #[test]
    fn find_bar_controller_show_find_pushes_show_find_command() {
        // G111 — `show_find` enqueues `ShowFind` (forces find mode) and flips
        // the visibility facade eagerly.
        on_main(|| {
            let id = WindowId::from_raw(std::num::NonZeroU64::new(121).unwrap());
            let (controller, queue) = register_test_state(id);
            controller.show_find();
            assert!(
                controller.visible_signal().get(),
                "show_find() sets visible=true"
            );
            assert_eq!(
                queue.borrow().as_slice(),
                &[FindBarCommand::ShowFind],
                "show_find() enqueues exactly one ShowFind command",
            );
            unregister_find_bar_state(id);
        });
    }

    #[test]
    fn find_bar_controller_show_replace_no_runtime_gracefully_noop() {
        // G111 — like every controller method, show_find / show_replace on a
        // controller for an unregistered window gracefully no-op (no panic).
        on_main(|| {
            let id = WindowId::from_raw(std::num::NonZeroU64::new(122).unwrap());
            let controller = FindBarController::new(id);
            controller.show_find();
            controller.show_replace();
            let v = controller.visible_signal();
            SignalRuntime::flush();
            assert!(!v.get());
        });
    }

    #[test]
    fn find_bar_controller_no_runtime_gracefully_noop() {
        // P1.8.5 AC 10 — `FindBarController` is cheap to construct;
        // operations on a controller for an unregistered window
        // gracefully no-op (no panic, signals fresh-default).
        on_main(|| {
            let id = WindowId::from_raw(std::num::NonZeroU64::new(99).unwrap());
            let controller = FindBarController::new(id);
            controller.show();
            controller.hide();
            controller.toggle();
            let v = controller.visible_signal();
            // Fresh signal — value is its initial `false`.
            SignalRuntime::flush();
            assert!(!v.get());
        });
    }

    #[test]
    fn find_bar_controller_search_text_reflects_state() {
        // `search_text` returns one shared read handle; `set_search_text`
        // (the named write door, card w7-18a) both (a) round-trips to
        // every read handle AND (b) drives the live search — the
        // platform-side reconcile effect turns each real change into a
        // `SetSearchText` command the runtime drains.
        on_main(|| {
            let id = WindowId::from_raw(std::num::NonZeroU64::new(14).unwrap());
            let (controller, queue) = register_test_state(id);
            let st2 = controller.search_text_signal();
            controller.set_search_text("hello".to_string());
            SignalRuntime::flush();
            assert_eq!(st2.get(), "hello", "the write round-trips to every clone");
            // The reconcile effect enqueued a SetSearchText for the runtime
            // to drain onto the live bar — the write is NOT a dead cell.
            assert_eq!(
                queue.borrow().as_slice(),
                &[FindBarCommand::SetSearchText("hello".to_string())],
                "a search_text_signal() write enqueues SetSearchText for the live search",
            );
            unregister_find_bar_state(id);
        });
    }

    #[test]
    fn find_bar_controller_search_text_reconcile_skips_seed_and_same_value() {
        // The reconcile effect's last-value guard: the effect's mandatory
        // first run (facade seeded at "") enqueues nothing, and a re-set to
        // the SAME value is not re-enqueued (only real changes drive the
        // live search).
        on_main(|| {
            let id = WindowId::from_raw(std::num::NonZeroU64::new(16).unwrap());
            let (controller, queue) = register_test_state(id);
            // Force the effect's first run; the "" seed must not enqueue.
            SignalRuntime::flush();
            assert!(
                queue.borrow().is_empty(),
                "the initial \"\" seed must not enqueue a spurious command",
            );
            controller.set_search_text("dup".to_string());
            SignalRuntime::flush();
            controller.set_search_text("dup".to_string());
            SignalRuntime::flush();
            assert_eq!(
                queue.borrow().as_slice(),
                &[FindBarCommand::SetSearchText("dup".to_string())],
                "a same-value re-set must not enqueue a second command",
            );
            unregister_find_bar_state(id);
        });
    }

    /// Audit Rank 15b — `FindBarController::for_window`
    /// (`find_bar.rs:243`) is the production-public entry point
    /// (the no-`WindowHandle` counterpart to
    /// [`crate::WindowHandle::find_bar`], for the `WindowId::MAIN` body
    /// that winit owns). It was never exercised. This pins that
    /// `for_window` binds to the SAME registered per-window state as the
    /// crate-private `FindBarController::new` — i.e. a controller minted
    /// via `for_window` drives the registered `visible` signal +
    /// command queue exactly like the `WindowHandle::find_bar` path, and
    /// gracefully severs (no panic) once the state is unregistered.
    #[test]
    fn for_window_binds_registered_state_and_drives_visibility() {
        on_main(|| {
            let id = WindowId::from_raw(std::num::NonZeroU64::new(15).unwrap());
            // Register per-window state the way Runtime::new would.
            let visible = Signal::new(false);
            let search_text: Signal<String> = Signal::new(String::new());
            let queue = register_find_bar_state(id, visible, search_text);

            // Build the controller via the production-public entry.
            let controller = FindBarController::for_window(id);
            assert_eq!(
                controller.window_id(),
                id,
                "for_window must bind the controller to the given WindowId"
            );

            let vis = controller.visible_signal();
            assert!(!vis.get(), "freshly-registered state starts hidden");

            // show → visible flips true AND a Show command is enqueued for
            // the runtime drain — proving for_window reached the registered
            // state (not a severed no-op handle).
            controller.show();
            assert!(vis.get(), "show() through for_window set visible=true");
            assert_eq!(
                queue.borrow().as_slice(),
                &[FindBarCommand::Show],
                "show() must enqueue FindBarCommand::Show on the registered queue"
            );

            // hide → visible flips false.
            controller.hide();
            assert!(!vis.get(), "hide() through for_window set visible=false");

            // toggle → flips back to true (state is currently false).
            controller.toggle();
            assert!(
                vis.get(),
                "toggle() through for_window flipped visible=true"
            );
            assert_eq!(
                queue.borrow().as_slice(),
                &[
                    FindBarCommand::Show,
                    FindBarCommand::Hide,
                    FindBarCommand::Show,
                ],
                "the show/hide/toggle sequence enqueues Show, Hide, Show in order"
            );

            // After unregister the controller's per-call registry
            // re-resolution returns None — further operations gracefully
            // no-op (no panic) per the for_window rustdoc contract.
            unregister_find_bar_state(id);
            controller.show();
            controller.hide();
            controller.toggle();
            // is_visible falls back to a fresh false-valued signal.
            let severed = controller.visible_signal();
            SignalRuntime::flush();
            assert!(
                !severed.get(),
                "after unregister, is_visible() returns a fresh false signal"
            );
        });
    }
}

/// Options controlling a `Findable::find` call.
///
/// Default is `case_sensitive: false, whole_word: false, regex: false`
/// — the canonical FindBar starting state.
///
/// `Copy + Default`; the
/// struct is intentionally three plain `bool` fields with no internal
/// invariants.
///
/// # `#[non_exhaustive]` (findable-v2)
///
/// The struct is `#[non_exhaustive]` so future find knobs (e.g. a
/// `unicode_case_fold` flag) append without a breaking change. Construct
/// via [`FindOptions::default`] + the builder setters
/// ([`Self::with_case_sensitive`] / [`Self::with_whole_word`] /
/// [`Self::with_regex`]) — a struct literal `FindOptions { .. }` is
/// rejected outside this crate by construction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct FindOptions {
    /// When `true`, match queries case-sensitively. When `false`
    /// (default), `find("Hello", ...)` matches "hello" / "HELLO" /
    /// "HeLLo" all the same. The framework's own text-widget
    /// `Findable::find` impls fold BOTH query and content through
    /// Unicode simple case folding in both literal and regex modes, so a
    /// case-insensitive `über` also matches `Über`, `ß` matches `ẞ`,
    /// and Cyrillic / other cased scripts fold correctly — not just
    /// ASCII. A caseless script (CJK) matches verbatim.
    pub case_sensitive: bool,
    /// When `true`, only match when the query forms a whole word
    /// (both ends lie on UAX-29 word boundaries). Implementations use
    /// `unicode-segmentation` for the word-boundary test.
    pub whole_word: bool,
    /// When `true`, interpret `query` as a regular expression rather
    /// than a literal substring.
    ///
    /// The framework's own text-widget `Findable::find` impls honor
    /// this with a Unicode-aware regex engine. [`Self::case_sensitive`] and
    /// [`Self::whole_word`] apply in both modes; whole-word filtering uses
    /// UAX-29 boundaries in the original text. Invalid patterns (e.g. a
    /// half-typed `a(`) and zero-width matches yield no matches.
    pub regex: bool,
}

impl FindOptions {
    /// Builder setter: return a copy with `case_sensitive` set.
    ///
    /// Composes off [`FindOptions::default`] — the canonical construction
    /// path now that the struct is `#[non_exhaustive]`.
    #[must_use]
    pub fn with_case_sensitive(mut self, case_sensitive: bool) -> Self {
        self.case_sensitive = case_sensitive;
        self
    }

    /// Builder setter: return a copy with `whole_word` set.
    #[must_use]
    pub fn with_whole_word(mut self, whole_word: bool) -> Self {
        self.whole_word = whole_word;
        self
    }

    /// Builder setter: return a copy with `regex` set.
    #[must_use]
    pub fn with_regex(mut self, regex: bool) -> Self {
        self.regex = regex;
        self
    }
}

/// Current matcher options for runtime reconciliation, from the same controller facade.
#[doc(hidden)]
pub fn find_bar_options_for(window_id: WindowId) -> Option<FindOptions> {
    find_bar_state_for(window_id).map(|state| state.options.peek())
}

#[cfg(test)]
mod cowriter_g252_checks {
    use super::*;
    #[test]
    fn canonical_options_reconcile_without_surface_and_park_on_close() {
        super::tests_support::on_main(|| {
            let id = WindowId::from_raw(std::num::NonZeroU64::new(242252).unwrap());
            let (controller, queue) = super::tests::register_test_state(id);
            let options = FindOptions::default()
                .with_case_sensitive(true)
                .with_whole_word(true)
                .with_regex(true);
            controller.set_options(options);
            openapp_signals::SignalRuntime::flush();
            assert_eq!(find_bar_options_for(id), Some(options));
            assert_eq!(
                queue.borrow().as_slice(),
                &[FindBarCommand::SetOptions(options)]
            );
            queue.borrow_mut().clear();
            controller.set_options(options);
            openapp_signals::SignalRuntime::flush();
            assert!(queue.borrow().is_empty());
            controller.next();
            controller.previous();
            assert_eq!(
                queue.borrow().as_slice(),
                &[FindBarCommand::Next, FindBarCommand::Previous]
            );
            assert!(!controller.visible_signal().peek());
            let read = controller.options_signal();
            unregister_find_bar_state(id);
            assert_eq!(read.peek(), FindOptions::default());
            assert_eq!(controller.options_signal().peek(), FindOptions::default());
        });
    }
}
