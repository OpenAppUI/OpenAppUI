//! [`WidgetApp`] — the framework-shipped multi-window [`App`] orchestrator.
//!
//! The runtime (in `openapp-widget`) implements `App` on top of the widget
//! tree; games and custom apps can implement `App` directly. This module
//! provides the canonical
//! framework [`App`] impl that coordinates one [`Runtime`] per window plus
//! a global [`SignalScope`] shared across windows.
//!
//! # Architecture
//!
//! ```text
//!                          WidgetApp
//!  ┌─────────────────────────────────────────────────────────────┐
//!  │                                                             │
//!  │   global_scope: SignalScope   ← cross-window signals        │
//!  │                                                             │
//!  │   runtimes: HashMap<WindowId, Runtime>                      │
//!  │     ├── WindowId::MAIN  ──→ Runtime { arena, scope, ... }   │
//!  │     ├── WindowId(2)     ──→ Runtime { arena, scope, ... }   │
//!  │     └── WindowId(3)     ──→ Runtime { arena, scope, ... }   │
//!  │                                                             │
//!  │   per_window_body_factory: Option<Rc<dyn Fn(WindowId) ->    │
//!  │                                  Box<dyn Widget>>>          │
//!  │     ← invoked inside `App::window_created` to build the     │
//!  │       new window's root widget.                              │
//!  │                                                             │
//!  │   pending_bodies: HashMap<WindowId, Box<dyn FnOnce()->Child>>│
//!  │     ← deferred BUILD closures for `WidgetApp::set_body`.    │
//!  │       run under the target window's scope_run               │
//!  │       (build-arena cx live) at the first-frame drain.       │
//!  │       `WidgetApp::new`'s build closure bypasses this map    │
//!  │       and constructs in-session at construction time.       │
//!  │                                                             │
//!  └─────────────────────────────────────────────────────────────┘
//! ```
//!
//! # Lifecycle
//!
//! 1. User code: `let app = WidgetApp::new(|| WidgetApp::root(my_root_widget()));`.
//! 2. User code: `openapp_platform::run_app(config, app)`.
//! 3. Inside `run_app`, the platform `OpenAppHandler` opens the OS-level
//!    main window and calls `App::draw(WindowId::MAIN, painter, size)` /
//!    `App::on_event(WindowId::MAIN, event)` per frame.
//! 4. To open additional windows from inside an event handler, user code
//!    calls [`openapp_platform::WindowHandle::open(config)`][open]. The
//!    platform creates the window and calls `App::window_created` on the
//!    active `WidgetApp`, which registers a fresh [`Runtime`] for the new
//!    [`WindowId`] (see the interplay section below).
//! 5. When the user closes a window, the window's
//!    [`ClosePolicy`](openapp_platform::ClosePolicy) (set on its
//!    [`WindowConfig`](openapp_platform::WindowConfig)) is asked first — every
//!    window, the last one included — so a document window can offer "save
//!    before closing": `Cancel` keeps the window and its content. An allowed
//!    close of the last window is a quit attempt that the app's
//!    [`QuitPolicy`](openapp_platform::QuitPolicy) decides. Once a window
//!    closes, the platform calls [`App::on_window_close(window)`][close] and
//!    the orchestrator drops the per-window [`Runtime`], which fires the
//!    slotmap-drop unregister path (Q40 trampoline) for every widget in that
//!    window's arena.
//!
//! [open]: openapp_platform::WindowHandle::open
//! [close]: openapp_platform::App::on_window_close
//!
//! # Per-window vs. global signal scope
//!
//! The scope rule:
//!
//! > Each window has its own widget tree, signal scope, and focus manager.
//! > **Global signals (signals declared outside any window's scope) are
//! > visible across windows.** Menu bar shortcuts route to the focused
//! > window.
//!
//! The implementation honors this by:
//!
//! - Each per-window [`Runtime`] (constructed by `Runtime::new`)
//!   owns its own [`SignalScope`].
//! - [`WidgetApp`] owns a single global [`SignalScope`] shared across
//!   windows. Signals declared while neither a per-window scope nor any
//!   widget body is active live in this global scope.
//!
//! A global signal write reaches every window's paint through each
//! runtime's own per-window dirty-bit propagation, not through the
//! orchestrator, which provides the foundation: one Runtime per window,
//! fresh ids, isolated arenas.
//!
//! # `WindowHandle::open` ↔ `App::window_created` interplay
//!
//! When user code calls `WindowHandle::open(config)` from inside an event
//! handler in production:
//!
//! 1. `WindowHandle::open` looks up the per-thread dispatcher
//!    (`openapp_platform::window::OPEN_DISPATCHER`); if unbound (the
//!    runtime has not started yet) it returns
//!    [`PlatformError::RuntimeNotStarted`].
//! 2. The production dispatcher (installed by `OpenAppHandler::resumed`)
//!    pre-allocates a fresh [`WindowId`] from a per-thread monotonic
//!    counter, enqueues a `(WindowId, WindowConfig)` pair onto the per-
//!    thread deferred-creation queue, and mints a [`WindowHandle`] for
//!    that id. The handle is returned synchronously.
//! 3. On the next `winit::application::ApplicationHandler::about_to_wait`
//!    callback, `OpenAppHandler::drain_pending_windows` walks the queue
//!    with `&ActiveEventLoop` in scope. For each pending request it
//!    materializes the OS-level winit window via
//!    `event_loop.create_window(attrs)` and then invokes
//!    [`App::window_created(id, &config)`][window_created] on the
//!    orchestrator. The orchestrator's [`Self::window_created`] override
//!    allocates a per-window [`Runtime`] for the pre-allocated id.
//!
//! [window_created]: openapp_platform::App::window_created
//!
//! The framework-driven path (e.g., a "New Window…" menu action)
//! calls `App::create_window(config)` directly without going
//! through `WindowHandle::open`. That path stays inline / synchronous —
//! the menu handler IS already inside a winit-supplied callback.
//!
//! Either path keeps the orchestrator's invariant — **one `WindowId` ↔ one
//! `Runtime` ↔ one OS window**.
//!
//! ## Asynchronous-creation user contract
//!
//! Apps must wait at least one event-loop tick after `WindowHandle::open`
//! returns before inserting widgets into the new window's arena. The
//! handle's `id()` is valid synchronously (so `set_body(handle.id(), …)`
//! may be called immediately — the body lands in `pending_bodies` and is
//! drained on first paint), but `WidgetApp::runtime_mut(handle.id())`
//! returns `None` until `App::window_created` fires for that id.
//!
//! Apps that prefer the declarative path register a per-window factory
//! at construction time via [`WidgetApp::with_per_window_body`]; the
//! framework invokes the factory inside `App::window_created` and
//! installs the returned body as the new window's root with no further
//! user-side bookkeeping required.
//!
//! # Foreign-type discipline
//!
//! No `winit::*` / `softbuffer::*` / `taffy::*` / `skia_safe::*` types
//! appear in any signature in this module. The orchestrator composes
//! first-party types (`Runtime`, `WindowId`, `WindowConfig`,
//! `SignalScope`, `Box<dyn Widget>`).
use openapp_platform::clock::Instant;
use std::collections::HashMap;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::time::Duration;

#[cfg(any(test, feature = "__test-support"))]
use openapp_geo::Rect;
use openapp_geo::{LayoutDirection, Point, Size};
use openapp_paint::Painter;
#[cfg(any(test, feature = "__test-support"))]
use openapp_platform::HeadlessAnswer;
use openapp_platform::{App, EventResult, NextWake, UiEvent, WindowConfig, WindowHandle, WindowId};
use openapp_signals::{ReadSignal, Signal, SignalRuntime, SignalScope};
use openapp_style::Theme;

#[cfg(any(test, feature = "__test-support"))]
use openapp_platform::PlatformError;

// CARD AQ — `window_handles` is now `Rc<RefCell<…>>` (shared with the OS-terminate
// resolver), so `RefCell` is needed in production, not only under test.
use std::cell::RefCell;

use crate::build_arena::Child;
use crate::hot_patch::hot_body;
use crate::runtime::{Runtime, WindowBody};
use crate::widget::Widget;

/// First non-`MAIN` [`WindowId`] the orchestrator hands out. [`WindowId::MAIN`]
/// is `1`; [`WidgetApp::create_window`] allocates 2, 3, 4, ...
const FIRST_FRESH_WINDOW_ID: u64 = 2;

/// Deferred per-window root BUILD closure.
///
/// A body registered before its window's [`Runtime`] exists is stored as a
/// build closure, NOT a pre-built value: the closure runs inside the target
/// window's full ambient scope set ([`Runtime::scope_run`], which includes the
/// 5th build-arena scope), so the tree CONSTRUCTS under that window's live
/// arena cx and returns the inserted root's typed [`Child`] id. This is the
/// multi-window arm of the build-closure model — per-window
/// signal/scope isolation is preserved because construction runs
/// under the window's OWN scopes, never MAIN's.
type PendingRootBuild = Box<dyn FnOnce() -> Child>;

/// Per-window body factory closure. Stored on [`WidgetApp`] when a user
/// calls [`WidgetApp::with_per_window_body`]; invoked by the
/// orchestrator inside `App::window_created` for every new window the
/// platform's deferred-creation queue surfaces. The factory's return
/// value is inserted as the new window's root via
/// [`crate::WidgetArena::insert_dyn`]. Aliased to keep the
/// `WidgetApp::per_window_body_factory` field type below clippy's
/// `type_complexity` lint threshold.
type PerWindowBodyFactory = Rc<dyn Fn(WindowId) -> Box<dyn Widget>>;
/// Installs one detached presenter in a freshly created window's runtime; see
/// [`WidgetApp::with_per_window_detached`].
type PerWindowDetached = Rc<dyn Fn(&mut Runtime, &WindowHandle)>;
type ThemeBrand = Rc<dyn Fn(&mut Theme)>;
#[derive(Clone, Copy, PartialEq, Eq)]
enum ThemeDoor {
    Default,
    Appearance,
    Custom,
}

// The type lives in `openapp-platform` (a window's theme intent rides its
// `WindowConfig`); this crate re-exports it.
pub use openapp_platform::ThemeIntent;

/// The app's appearance intent, supplied to [`WidgetApp::appearance`].
/// Auto follows live system theme changes; Light and Dark select a fixed family.
/// A bound signal can change this choice while the app's windows remain mounted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Appearance {
    /// Follow live system appearance (the default).
    #[default]
    Auto,
    /// Use the light family.
    Light,
    /// Use the dark family.
    Dark,
}
impl crate::PersistEncode for Appearance {
    type Record = String;
    fn encode(&self) -> String {
        match self {
            Self::Auto => "auto",
            Self::Light => "light",
            Self::Dark => "dark",
        }
        .into()
    }
    fn decode(record: String) -> Option<Self> {
        match record.as_str() {
            "auto" => Some(Self::Auto),
            "light" => Some(Self::Light),
            "dark" => Some(Self::Dark),
            _ => None,
        }
    }
}

/// Framework-shipped [`App`] orchestrator. Owns a [`Runtime`] per window
/// plus a global [`SignalScope`] shared across windows.
///
/// User code constructs via [`WidgetApp::new`], optionally registers a
/// per-window body factory via [`WidgetApp::with_per_window_body`], and
/// passes the result to [`openapp_platform::run_app`].
///
/// # Single-window apps
///
/// ```ignore
/// use openapp_platform::{run_app, WindowConfig};
/// use openapp_widget::WidgetApp;
///
/// let body: Box<dyn openapp_widget::Widget> = Box::new(/* your root */);
/// let app = WidgetApp::new(body);
/// run_app(WindowConfig::default().title("Hello"), app)?;
/// # Ok::<(), openapp_platform::PlatformError>(())
/// ```
///
/// # Multi-window apps
///
/// Windows are opened imperatively: user code calls `WindowHandle::open(config)`
/// from inside an event handler; the orchestrator's `create_window` allocates
/// a fresh id and registers the per-window [`Runtime`]. The widget tree for
/// that window comes from the per-window body factory passed to
/// [`WidgetApp::with_per_window_body`].
///
/// # `App` impl
///
/// `WidgetApp` implements [`App`]: `on_event` / `draw` route to the
/// per-window [`Runtime`]; `create_window` allocates fresh ids;
/// `on_window_close` drops the per-window runtime (firing the slotmap
/// drop unregister path).
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct WidgetApp {
    /// The window this app stands for: `MAIN` for
    /// [`Self::new`], the given id for [`Self::new_as`]. Returned by
    /// [`App::primary_window`]; every window-keyed piece of app state (the
    /// menu bar registry, the geometry key, the menu-focus fallback) reads it.
    primary: WindowId,
    /// Per-window runtimes. Each entry owns its own arena, signal scope,
    /// focus manager, etc. The dirty-propagation cost-model is
    /// per-window: writing a signal in window A's scope only invalidates
    /// window A.
    runtimes: HashMap<WindowId, Runtime>,
    /// Independent native minimized and occluded axes, folded for runtime pause.
    window_visibility: HashMap<WindowId, (bool, bool)>,
    /// Body BUILD closures registered before the corresponding [`Runtime`]
    /// was constructed (e.g. via the __test-support [`WidgetApp::set_body`]
    /// path before `App::window_created` fires). Drained on first frame:
    /// each closure runs inside the target window's [`Runtime::scope_run`]
    /// ambient scope set (incl. the 5th build-arena scope), so the deferred
    /// tree constructs under that window's OWN arena cx and the returned
    /// [`Child`] becomes the window root.
    ///
    /// The [`WidgetApp::new`] path does
    /// not route the MAIN body through `pending_bodies` — it mounts at
    /// construction time. The map is kept for the `set_body` escape hatch
    /// and for windows registered via [`Self::create_window`] /
    /// [`App::window_created`] without a per-window body factory.
    pending_bodies: HashMap<WindowId, PendingRootBuild>,
    /// Optional per-window body factory. When `App::window_created`
    /// fires for a fresh window, the factory is invoked with the
    /// allocated [`WindowId`] and its return value is inserted as the
    /// new window's root via [`crate::WidgetArena::insert_dyn`]. The
    /// closure runs inside the per-window runtime's [`SignalScope`], so
    /// signals constructed inside the factory belong to that window's
    /// scope (state isolation).
    per_window_body_factory: Option<PerWindowBodyFactory>,
    /// Detached presenters every window that takes the per-window body also
    /// gets, in registration order ([`Self::with_per_window_detached`]).
    per_window_detached: Vec<PerWindowDetached>,
    /// Global cross-window [`SignalScope`]. Signals declared outside any
    /// per-window scope live here.
    global_scope: SignalScope,
    /// Next fresh [`WindowId`] to hand out. Monotonically increasing
    /// from [`FIRST_FRESH_WINDOW_ID`]; never reused within a session.
    next_id: u64,
    /// Orchestrator-level theme signal, installed via
    /// [`Self::theme`] (or its [`Self::appearance`] shorthand).
    ///
    /// The per-window `Runtime` subscribes to this signal inside
    /// `App::window_created`. The signal is stored at the orchestrator level
    /// (not inside a global static) so cross-window scope isolation is
    /// preserved: each window's
    /// subscription is independent; theme writes fan out to every open
    /// window via the per-window subscription path, NOT via a shared
    /// global listener.
    ///
    /// **The build-time DEFAULT theme intent.**
    ///
    /// The intent [`App::window_created`] applies to any window that does NOT
    /// have an explicit per-window override in [`Self::window_intents`]. The
    /// three builders set this: [`Self::theme`] / [`Self::appearance`]
    /// → [`ThemeIntent::Explicit`]; [`Self::no_theme`] →
    /// [`ThemeIntent::Disabled`]; un-chained `WidgetApp::new` leaves the
    /// default [`ThemeIntent::FollowSystem`].
    ///
    /// Theme intent is window-scoped, not process-global (see
    /// [`ThemeIntent`]).
    ///
    /// **Mutual exclusion.** The builders [`Self::theme`] /
    /// [`Self::appearance`] / [`Self::no_theme`] panic with a clear
    /// diagnostic when chained after the other has set a contradictory
    /// default (Explicit ⇄ Disabled). The mutual exclusion is the "no silent
    /// breakage" choice:
    /// chaining both would silently pick last-write-wins, which is bug-prone.
    default_intent: ThemeIntent,
    theme_door: ThemeDoor,
    /// App-owned appearance choice; the derived theme reads it.
    appearance_source: crate::MaybeSignal<Appearance>,
    /// One lazy system subscription per app, reused when its choice changes.
    appearance_system: Option<ReadSignal<Theme>>,
    /// Brand projection, run inside the derived theme's tracking scope.
    brand: Option<ThemeBrand>,

    /// **The per-window `window_id →
    /// ThemeIntent` map.**
    ///
    /// Per-window overrides keyed on [`WindowId`]. A window present here
    /// resolves to its own entry; a window absent here resolves to
    /// [`Self::default_intent`]. [`Self::window_theme_intent`] is the builder
    /// that seeds an explicit per-window entry; [`App::window_created`]
    /// records each window's RESOLVED intent here (e.g. a [`ThemeIntent::
    /// FollowSystem`] window records the `Theme::system_signal()` it
    /// auto-installed as [`ThemeIntent::Explicit`]) so each window resolves
    /// **independently**: no window's resolution mutates state another
    /// window reads.
    window_intents: HashMap<WindowId, ThemeIntent>,
    /// **The per-window `window_id →
    /// [`LayoutDirection`]` override map.**
    ///
    /// Seeded at [`App::window_created`] from the window's
    /// `WindowConfig::layout_direction` (the test-support
    /// `set_layout_direction` writes it too), mirroring [`Self::window_theme_intent`]'s [`Self::window_intents`] map). A
    /// window present here carries an explicit base-direction *intent* (`Auto |
    /// Ltr | Rtl`); a window absent here resolves to the C1 locale-default
    /// (`Auto`). [`Self::resolve_direction`] turns the intent into the concrete
    /// `Ltr`/`Rtl` threaded into the per-window [`Runtime`] before each frame.
    ///
    /// Stores the raw *intent* (`Auto` is kept, not eagerly resolved) so a later
    /// locale switch re-resolves an `Auto`-intent window — exactly the
    /// `ThemeIntent::FollowSystem` shape ([`Self::window_intents`]). Resolution
    /// happens at the read (`resolve_direction`), not the write.
    window_directions: HashMap<WindowId, LayoutDirection>,
    /// The reading direction an `Auto` window follows: the
    /// locale service's derived `layout_direction` signal, handed in by the
    /// umbrella (`openapp::WidgetApp`, which owns the service) through
    /// [`Self::follow_locale_direction`]. `None`: no locale service, and an
    /// `Auto` window is left-to-right.
    locale_direction: Option<ReadSignal<LayoutDirection>>,
    /// App-wide synchronous quit policy, captured by the platform at run start.
    quit_policy: openapp_platform::QuitPolicy,
    /// Wall-clock timestamp of the previous
    /// [`App::about_to_wait`] invocation. `None` until first call;
    /// thereafter holds the [`Instant`] used to compute the per-frame
    /// `delta: Duration` fed into each per-window
    /// [`crate::Runtime::advance_animations`].
    last_animation_tick: Option<Instant>,
    /// **Orchestrator-level cross-window drag forwarding cache.**
    ///
    /// Holds the destination [`WindowId`] of the most recent
    /// `Start` / `Over` / `Drop` forward through
    /// [`Self::dispatch_drag_event`]. When the next non-`Cancel`
    /// event targets a DIFFERENT window than this cache, the
    /// orchestrator emits `drag::cross_window_forward` BEFORE
    /// forwarding into the destination's per-window
    /// [`crate::Runtime::dispatch_drag_event`].
    ///
    /// Cleared on `Cancel`. The cache spans the lifetime of a single
    /// drag-and-drop interaction (Start → Over* → Drop OR Cancel).
    ///
    /// Cross-window forwarding is the orchestrator's
    /// responsibility, NOT the OS drag layer. The orchestrator holds
    /// the single-in-flight-drag invariant; per-window runtimes
    /// observe only their slice of the drag's lifecycle.
    last_drag_window: Option<WindowId>,
    drag_source_owner: Option<(WindowId, openapp_geo::WidgetId)>,
    /// **Orchestrator-level menu-bar definition.**
    ///
    /// Installed via [`Self::with_menu_bar`]; persisted here so every
    /// future window opened via `App::window_created` can re-install
    /// the same `MenuDef` into its per-window registry entry. The
    /// builder ALSO writes the def into the registry for
    /// `WindowId::MAIN` immediately (the registry is the
    /// state-of-truth that the per-window runtime's overlay paint
    /// pass reads on every frame).
    ///
    /// `None` = no menu bar installed (the default). The runtime's
    /// overlay paint pass skips silently when
    /// `openapp_platform_services::menu::registry::get_menu_bar`
    /// returns `None` for the current window.
    ///
    /// **Last-write-wins.** Calling `with_menu_bar` a second time
    /// replaces the prior def (matches the
    /// `palette_request_handler` last-write-wins semantics).
    menu_bar_def: Option<openapp_platform_services::MenuDef>,
    /// The find bar every window of this app opens on ⌘F
    /// ([`Self::with_find_bar`]); handed to each runtime as it is created.
    /// `None` — the app's windows have no find bar.
    find_bar: Option<crate::FindBarFactory>,
    /// The find bar's parts every window applies ([`Self::find_bar_styles`]);
    /// handed to each runtime as it is created. `None`: the presenter's own.
    find_bar_styles: Option<crate::FindBarStyles>,
    /// The framework's drawn bar, supplied by the upper widgets layer
    /// ([`Self::with_drawn_menu_bar`]); `Drawn` mounts it and `Native` keeps it as
    /// the stand-in where no native bar exists. `None`: this app draws no bar.
    drawn_menu_bar: Option<crate::MenuBarFactory>,
    /// The app's chosen presentation ([`Self::menu_bar_presentation`]); `None`
    /// is the default, `Drawn`.
    menu_bar_presentation: Option<crate::MenuBarPresentation>,
    /// Menu Tier-2 (2026-07-06) — the reactive re-install effect for
    /// the stashed menu-bar def. Created by [`Self::with_menu_bar`];
    /// its closure touches every `enabled_when`/`checked` signal in
    /// the def (subscribing itself) and re-fires `set_menu_bar(MAIN)`
    /// whenever one changes, so the NATIVE (`Native`) NSMenu is
    /// rebuilt with fresh enabled/checkmark state. (The in-canvas
    /// strip needs no effect — its per-frame paint reads subscribe the
    /// strip widget directly.) Held here because dropping the
    /// `EffectHandle` disposes the effect.
    menu_reactive_effect: Option<openapp_signals::EffectHandle>,
    /// Menu buildout — the window predefined-role keystrokes route to:
    /// the most recent window to receive [`UiEvent::FocusGained`]
    /// (`MAIN` until then). A menu selection acts on the app's focused
    /// window by definition, and the OS delivers `FocusGained` before
    /// any menu interaction can occur.
    menu_focused_window: WindowId,
    /// The app-owned persistence identity, shared by preferences and geometry.
    ///
    /// Set by [`Self::with_app_id`], shared with the ambient preference context. When `Some(app_id)`,
    /// the runtime RESTORES each window's last-saved frame (origin + size) at
    /// creation and SAVES the live frame on close, keyed under `app_id` in
    /// [`openapp_platform_services::Preferences`]. `None` (the default) = the
    /// hook is OFF and a window opens at the OS default frame, exactly as
    /// before. This is the single source of truth the RESTORE arm
    /// ([`App::window_created`] / [`Self::restored_window_config`]) and the
    /// SAVE arm ([`App::on_window_close`]) both gate on.
    ///
    /// **Layering (the B3 trap).** `Window` lives in `openapp-platform`, BELOW
    /// `openapp-platform-services` where `Preferences` lives — a window cannot
    /// read `Preferences`. This wiring lives in the runtime (`openapp-widget`),
    /// ABOVE both: it reads `Preferences` (services) and applies the frame via
    /// the platform `WindowConfig::position` surface. No `platform → services`
    /// edge.
    app_id: Option<Rc<str>>,
    /// **Per-window [`WindowHandle`] stash.**
    ///
    /// [`App::on_window_close`] receives only a [`WindowId`], NOT a
    /// `&WindowHandle`, but the SAVE arm must read the live frame off the
    /// handle (`outer_position()` + `size()`) before dropping the runtime. So
    /// [`App::window_created`] (which DOES receive `&WindowHandle`) stashes a
    /// cheap `handle.clone()` here — the same capture idiom the IME / cursor /
    /// scale seams already use — and `on_window_close` reads it back. Only
    /// populated when `app_id.is_some()` (a non-persisting app
    /// pays nothing).
    ///
    /// Live handles for geometry persistence and native window context.
    window_handles: Rc<RefCell<HashMap<WindowId, WindowHandle>>>,
    /// api-frame-key — the preferences key each window's frame is saved under,
    /// recorded at `window_created` from its config (`WindowConfig::frame_key`
    /// and `remember_frame`) for the SAVE arm in `on_window_close`, which knows
    /// the window by id only. `None`: the window saves nothing — opted out, or a
    /// secondary window without a key. The RESTORE arm reads the config itself.
    frame_keys: HashMap<WindowId, Option<String>>,
    /// App-owned one-shot cleanup, transferred to the platform at run start.
    final_teardown: Option<Box<dyn FnOnce() + 'static>>,
    /// The window whose LIVE input the DevTools bridge is recording, if
    /// any. Set by an applied `InspectRequest::Record { start: Some }`; read by
    /// [`App::on_event`] to tap every dispatched [`UiEvent`] into the bridge
    /// recorder. Per-`WidgetApp` (not a bridge thread-local) so a two-window
    /// process records ONLY its inspected window, never the DevTools window.
    #[cfg(feature = "devtools-bridge")]
    devtools_recording: Option<WindowId>,
    /// The in-flight bridge input REPLAY driver, if any. Set by an
    /// applied `InspectRequest::Replay { trace }`; pumped each frame
    /// ([`Self::pump_input_replay`]) which injects each recorded step through
    /// the normal event entry on the recorded clock deltas.
    #[cfg(feature = "devtools-bridge")]
    devtools_replay: Option<InputReplayDriver>,
}

/// The in-flight bridge input-replay state. Injects [`steps`] into
/// [`window`] one recorded clock-delta at a time.
#[cfg(feature = "devtools-bridge")]
struct InputReplayDriver {
    /// The inspected window the steps are injected into.
    window: WindowId,
    /// The recorded steps (event + clock delta before it).
    steps: Vec<openapp_platform::input_trace::TraceStep>,
    /// The index of the next step to inject.
    next: usize,
    /// The platform-clock instant the next step is due.
    deadline: Instant,
}

/// 60 Hz nominal frame budget for animation pacing. The
/// `Duration::from_micros(16_667)` form preserves precision; using
/// `Duration::from_millis(16)` would drift to 62.5 Hz. Variable-refresh
/// (ProMotion / 120Hz) pacing via a per-window `refresh_rate_hz`
/// display-link — replacing this fixed constant — is tracked:
/// architectural_debt.md Entry 7.
pub const FRAME_BUDGET: Duration = Duration::from_micros(16_667);

/// **Encode a window frame as a 16-byte record.**
///
/// The frame is four `f32` logical-pixel scalars — `origin.x`, `origin.y`,
/// `size.width`, `size.height` — laid out little-endian (`f32::to_le_bytes`),
/// 16 bytes total. No serde, no new dependency: the record
/// rides the [`openapp_platform_services::Preferences`] serde-free bytes layer
/// (`set_bytes`/`get_bytes`). The inverse is [`decode_frame`].
fn encode_frame(origin: Point, size: Size) -> [u8; 16] {
    let mut out = [0u8; 16];
    out[0..4].copy_from_slice(&origin.x.to_le_bytes());
    out[4..8].copy_from_slice(&origin.y.to_le_bytes());
    out[8..12].copy_from_slice(&size.width.to_le_bytes());
    out[12..16].copy_from_slice(&size.height.to_le_bytes());
    out
}

/// **Decode a 16-byte window-frame record.**
///
/// Inverse of [`encode_frame`]. Returns `None` for any record that is not
/// exactly 16 bytes (a short / garbage / foreign on-disk record), so a corrupt
/// preferences entry degrades to the OS-default frame rather than panicking or
/// restoring a bogus origin.
fn decode_frame(bytes: &[u8]) -> Option<(Point, Size)> {
    let raw: &[u8; 16] = bytes.try_into().ok()?;
    let f = |i: usize| f32::from_le_bytes([raw[i], raw[i + 1], raw[i + 2], raw[i + 3]]);
    Some((
        Point::new(f(0), f(4)),
        Size {
            width: f(8),
            height: f(12),
        },
    ))
}

fn decode_saved_frame(bytes: &[u8]) -> Option<(Option<Point>, Size)> {
    if bytes.len() == 12 && &bytes[..4] == b"SIZE" {
        let size = Size {
            width: f32::from_le_bytes(bytes[4..8].try_into().ok()?),
            height: f32::from_le_bytes(bytes[8..12].try_into().ok()?),
        };
        if size.width.is_finite()
            && size.height.is_finite()
            && size.width > 0.0
            && size.height > 0.0
        {
            return Some((None, size));
        }
        return None;
    }
    let (origin, size) = decode_frame(bytes)?;
    if !origin.x.is_finite()
        || !origin.y.is_finite()
        || !size.width.is_finite()
        || !size.height.is_finite()
        || size.width <= 0.0
        || size.height <= 0.0
    {
        return None;
    }
    Some((Some(origin), size))
}

impl WidgetApp {
    /// Native menu callbacks enqueue commands outside winit dispatch. Apply
    /// older commands before the next input event, including its key-up.
    fn drain_pending_menu_roles(&mut self) {
        for role in openapp_platform_services::take_pending_menu_roles() {
            if role.perform_window_role(self.menu_focused_window) {
                continue;
            }
            match role.edit_command() {
                Some(command) => {
                    // U5-3 — the edit command's canonical chord, stamped with
                    // the platform's concrete accelerator twin (⌘ / Ctrl) by
                    // the one table: exactly the KeyDown the platform's key
                    // translation produces, so widgets decode it through
                    // `EditCommand::from_key` like a real keystroke.
                    let ev = command.key_down(openapp_geo::Platform::current());
                    if let Some(runtime) = self.runtimes.get_mut(&self.menu_focused_window) {
                        let _consumed = runtime.dispatch_event(&ev);
                    } else {
                        // A1-16 — the routing target names no live runtime.
                        // With the `on_window_close` reset above this should be
                        // unreachable in production (the id always resolves to
                        // MAIN or the live focused window); trace the miss so a
                        // future dangling-id regression is observable rather
                        // than a silently-dropped edit action.
                        let target = format!("{:?}", self.menu_focused_window);
                        openapp_trace::event!(
                            "menu::role::routing_miss",
                            "menu_focused_window" => target.as_str(),
                        );
                    }
                }
                None => {
                    let role_str = format!("{role:?}");
                    openapp_trace::event!(
                        "menu::role::unhandled",
                        "role" => role_str.as_str(),
                    );
                }
            }
        }
    }

    /// Snapshot first: receiving callbacks may enqueue another broadcast.
    /// Never clear that later work after this fanout has completed.
    fn apply_unattributed_pending_widget_dirty(&self) {
        let entries = SignalRuntime::take_unattributed_pending_widget_dirty();
        if entries.is_empty() {
            return;
        }
        for (window, runtime) in &self.runtimes {
            runtime.apply_pending_signal_dirty_entries(&entries);
            SignalRuntime::mark_pending_paint_for(window.raw().get());
        }
    }

    /// Build a fresh orchestrator whose [`WindowId::MAIN`] widget tree is
    /// CONSTRUCTED by `build` under a live build session — **the build-closure
    /// entry**.
    ///
    /// `new()` mints the MAIN [`Runtime`] (and thus the per-window arena)
    /// FIRST, then runs `build` inside [`Runtime::scope_run`] — the full
    /// per-window ambient scope set with the 5th build-arena scope on top —
    /// so every constructor run inside the closure self-inserts into the
    /// live MAIN arena at construction (ids, not values). The
    /// closure returns the root's typed [`Child`] (see [`Self::root`]),
    /// which is pinned via `set_root`. The body is live as soon as
    /// `App::draw(MAIN, ...)` first fires — ZERO ticks, the
    /// construction invariant.
    ///
    /// ```ignore
    /// let app = WidgetApp::new(|| WidgetApp::root(column().child(text("hi"))));
    /// ```
    ///
    /// Constructing a composite OUTSIDE a build session panics;
    /// standalone construction runs inside
    /// [`crate::build_arena::with_build_arena_scope`].
    ///
    /// # Thread affinity
    ///
    /// Constructing a [`Runtime`] (transitively a [`SignalScope`]) calls
    /// `openapp_signals::SignalRuntime::assert_main_thread`. This means
    /// `WidgetApp::new` must run on the same thread that will later call
    /// [`openapp_platform::run_app`] (the main thread on macOS).
    ///
    /// # Accessibility preferences
    ///
    /// The app follows the operating system's accessibility preferences
    /// (increase contrast, reduce motion, reduce transparency, text scale)
    /// from the start: the constructor installs the OS reader before `build`
    /// runs, so the body already reads the user's settings and every later
    /// change reaches [`openapp_style::AccessibilityPreferences::signal`].
    /// [`Self::ignore_system_accessibility`] opts out;
    /// [`Self::accessibility_preferences`] supplies the app's own values.
    pub fn new(build: impl Fn() -> Child + 'static) -> Self {
        Self::new_as(WindowId::MAIN, build)
    }

    /// Build the app's observable state once, then the window body that
    /// borrows it, both inside the real mount session. The body is kept and
    /// re-run by a hot-reload rebuild; the state is not, so the returned
    /// handle stays the one every rebuilt body reads.
    ///
    /// # What owns the state
    ///
    /// `state` runs inside the main window's scope: not the body's scope,
    /// which a rebuild replaces, and not an application-wide one. What the
    /// closure registers there (an effect, an event listener, a scoped task
    /// or resource, a timer) is owned by the main window. It survives a
    /// hot-reload rebuild, and it ends when the main window closes, even
    /// while other windows of the application stay open. The values in `S`
    /// are handles: a signal `S` holds stays readable and writable as long
    /// as a handle exists; only what was registered to run stops.
    ///
    /// State whose effects must outlive the main window is registered under
    /// an owner the application keeps: a [`SignalScope`] held in `S`
    /// (`scope.run(|| ..)`), or `openapp_signals::root_effect`.
    ///
    /// Follows the OS accessibility preferences like [`Self::new`].
    pub fn build<S: Clone + 'static>(
        state: impl FnOnce() -> S,
        body: impl Fn(&S) -> Child + 'static,
    ) -> (Self, S) {
        follow_system_accessibility();
        let mut primary = Runtime::new(WindowId::MAIN);
        let state = primary.scope_run(state);
        let kept = state.clone();
        primary.mount_body(WindowBody::Root(Rc::new(move || hot_body(|| body(&kept)))));
        (Self::assemble(WindowId::MAIN, primary), state)
    }

    /// [`Self::new`] with the primary window at `window` instead of
    /// [`WindowId::MAIN`]: the app's first runtime — the one `build` mounts
    /// into — is `window`'s, and the app owns NO `MAIN` runtime until one is
    /// created. A harness that stands for a specific window (a DevTools
    /// window beside an inspected `MAIN`) builds its app here,
    /// so nothing it runs is attributed to, published for, or routed to a
    /// `MAIN` it is not. [`Self::new`] is this with `MAIN`.
    ///
    /// The window keeps `build` and runs it again for a hot-reload rebuild
    /// (`openapp_async::hot_reload::request_rebuild`): state created inside
    /// resets, state created outside and moved in survives.
    ///
    /// Follows the OS accessibility preferences like [`Self::new`].
    pub fn new_as(window: WindowId, build: impl Fn() -> Child + 'static) -> Self {
        follow_system_accessibility();
        let mut primary = Runtime::new(window);
        primary.mount_body(WindowBody::Root(Rc::new(move || hot_body(&build))));
        Self::assemble(window, primary)
    }

    /// Test-support: [`Self::new`] with a one-shot body that is never kept,
    /// so the window never rebuilds — for harnesses that mount a widget
    /// value or a borrowing closure. A fixture does not read the OS: it keeps
    /// the accessibility preferences the test set (the harness's environment).
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn new_once(build: impl FnOnce() -> Child) -> Self {
        Self::mount_once(WindowId::MAIN, build)
    }

    /// Test-support: [`Self::new_as`] with a one-shot body (see [`Self::new_once`]).
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn new_as_once(window: WindowId, build: impl FnOnce() -> Child) -> Self {
        Self::mount_once(window, build)
    }

    #[cfg(any(test, feature = "__test-support"))]
    fn mount_once(window: WindowId, build: impl FnOnce() -> Child) -> Self {
        let mut primary = Runtime::new(window);

        // Construct the body IN-SESSION (the full ambient scope set with
        // the build-arena cx on top) and pin the returned root id.
        let root = primary.scope_run(build);
        primary.set_root(root.id());

        Self::assemble(window, primary)
    }

    /// Insert `widget` as a ROOT-candidate into the live build session and
    /// return its typed [`Child`] id.
    ///
    /// This is the standard tail of a [`Self::new`] /
    /// window/root build closure:
    /// `WidgetApp::new(|| WidgetApp::root(column().child(...)))`. The
    /// insert runs through the full [`crate::WidgetArena::insert_dyn`]
    /// funnel under the ambient scope set the surrounding session installed,
    /// so every insert-time hook (register_children realize, text-model,
    /// findable, drop/drag, reactive trigger) fires exactly as a mounted
    /// tree requires.
    ///
    /// # Panics
    ///
    /// Panics when called OUTSIDE a build session (no ambient build arena):
    /// call it from a build closure the framework runs ([`Self::new`],
    /// [`Self::build`], [`Self::with_per_window_body`],
    /// [`Self::with_detached`], [`Self::with_per_window_detached`]).
    pub fn root(widget: impl Widget + 'static) -> Child {
        let cx = crate::build_arena::current_build_arena().expect(
            "WidgetApp::root() called outside a build session; call it at the \
             end of a build closure the framework runs: `WidgetApp::new(|| ...)`, \
             `WidgetApp::build`, `WidgetApp::with_per_window_body` or \
             `WidgetApp::with_detached`",
        );
        // 04d idiom: `into_boxed_widget` hands a `Box<dyn Widget>` to the
        // funnel AS-IS (never double-boxes an already-boxed body, whose
        // outer box would bind the no-op blanket `register_children`).
        let boxed = widget.into_boxed_widget();
        // Scoped borrow (G1): released as soon as the funnel returns.
        let (id, _handle) = {
            let mut arena = cx.borrow_mut();
            arena.insert_dyn(boxed)
        };
        Child::new(id)
    }

    /// Shared constructor tail: wrap the freshly-mounted primary runtime (at
    /// `window`) in the orchestrator's default state. Field semantics
    /// documented inline.
    fn assemble(window: WindowId, primary: Runtime) -> Self {
        // Tier 3: join `dx serve --hot-patch` when it started this process.
        #[cfg(feature = "hot-patch")]
        openapp_async::hot_patch::connect();
        let mut runtimes = HashMap::new();
        runtimes.insert(window, primary);

        Self {
            primary: window,
            runtimes,
            window_visibility: HashMap::new(),
            pending_bodies: HashMap::new(),
            per_window_body_factory: None,
            per_window_detached: Vec::new(),
            global_scope: SignalScope::new(),
            next_id: FIRST_FRESH_WINDOW_ID,
            // Phase 4.3 TC.1a (D1): the post-`p4-theme-fix3` auto-follow
            // default. Un-chained `WidgetApp::new(body)` resolves every
            // window to `FollowSystem` (auto-installs `Theme::system_signal()`
            // at `window_created`). `.theme(...)` / `.appearance(Appearance::Auto)`
            // override this default with `Explicit`; `.no_theme()` with
            // `Disabled`.
            //
            // Merge note (p43-merge-closure): reconciled with main's
            // Phase 4.2 one-state repaint migration (04f4c96) — the v0.1
            // `theme_signal`/`theme_explicitly_disabled` fields are
            // replaced by this per-window ThemeIntent map, and the deleted
            // `repaint_request` closure field is gone (no longer passed to
            // `Runtime::new`).
            default_intent: ThemeIntent::FollowSystem,
            theme_door: ThemeDoor::Default,
            appearance_source: crate::MaybeSignal::value(Appearance::Auto),
            appearance_system: None,
            brand: None,

            // Phase 4.3 TC.1a (D1): no per-window overrides at construction.
            // `.window_theme_intent(id, intent)` seeds explicit entries;
            // `window_created` records each window's resolved intent.
            window_intents: HashMap::new(),
            // P5.0-i18n C6/B2a — no per-window direction overrides at
            // construction. A window's `WindowConfig::layout_direction` seeds its
            // entry at `window_created`; a window absent here resolves to the
            // locale-default `Auto`.
            window_directions: HashMap::new(),
            locale_direction: None,
            // P4.24-bundle1c — no palette-request handler installed by
            // default. Embedders opt in via registered actions.
            // C7 (GAPS G81) — no pre-quit veto hook by default. Embedders opt
            // in via `Self::quit_policy`; absent, `MenuRole::Quit` resolves
            // straight to `request_quit()` as before.
            quit_policy: openapp_platform::QuitPolicy::Allow,
            last_animation_tick: None,
            // P4.7: cross-window drag-forwarding cache. None means no
            // drag is in flight (no prior window to detect a crossing
            // against).
            last_drag_window: None,
            drag_source_owner: None,
            // P4.8-fix1: no menu-bar def installed by default.
            // Embedders opt in via `Self::with_menu_bar`.
            menu_bar_def: None,
            // w5-148: no find bar until `Self::with_find_bar`.
            find_bar: None,
            find_bar_styles: None,
            drawn_menu_bar: None,
            menu_bar_presentation: None,
            // Menu Tier-2: the reactive re-install effect rides in with
            // the def (`Self::with_menu_bar`).
            menu_reactive_effect: None,
            // Menu buildout: predefined-role keystroke synthesis routes
            // to the most-recently-focused window; MAIN until the
            // first FocusGained arrives.
            menu_focused_window: window,
            // Phase 6.1 B3 (p61-10): window-geometry persistence is OFF by
            // default. Embedders opt in via
            // `Self::with_app_id`; the per-window handle
            // stash stays empty until then.
            app_id: None,
            window_handles: Rc::new(RefCell::new(HashMap::new())),
            frame_keys: HashMap::new(),
            // CARD AQ — no final teardown by default; embedders opt in via
            // `Self::on_final_teardown`, captured by the platform before native init.
            final_teardown: None,

            #[cfg(feature = "devtools-bridge")]
            devtools_recording: None,
            #[cfg(feature = "devtools-bridge")]
            devtools_replay: None,
        }
    }

    /// Register a per-window body factory.
    ///
    /// When a NEW window is created (via
    /// [`openapp_platform::WindowHandle::open(config)`][open] from inside
    /// an event handler — the deferred-creation path),
    /// the factory is invoked with the assigned [`WindowId`] and its
    /// return value is inserted into the new window's arena as the
    /// root. The factory runs INSIDE the new per-window runtime's
    /// [`SignalScope`], so signals constructed inside the factory
    /// closure are owned by that window's scope (per-window
    /// state-isolation).
    ///
    /// The DevTools window (when `openapp-devtools` is installed) is not
    /// this factory's: the framework mounts the DevTools root there itself
    /// and never asks the factory for it.
    ///
    /// Calling this method multiple times replaces the prior factory
    /// (last-write wins). Calling it after the first non-MAIN window
    /// has already been created does NOT retroactively re-provision
    /// that window — the factory only runs for windows created AFTER
    /// the factory is registered.
    ///
    /// **Multi-window app contract:** users construct the orchestrator
    /// via `WidgetApp::new(body).with_per_window_body(|id| ...)` to
    /// drop a wrapper-`App` pattern for multi-window apps.
    ///
    /// [open]: openapp_platform::WindowHandle::open
    ///
    /// # Lifetime
    ///
    /// The factory closure is `'static` — it cannot borrow non-`'static`
    /// data from the calling scope. Closures that need to share state
    /// across invocations should clone an [`std::rc::Rc`] / [`std::sync::Arc`]
    /// of the shared state into themselves.
    pub fn with_per_window_body<F>(mut self, factory: F) -> Self
    where
        F: Fn(WindowId) -> Box<dyn Widget> + 'static,
    {
        self.per_window_body_factory = Some(Rc::new(move |id| hot_body(|| factory(id))));
        self
    }

    /// Install a detached widget in every window opened after startup: each
    /// window the [per-window body factory](Self::with_per_window_body) builds
    /// a body for. This is where a later window gets its own tooltip or toast
    /// presenter; the app's own window takes [`Self::with_detached`].
    ///
    /// `build` runs once per such window, right after its body mounts, inside
    /// that window's signal, timer, animation and arena scopes, and receives
    /// the new window's handle. The widget is installed at
    /// [`OverlayOrigin::Window`](crate::OverlayOrigin::Window) and lives until
    /// the window closes. Each call adds one presenter; they install in call
    /// order.
    ///
    /// The DevTools window and a splash window are the framework's and get
    /// none, as they take no per-window body. A window that was already open
    /// when this builder ran is not revisited.
    pub fn with_per_window_detached<W: crate::Widget + 'static>(
        mut self,
        build: impl Fn(&WindowHandle) -> W + 'static,
    ) -> Self {
        let build = Rc::new(build);
        self.per_window_detached
            .push(Rc::new(move |runtime, window| {
                let (build, window) = (Rc::clone(&build), window.clone());
                runtime.install_detached(crate::OverlayOrigin::Window, move || build(&window));
            }));
        self
    }

    /// **Install a theme signal as the app's theme-source-of-truth.**
    ///
    /// Every per-window [`Runtime`] subscribes to `signal` inside the
    /// [`App::window_created`] callback (per `App::window_created`'s
    /// `theme_signal` arm below). When the signal updates (e.g.,
    /// macOS NSAppearance toggles dark mode, or the user
    /// programmatically writes a new `Theme` into the signal), every
    /// open window receives the new theme within one frame via the
    /// per-window paint-dirty propagation path.
    ///
    /// **Per-window scope isolation preserved**: the
    /// subscription lives inside each
    /// window's [`Runtime`] (owned by its `EffectHandle`), so theme
    /// writes fan out to all windows BUT per-window FocusManager /
    /// signal scope / clipboard scope independence is not collapsed.
    /// The per-window runtime contracts hold after subscription.
    ///
    /// **One-line auto-follow convenience:** use
    /// [`Self::appearance`] for the common "follow OS
    /// Appearance" case — Auto resolves the system signal through the
    /// private appearance installer, shared with Light and Dark.
    ///
    /// **Idempotency / re-install:** calling `theme` a second time
    /// replaces the prior signal. Every existing runtime drops its
    /// old subscription and installs a fresh one bound to the new
    /// signal (Pitfall 6 — already-allocated MAIN runtime stays
    /// connected after the swap).
    pub fn theme(mut self, signal: impl Into<ReadSignal<Theme>>) -> Self {
        if self.theme_door == ThemeDoor::Appearance {
            panic!("WidgetApp::theme() conflicts with .appearance(...) / .brand(...); choose one theme door.");
        }
        if matches!(self.default_intent, ThemeIntent::Disabled) {
            panic!("WidgetApp::theme() called after .no_theme(); the two are mutually exclusive.");
        }
        self.theme_door = ThemeDoor::Custom;
        self.install_theme(signal.into())
    }

    // Appearance uses the subscription installer without selecting custom theme.
    fn install_theme(mut self, signal: ReadSignal<Theme>) -> Self {
        // Subscribe every already-allocated runtime to the new
        // signal. The MAIN runtime allocated in `WidgetApp::new` is
        // always present; additional runtimes may be present if the
        // user opened a window before calling `theme` (Pitfall 6).
        for runtime in self.runtimes.values_mut() {
            runtime.subscribe_theme(signal.clone());
        }
        // Phase 4.3 TC.1a (D1): record the explicit signal as the build-time
        // DEFAULT intent. Every window not given a per-window override via
        // `.window_theme_intent(...)` resolves to this signal at
        // `window_created` time.
        self.default_intent = ThemeIntent::Explicit(signal);
        self
    }

    /// Apply Light / Dark / Auto through the app's one appearance binding.
    /// A signal keeps the user's choice live; Auto follows system changes.
    /// Composes with brand; mutually exclusive with custom theme in both orders.
    pub fn appearance(mut self, appearance: impl Into<crate::MaybeSignal<Appearance>>) -> Self {
        self.select_appearance_door("appearance");
        self.appearance_source = appearance.into();
        self.refresh_appearance()
    }

    /// Brand the resolved appearance with tokens and app colour roles.
    /// Signal reads inside this projection participate in the same derived theme.
    /// Composes with appearance; mutually exclusive with custom theme in both orders.
    pub fn brand(mut self, brand: impl Fn(&mut Theme) + 'static) -> Self {
        self.select_appearance_door("brand");
        self.brand = Some(Rc::new(brand));
        self.refresh_appearance()
    }

    fn select_appearance_door(&mut self, name: &str) {
        if self.theme_door == ThemeDoor::Custom {
            panic!("WidgetApp::{name}() conflicts with .theme(...); choose one theme door.");
        }
        if matches!(self.default_intent, ThemeIntent::Disabled) {
            panic!("WidgetApp::{name}() called after .no_theme(); the two are mutually exclusive.");
        }
        self.theme_door = ThemeDoor::Appearance;
    }

    fn refresh_appearance(mut self) -> Self {
        let system = self
            .appearance_system
            .get_or_insert_with(Theme::system_signal)
            .clone();
        let choice = self.appearance_source.clone();
        let brand = self.brand.clone();
        let resolved = openapp_signals::derived(move || {
            let mut theme = match choice.get() {
                Appearance::Auto => system.get(),
                Appearance::Light => Theme::light(),
                Appearance::Dark => Theme::dark(),
            };
            if let Some(brand) = &brand {
                brand(&mut theme);
            }
            theme
        });
        self.install_theme(resolved)
    }

    /// **Seed an explicit per-window
    /// [`ThemeIntent`] override.**
    ///
    /// Records `intent` as the resolution for `window` in the per-window
    /// `window_id → ThemeIntent` map. A window with an explicit entry here
    /// resolves to it at [`App::window_created`] time, **independent** of the
    /// build-time default ([`Self::theme`] / [`Self::no_theme`] /
    /// [`Self::appearance`]) and of every other window's intent.
    /// This is how two windows of the SAME app carry different theme
    /// intent (one [`ThemeIntent::Explicit`], one [`ThemeIntent::Disabled`]).
    ///
    /// Calling this with the same `window` a second time replaces the prior
    /// entry (last-write-wins).
    // A window's theme intent is set at open with `WindowConfig::theme`; this is
    // for framework tests that seed a window before it opens.
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn window_theme_intent(mut self, window: WindowId, intent: ThemeIntent) -> Self {
        self.window_intents.insert(window, intent);
        self
    }

    /// **Read back a window's RESOLVED
    /// [`ThemeIntent`].**
    ///
    /// Returns the per-window map entry for `window` if present (set by
    /// [`Self::window_theme_intent`] or recorded by [`App::window_created`]
    /// when it resolved the window), otherwise the build-time
    /// [`Self::default_intent`]. This is the direct read of the per-window
    /// intent map — two windows of one process may legitimately return
    /// different variants.
    // The app-facing debug door is `WindowHandle::theme_intent`; this is for
    // framework tests.
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn theme_intent(&self, window: WindowId) -> ThemeIntent {
        self.resolved_theme_intent(window)
    }

    fn resolved_theme_intent(&self, window: WindowId) -> ThemeIntent {
        self.window_intents
            .get(&window)
            .cloned()
            .unwrap_or_else(|| self.default_intent.clone())
    }

    /// **Set a per-window base
    /// [`LayoutDirection`] override.**
    ///
    /// Records `dir` (an `Auto | Ltr | Rtl` *intent*) as this `window`'s
    /// override in the per-window `window_id → LayoutDirection` map, mirroring
    /// [`Self::window_theme_intent`]'s [`ThemeIntent`] map. The override is
    /// resolved to a concrete `Ltr`/`Rtl` per frame by [`Self::resolve_direction`]
    /// and threaded into the window's [`Runtime`] (and from there into every
    /// `MeasureCtx` / `PaintCtx`).
    ///
    /// # Resolution order (override `>` locale-default)
    ///
    /// An explicit [`LayoutDirection::Ltr`] / [`LayoutDirection::Rtl`] override
    /// WINS. An [`LayoutDirection::Auto`] override (or no override at all) falls
    /// back to the locale's direction ([`LocaleService::layout_direction_signal()`],
    /// handed in through [`Self::follow_locale_direction`]) — the
    /// same "resolve a default late" shape as [`ThemeIntent::FollowSystem`]. A
    /// locale switch re-resolves every `Auto` window on its next frame.
    ///
    /// Calling this with the same `window` a second time replaces the prior
    /// entry (last-write-wins). The new direction takes effect on the window's
    /// next frame (it is re-pushed into the [`Runtime`] at the top of
    /// [`App::draw`]).
    ///
    /// [`LocaleService::layout_direction_signal()`]: https://docs.rs/openapp-i18n
    // The direction is set at open with `WindowConfig::layout_direction`; this live
    // setter is for framework tests.
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn set_layout_direction(&mut self, window: WindowId, dir: LayoutDirection) {
        self.window_directions.insert(window, dir);
        openapp_platform::window_intents::publish_layout_direction(window, dir);
        // Push the freshly-resolved direction into the window's runtime
        // immediately (if it already exists) so a setter call between frames
        // is reflected on the next paint even if no other state changes mark
        // the window dirty. `App::draw` also re-pushes it every frame (the
        // authoritative per-frame sync); this is the eager between-frames path.
        let resolved = self.resolve_direction(window);
        if let Some(runtime) = self.runtimes.get_mut(&window) {
            runtime.set_direction(resolved);
        }
    }

    /// Read back a window's raw
    /// base-direction *intent* (the unresolved `Auto | Ltr | Rtl`).
    ///
    /// Returns the per-window override if one was set via
    /// [`Self::set_layout_direction`], otherwise [`LayoutDirection::Auto`] (no
    /// override → defer to the locale-default). Use [`Self::resolve_direction`]
    /// for the concrete `Ltr`/`Rtl` actually threaded into the runtime.
    // The app-facing read-back is `WindowHandle::layout_direction`; this is
    // for framework tests.
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn layout_direction(&self, window: WindowId) -> LayoutDirection {
        self.direction_intent(window)
    }

    fn direction_intent(&self, window: WindowId) -> LayoutDirection {
        self.window_directions
            .get(&window)
            .copied()
            .unwrap_or(LayoutDirection::Auto)
    }

    /// Follow `source`, the locale service's derived reading
    /// direction, in every window without an explicit override. The umbrella
    /// (`openapp::WidgetApp`) calls it with `LocaleService::layout_direction_signal()`
    /// once, before the first frame; the service stays the ONE producer of the
    /// direction. A flip reaches each `Auto` window on its next frame
    /// ([`App::window_needs_redraw`] reports the window whose resolved direction
    /// differs from its runtime's, and [`App::draw`] pushes it).
    // AP#11-DEFERRED: production caller is the umbrella `crates/openapp/src/widget_app.rs::WidgetApp::new` (card w5-89); the audit's framework-caller scope is the dash-suffixed `crates/openapp-*/src` trees, which excludes the umbrella.
    pub fn follow_locale_direction(&mut self, source: ReadSignal<LayoutDirection>) {
        self.locale_direction = Some(source);
    }

    /// Resolve a window's base direction to a concrete [`LayoutDirection::Ltr`]
    /// / [`LayoutDirection::Rtl`] — what is threaded into the window's
    /// [`Runtime`] (and every `MeasureCtx` / `PaintCtx`), never `Auto`.
    ///
    /// Resolution order: an explicit `Ltr` / `Rtl` window override wins; an
    /// `Auto` override (or none) follows the locale's direction
    /// [`Self::follow_locale_direction`]); with no locale service it is `Ltr`.
    fn resolve_direction(&self, window: WindowId) -> LayoutDirection {
        match self.direction_intent(window) {
            LayoutDirection::Ltr => LayoutDirection::Ltr,
            LayoutDirection::Rtl => LayoutDirection::Rtl,
            LayoutDirection::Auto => match self.locale_direction.as_ref().map(ReadSignal::peek) {
                Some(LayoutDirection::Rtl) => LayoutDirection::Rtl,
                _ => LayoutDirection::Ltr,
            },
        }
    }

    /// **Explicitly opt OUT of theme tracking.**
    ///
    /// Per-window [`Runtime`]s allocated by this orchestrator stay at
    /// [`openapp_style::ComputedStyle::root_default`] for their
    /// lifetime; no `subscribe_theme` effect is installed (the
    /// `App::window_created` per-window resolution skips a window whose
    /// resolved [`ThemeIntent`] is [`ThemeIntent::Disabled`], unless the
    /// DevTools framework-chrome title override applies).
    ///
    /// Without it, an un-chained `WidgetApp::new(body)` follows the system
    /// theme ([`ThemeIntent::FollowSystem`]); `.no_theme()` is the stable
    /// opt-out for apps that want the `root_default` style.
    ///
    /// # When to use
    ///
    /// - **Test harnesses** that need deterministic
    ///   BLACK-on-`TRANSPARENT` rendering with no NSAppearance observer
    ///   registration and no per-frame theme reads (e.g.,
    ///   `openapp_platform::headless::HeadlessHarness`-driven V-23
    ///   tests over apps that don't otherwise want a real theme).
    /// - **Apps with hardcoded color schemes** that paint chrome with
    ///   literal colors rather than reading `ctx.theme.*`.
    ///
    /// # Mutually exclusive with `.theme(...)` / `.appearance(Appearance::Auto)`
    ///
    /// Calling both panics with a clear diagnostic. The framework
    /// treats theme installation as a one-shot decision at app-build
    /// time — chaining both would silently pick last-write-wins, so the
    /// conflict fails loudly instead.
    ///
    /// The `counter` example chains `.no_theme()` so its rendering stays
    /// byte-stable whatever the system appearance.
    ///
    /// # Example
    ///
    /// ```ignore
    /// use openapp_platform::{run_app, WindowConfig};
    /// use openapp_widget::WidgetApp;
    ///
    /// let body: Box<dyn openapp_widget::Widget> = Box::new(/* root */);
    /// let app = WidgetApp::new(body).no_theme();
    /// run_app(WindowConfig::default().title("Hardcoded"), app)?;
    /// # Ok::<(), openapp_platform::PlatformError>(())
    /// ```
    pub fn no_theme(mut self) -> Self {
        // P4-theme-fix1 mutual-exclusion panic guard. Calling
        // `.no_theme()` after `.theme(...)` / `.appearance(Appearance::Auto)`
        // is a builder-chain contradiction; see `Self::theme`'s
        // symmetric guard. The two-sided guard is what makes the
        // mutual exclusion observable at panic time regardless of call
        // order.
        // Phase 4.3 TC.1a (D1) — the symmetric mutual-exclusion panic guard,
        // re-expressed against the per-window intent. Chaining `.no_theme()`
        // after `.theme(...)` / `.appearance(Appearance::Auto)` is a builder-chain
        // contradiction: those set the default intent to `Explicit`, and
        // `.no_theme()` would flip it to `Disabled`. The witness is
        // `matches!(self.default_intent, Explicit(_))` (replacing the v0.1
        // `self.theme_signal.is_some()` read). The two-sided guard makes the
        // mutual exclusion observable at panic time regardless of call order.
        if matches!(self.default_intent, ThemeIntent::Explicit(_)) {
            panic!(
                "WidgetApp::no_theme() called after .theme(...) or \
                 .appearance(Appearance::Auto); the two are mutually exclusive. \
                 Pick one: (a) use .no_theme() for hardcoded root_default \
                 rendering, OR (b) use .theme(signal) / \
                 .appearance(Appearance::Auto) for live theme tracking. The \
                 framework treats theme installation as a one-shot \
                 decision at app-build time."
            );
        }
        // Phase 4.3 TC.1a (D1): record `Disabled` as the build-time DEFAULT
        // intent. Every app-content window not given a per-window override
        // resolves to `root_default` (no `subscribe_theme`) at
        // `window_created` time. Framework chrome (DevTools) overrides this
        // at the gate (the title band-aid today; `WindowKind` at TC.1b).
        self.default_intent = ThemeIntent::Disabled;
        self
    }

    /// **P4-theme-fix1 __test-support accessor — peek at whether the app
    /// has explicitly opted out of theme tracking via [`Self::no_theme`].**
    ///
    /// Used by the seam test
    /// `crates/openapp-widget/tests/seam_14/seam_no_theme_keeps_runtime_at_root_default.rs`
    /// to cross-check the opt-out flag survived the builder chain.
    /// Gated behind `__test-support` per the established sibling pattern
    /// ([`Self::has_theme`], [`Self::has_menu_bar_def`]) — the
    /// production-caller audit treats cfg-gated `pub fn`s
    /// as legitimate __test-support introspection, not
    /// crate-local-tests-as-production-caller surfaces.
    ///
    /// Reports whether the build-time DEFAULT intent is
    /// [`ThemeIntent::Disabled`].
    /// Preserved verbatim in signature because it is read by seam tests
    /// across `openapp-widget` AND `openapp-devtools`.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn theme_explicitly_disabled(&self) -> bool {
        matches!(self.default_intent, ThemeIntent::Disabled)
    }

    /// Set the synchronous app-wide quit policy.
    ///
    /// Return Cancel to keep windows alive for confirmation or saving, then
    /// call request_quit for a fresh policy-gated attempt. The last policy wins.
    pub fn quit_policy(mut self, policy: openapp_platform::QuitPolicy) -> Self {
        self.quit_policy = policy;
        self
    }

    /// Register final cleanup for a committed deliberate quit.
    /// Runs once, after all window/runtime teardown, with the app scope alive.
    /// Windows session queries and cancellations do not run it. The last hook wins.
    pub fn on_final_teardown<F>(mut self, teardown: F) -> Self
    where
        F: FnOnce() + 'static,
    {
        self.final_teardown = Some(Box::new(teardown));
        self
    }

    /// Framework plumbing: the upper widgets layer supplies its drawn bar (this
    /// crate cannot name it). `openapp::WidgetApp::new` calls it; apps choose a
    /// presentation with [`Self::menu_bar_presentation`].
    #[doc(hidden)]
    pub fn with_drawn_menu_bar(mut self, factory: crate::MenuBarFactory) -> Self {
        self.drawn_menu_bar = Some(factory);
        self.install_menu_bar_factory();
        self
    }

    /// The drawn-bar factory every window of this app mounts.
    fn menu_bar_factory(&self) -> Option<crate::MenuBarFactory> {
        match &self.menu_bar_presentation {
            Some(crate::MenuBarPresentation::Custom(factory)) => Some(factory.clone()),
            _ => self.drawn_menu_bar.clone(),
        }
    }

    fn install_menu_bar_factory(&mut self) {
        if let Some(factory) = self.menu_bar_factory() {
            for runtime in self.runtimes.values_mut() {
                runtime.set_menu_bar_factory(factory.clone());
            }
        }
    }

    /// **The one menu-bar presentation door.** Present the
    /// model installed with [`Self::with_menu_bar`] as the platform's bar
    /// ([`MenuBarPresentation::Native`](crate::MenuBarPresentation::Native)),
    /// the framework's drawn strip (`Drawn`, the default when nothing is
    /// chosen) or the app's own drawn bar (`Custom(factory)`, a
    /// [`MenuBarFactory`](crate::MenuBarFactory) closure that may capture app
    /// state):
    ///
    /// ```ignore
    /// WidgetApp::new(body).with_menu_bar(def).menu_bar_presentation(MenuBarPresentation::Native)
    /// ```
    ///
    /// The framework sets the presentation for the whole process and every
    /// window's drawn-bar slot together from this one builder. With
    /// [`MenuBarPresentation::Native`](crate::MenuBarPresentation::Native), on
    /// macOS the def becomes an `NSMenu` tree (synthesized application menu,
    /// closures target-action-wired, `Shortcut`s as real key equivalents) and
    /// no strip is drawn; Windows installs a per-window HMENU through its live
    /// HWND subclass; where no native bar is available the drawn bar stands in.
    /// [`Drawn`](crate::MenuBarPresentation::Drawn) and
    /// [`Custom`](crate::MenuBarPresentation::Custom) draw the bar in the
    /// window. The builder order does not matter: a model installed before
    /// this call is re-installed under the new presentation.
    ///
    /// # Policy conflicts
    ///
    /// The choice between the platform's bar and a drawn bar is process-global
    /// and write-once: if the process already committed to the OTHER one (an
    /// earlier app in the same process), the write fails, this builder emits a
    /// `menu::set_menu_policy::error` trace event, writes a stderr line in
    /// debug builds naming the requested and the committed choice, and
    /// proceeds — the def installs under the existing one, the least
    /// surprising degraded mode.
    ///
    /// # Production callers
    ///
    /// `examples/statusbar-demo::build_app` (`Native` under
    /// `STATUSBAR_DEMO_NATIVE_MENU=1`), `examples/support-desk`, `examples/todo`.
    pub fn menu_bar_presentation(mut self, presentation: crate::MenuBarPresentation) -> Self {
        let policy = match presentation {
            crate::MenuBarPresentation::Native => openapp_platform::MenuPolicy::Native,
            _ => openapp_platform::MenuPolicy::Drawn,
        };
        if let Err(e) = openapp_platform_services::set_menu_policy(policy) {
            let policy_str = format!("{policy:?}");
            let err_str = format!("{e:?}");
            openapp_trace::event!(
                "menu::set_menu_policy::error",
                "policy" => policy_str.as_str(),
                "error" => err_str.as_str(),
            );
            // The policy has two modes, so a refused one means the process
            // committed the other.
            #[cfg(debug_assertions)]
            {
                let committed = match presentation {
                    crate::MenuBarPresentation::Native => "Drawn",
                    _ => "Native",
                };
                eprintln!(
                    "[openapp] menu bar: the {policy_str} menu policy was refused, the \
                     process already committed {committed}; the menu bar keeps {committed} \
                     ({err_str})"
                );
            }
        }
        self.menu_bar_presentation = Some(presentation);
        self.install_menu_bar_factory();
        // A model installed before this call was registered under the previous
        // policy (the drawn registry entry); re-install it under the new one.
        if let Some(def) = self.menu_bar_def.take() {
            openapp_platform_services::menu::registry::clear_menu_bar(self.primary);
            self = self.with_menu_bar(def);
        }
        self
    }

    /// Give every window of this app a find bar: `factory` builds it on each
    /// ⌘F opening. Find is a window capability — every visible
    /// widget is searchable (findable-v2 C4) — so the window is the bar's one
    /// source. Without it the app's windows have no find bar: ⌘F mounts
    /// nothing and propagates. `openapp::WidgetApp::new` sets the framework's
    /// (`openapp::find_bar_surface`); a custom findable that wants its own
    /// bar configures its window here. Applies to the windows the app
    /// already has and to every window created later. Last write wins.
    pub fn with_find_bar(mut self, factory: crate::FindBarFactory) -> Self {
        for runtime in self.runtimes.values_mut() {
            runtime.set_find_bar(factory);
        }
        self.find_bar = Some(factory);
        self
    }

    /// Style the find bar every window of this app opens on ⌘F: its panel,
    /// fields, buttons and match counter ([`crate::FindBarStyles`]). Applies
    /// to the windows the app already has (an open bar restyles at once) and
    /// to every window created later; a bar opened later starts styled.
    /// Unset parts keep the presenter's defaults. Last write wins.
    pub fn find_bar_styles(mut self, styles: crate::FindBarStyles) -> Self {
        for runtime in self.runtimes.values_mut() {
            runtime.set_find_bar_styles(styles.clone());
        }
        self.find_bar_styles = Some(styles);
        self
    }

    /// Hand a new window's runtime the app's find bar and its parts.
    fn install_find_bar(&self, runtime: &mut Runtime) {
        if let Some(factory) = self.find_bar {
            runtime.set_find_bar(factory);
        }
        if let Some(styles) = &self.find_bar_styles {
            runtime.set_find_bar_styles(styles.clone());
        }
    }

    /// **Install a native menu-bar definition.**
    ///
    /// Writes `def` into the per-window menu-bar registry
    /// ([`openapp_platform_services::menu::registry`]) for
    /// `WindowId::MAIN` immediately (the registry write is
    /// synchronous; the `MAIN` window's per-window runtime allocated
    /// in [`Self::new`] reads the registry on its first paint pass
    /// and renders the strip at the top of the viewport). Stashes
    /// `def` so every future window opened via `App::window_created`
    /// ALSO receives the same registration on creation — multi-
    /// window apps that want a single shared menu bar get it for
    /// free.
    ///
    /// # Idempotency / last-write-wins
    ///
    /// Calling this method a second time REPLACES any prior def
    /// (mirrors [`Self::theme`] / registered actions
    /// last-write-wins semantics). The registry's
    /// `register_menu_bar` overwrites by design; a reactive-menu-update
    /// path (a `Signal<MenuDef>` subscriber that calls `set_menu_bar` on
    /// every signal write) is tracked: architectural_debt.md Entry 8.
    ///
    /// # Error handling
    ///
    /// The underlying [`openapp_platform_services::set_menu_bar`]
    /// returns a `Result<(), PlatformError>` because the platform's own
    /// bar (`MenuBarPresentation::Native`) refuses a def it cannot build. The
    /// builder emits a
    /// `set_menu_bar::error` trace event via
    /// [`openapp_trace::event`] and continues — production binaries
    /// should never see this path under the implicit `Drawn`
    /// default. The registry write is best-effort; a failure here
    /// does not invalidate the builder chain. So nothing breaks
    /// silently, the trace
    /// event surfaces the failure to anyone reading the trace stream.
    ///
    /// # Production callers
    ///
    /// `examples/counter::build_app` and
    /// `examples/text-playground::build_app` are the production
    /// consumers — see those crates' `with_menu_bar(counter_menu_def)`
    /// / `with_menu_bar(text_playground_menu_def)` call sites.
    pub fn with_menu_bar(mut self, def: openapp_platform_services::MenuDef) -> Self {
        // Synchronously register the entry for the app's window (card
        // `w6-06a` — `MAIN` for `new`, the given id for `new_as`). The
        // registry is a thread-local map keyed by WindowId; the per-window
        // runtime that paints the strip reads it on every frame.
        let primary = self.primary;
        if let Err(e) = openapp_platform_services::set_menu_bar(primary, &def) {
            // Surface the failure via the trace stream per STAFF_GUIDE.md
            // §5 Framework quality value #4 ("no silent breakage").
            // Production binaries should never see this arm under the
            // implicit `Drawn` default.
            let err_str = format!("{e:?}");
            openapp_trace::event!(
                "menu::set_menu_bar::error",
                "window" => "MAIN",
                "error" => err_str.as_str(),
            );
        }
        // Menu Tier-2 — the reactive re-install effect. The closure
        // touches EVERY `enabled_when`/`checked` signal in the def
        // (subscribing this effect to all of them) and re-fires the
        // install; on the native (`Native`) path that rebuilds the
        // NSMenu with fresh enabled/checkmark state, on the in-canvas
        // path it is a cheap idempotent registry overwrite (the strip
        // repaints through its own paint-read subscriptions). Homed in
        // the ROOT scope (`root_effect`) because the menu outlives any
        // per-build widget scope; the handle is stashed on `self` —
        // dropping it would dispose the effect. Replaces any prior
        // effect (last-write-wins, matching the def itself).
        let effect_def = def.clone();
        self.menu_reactive_effect = Some(openapp_signals::guarded_root_effect(move || {
            let _action_window =
                openapp_platform_services::commands::ActionWindowContext::enter(primary);
            effect_def.touch_reactive_state();
            if let Err(e) = openapp_platform_services::set_menu_bar(primary, &effect_def) {
                let err_str = format!("{e:?}");
                openapp_trace::event!(
                    "menu::set_menu_bar::error",
                    "window" => "MAIN",
                    "error" => err_str.as_str(),
                );
            }
        }));
        // Stash the def so freshly-created windows opened via
        // `App::window_created` ALSO receive the registration. (The
        // `set_menu_bar` arm in `App::window_created` mirrors the
        // theme-signal / palette-handler fan-out shape above.)
        self.menu_bar_def = Some(def);
        self
    }

    /// **Set the app id: where [`persist_signal`](crate::persist_signal)
    /// persists, and the identity of the app's preferences store.**
    ///
    /// [`persist_signal`](crate::persist_signal) takes no app id; it reads the
    /// ambient id this builder installs (the same thread-local idiom the timer
    /// and signal scopes use). The id is installed when this builder runs, and
    /// every `persist_signal` call made earlier — for example inside the body
    /// [`Self::new`] already built — is armed then: it loads its stored value
    /// and starts saving. Before an id exists such a signal stays in memory.
    ///
    /// Values are stored under `app_data_dir(app_id)`
    /// (`~/Library/Application Support/<app_id>/` on macOS) — the same root
    /// the `Preferences` store and the single-instance lockfile use. The id
    /// also enables window geometry save and restore (the primary window
    /// under `main`, any other window under its `WindowConfig::frame_key`).
    /// Calling it again replaces the id for later construction and geometry
    /// restore.
    ///
    /// On Linux the app id is also the desktop identity: the app's `.desktop`
    /// file must be named `<app_id>.desktop` (its basename equals the id) for
    /// the desktop to match running windows, notifications and launcher entries
    /// to the app. Generating and installing that file is the packaging
    /// tooling's job.
    ///
    /// # Errors
    /// An id that is not one portable path component (the grammar
    /// [`openapp_platform::identity::validate_app_id`] checks) is refused and
    /// nothing is installed.
    pub fn with_app_id(mut self, app_id: &str) -> Result<Self, openapp_platform::PlatformError> {
        let id: Rc<str> = Rc::from(app_id);
        crate::reactive::install_app_identity(Rc::clone(&id))?;
        self.app_id = Some(id);
        Ok(self)
    }

    /// **The stable per-window preferences key.**
    ///
    /// A config key (`WindowConfig::frame_key`) names the frame outright:
    /// `"window-geometry.<key>"`. Without one, the app's own window (`primary`
    /// — `MAIN` unless built with [`Self::new_as`]) maps to
    /// `"window-geometry.main"`, and any other window has NO key: `None`, it is
    /// neither restored nor saved.
    // Ids are handed out in open order, so a secondary window opened second in
    // one session and third in the next would inherit whichever frame was
    // saved under that number; a secondary window persists only under an
    // explicit `WindowConfig::frame_key`.
    fn window_geometry_key(
        primary: WindowId,
        window: WindowId,
        key: Option<&str>,
    ) -> Option<String> {
        match key {
            Some(key) => Some(format!("window-geometry.{key}")),
            None if window == primary => Some("window-geometry.main".to_string()),
            None => None,
        }
    }

    /// **CARD AQ — persist one window's live frame to `Preferences`.**
    ///
    /// Factored out of [`App::on_window_close`]'s SAVE arm so the per-window
    /// close AND the synchronous OS-terminate resolver
    /// (the canonical App close hook, which saves every live window
    /// before an unavoidable OS exit) share ONE implementation. When the handle
    /// is stale the write is skipped. Wayland stores a size-only record when
    /// its global origin is unavailable. The caller gates on `app_id.is_some()`
    /// and on the window having a `key` (api-frame-key), so a non-persisting
    /// app, an opted-out window and an unkeyed secondary window never reach here.
    fn save_window_geometry(app_id: &str, key: &str, window: WindowId, handle: &WindowHandle) {
        // The screen-filling frame of a maximized window, or the parked one of a
        // minimized window, is not where the next start should open it. Keep the
        // last frame saved from a normal window.
        if !handle.shows_normal_frame() {
            return;
        }
        #[cfg(target_os = "linux")]
        if handle.outer_position().is_none() && handle.wayland_surface().is_some() {
            let size = handle.size();
            if size.width.is_finite()
                && size.height.is_finite()
                && size.width > 0.0
                && size.height > 0.0
            {
                let mut bytes = Vec::from(*b"SIZE");
                bytes.extend_from_slice(&size.width.to_le_bytes());
                bytes.extend_from_slice(&size.height.to_le_bytes());
                // A store this build cannot read is the app's to reset, never
                // the framework's to overwrite (PreferencesError, api-h3 lane E).
                match openapp_platform_services::Preferences::load(app_id) {
                    Ok(mut prefs) => prefs.set_bytes(key, &bytes),
                    Err(e) => log::warn!("window geometry not saved: {e}"),
                }
            }
            return;
        }
        if let Some(origin) = handle.outer_position() {
            let size = handle.size();
            let bytes = encode_frame(origin, size);
            match openapp_platform_services::Preferences::load(app_id) {
                Ok(mut prefs) => prefs.set_bytes(key, &bytes),
                Err(e) => {
                    log::warn!("window geometry not saved: {e}");
                    return;
                }
            }
            let window_str = format!("{window:?}");
            openapp_trace::event!(
                "window::geometry::save",
                "window" => window_str.as_str(),
                "origin_x" => origin.x as f64,
                "origin_y" => origin.y as f64,
                "width" => size.width as f64,
                "height" => size.height as f64,
            );
        }
    }

    /// **Read + decode a saved frame from
    /// `Preferences`.**
    ///
    /// Returns `Some((origin, size))` when persistence is enabled AND a valid
    /// legacy 16-byte frame or size-only record exists under `key` (the
    /// window's, from [`Self::window_geometry_key`]); `None` when the hook is
    /// off, no record exists (first run / cleared prefs), or the record is
    /// short/corrupt (`decode_frame` returns `None`), or the store is in a
    /// format version this build does not read. Never panics on bad
    /// on-disk data — a corrupt record degrades to the OS-default frame.
    fn read_saved_frame(&self, key: &str) -> Option<(Option<Point>, Size)> {
        let app_id = self.app_id.as_ref()?;
        let prefs = openapp_platform_services::Preferences::load(app_id).ok()?;
        let bytes = prefs.get_bytes(key)?;
        decode_saved_frame(&bytes)
    }

    /// **RESTORE: seed a saved frame onto a window
    /// config.**
    ///
    /// Run automatically by [`App::configure_window`] — the platform's
    /// pre-creation hook for the initial `run_app` window and every
    /// `WindowHandle::open` request — for a window whose config remembers its
    /// frame (`WindowConfig::remember_frame`, the default). When persistence is
    /// enabled and a saved frame exists under the window's key — its
    /// `WindowConfig::frame_key`, or `main` for the primary window; an unkeyed
    /// secondary window has none (api-frame-key) — the returned
    /// [`WindowConfig`] carries the saved size and optional origin. A Wayland
    /// size-only record leaves position unset; otherwise `base` is returned
    /// UNCHANGED (OS-default frame — a first run, no key, or the hook off).
    ///
    /// The applied origin/size reach the OS window through the platform
    /// surface (`WindowConfig::position` → `WindowAttributes::with_position`),
    /// the only apply surface that exists (there is no live-window position
    /// setter).
    pub(crate) fn restored_window_config(
        &self,
        window: WindowId,
        base: WindowConfig,
    ) -> WindowConfig {
        let Some(key) = Self::window_geometry_key(self.primary, window, base.frame_key.as_deref())
        else {
            return base;
        };
        match self.read_saved_frame(&key) {
            Some((origin, size)) => {
                let window_str = format!("{window:?}");
                openapp_trace::event!(
                    "window::geometry::restore",
                    "window" => window_str.as_str(),
                    "origin_x" => origin.map_or(f64::NAN, |o| o.x as f64),
                    "origin_y" => origin.map_or(f64::NAN, |o| o.y as f64),
                    "width" => size.width as f64,
                    "height" => size.height as f64,
                );
                // A window the user cannot resize has the size the app gives it
                // now; an older saved size could not be undone by hand.
                let mut config = if base.resizable {
                    base.size(size)
                } else {
                    base
                };
                config.position = origin;
                config
            }
            None => base,
        }
    }

    /// **__test-support accessor for the installed
    /// [`openapp_platform_services::MenuDef`].**
    ///
    /// Used by tests that want to assert on whether
    /// [`Self::with_menu_bar`] stashed a def on the orchestrator
    /// (separate from the registry-read assertion that confirms the
    /// synchronous write through to `registry::get_menu_bar`).
    #[cfg(any(test, feature = "__test-support"))]
    // AP#11-DEFERRED: test-support introspection accessor mirroring `has_theme_signal` at `app.rs:543`; the production observable is `registry::get_menu_bar(WindowId::MAIN)` (asserted in `crates/openapp/tests/misc_4/seam_p4_8_fix1_with_menu_bar_registry_roundtrip.rs`).
    pub fn has_menu_bar_def(&self) -> bool {
        self.menu_bar_def.is_some()
    }

    /// __test-support: peek at whether a theme signal is
    /// installed on this orchestrator.
    ///
    /// Used by the `seam_widgetapp_follow_system_theme_one_line`
    /// seam test to assert that `follow_system_theme()` actually
    /// installs the signal (closing the "shipped-but-unwired"
    /// failure mode).
    ///
    /// Reports whether an [`ThemeIntent::Explicit`] signal exists either
    /// as the build-time DEFAULT intent (set by `.theme(...)` /
    /// `.appearance(Appearance::Auto)`) OR as any per-window RESOLVED entry (a
    /// [`ThemeIntent::FollowSystem`] window records the
    /// `Theme::system_signal()` it auto-installed as `Explicit` at
    /// `window_created` time).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn has_theme(&self) -> bool {
        matches!(self.default_intent, ThemeIntent::Explicit(_))
            || self
                .window_intents
                .values()
                .any(|i| matches!(i, ThemeIntent::Explicit(_)))
    }

    /// The initially constructed window's identity, including after it closes.
    /// This does not fall back to a different live window.
    pub fn primary_window(&self) -> WindowId {
        self.primary
    }

    /// Install an ordinary detached widget in the explicitly selected window.
    /// The factory runs once inside that runtime's signal, timer, animation
    /// and arena scopes. A Node origin must be live in that receiving runtime.
    /// A window opened later takes [`Self::with_per_window_detached`].
    ///
    /// # Panics
    /// Panics in every build, before running the factory, if the window is
    /// absent or the Node origin is absent or pending removal in that runtime.
    /// The diagnostic names the receiving window; no fallback is performed.
    pub fn with_detached<W: crate::Widget + 'static>(
        mut self,
        window: WindowId,
        origin: crate::OverlayOrigin,
        build: impl FnOnce() -> W + 'static,
    ) -> Self {
        self.install_detached(window, origin, build);
        self
    }

    /// Install a presenter into a live window from a running app's mutable
    /// reference, including a window created after startup. The consuming
    /// [`Self::with_detached`] builder delegates to this same installer.
    ///
    /// # Panics
    /// Uses the same window and Node-origin checks as [`Self::with_detached`],
    /// before the factory executes, in every build.
    pub fn install_detached<W: crate::Widget + 'static>(
        &mut self,
        window: WindowId,
        origin: crate::OverlayOrigin,
        build: impl FnOnce() -> W + 'static,
    ) -> &mut Self {
        let runtime = self.runtimes.get_mut(&window).unwrap_or_else(|| {
            panic!(
                "WidgetApp::install_detached: receiving window {} is not live",
                window.raw().get()
            )
        });
        runtime.install_detached(origin, build);
        self
    }

    /// Register a fresh widget tree as the body of `window`.
    ///
    /// Called from inside an event handler that opened a new window via
    /// [`openapp_platform::WindowHandle::open`] — the orchestrator's
    /// [`App::create_window`] hook allocated the new [`WindowId`] and
    /// runtime; this method gives that window its widget body. The body
    /// is inserted into the per-window arena on the next frame.
    ///
    /// If `window` is not registered in the orchestrator, the body is
    /// stored as pending and applied if/when the window is registered.
    /// (Tests may use this to seed bodies before calling
    /// `App::create_window` indirectly via the dispatcher path.)
    ///
    /// Replacing an existing pending body silently drops the previous
    /// one.
    ///
    /// `build` is a deferred BUILD closure. At
    /// the mount drain it runs under the TARGET window's full ambient scope
    /// set ([`Runtime::scope_run`] — the 5th build-arena scope + the
    /// reactive-queue / window-size / timer / animation scopes the old
    /// `insert_dyn_scoped` mount installed), so the deferred tree constructs
    /// in-session and per-window isolated; the returned
    /// [`Child`] (see [`Self::root`]) becomes the window root.
    // AP#11-DEFERRED: test-support multi-window escape hatch (zero live callers before AND after the p7-3-06a closure flip); the wired production mount is WidgetApp::new + the per-window factory — this deferred-mount seam awaits a consumer that seeds a body before window_created.
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn set_body(&mut self, window: WindowId, build: impl FnOnce() -> Child + 'static) {
        self.pending_bodies.insert(window, Box::new(build));
    }

    /// Borrow the global signal runtime (cross-window scope).
    ///
    /// Signals declared outside any per-window scope live here. The
    /// per-window dirty-bit propagation makes a global write
    /// invalidate every window's paint.
    ///
    /// Note: returns [`SignalScope`] (the per-scope handle), not
    /// [`openapp_signals::SignalRuntime`]: `SignalRuntime`'s
    /// public surface is static methods only; the per-scope lifetime
    /// boundary is owned by [`SignalScope`].
    pub fn global_signals(&self) -> &SignalScope {
        &self.global_scope
    }

    /// Number of per-window [`Runtime`]s currently registered.
    ///
    /// Test-support: AC #4's `on_window_close_*` tests assert this counter
    /// before / after `on_window_close` returns true / false.
    pub fn runtime_count(&self) -> usize {
        self.runtimes.len()
    }

    /// Whether the orchestrator has a [`Runtime`] for `window`.
    pub fn has_runtime(&self, window: WindowId) -> bool {
        self.runtimes.contains_key(&window)
    }

    /// Borrow the per-window [`Runtime`], if registered.
    pub fn runtime(&self, window: WindowId) -> Option<&Runtime> {
        self.runtimes.get(&window)
    }

    /// Mutably borrow the per-window [`Runtime`], if registered.
    pub fn runtime_mut(&mut self, window: WindowId) -> Option<&mut Runtime> {
        self.runtimes.get_mut(&window)
    }

    /// **Orchestrator-level typed drag-event seam (cross-window forwarding).**
    ///
    /// Cross-window drag forwarding
    /// routes through the runtime (NOT the OS drag layer). This is the
    /// orchestrator-level entry point that selects a destination
    /// window + forwards a [`crate::drag::DragEvent<T>`] into that
    /// window's per-`Runtime` [`Runtime::dispatch_drag_event`].
    ///
    /// # Cross-window-forward trace event
    ///
    /// Emits `drag::cross_window_forward` exactly ONCE per window-
    /// boundary crossing. The orchestrator tracks the previously-
    /// observed `target_window` across calls; when the new
    /// `target_window` differs from the prior, the trace event fires
    /// (with the new + prior window ids). Two-window cross-window forwarding
    /// tests grep the trace stream for
    /// the event count.
    ///
    /// # Per-event semantics
    ///
    /// - `Start` — requires a live mounted source; replaces any existing drag. The runtime
    ///   emits `drag::start`. The source-window observation is
    ///   recorded as the prior window for subsequent Over crossings.
    /// - `Over` — forwarded to the destination window; runtime emits
    ///   `drag::over`. If the destination differs from the prior
    ///   observed window, `drag::cross_window_forward` fires FIRST.
    /// - `Drop` — forwarded to the destination window; runtime emits
    ///   `drag::drop`. Acceptance is the runtime's report.
    /// - `Cancel` — cancels the current receiving window, regardless of the
    ///   supplied target; idle cancellation is a no-op. Drop and cancel clear
    ///   the session. Source retirement or closure revokes transferred payloads.
    ///
    /// # Returns
    ///
    /// The destination runtime's `dispatch_drag_event` return value;
    /// `false` if `target_window` is not registered.
    ///
    /// # Production caller
    ///
    /// `examples/drag-drop-smoke` drives this orchestrator-level
    /// seam through `crate::WidgetApp::dispatch_drag_event` and the
    /// V-23 smoke test
    /// `tests/v23_drag_drop_smoke_user_binary.rs`.
    pub fn dispatch_drag_event<T: 'static>(
        &mut self,
        target_window: WindowId,
        event: crate::drag::DragEvent<T>,
    ) -> bool {
        use crate::drag::DragEvent;

        if matches!(event, DragEvent::Start { .. }) {
            self.cancel_forwarded_drag();
        } else {
            // Resolve pending layout retirement before accepting another event.
            if let Some((window, _)) = self.drag_source_owner {
                if let Some(runtime) = self.runtimes.get_mut(&window) {
                    runtime.prepare_geometry();
                }
            }
            self.reconcile_forwarded_drag();
        }
        if matches!(event, DragEvent::Cancel) {
            self.cancel_forwarded_drag();
            return false;
        }
        if !self.runtimes.contains_key(&target_window) {
            self.cancel_forwarded_drag();
            return false;
        }
        let starting_source = match &event {
            DragEvent::Start { source_id, .. } => Some(*source_id),
            _ => None,
        };
        let terminal = matches!(event, DragEvent::Drop { .. });
        if starting_source.is_none() && self.last_drag_window.is_none() {
            return false;
        }
        if let Some(prior) = self
            .last_drag_window
            .filter(|prior| *prior != target_window)
        {
            let carrier = self
                .runtimes
                .get_mut(&prior)
                .and_then(|src| src.take_active_drag_payload());
            let Some(carrier) = carrier else {
                self.cancel_forwarded_drag();
                return false;
            };
            openapp_trace::event!("drag::cross_window_forward",
                "prior_window_id" => prior.raw().get(),
                "target_window_id" => target_window.raw().get());
            self.runtimes
                .get_mut(&target_window)
                .unwrap()
                .set_active_drag_payload(Some(carrier));
        }
        let result = self
            .runtimes
            .get_mut(&target_window)
            .unwrap()
            .dispatch_drag_event(event);
        if terminal || !result {
            self.last_drag_window = None;
            self.drag_source_owner = None;
        } else {
            self.last_drag_window = Some(target_window);
            if let Some(source) = starting_source {
                self.drag_source_owner = Some((target_window, source));
            }
        }
        result
    }

    fn cancel_forwarded_drag(&mut self) {
        if let Some(window) = self.last_drag_window.take() {
            if let Some(runtime) = self.runtimes.get_mut(&window) {
                runtime.dispatch_drag_event::<()>(crate::drag::DragEvent::Cancel);
            }
        }
        self.drag_source_owner = None;
    }

    fn reconcile_forwarded_drag(&mut self) {
        if self.drag_source_owner.is_some_and(|(window, source)| {
            !self
                .runtimes
                .get(&window)
                .is_some_and(|runtime| runtime.drag_owner_live(source))
        }) {
            self.cancel_forwarded_drag();
        }
    }

    /// Allocate a fresh non-`MAIN` [`WindowId`].
    ///
    /// Monotonic from [`FIRST_FRESH_WINDOW_ID`] (2). Used internally by
    /// [`App::create_window`]; exposed test-side so the
    /// `create_window_allocates_monotonically_from_two` AC test can
    /// assert directly without going through the dispatcher.
    fn allocate_window_id(&mut self) -> WindowId {
        let raw = NonZeroU64::new(self.next_id)
            .expect("WidgetApp::allocate_window_id: counter starts at 2 and only increments");
        self.next_id = self
            .next_id
            .checked_add(1)
            .expect("WidgetApp: WindowId counter overflowed u64");
        WindowId::from_raw(raw)
    }

    /// Drive every per-window runtime's animation registry by `delta`,
    /// returning the windows that still have an active animation after the
    /// step (each window advances inside its own trace origin, and the
    /// animating windows are the ones an animation wake is FOR).
    ///
    /// Factored out of [`Self::about_to_wait`]'s animation arm so the
    /// explicit-delta hook [`App::advance_animations`] runs the IDENTICAL
    /// per-window loop. `about_to_wait` supplies a clamped wall-clock
    /// delta; the harness hook supplies a caller-chosen delta. Neither
    /// path changes the other — `about_to_wait` keeps owning the
    /// `last_animation_tick` baseline + the timer-fold / `NextWake`
    /// scheduling decision around this call.
    fn advance_all_window_animations(&mut self, delta: std::time::Duration) -> Vec<WindowId> {
        let mut animating = Vec::new();
        self.each_window_mut(|id, runtime| {
            if runtime.advance_animations(delta) {
                animating.push(id);
            }
        });
        animating
    }

    /// **The app's per-window iteration.** Runs `f` once per window
    /// runtime, inside that window's trace origin ([`Runtime::trace_scope`]):
    /// the app's per-window work between frames (signal dirt, async damage,
    /// timers, animations, pointer reconciliation) is recorded as that
    /// window's, never unattributed.
    fn each_window(&self, mut f: impl FnMut(WindowId, &Runtime)) {
        for (id, runtime) in &self.runtimes {
            let _origin = runtime.trace_scope();
            f(*id, runtime);
        }
    }

    /// [`Self::each_window`] over `&mut Runtime`.
    fn each_window_mut(&mut self, mut f: impl FnMut(WindowId, &mut Runtime)) {
        for (id, runtime) in &mut self.runtimes {
            let _origin = runtime.trace_scope();
            f(*id, runtime);
        }
    }

    /// **`wake::next` is a per-window fact.** A window's need
    /// armed the wake, so the record is emitted once per waking window, inside
    /// that window's trace origin, with the reason. An idle decision armed
    /// nothing and emits nothing: every wake record has a window origin.
    fn emit_wake_for(&self, windows: &[WindowId], reason: &'static str, delay_ms: Option<u64>) {
        let mut windows: Vec<WindowId> = windows.to_vec();
        windows.sort_by_key(|id| id.raw().get());
        windows.dedup();
        for id in windows {
            if let Some(runtime) = self.runtimes.get(&id) {
                let _origin = runtime.trace_scope();
                emit_wake_next(reason, delay_ms);
            }
        }
    }

    /// The window app-level pending work (an orphan signal write, queued
    /// main-thread async work) is attributed to: the lowest-id window, the
    /// same owner [`Self::about_to_wait`] already marks such work for.
    fn app_owner_window(&self) -> Option<WindowId> {
        self.runtimes
            .keys()
            .min_by_key(|id| id.raw().get())
            .copied()
    }

    /// Supply the app's own accessibility preferences instead of the OS's.
    ///
    /// `signal`'s current value becomes the value
    /// [`openapp_style::AccessibilityPreferences::signal`] reports, in
    /// place of the operating system's preferences the constructor follows;
    /// the OS observer is detached, so later OS changes do not overwrite it.
    /// For tests and apps with an in-app accessibility setting.
    pub fn accessibility_preferences(
        self,
        signal: impl Into<openapp_signals::ReadSignal<openapp_style::AccessibilityPreferences>>,
    ) -> Self {
        openapp_platform::accessibility::uninstall_change_observers();
        let backend = AppInjectedAccessibilityBackend::new(signal.into());
        openapp_style::__install_backend(Box::new(backend));
        self
    }

    /// Opt out of following the operating system's accessibility preferences.
    ///
    /// By default a `WidgetApp` follows increase contrast, reduce motion,
    /// reduce transparency, the text scale and the chosen high-contrast
    /// system colors the user set in the OS (on macOS, Windows and Linux;
    /// other hosts report the defaults). After this call
    /// [`openapp_style::AccessibilityPreferences::signal`] keeps the
    /// defaults (everything off, text scale 1.0, no chosen system colors)
    /// whatever the OS reports:
    /// the OS observer is detached.
    pub fn ignore_system_accessibility(self) -> Self {
        openapp_platform::accessibility::uninstall_change_observers();
        openapp_style::__install_backend(Box::new(openapp_style::DefaultBackend));
        self
    }

    // Native capabilities bind together through Runtime::bind_window_sink.

    /// Present Windows requests after runtime dispatch, cloning the owner out
    /// before entering the native tracking loop; preserve in-canvas fallback.
    #[cfg(windows)]
    fn drain_windows_context_menu_requests(&mut self, window: WindowId) {
        let _action_window =
            openapp_platform_services::commands::ActionWindowContext::enter(window);
        let requests = crate::runtime::take_pending_native_context_menu_requests();
        let handle = self.window_handles.borrow().get(&window).cloned();
        for request in requests {
            let displayed = handle.as_ref().is_some_and(|handle| {
                openapp_platform_services::windows::context_menu::show_native_context_menu(
                    handle,
                    request.at,
                    &request.items,
                )
                .is_ok()
            });
            if !displayed {
                if let Some(runtime) = self.runtimes.get_mut(&window) {
                    (request.fallback)(runtime);
                }
            }
        }
    }

    /// **CM-5 — drain the deferred native context-menu POP requests** the
    /// just-completed [`App::on_event`] dispatch enqueued for `window`.
    ///
    /// Called from [`App::on_event`] AFTER `Runtime::dispatch_event` returns, so
    /// every runtime `RefCell` borrow the winit event held is released. This is
    /// mandatory: `popUpMenuPositioningItem:atLocation:inView:` spins AppKit's
    /// NESTED modal tracking loop until the menu closes, and while it spins winit
    /// keeps delivering events into this handler — a pop started INSIDE
    /// `dispatch_event` (still borrowing the runtime) would re-enter a borrowed
    /// `RefCell` and panic. A selected item's closure fires enqueue-only (CM-3),
    /// so the selection never touches runtime state during the loop; its work
    /// runs on the NEXT dispatch tick.
    ///
    /// For each request: resolve this window's live `NSView` via
    /// [`WindowHandle::ns_view_ptr`](openapp_platform::WindowHandle::ns_view_ptr).
    /// - `Some(view)` — the production macOS path: pop the real `NSMenu` at the
    ///   request's window-space location (== the flipped `WinitView`'s view-local
    ///   top-left, so it passes straight through — no y-flip).
    /// - `None` — headless / pre-create / post-close: no live view to root an
    ///   `NSMenu` on, so run the request's in-canvas FALLBACK against the
    ///   window's [`Runtime`] instead (the same `Popup<Menu>` the `InCanvas`
    ///   policy mounts). This is what keeps `HeadlessHarness` + the existing
    ///   suite green under the native DEFAULT.
    #[cfg(target_os = "macos")]
    fn drain_native_context_menu_requests(&mut self, window: WindowId) {
        let _action_window =
            openapp_platform_services::commands::ActionWindowContext::enter(window);
        let requests = crate::runtime::take_pending_native_context_menu_requests();
        if requests.is_empty() {
            return;
        }
        // Resolve the live NSView pointer for this window ONCE (None in headless /
        // pre-create / post-close — no live winit window in the registry).
        let ns_view = self
            .window_handles
            .borrow()
            .get(&window)
            .and_then(openapp_platform::WindowHandle::ns_view_ptr);

        for request in requests {
            match ns_view {
                Some(view_ptr) => {
                    // Production macOS pop. `request.at` is already window space
                    // == view-local top-left (flipped view), forwarded straight
                    // through. Errors (off-main / null view) are swallowed: a
                    // context menu that fails to open must not tear down the app.
                    let _ =
                        openapp_platform_services::macos::context_menu::show_native_context_menu(
                            view_ptr,
                            request.at,
                            &request.items,
                        );
                }
                None => {
                    // Fallback: mount the in-canvas Popup<Menu> on this window's
                    // Runtime (post-dispatch `&mut Runtime`; `push_popup` marks
                    // paint-dirty so the overlay walk picks it up).
                    if let Some(runtime) = self.runtimes.get_mut(&window) {
                        (request.fallback)(runtime);
                    }
                }
            }
        }
    }
}

/// Which candidate won the `earliest` min-fold — the honest source for the
/// `wake::next` `reason`. (The `signal`/`event`/`idle` reasons come
/// from the other `about_to_wait` arms, not from a fold candidate.)
#[derive(Clone, Copy)]
enum WakeSource {
    Animation,
    Timer,
}
impl WakeSource {
    fn reason(self) -> &'static str {
        match self {
            WakeSource::Animation => "animation",
            WakeSource::Timer => "timer",
        }
    }
}

/// The `wake::next` record. `delay_ms` is emitted only when present (absent on the
/// idle no-wake path, so a `0` never falsely reads as "wake immediately").
fn emit_wake_next(reason: &'static str, delay_ms: Option<u64>) {
    match delay_ms {
        Some(ms) => openapp_trace::event!("wake::next", "reason" => reason, "delay_ms" => ms),
        None => openapp_trace::event!("wake::next", "reason" => reason),
    }
}

/// Follow the operating system's accessibility preferences: seed
/// `openapp_style::AccessibilityPreferences::signal()` with the OS
/// snapshot read now, and install the platform change observer (when the
/// signal is first read, or at once when it already exists) so every later
/// System Settings change reaches it. The default of every production
/// [`WidgetApp`] constructor.
///
/// Hosts: macOS (NSWorkspace display options + the text-size default),
/// Windows (system parameters + UISettings) and Linux (the settings portal)
/// report and observe the preferences; any other host reports the defaults.
fn follow_system_accessibility() {
    let snapshot = system_accessibility_seed();
    openapp_style::__install_backend(Box::new(SnapshotAccessibilityBackend { snapshot }));
}

/// The preferences a constructor starts from: what the operating system
/// reports now.
#[cfg(not(any(test, feature = "__test-support")))]
fn system_accessibility_seed() -> openapp_platform::accessibility::AccessibilityPreferencesSnapshot
{
    openapp_platform::accessibility::read_current_snapshot()
}

/// Under test a constructor starts from the defaults, not from the machine's
/// settings: a host with reduce motion on (GitHub's macOS and Windows runners)
/// snapped every animation a test had just started. The observer is the same
/// one, so a change the OS reports later, or a test delivers, still arrives.
#[cfg(any(test, feature = "__test-support"))]
fn system_accessibility_seed() -> openapp_platform::accessibility::AccessibilityPreferencesSnapshot
{
    openapp_platform::accessibility::AccessibilityPreferencesSnapshot::default()
}

/// Install `prefs` as the process-global accessibility snapshot through the
/// ungated `openapp_style::__install_backend` seam
/// the constructors' `follow_system_accessibility` uses, as a one-shot fixed
/// backend, for `App::set_headless_accessibility_prefs` (the harness path).
/// The DevTools inspection bridge no longer swaps the backend: its
/// `AccessibilityPrefs` request is an override over the system's backend
/// (`openapp_style::__set_preferences_override`). `__install_backend`
/// pushes the value into the live `AccessibilityPreferences::signal`
/// (set-if-changed), so an already-subscribed runtime's `reduce_motion` gate +
/// theme-cascade ingestion re-fire within one frame.
#[cfg(any(test, feature = "__test-support"))]
fn install_fixed_accessibility_backend(prefs: openapp_style::AccessibilityPreferences) {
    struct FixedBackend(openapp_style::AccessibilityPreferences);
    impl openapp_style::AccessibilityBackend for FixedBackend {
        fn current(&self) -> openapp_style::AccessibilityPreferences {
            self.0
        }
        fn install_change_callback(
            &self,
            _callback: Box<dyn Fn(openapp_style::AccessibilityPreferences)>,
        ) {
            // One-shot snapshot; no live updates.
        }
    }
    openapp_style::__install_backend(Box::new(FixedBackend(prefs)));
}

// du-01 — the DevTools inspection bridge's per-frame drain/apply/publish on
// `WidgetApp`. See `crate::devtools_bridge` for the request/snapshot model.
#[cfg(feature = "devtools-bridge")]
impl WidgetApp {
    /// Whether a bridge request may target `window`: it must exist AND must not
    /// be the DevTools window itself (the inspector must not drive
    /// itself). Drops-with-`log::warn!` otherwise; a devtools-window target is
    /// also a `debug_assert!` (a bridge caller bug).
    fn bridge_target_ok(&self, window: WindowId) -> bool {
        if crate::runtime::window_is_devtools(window) {
            debug_assert!(
                false,
                "devtools_bridge: a request targeted the DevTools window {window:?}"
            );
            log::warn!(
                "openapp_widget::devtools_bridge: request targeting the DevTools window \
                 {window:?} dropped (ARCH §15.5 — the inspector may not drive itself)"
            );
            return false;
        }
        if !self.runtimes.contains_key(&window) {
            log::warn!(
                "openapp_widget::devtools_bridge: request targeting unknown window {window:?} \
                 dropped"
            );
            return false;
        }
        true
    }

    /// Drain the bridge request queue and apply each request through the SAME
    /// runtime internals the harness `App` hooks use — run at the TOP of the
    /// per-frame tick, before any window's `Runtime::tick`.
    fn apply_inspect_requests(&mut self) {
        use crate::devtools_bridge::{self, InspectRequest};
        for req in devtools_bridge::drain_requests() {
            match req {
                InspectRequest::SystemTheme(Some(theme)) => {
                    // Override: re-subscribe every inspected (non-DevTools)
                    // runtime to a fresh constant signal of `theme` — the SAME
                    // `subscribe_theme` cascade `set_headless_system_theme`
                    // drives. Each signal is minted inside the runtime's own
                    // scope so it outlives the effect that reads it. The
                    // window's recorded intent (`window_intents`) is left as it
                    // is: it is what a cleared override gives back.
                    for (window, runtime) in self.runtimes.iter_mut() {
                        if crate::runtime::window_is_devtools(*window) {
                            continue;
                        }
                        let signal = runtime.scope_run(|| Signal::new(Theme::clone(&theme)));
                        runtime.subscribe_theme(signal.read_only());
                    }
                }
                InspectRequest::SystemTheme(None) => {
                    // w5-128 — give back: every inspected runtime re-subscribes
                    // to its window's recorded intent (a `FollowSystem` window
                    // recorded its system signal at creation, so it follows the
                    // system again). A window with no recorded signal (a
                    // `.no_theme()` window) was never overridable here.
                    for (window, runtime) in self.runtimes.iter_mut() {
                        if crate::runtime::window_is_devtools(*window) {
                            continue;
                        }
                        if let Some(ThemeIntent::Explicit(signal)) = self.window_intents.get(window)
                        {
                            runtime.subscribe_theme(signal.clone());
                        }
                    }
                }
                InspectRequest::AccessibilityPrefs(prefs) => {
                    // Process-global (not per-window, so no target guard). An
                    // override over the system's backend, never a replacement
                    // of it (w5-128): `None` gives the system's value back.
                    openapp_style::__set_preferences_override(prefs);
                }
                InspectRequest::PowerPaused { window, paused } => {
                    if self.bridge_target_ok(window) {
                        if let Some(runtime) = self.runtimes.get(&window) {
                            runtime.set_power_paused(paused);
                        }
                    }
                }
                InspectRequest::Occluded { window, occluded } => {
                    if self.bridge_target_ok(window) {
                        self.on_window_occluded(window, occluded);
                    }
                }
                InspectRequest::WindowFocused { window, focused } => {
                    // The SAME event `WidgetApp` dispatches on
                    // `WindowEvent::Focused(bool)`; re-solidifies (or suspends)
                    // the caret blink + focus ring for the inspected window.
                    if self.bridge_target_ok(window) {
                        if let Some(runtime) = self.runtimes.get_mut(&window) {
                            let event = if focused {
                                UiEvent::FocusGained
                            } else {
                                UiEvent::FocusLost
                            };
                            let _ = runtime.dispatch_event(&event);
                        }
                    }
                }
                InspectRequest::ScaleOverride { window, scale } => {
                    // w5-128 — a layer over the window's own scale (its
                    // provider, or a harness pin), never a replacement of it:
                    // `None` gives the window's own scale back.
                    if self.bridge_target_ok(window) {
                        if let Some(runtime) = self.runtimes.get(&window) {
                            runtime.set_inspector_scale_override(scale);
                        }
                    }
                }
                InspectRequest::AxPerform {
                    window,
                    target,
                    action,
                } => {
                    if self.bridge_target_ok(window) {
                        if let Some(runtime) = self.runtimes.get_mut(&window) {
                            let _ = runtime.ax_enqueue_action(target, action);
                        }
                    }
                }
                InspectRequest::FrameReports { window, enabled } => {
                    if self.bridge_target_ok(window) {
                        if let Some(runtime) = self.runtimes.get(&window) {
                            runtime.set_frame_probe(enabled);
                        }
                        devtools_bridge::set_frame_reports_demand(window, enabled);
                    }
                }
                InspectRequest::SignalOwners { window, enabled } => {
                    if self.bridge_target_ok(window) {
                        devtools_bridge::set_signal_owner_demand(window, enabled);
                    }
                }
                InspectRequest::AxSnapshot { window, enabled } => {
                    if self.bridge_target_ok(window) {
                        devtools_bridge::set_ax_snapshot_demand(window, enabled);
                        // D-13 — the snapshot is published by the target's
                        // NEXT frame; an idle target owes one, or the pane
                        // reads "Nothing published yet" until the app happens
                        // to repaint.
                        if enabled {
                            SignalRuntime::mark_pending_paint_for(window.raw().get());
                        }
                    }
                }
                InspectRequest::TabOrder { window, enabled } => {
                    if self.bridge_target_ok(window) {
                        devtools_bridge::set_tab_order_demand(window, enabled);
                        // D-13 — published by the target's next frame, as above.
                        if enabled {
                            SignalRuntime::mark_pending_paint_for(window.raw().get());
                        }
                    }
                }
                // du-07 — arm / stop-and-write the LIVE input recorder.
                InspectRequest::Record { window, start } => {
                    if self.bridge_target_ok(window) {
                        match start {
                            Some(path) => {
                                let (size, scale) = self
                                    .runtimes
                                    .get(&window)
                                    .map(|rt| (rt.window_size(), rt.scale_factor()))
                                    .unwrap_or((
                                        openapp_geo::Size {
                                            width: 0.0,
                                            height: 0.0,
                                        },
                                        1.0,
                                    ));
                                devtools_bridge::arm_recording(path, size, scale);
                                self.devtools_recording = Some(window);
                            }
                            None => {
                                if let Some((path, trace)) = devtools_bridge::stop_recording() {
                                    if let Err(e) = std::fs::write(&path, trace.to_string()) {
                                        log::warn!(
                                            "openapp_widget::devtools_bridge: could not write \
                                             input trace to {path:?}: {e}"
                                        );
                                    }
                                }
                                self.devtools_recording = None;
                            }
                        }
                    }
                }
                // du-07 — start / stop an input replay into the inspected window.
                InspectRequest::Replay { window, trace } => {
                    if self.bridge_target_ok(window) {
                        if trace.steps.is_empty() {
                            self.devtools_replay = None;
                            devtools_bridge::set_replay_status(None);
                        } else {
                            let of = trace.steps.len();
                            let deadline = openapp_platform::clock::now() + trace.steps[0].delta;
                            self.devtools_replay = Some(InputReplayDriver {
                                window,
                                steps: trace.steps,
                                next: 0,
                                deadline,
                            });
                            devtools_bridge::set_replay_status(Some(
                                devtools_bridge::ReplayStatus { step: 0, of },
                            ));
                        }
                    }
                }
                // du-09 — arm / adjust / disarm a fault-injection knob on the
                // inspected window. The armed STATE lands in the bridge (read
                // by the pane + the per-frame draw drain); the `DelayAsync` /
                // `DisarmAll` async-hold side effect is driven HERE (the apply
                // path owns the process-global `openapp_async` seam + the real
                // release timer).
                InspectRequest::Fault { window, fault } => {
                    if self.bridge_target_ok(window) {
                        use devtools_bridge::FaultRequest;
                        devtools_bridge::apply_fault(window, fault);
                        match fault {
                            FaultRequest::DelayAsync(Some(d)) => {
                                self.arm_async_delay(d);
                            }
                            FaultRequest::DelayAsync(None) => {
                                openapp_async::set_main_thread_drain_hold(false);
                            }
                            FaultRequest::DisarmAll => {
                                openapp_async::set_main_thread_drain_hold(false);
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
    }

    /// Engage the process-global main-thread drain hold and schedule a
    /// REAL wall-clock release `d` from now (the live `delay_async` fault). The
    /// release runs on a detached OS timer thread — a genuine wall-clock delay,
    /// off the (held) main-thread queue so it can never deadlock against the
    /// hold it releases. `set_main_thread_drain_hold(false)` is an idempotent
    /// atomic store, so a stale timer that fires after a `DisarmAll` is a
    /// harmless no-op. Fault-injection only (armed on request), so the detached
    /// thread is spawned solely while a fault is engaged.
    #[cfg(feature = "devtools-bridge")]
    fn arm_async_delay(&self, d: std::time::Duration) {
        openapp_async::set_main_thread_drain_hold(true);
        std::thread::spawn(move || {
            std::thread::sleep(d);
            openapp_async::set_main_thread_drain_hold(false);
        });
    }

    /// Pump the in-flight input replay: inject every step whose recorded
    /// clock delta has elapsed, one at a time, through the normal event entry
    /// (so replay is indistinguishable from real input). Runs each frame at the
    /// top of the tick; a no-op (one `Option` check) when no replay is running.
    /// When the last step drains, clears the driver and `replay_status()`.
    #[cfg(feature = "devtools-bridge")]
    fn pump_input_replay(&mut self) {
        let Some(mut driver) = self.devtools_replay.take() else {
            return;
        };
        let now = openapp_platform::clock::now();
        while driver.next < driver.steps.len() && now >= driver.deadline {
            let event = driver.steps[driver.next].event.clone();
            if let Some(ui) = event.to_ui_event() {
                if let Some(runtime) = self.runtimes.get_mut(&driver.window) {
                    let _ = runtime.dispatch_event(&ui);
                }
            }
            driver.next += 1;
            if driver.next < driver.steps.len() {
                driver.deadline = now + driver.steps[driver.next].delta;
            }
        }
        if driver.next >= driver.steps.len() {
            crate::devtools_bridge::set_replay_status(None);
        } else {
            crate::devtools_bridge::set_replay_status(Some(crate::devtools_bridge::ReplayStatus {
                step: driver.next,
                of: driver.steps.len(),
            }));
            self.devtools_replay = Some(driver);
        }
    }
}

impl WidgetApp {
    /// A hidden window runs no timers. Hand the ones made outside every window
    /// to a window the user can see, if there is one.
    fn rehome_work_of_hidden_windows(&self) {
        let Some(shown) = self.runtimes.values().find(|rt| !rt.is_occluded()) else {
            return;
        };
        for hidden in self.runtimes.values().filter(|rt| rt.is_occluded()) {
            hidden.rehome_outside_work(Some(shown));
        }
    }
}

impl App for WidgetApp {
    fn quit_window_ids(&self) -> Vec<WindowId> {
        self.runtimes.keys().copied().collect()
    }
    fn prepare_quit_input(&mut self) -> bool {
        if !self.runtimes.values().all(Runtime::quit_input_can_settle) {
            return false;
        }
        self.runtimes.values_mut().all(Runtime::settle_quit_input)
    }
    fn quit_input_is_settled(&self) -> bool {
        self.runtimes.values().all(Runtime::quit_input_is_settled)
    }
    fn quit_policy(&self) -> openapp_platform::QuitPolicy {
        self.quit_policy.clone()
    }
    fn take_final_teardown(&mut self) -> Option<Box<dyn FnOnce()>> {
        let teardown = self.final_teardown.take()?;
        // No window closes after this hook, so nothing else would write what it
        // stored in a persisted signal.
        Some(Box::new(move || {
            teardown();
            SignalRuntime::flush();
            crate::reactive::flush_pending_persists();
        }))
    }

    fn primary_window(&self) -> WindowId {
        self.primary
    }

    fn pointer_facts_changed(&mut self, window: WindowId, facts: openapp_platform::PointerFacts) {
        if let Some(runtime) = self.runtimes.get_mut(&window) {
            runtime.pointer_facts_changed(facts);
        }
    }

    fn pointer_released_without_position(
        &mut self,
        window: WindowId,
        button: openapp_platform::MouseButton,
        _: openapp_platform::Modifiers,
    ) {
        if let Some(runtime) = self.runtimes.get_mut(&window) {
            runtime.pointer_released_without_position(button);
            if button == openapp_platform::MouseButton::Left {
                runtime.cancel_drag_without_position();
            }
        }
    }

    fn on_window_occluded(&mut self, window: WindowId, occluded: bool) {
        let state = self.window_visibility.entry(window).or_default();
        state.1 = occluded;
        if let Some(runtime) = self.runtimes.get(&window) {
            runtime.set_occluded(state.0 || state.1);
            if !runtime.is_occluded() {
                runtime.mark_root_paint_dirty_window_scoped();
                SignalRuntime::mark_pending_paint_for(window.raw().get());
            }
        }
        self.rehome_work_of_hidden_windows();
    }

    fn on_window_minimized(&mut self, window: WindowId, minimized: bool) {
        let state = self.window_visibility.entry(window).or_default();
        state.0 = minimized;
        if let Some(runtime) = self.runtimes.get(&window) {
            runtime.set_occluded(state.0 || state.1);
            if !runtime.is_occluded() {
                runtime.mark_root_paint_dirty_window_scoped();
                SignalRuntime::mark_pending_paint_for(window.raw().get());
            }
        }
        self.rehome_work_of_hidden_windows();
    }

    fn on_event(&mut self, window: WindowId, event: &UiEvent) -> EventResult {
        // Preserve native ordering: Cmd+A's menu callback can precede typing
        // in the same event burst, before any about_to_wait callback occurs.
        // Drain before FocusGained too, so an older role keeps its old target.
        self.drain_pending_menu_roles();
        // Menu buildout — track the focused window so drained
        // predefined-role keystrokes (`about_to_wait`) route to the
        // window the user is actually working in.
        if matches!(event, UiEvent::FocusGained) {
            self.menu_focused_window = window;
        }
        let result = match self.runtimes.get_mut(&window) {
            Some(runtime) => runtime.dispatch_event(event),
            None => EventResult::Ignored,
        };

        // du-07 — while the DevTools bridge is recording THIS window, tap every
        // dispatched event into the recorder (the SAME `UiEvent` a widget saw,
        // so a live capture replays headless). The `== Some(window)` guard is
        // what keeps the DevTools window's own events out: a two-window process
        // records only its inspected window (never the DevTools window), and a
        // two-harness test records only the harness that applied the arm.
        #[cfg(feature = "devtools-bridge")]
        if self.devtools_recording == Some(window) {
            crate::devtools_bridge::record_event(event);
        }

        // CM-5 — drain any native context-menu POP request the just-completed
        // dispatch enqueued (a text-host right-click under the default
        // `ContextMenuPolicy::PlatformNative`). This runs HERE, after
        // `dispatch_event` has fully unwound and released every runtime
        // `RefCell` borrow, which is mandatory: `popUpMenuPositioningItem:` spins
        // AppKit's NESTED modal tracking loop, and the loop keeps pumping winit
        // events into this very handler — popping inline (inside `dispatch_event`)
        // would re-enter the runtime while it is still borrowed. macOS-only (the
        // native pop + its request type are macOS-only); a no-op elsewhere.
        #[cfg(target_os = "macos")]
        self.drain_native_context_menu_requests(window);
        #[cfg(windows)]
        self.drain_windows_context_menu_requests(window);

        result
    }

    /// **Theme-sourced canvas-clear color for the per-window painter.**
    /// The platform's
    /// `redraw` path calls this immediately before
    /// `SkiaPainter::begin_frame_into`; the returned color overwrites
    /// the canvas pre-paint, replacing the pre-fix hardcoded
    /// `#F5F5F7` baked into `SkiaPainter::with_cache_config` /
    /// `::begin_frame_into`. With this override `Theme::dark()`
    /// toggles produce dark-themed window backgrounds (closing
    /// Class E #25; the cascade-discontinuity-at-widget-fill defect
    /// surfaced by V-23 observation 6).
    ///
    /// When the per-window runtime is missing (e.g., redraws issued
    /// after `App::on_window_close` cleared the entry but before
    /// the platform actually destroyed the winit window), falls
    /// back to the [`App::clear_color`] trait default (light theme
    /// `#F5F5F7`). Non-solid theme backgrounds (gradient / image)
    /// likewise fall through to transparent because the trait returns a
    /// solid `Color`; broadening it to a `Paint`-returning clear so
    /// gradient backgrounds clear without a pre-rasterize step is
    /// tracked: architectural_debt.md Entry 3.
    fn clear_color(&self, window: WindowId) -> openapp_paint::Color {
        // **P3.5.8 (Class E #27 close) — clear-color timing fix.**
        // Flush the signal runtime BEFORE reading the per-window
        // theme. Pre-fix: the platform's `redraw` path read
        // `clear_color` BEFORE calling `App::draw`; `draw` was the
        // only call site that flushed signals (via
        // `runtime.flush_signals`). So when a `dark_mode.set(true)`
        // landed mid-frame (e.g., a `Button::on_click` handler) and
        // the next `RedrawRequested` fired, `clear_color` saw the
        // STALE light-theme `Runtime.theme.background` because the
        // theme-signal effect hadn't yet run. Result: window-clear
        // canvas was light, widget paint bodies were dark — the
        // user-reported "sidebar flipped, backdrop stayed light"
        // defect on the first dark-mode toggle.
        //
        // Flushing here drives the `subscribe_theme` effect
        // closure (which writes `Runtime.theme` via the per-window
        // cell) BEFORE the theme read below. The flush is cheap
        // when there's nothing pending (one
        // `RefCell::borrow().is_empty()` check on the global
        // dirty queue + a short walk over registered computations
        // per ARCH §12.1 step 4). Subsequent `runtime.flush_signals`
        // calls in `draw` no-op on the queue we just drained.
        //
        // **N5** — window-attributed like every other per-window drain: this
        // runs on the platform's redraw path for `window`, so it must
        // discharge only `window`'s owed-paint attribution. The wholesale
        // `flush()` here previously wiped every OTHER window's owed paint on
        // any window's redraw.
        // Through the effect-panic recovery boundary
        // (`Runtime::flush_for_guarded`) like every other production flush.
        Runtime::flush_for_guarded(window.raw().get());
        match self.runtimes.get(&window) {
            Some(runtime) => runtime.clear_color(),
            // P3.7.1: was `Color::rgb(0xF5, 0xF5, 0xF7)` — matches the
            // `App::clear_color` trait default in `openapp-platform`.
            None => openapp_style::palette::NEUTRAL_BACKDROP_LIGHT,
        }
    }

    fn draw(&mut self, window: WindowId, painter: &mut dyn Painter, size: Size) {
        // du-01 — apply queued DevTools inspection-bridge requests through the
        // same runtime internals the harness hooks use, at the TOP of the tick,
        // BEFORE any window's `Runtime::tick`, so this frame observes them. The
        // queue is process-global; the first window drawn this frame drains it
        // (later draws find it empty). Cheap empty-`Vec` check when idle.
        #[cfg(feature = "devtools-bridge")]
        self.apply_inspect_requests();
        // Control requests must still reach a hidden window: in particular,
        // Occluded(false) is what releases this paint gate on reveal.
        if self.runtimes.get(&window).is_some_and(Runtime::is_occluded) {
            return;
        }
        // du-07 — advance any in-flight input replay (a no-op Option check when
        // idle), after the requests so a just-armed replay pumps this frame.
        #[cfg(feature = "devtools-bridge")]
        self.pump_input_replay();

        // Drain any body registered via the __test-support
        // [`WidgetApp::set_body`] escape hatch. Phase 1.5 routes the
        // `WidgetApp::new` body through `WidgetArena::insert_dyn` at
        // construction time; the per-window factory installed via
        // `WidgetApp::with_per_window_body` likewise inserts inside
        // `App::window_created`. The drain below catches the rare case
        // where `set_body(window, ...)` ran and no factory is
        // registered for that window — the body becomes the per-window
        // root on the first paint.
        //
        // phase7.3 `p7-3-06a`: the pending entry is now a BUILD closure.
        // Running it inside `Runtime::scope_run` gives it the target
        // window's FULL ambient scope set — the 5th build-arena scope (so
        // deferred construction is in-session, per-window isolated per
        // ARCH §11.2) PLUS the reactive-queue / window-size / timer /
        // animation scopes the old `insert_dyn_scoped` mount installed
        // (D8/D9: a reactive body is not silently frozen; a TextField
        // blinks its caret — every insert-time hook fires under the same
        // ambient set as before).
        if let Some(build) = self.pending_bodies.remove(&window) {
            if let Some(runtime) = self.runtimes.get_mut(&window) {
                // A test-support seam: the body is one-shot, never kept, so
                // this window does not rebuild.
                let root = runtime.scope_run(build);
                runtime.set_root(root.id());
            }
        }
        // P3.7 / w5-140 — multi-window dirty propagation. The pending queue is
        // keyed by owner: this window's tick below drains ITS bucket (and the
        // unattributed one); every other window's bucket waits for that
        // window's own frame, and its wake (`owner_has_pending_widget_dirty`)
        // reads that bucket. Only the UNATTRIBUTED bucket (entries enqueued
        // outside any owner scope — owed by every window) must reach the other
        // windows before this tick takes it: apply it to each of them and keep
        // them owing a frame.
        //
        // Taking the exact broadcast first serves every runtime, including
        // this receiver, without retiring callback-created broadcasts from the
        // same frame.
        self.apply_unattributed_pending_widget_dirty();
        // P5.0-i18n C6/B2a (`p5i18n-19`) — resolve this window's base direction
        // (override `>` locale-default) and push it into the runtime BEFORE the
        // per-frame `tick`, so the layout/paint passes thread the live value.
        // Resolved here (a `&self` read) before the `&mut` `get_mut` borrow
        // below to keep the borrow checker happy.
        let resolved_direction = self.resolve_direction(window);
        let Some(runtime) = self.runtimes.get_mut(&window) else {
            return;
        };
        runtime.set_direction(resolved_direction);
        // du-09 — consume this window's per-frame fault knobs (armed by the
        // DevTools Fault pane through the bridge). A DROPPED frame skips its
        // present entirely (returns before `tick`): no paint, no published
        // record, and the window stays dirty (no `tick` clears its bits) so a
        // later frame self-heals — the live analogue of a coalesced
        // `RedrawRequested`. Stale-scale pins/restores the device scale for one
        // frame; swallow / force-full-clear arm the one-shot runtime render
        // faults; slow-paint is applied as a REAL stall around `tick` below.
        #[cfg(feature = "devtools-bridge")]
        let bridge_slow_paint = {
            let ff = crate::devtools_bridge::take_frame_faults(window, runtime.scale_factor());
            if ff.drop {
                return;
            }
            if let Some(real) = ff.stale_scale_restore {
                runtime.set_headless_scale_factor(Some(real));
            }
            if let Some(stale) = ff.stale_scale {
                runtime.set_headless_scale_factor(Some(stale));
            }
            if ff.swallow_damage {
                runtime.arm_fault_swallow_damage();
            }
            if ff.force_full_clear {
                runtime.arm_fault_force_full_clear();
            }
            ff.slow_paint
        };
        // **P4.2.0c — Frame-span producer wiring (architectural).**
        //
        // Pre-P4.2.0c: `draw` called `flush_signals` / `layout` /
        // `paint` / `publish_ax` directly on the runtime, BYPASSING
        // `Runtime::tick` entirely. The canonical
        // `span_enter!("frame", "frame_no" => N)` emitter lived ONLY
        // inside `Runtime::tick` (`runtime.rs:6386-6393`), so the
        // production paint path emitted ZERO `frame` SpanEnter
        // records. `FpsPane::frame_durations` filters for exactly
        // those records, so `FpsOverlay::bars` was always empty and
        // the overlay early-returned at `overlays.rs:396` with no
        // pixels committed — the AP#15 FPS-sampling-pipeline defect.
        //
        // Post-P4.2.0c (this site): `draw` delegates the per-window
        // frame to `Runtime::tick`, which owns the canonical per-
        // frame discipline:
        //   1. Drain pending AccessKit ActionRequests
        //   2. Dispatch events (none here — see below)
        //   3. Drain queued focus events (latent fix: pre-P4.2.0c the
        //      production `draw` path never drained focus events;
        //      they accumulated until the next event came in. Routing
        //      through `Runtime::tick` brings production behavior in
        //      line with what `HeadlessHarness::tick` already did.)
        //   4. Flush signal invalidations
        //   5. Run per-overlay `tick(now)` (P4.12-fix1)
        //   6. Layout pass
        //   8. Paint pass (with `frame::complete` Event + overlay
        //      paint via `poll_devtools_overlay_paint`)
        //  10. Publish AccessKit tree update + forward to AdapterHandle
        // ALL wrapped in `span_enter!("frame", "frame_no" => N)` →
        // `span_exit!(frame_span)` — the producer the FPS overlay
        // needs.
        //
        // # Events parameter (`&[]`)
        //
        // In production, `OpenAppHandler::window_event` dispatches
        // each `UiEvent` separately via `App::on_event` BEFORE
        // emitting a redraw request that triggers `App::draw`. So by
        // the time `draw` runs, all events have already been routed
        // through `runtime.dispatch_event` (see
        // `WidgetApp::on_event`). The `events: &[]` slice here is the
        // natural shape; `Runtime::tick`'s "step 1: drain platform
        // events" loop iterates zero times and is a no-op.
        //
        // # Owner-level pre-work retained
        //
        // The pending-body drain and cross-window peek-apply above
        // are owner-level concerns (they cross runtime boundaries),
        // so they STAY in `WidgetApp::draw`. Only the per-window
        // frame steps move into `Runtime::tick`. This is Option β in
        // the impl doc.
        //
        // # Behavior preserved exactly
        //
        // - `Runtime::tick` already does AccessKit drain → flush →
        //   layout → paint → publish_ax → adapter_handle forward,
        //   matching the pre-P4.2.0c sequence here line-for-line.
        // - The `event!("accesskit::publish", ...)` emission moved
        //   into `Runtime::tick` where it includes the `frame_no`
        //   field (a slight enrichment vs. the prior site).
        // - `Runtime::tick` ALSO drains focus events + ticks
        //   overlays — pre-P4.2.0c production missed both of these
        //   (latent gaps); P4.2.0c closes them as a structural side-
        //   effect of routing through the canonical per-frame entry.
        // du-01 — measure the inspected frame's wall-clock cost around
        // `Runtime::tick` (real `Instant`, so the published record's `duration`
        // is > 0 even under an injected test clock).
        #[cfg(feature = "devtools-bridge")]
        let bridge_frame_started = std::time::Instant::now();
        runtime.tick(&[], size, painter);
        // The running app's accessibility audit: a debug build reports each
        // unnamed focusable control of this window once on stderr.
        #[cfg(debug_assertions)]
        crate::a11y_audit::debug_report_unnamed_controls(window, runtime);
        // du-09 — slow-paint fault: a REAL wall-clock stall INSIDE the measured
        // span, so the published record's `duration` carries it (unlike the
        // harness knob's synthetic-clock advance). Only while armed.
        #[cfg(feature = "devtools-bridge")]
        if let Some(d) = bridge_slow_paint {
            std::thread::sleep(d);
        }
        #[cfg(feature = "devtools-bridge")]
        let bridge_frame_duration = bridge_frame_started.elapsed();
        // **Phase 4.8 P4.8.4 — post-layout focus drain (ARCH §5.3,
        // INV9/INV10).**
        //
        // `tick`'s only focus drain runs at the TOP of the frame (Step 1),
        // BEFORE the Step-6 layout pass. But `Runtime::layout` runs
        // `rebuild_tab_ring`, which can enqueue `FocusLost(prev)` when the
        // focused widget has left the active focus ring (e.g. a pushed
        // modal scope filtered it out). That layout-produced focus event
        // is left in the queue with no later drain, so the outgoing widget
        // would receive its `FocusLost` only on the NEXT frame's drain.
        //
        // Calling `drain_and_redispatch_focus_events` here — AFTER `tick`
        // has completed its layout pass — re-dispatches any
        // `FocusLost`/`FocusGained` THIS frame's layout produced within the
        // SAME `draw` frame. It uses the PRODUCTION
        // `FocusManager::drain_focus_events` (not the `*_for_test_support`
        // shim). The pre-layout drain inside `tick` stays — it catches
        // events queued by Step-1 event dispatch.
        runtime.drain_and_redispatch_focus_events();

        // du-01 — publish this inspected frame's snapshots into the bridge cells
        // (only for the demanded kinds), at the END of the frame after paint —
        // the point at which the harness would call `take_frame_report`. This is
        // the SINGLE probe drain: the assembled report is stashed so the
        // harness's `App::take_frame_report` returns the SAME value the ring
        // holds. The DevTools window never reaches here with demand on (a
        // request may not target it — see `bridge_target_ok`).
        #[cfg(feature = "devtools-bridge")]
        {
            use crate::devtools_bridge;
            if devtools_bridge::frame_reports_demanded(window) {
                if let Some(mut report) = runtime.take_frame_report() {
                    // Fill the two assembly fields reachable in-process; the
                    // shared helper keeps this in one place. `wake` is not known
                    // until `about_to_wait`, so it stays the `Idle` placeholder;
                    // `paint_ops` / `full_clear` are harness-surface facts the
                    // in-process bridge cannot see.
                    devtools_bridge::finish_frame_report(
                        &mut report,
                        runtime.frame_index(),
                        openapp_platform::NextWake::Idle,
                    );
                    // Stash for the harness `App` hook (the same report the ring
                    // holds — one shared drain, no drift).
                    #[cfg(any(test, feature = "__test-support"))]
                    devtools_bridge::stash_frame_report(window, report.clone());
                    devtools_bridge::push_frame_record(devtools_bridge::FrameRecord {
                        report,
                        duration: bridge_frame_duration,
                        wall_time: std::time::Instant::now(),
                    });
                }
            }
            if devtools_bridge::ax_snapshot_demanded(window) {
                devtools_bridge::publish_ax_snapshot(runtime.ax_hits());
            }
            if devtools_bridge::tab_order_demanded(window) {
                devtools_bridge::publish_tab_order(runtime.tab_order());
                devtools_bridge::publish_focused_widget(runtime.focus().focused().map(|h| h.id()));
            }
        }
    }

    fn about_to_wait(&mut self) -> NextWake {
        self.reconcile_forwarded_drag();
        // D-13 — apply the DevTools requests queued by this event burst HERE,
        // before the wake decision, not only at the top of the next `draw`: a
        // request (an inspector action, a snapshot demand) comes from a click
        // in the DevTools window, and a click that leaves no window owing a
        // paint draws nothing — the request then sat in the queue until some
        // unrelated repaint, and the inspected app never saw it. Applied here,
        // its effect (a pending AccessKit action, a demand that owes the
        // target a frame) drives the wake decision below.
        #[cfg(feature = "devtools-bridge")]
        self.apply_inspect_requests();
        // w5-128 — publish every inspected window's environment for the DevTools
        // Environment pane's "auto" rows (change-guarded; an occluded window
        // paints no frame, so this is not the per-frame publish block).
        #[cfg(feature = "devtools-bridge")]
        for (window, runtime) in &self.runtimes {
            if crate::runtime::window_is_devtools(*window) {
                continue;
            }
            crate::devtools_bridge::publish_window_environment(
                *window,
                crate::devtools_bridge::WindowEnvironment {
                    scale: runtime.scale_factor(),
                    focused: runtime.is_window_focused(),
                    occluded: runtime.is_occluded(),
                    power_paused: runtime.is_power_paused(),
                },
            );
            crate::devtools_bridge::publish_signal_owners(*window, runtime);
        }
        // svc-08 (Windows-port Wave 3): drain every live `FsWatch` channel
        // into its `events` signal once per frame — the production caller
        // `pump_fs_watches` never had (FsWatch was dead on every platform).
        // A no-op without the `fs-watch` feature.
        let _ = openapp_platform_services::pump_fs_watches();
        // A hidden window retains arena damage until reveal, but cannot service
        // a redraw wake. Settle its reactive work without painting when no
        // visible window can drain it. Keep derived invalidations in all arenas
        // and re-attribute any visible work produced by those effects.
        let hidden: Vec<_> = self
            .runtimes
            .iter()
            .filter_map(|(id, runtime)| runtime.is_occluded().then_some(*id))
            .collect();
        if !hidden.is_empty()
            && SignalRuntime::has_pending()
            && !self.runtimes.keys().any(|id| self.window_needs_redraw(*id))
        {
            self.apply_unattributed_pending_widget_dirty();
            self.each_window(|_, runtime| runtime.apply_pending_signal_dirty());
            for id in hidden {
                #[cfg(feature = "devtools-bridge")]
                let _devtools_guard = crate::runtime::window_is_devtools(id)
                    .then(openapp_trace::DevToolsScopeGuard::new);
                // `scope_run` enters the window's trace origin (w5-78).
                self.runtimes[&id].scope_run(|| Runtime::flush_for_guarded(id.raw().get()));
            }
            let mut visible_owed = Vec::new();
            self.apply_unattributed_pending_widget_dirty();
            self.each_window(|id, runtime| {
                if runtime.is_occluded() {
                    runtime.drain_named_pending_signal_dirty();
                } else {
                    runtime.apply_pending_signal_dirty();
                }
                if !runtime.is_occluded()
                    && (SignalRuntime::owner_has_pending_paint(id.raw().get())
                        || SignalRuntime::owner_has_pending_widget_dirty(id.raw().get())
                        || runtime.owes_caret_repaint())
                {
                    visible_owed.push(id.raw().get());
                }
            });
            // Hidden named rows were taken before their callbacks above.
            // No trailing clear: later named or broadcast writes stay owed.
            for owner in visible_owed {
                SignalRuntime::mark_pending_paint_for(owner);
            }
        }
        // **Frameless drain for otherwise-starving async work (disk-treemap
        // live regression, 2026-08-28).** The main-thread queue normally
        // drains at `Runtime::tick`'s top-of-frame — but a frame only runs
        // for a window the `Soon` fan-out selects, and queued async work is
        // UNATTRIBUTABLE: it makes no window owe a frame. Pre-fix, a
        // `main_thread_post` / `spawn_local` drive tick landing on a fully
        // idle app answered `Soon` forever while the fan-out selected
        // NOBODY — no frame, no drain, and the job starved until a real
        // input event (live symptom: a `spawn_interval`-driven progressive
        // scan repainted only under mouse movement; probed at 0 ticks in
        // 8 s). The fix is NOT to force-wake windows (a global-broadcast
        // arm in `window_needs_redraw` cascades frames in multi-window
        // topologies — it broke the P4.7c redx quiesce): run the queue
        // RIGHT HERE, framelessly, when no window owes a paint. Whatever
        // the drained work dirties then drives the normal, attributed wake
        // decision below; work that dirties nothing costs zero frames and
        // the app settles straight back to `Idle`. The frame-ful path is
        // untouched: while any window owes a frame the drain stays at
        // `Runtime::tick`'s documented top-of-frame slot. Pinned by
        // `queued_frameless_drain_runs_starving_async_work` + the updated
        // T1 contract in
        // `crates/openapp/tests/misc_4/seam_async_frame_loop_drain.rs`.
        if openapp_async::has_queued_main_thread_work()
            && !self
                .runtimes
                .keys()
                .any(|window| self.window_needs_redraw(*window))
        {
            // This is a new handler boundary, just like an input dispatch.
            // A control's queued Event (notably Cancel opening) must settle
            // before a later worker completion can replace its document.
            // The normal frame path already prepares pending user work;
            // this otherwise-frameless path must preserve the same ordering.
            if SignalRuntime::has_pending_reactive_work()
                && let Some(window) = self.app_owner_window()
            {
                self.runtimes[&window].scope_run(|| {
                    Runtime::flush_for_guarded(window.raw().get());
                });
            }
            openapp_async::try_drain_main_thread_queue();
        }
        // AT callbacks remain application work while the native window is
        // occluded. They must not depend on the disabled GPU redraw path.
        for (window, runtime) in &mut self.runtimes {
            let viewport = self
                .window_handles
                .borrow()
                .get(window)
                .map(WindowHandle::size);
            runtime.service_occluded_accessibility(viewport);
        }
        // Resolve any ASYNC CONTENT DAMAGE the drained work requested
        // (`MountedNode::damage_rect`) into the owning window's
        // damage hints. This is what turns "the work dirtied something" into an
        // ATTRIBUTED paint-need for a completion that deliberately writes NO
        // paint-subscribed signal — the partial-repaint idiom, whose whole
        // point is not to contribute the widget's entire bounds. Runs on every
        // quiescence (not just the frameless branch): a request enqueued during
        // a FRAME is already resolved at `Runtime::tick`'s top-of-frame drain,
        // and this second, idempotent pass costs one empty-queue check when
        // there is nothing to take.
        self.each_window(|_, runtime| {
            let _ = runtime.drain_async_content_damage();
            // w5-14c — a rect reveal queued outside a frame (a timer, a
            // completion) moves its viewport's offset now: the offset write
            // is a signal, so the loop wakes for the frame that shows it.
            let _ = runtime.drain_reveal_requests();
        });

        // The ONE hot-reload drain (`openapp_async::hot_reload`) once per
        // event-loop quiescence: themes, fonts, images, files, style sheets
        // and `.ftl` catalogs apply live with NO manual pump. Each drained
        // value is a `Signal::set`, which
        // registers on the one-state wake channel read below, so a reload
        // schedules its own repaint THIS frame. Cheap no-op when the
        // thread-local pump registry is empty (the default — no watcher
        // registered). Feature-gated so builds without `hot-reload` pull
        // neither the drain nor `notify` / `notify-debouncer-full`.
        // Consumed via the `if`-arm (not `let _`) so the AP#11 ghost-reach
        // audit counts this as a real production caller.
        #[cfg(feature = "hot-reload")]
        if openapp_async::pump_pending_reloads() > 0 {
            // Reloads drained; the `Signal::set`(s) already registered on
            // the one-state wake channel, so the wake decision below
            // schedules the coalesced repaint. Nothing further here.
        }
        // Tier 2: a pending rebuild request (`request_rebuild`, any thread)
        // reruns every window's kept body this turn — state built inside
        // resets, state outside survives. The new root is a structural change,
        // so each window owes a frame.
        // Tier 3: fold the patch client's events into `hot_patch_status`
        // before the rebuild a patch requested.
        crate::hot_patch::apply_events(&openapp_async::hot_patch::take_events());
        #[cfg(feature = "hot-reload")]
        if openapp_async::hot_reload::take_rebuild_request() {
            for runtime in self.runtimes.values_mut() {
                runtime.rebuild_body();
            }
            // A body still at its launch address after a patch was not part of
            // it: the edit needs a restart (`HotPatchEvent::BodyNotPatched`).
            if crate::hot_patch::hot_patch_status().peek().patches() > 0
                && self.runtimes.values().any(Runtime::body_not_patched)
            {
                crate::hot_patch::apply_events(&[
                    openapp_async::hot_patch::HotPatchEvent::BodyNotPatched,
                ]);
            }
        }

        // P4.27a Sub-deliverable B — per-frame DevTools hotkey poll.
        //
        // The platform's `DEVTOOLS_POLL_CALLBACK` slot holds (when
        // DevTools or the seam test's probe is installed) the canonical
        // poll body — either:
        //
        // - The production shape installed by
        //   `openapp_devtools::install_devtools` (Sub-deliverable A): the
        //   full `take_hotkey_request → open_devtools_window` chain.
        // - The __test-support shape installed by
        //   `openapp_devtools::test_support::install_hotkey_poll_probe`
        //   (P4.26a Test 3): just the counter bump (`let _ =
        //   take_hotkey_request()`) so the probe counts per-frame polls
        //   regardless of whether DevTools is fully installed.
        //
        // When neither install ran (the production default without
        // `--features devtools`), the slot is `None` + this is a cheap
        // no-op (one `Cell::get` + one `match Option::None`).
        //
        // Insertion point: BEFORE the animation-tick driver below, so
        // the open call lands at the start of `about_to_wait` — the
        // canonical end-of-frame hook. Per the card spec's per-maker
        // decision the alternative was inside `draw` ("before paint");
        // `about_to_wait` is chosen here to avoid mid-`draw`
        // `WindowHandle::open` re-entrancy + to keep the open call
        // outside any per-window painter borrow. See
        // `docs/build/impl/p4-27a-devtools-window-runtime-wiring.md` §
        // "Per-frame poll insertion point" for the rationale.
        // Discard the bool via `if`-arm rather than `let _` so the
        // AP#11 audit's ghost-reach AST walker counts this as a real
        // production caller (`let _ = expr;` is classified as
        // syntactic-only per `xtask/src/audit_ap11.rs:917`).
        if openapp_platform::poll_devtools_hotkey() {
            // No-op: the callback (if registered) already ran inside
            // poll_devtools_hotkey; we just consume the return value.
        }

        // Menu buildout — drain pending predefined-role selections
        // (queued by the native NSMenu target-action and the in-canvas
        // dropdown via `dispatch_menu_role`; see `MenuRole`'s routing
        // doc). EDIT roles are performed by synthesizing the role's
        // canonical keystroke into the FOCUSED window's dispatch — the
        // exact path the physical shortcut takes, so selection-aware
        // clipboard ops / editor undo / focus discipline reuse the one
        // existing implementation. The APP role `Quit` is resolved to
        // the framework's graceful shutdown via
        // `openapp_platform::request_quit()` — the platform handler
        // closes every window through its normal teardown and exits the
        // loop on the next turn (this is the cross-platform companion to
        // the macOS app-menu Quit). WINDOW roles never reach this queue
        // on the native path (they ride pure AppKit selectors); when an
        // in-canvas dropdown queues one, v0.1 traces-and-ignores it
        // (no WindowHandle minimize/zoom surface yet — recorded
        // follow-on).
        //
        // Quit roles enqueue a command attempt. The platform consults the
        // app-wide policy once, before canonical per-window cleanup.
        openapp_platform_services::pump_secondary_launches();

        #[cfg(windows)]
        openapp_platform_services::windows::tray::pump_tray_events();

        #[cfg(windows)]
        openapp_platform_services::windows::menu::pump_pending_menu_actions();

        self.drain_pending_menu_roles();

        // phase4.7c PART 1 — DevTools ring-wake bridge. The seven non-EventLog
        // panes no longer declare `wants_continuous_repaint`, so the DevTools
        // window idle-skips and needs a reactive wake when the trace ring grows.
        // `poll_devtools_ring_wake` (the `openapp-devtools`-installed callback)
        // compares the process-global ring epoch to its last-seen snapshot and
        // returns `Some(devtools_window_id)` IFF the ring grew since the last
        // poll. We then flip ONLY that window's root paint-dirty bit
        // (window-scoped — NOT the global `pending_paint` flag, which would
        // re-wake the inspected window and re-open the storm), so the window
        // owes exactly one coalesced frame; `window_needs_redraw` will report
        // `true` for it via its own `needs_redraw()`. The OR-arm below folds the
        // resulting wake into the `Soon` return. When no DevTools is installed
        // the poll is a single `Cell::get()` no-op. IDLE STEADY STATE: the epoch
        // does not advance → `None` → nothing marked → the DevTools window keeps
        // idle-skipping (zero frames).
        let devtools_ring_wake =
            crate::runtime::poll_devtools_ring_wake().filter(|devtools_window| {
                self.runtimes
                    .get(devtools_window)
                    .is_some_and(|rt| rt.mark_root_paint_dirty_window_scoped())
            });

        // P3.5 — animation tick driver. Compute the wall-clock delta
        // since the last `about_to_wait`, apply any unocclusion-
        // baseline-shift the per-window runtimes recorded, and drive
        // `advance_animations` on every runtime. When any animation
        // is still active, return `NextWake::At(now + FRAME_BUDGET)`
        // so the platform schedules a 60 Hz wake via
        // `winit::ControlFlow::WaitUntil`.
        //
        // Per ARCH §12.4 + Decision 5 (`Runtime::advance_animations`
        // name pinned at `docs/build/phase3/INDEX.md:379-406`).
        let now = openapp_platform::clock::now();
        let mut last = self.last_animation_tick.unwrap_or(now);
        // Apply any pending occlusion baseline shifts: for each
        // runtime that just exited occlusion, advance the baseline
        // forward by the occluded duration so animations resume at
        // the same `t` value, not at wall-clock-elapsed-during-sleep.
        for runtime in self.runtimes.values() {
            if let Some(shift) = runtime.take_occlusion_baseline_shift() {
                last = last.checked_add(shift).unwrap_or(last);
            }
        }
        let raw_delta = now.saturating_duration_since(last);
        // Clamp the delta to FRAME_BUDGET * 4 = ~67ms so a long idle
        // never produces a hostile-large animation step. Per Pitfall
        // 6 + Pitfall 4 (catch-up storm). Animations advance up to
        // ~4 frames worth on a delayed wake; further idle time is
        // dropped on the floor (next tick continues from "now").
        let delta = raw_delta.min(FRAME_BUDGET * 4);
        self.last_animation_tick = Some(now);

        // (A) Animation fold — `any_animating` becomes a deadline
        // CANDIDATE, not a return. TIMER-3: the pre-TIMER early-return
        // (`if any_animating { return At(now + FRAME_BUDGET); }`) is
        // replaced by an accumulator both the animation arm and the NEW
        // timer arm feed; the wake decision is made ONCE at the bottom.
        let animating = self.advance_all_window_animations(delta);
        let any_animating = !animating.is_empty();
        // `earliest` is the running min of all candidate deadlines.
        // The animation candidate is `now + FRAME_BUDGET` (~16.667ms) iff
        // any animation is active — the SAME deadline the old early-return
        // produced, now folded instead of returned.
        let mut earliest: Option<(Instant, WakeSource)> = if any_animating {
            Some((now + FRAME_BUDGET, WakeSource::Animation))
        } else {
            None
        };

        // (B) Timer fold (NEW) — AFTER advance_animations, the SAME
        // `values_mut()` loop pass. For each runtime, `advance_intervals`
        // (TIMER-2) fires any due intervals at `now` (re-anchoring
        // `next_fire = now + period`, NEVER a catch-up loop — J3) and
        // returns `(fired, earliest_deadline)`. OR-fold `fired`; min-fold
        // the deadline. The fire decision and the min-with-FRAME_BUDGET
        // wake-schedule are SEPARATE (J1): an earlier animation wake
        // resamples `now` on the next frame and may DECLINE to fire.
        // w5-78: which window each fire / deadline belongs to — the waking
        // windows the `wake::next` records are emitted for.
        let mut fired_windows = Vec::new();
        let mut deadline_windows: Vec<(Instant, WindowId)> = Vec::new();
        self.each_window_mut(|id, runtime| {
            let (fired, deadline) = runtime.advance_intervals(now);
            if fired {
                fired_windows.push(id);
            }
            if let Some(d) = deadline {
                deadline_windows.push((d, id));
                earliest = Some(match earliest {
                    // A strictly-sooner timer deadline wins AND carries the Timer
                    // source; ties keep the existing (animation) source.
                    Some((cur, src)) => {
                        if d < cur {
                            (d, WakeSource::Timer)
                        } else {
                            (cur, src)
                        }
                    }
                    None => (d, WakeSource::Timer),
                });
            }
        });
        let any_fired = !fired_windows.is_empty();

        // SA39 (structural fix for the Class E "click increments signal
        // but display stays at old value" defect): if any signal has a
        // pending write that hasn't been flushed-and-painted, ask the
        // platform to schedule the next vsync so `App::draw` runs and
        // the display catches up.
        //
        // Without this, signal writes that happen inside event handlers
        // (e.g. `Button::on_click` calling `count.update(...)`) sit in
        // the dirty queue, and the platform's `OpenAppHandler` only
        // redraws on `RedrawRequested` events. The result was: signal
        // updates correctly, but the user sees no visual change.
        //
        // `SignalRuntime::has_pending` is cheap (a single
        // `borrow().is_empty()` check on the dirty queue + a short
        // `iter().any()` over computations); calling it once per
        // event-loop quiescence is well within the per-frame budget.
        //
        // **Phase 4.2 — one-state wake (ARCH §12.2).** This is the SOLE
        // wake condition. Every repaint trigger — signal writes
        // (`Signal::set`) AND __runtime-internal pseudo-state transitions
        // (routed through `Runtime::mark_paint_dirty` →
        // `SignalRuntime::mark_pending_paint`) — registers on the
        // framework's OWN pending-work channel that `has_pending()`
        // reads. The P4.2.0/0b `needs_redraw` band-aid + the legacy
        // per-window `repaint_request` closure that fed it were deleted
        // in P4.2.4 once every Cell-state trigger migrated to this
        // channel. See `docs/architectural_debt.md` Entry 1.
        // Async-audit-fix 2026-06-10 (deficiency A2 wiring,
        // docs/openapp-async-deficiency.md): queued openapp-async
        // main-thread work is the second OR-arm of the one-state wake.
        // A worker-thread `main_thread_post` (or a `spawn_local` drive
        // tick — they ride the same queue) pings the parked event loop
        // via the waker installed through `install_async_spawner`
        // (`openapp_platform::wake_event_loop`); the woken loop lands
        // here, observes the pending work, and schedules the next vsync
        // so `Runtime::tick`'s top-of-frame
        // `try_drain_main_thread_queue()` runs it. The probe is one
        // atomic load — same per-quiescence cost class as
        // `SignalRuntime::has_pending`, and `false` whenever no
        // `install_spawner*` variant has run.
        // phase5.0-a11y A2 — third OR-arm: an inbound AccessKit
        // `ActionRequest` enqueued on an otherwise-idle window (a
        // VoiceOver "press" routed through
        // `ForwardingActionHandler::do_action` →
        // `ActionRequestRouter::at_thread_send`) must also wake the loop,
        // so the next frame's `Runtime::tick` step-1a drain dispatches
        // it. `std::sync::mpsc::Receiver` has no non-consuming poll, so
        // each router tracks its pending count in an `AtomicUsize`; the
        // fold reads it via `Runtime::has_pending_ax_actions` (one atomic
        // load per window behind the `adapter_handle` `Option`). On
        // The forwarding handler pings the event-loop proxy after enqueue on
        // both macOS and Linux: a native accessibility callback can arrive while
        // winit is parked, including a callback running on the same OS thread.
        // This predicate requests the frame that drains that queued action.
        // (C) Race-12.4 `any_fired` short-circuit — the MAJOR-DEFECT fix.
        // A just-fired timer routes through `Soon` UNCONDITIONALLY,
        // independent of whether its action wrote a Signal — so it rides
        // the platform's synchronous `request_redraw` fan-out (which fires
        // ONLY for `matches!(wake, Soon)`). Without this arm, a timer
        // action that mutates PAINTABLE state without writing a Signal
        // (canonical: `move || animated.animate_to(v)`) would leave
        // `has_pending()` false, the deadline arm would return
        // `At(now + period)` → `WaitUntil` (NOT paired with the redraw
        // fan-out), and the just-started animation would freeze until the
        // next fire seconds later — the ARCH §12.4 stall. Cost: one extra
        // `Soon` frame per fire (NOT a 60Hz spin). See
        // `docs/architectural_debt.md` Entry 1 (the doc note is TIMER-5).
        // It short-circuits FIRST: a fired timer outranks every other arm.
        if any_fired {
            // §15.3 wake::next — a fired interval routes through Soon.
            self.emit_wake_for(&fired_windows, "timer", Some(0));
            return NextWake::Soon;
        }
        // (D) Deadline arm — the accumulated `earliest` (animation candidate
        // `now + FRAME_BUDGET` and/or the soonest armed timer deadline). It
        // takes precedence over the `has_pending()` one-state Soon below,
        // PRESERVING the pre-TIMER ordering: at HEAD the animation
        // early-return fired BEFORE the `has_pending()` check, so an active
        // animation (whose per-frame tick itself writes its value Signal,
        // leaving `has_pending()` true) returned `At(now + FRAME_BUDGET)`,
        // not `Soon`. TIMER-0 arm 3 pins exactly that. An OVERDUE deadline
        // (`t <= now`, a defensive case: `advance_intervals` re-anchors a
        // fired timer to the future and short-circuits occluded/power timers
        // to `None`, so a live overdue candidate is not normally produced)
        // collapses to `Soon`, NEVER `At(now)` (a 0ns `WaitUntil` busy-spin).
        // With NO deadline candidate (`None`) the wake falls through to the
        // existing one-state Soon (signal-dirty / queued-async-main-thread /
        // pending-AX-action) and finally `Idle`.
        //
        // **Typing-perf #1 — owed-paint outranks a future deadline (the
        // precedence-inversion fix).** At HEAD the `Some(t) => At(t)` arm
        // returned the future deadline UNCONDITIONALLY, ignoring whether a
        // frame was genuinely owed RIGHT NOW. A FOCUSED `TextField` keeps the
        // 500 ms caret-blink interval permanently armed, so a keystroke's
        // `earliest` is always `Some(blink_deadline)` and its owed frame —
        // the `version` Signal write + `damage_caret` / `caret_needs_redraw`
        // the edit path correctly sets — was deferred to the NEXT blink tick:
        // typed characters appeared in ~2/sec clumps ("sticky typing"). The
        // owed-paint check lived ONLY in the unreachable `None` arm. We hoist a
        // genuinely-owed NON-ANIMATION paint predicate so the `Some(t)` arm can
        // let it outrank the future deadline (return `Soon` → the platform's
        // synchronous `request_redraw` fan-out, which fires ONLY for `Soon`).
        //
        // **Animation carve-out (BINDING — do NOT regress).** The `Some(t)`
        // arm INTENTIONALLY frame-paces active animations: an active animation
        // writes its value Signal every tick (so `has_pending()` is true) yet
        // must keep returning `At(now + FRAME_BUDGET)`, NOT `Soon` (TIMER-0
        // arm 3 / TIMER-3 arm 1a pin this).
        //
        // **Quiescent-deadline carve-out (BINDING — do NOT regress).** The
        // deadline-arm TIMER witnesses construct an UNDRAWN app
        // (`WidgetApp::new` + an armed interval, NO `tick`) and assert `At`,
        // NOT `Soon`. An undrawn app's root carries a stale `layout_dirty`
        // (`arena.has_dirty_widgets()` true), so the predicate must NOT read
        // that bit — else every quiescent deadline witness flips to `Soon`.
        //
        // So the owed-paint predicate (a) reads only channels set by a GENUINE
        // this-cycle edit/reactive event: the per-window owner-attributed
        // `owner_has_pending_paint` (pseudo-state HOVER/PRESS/FOCUS +
        // model-mutation) and `owner_has_pending_widget_dirty` (a signal
        // WRITTEN this cycle: this window's bucket of the pending queue, not
        // the persistent arena bit), plus the window-scoped `owes_caret_repaint`
        // (the keystroke's `damage_caret` / caret-move / IME re-anchor) — and
        // deliberately EXCLUDES both `has_active_animations` and the stale
        // `arena.has_dirty_widgets()` mount bit; AND (b) is vetoed when ANY
        // window is actively animating (`any_animating`, the occlusion/power-
        // respecting accumulator). When a window IS animating, the deadline
        // stays `At(t)`: the animation repaints at frame budget (~16ms) and
        // carries the edit with it, so the keystroke is not starved. When
        // NOTHING is animating, a real keystroke/edit/pseudo-state owed paint
        // wins `Soon` immediately.
        // Pointer queries can consume reactive work without starting a frame.
        // Run after producers, before the effect-only fallback and wake choice.
        // The DevTools window's reconciliation is inspector work, like its
        // frame: recorded, it would advance the ring the window displays and
        // repaint it, which re-resolves the pointer, without end.
        self.each_window_mut(|_id, runtime| {
            #[cfg(feature = "devtools-bridge")]
            let _devtools_guard = crate::runtime::window_is_devtools(_id)
                .then(openapp_trace::DevToolsScopeGuard::new);
            runtime.reconcile_pointer();
        });

        // A signal with only effect/derived subscribers needs a flush but
        // contributes no widget paint subscription. In particular, DidWake
        // can strand the power effect while its runtime's timers are paused:
        // Soon -> no eligible window -> no tick -> no flush, indefinitely.
        // When no window already serves the work, schedule ONE normal frame.
        // Keep the flush in Runtime::tick so per-window paint attribution and
        // reactive rebuilds retain their usual ordering. Orphan writes still
        // cost no frame, and an already-owed frame needs no extra recipient.
        if SignalRuntime::has_pending()
            && !self
                .runtimes
                .keys()
                .any(|window| self.window_needs_redraw(*window))
        {
            SignalRuntime::drain_orphan_signals();
            if SignalRuntime::has_pending() {
                if let Some(window) = self.runtimes.keys().min_by_key(|id| id.raw().get()) {
                    SignalRuntime::mark_pending_paint_for(window.raw().get());
                }
            }
        }

        // w5-78: the windows that owe a frame — the waking windows of a
        // "signal" wake.
        let owed_windows: Vec<WindowId> = self
            .runtimes
            .iter()
            .filter(|(id, rt)| {
                if rt.is_occluded() {
                    return false;
                }
                let owner = id.raw().get();
                SignalRuntime::owner_has_pending_paint(owner)
                    || SignalRuntime::owner_has_pending_widget_dirty(owner)
                    || rt.owes_caret_repaint()
            })
            .map(|(id, _)| *id)
            .collect();
        let owed_paint = !any_animating && !owed_windows.is_empty();
        // The windows a deadline wake at `t` is for: the animating windows for
        // an animation deadline, the windows whose timer / overlay deadline is
        // `t` for a timer one.
        let deadline_wakers = |t: Instant, src: WakeSource| -> Vec<WindowId> {
            match src {
                WakeSource::Animation => animating.clone(),
                WakeSource::Timer => deadline_windows
                    .iter()
                    .filter(|(d, _)| *d == t)
                    .map(|(_, id)| *id)
                    .collect(),
            }
        };
        match earliest {
            Some((t, src)) if t <= now => {
                // Overdue deadline collapses to Soon. Source is exact (threaded).
                self.emit_wake_for(&deadline_wakers(t, src), src.reason(), Some(0));
                NextWake::Soon
            }
            // Typing-perf #1: a genuinely-owed non-animation paint (a
            // keystroke/edit/pseudo-state frame) OUTRANKS the future armed
            // deadline (the permanently-armed caret blink). Only when no such
            // paint is owed do we defer to the deadline `At(t)` — the
            // pure-blink idle case + the animation carve-out (vetoed inside
            // `owed_paint` via `any_animating`).
            Some((t, src)) => {
                if owed_paint {
                    // Owed paint rides the signal/paint-dirty channel.
                    self.emit_wake_for(&owed_windows, "signal", Some(0));
                    NextWake::Soon
                } else {
                    let delay = t.saturating_duration_since(now).as_millis() as u64;
                    self.emit_wake_for(&deadline_wakers(t, src), src.reason(), Some(delay));
                    NextWake::At(t)
                }
            }
            None => {
                // **Bug #2 — drain orphaned dirty signals before deciding to
                // spin.** `has_pending()` can be true for a write that owes NO
                // repaint and has NO reactive consumer: a SUBSCRIBERLESS signal
                // (canonically the per-window IME facade's idempotent
                // `Idle → Idle` publish on `FocusLost`). Its `dirty_signals`
                // entry is drained only inside a paint's `flush()`, and a paint
                // is owed only when a widget is dirty — which a subscriberless
                // signal never makes true. So it would return `Soon` →
                // `ControlFlow::Poll` forever without ever draining (the
                // ~90%-idle-CPU busy-spin `examples/counter` exhibits).
                // `drain_orphan_signals()` removes ONLY those zero-subscriber
                // entries (no computations run, no side effects — see its doc):
                // a widget-subscribed or reactive/derived-subscribed dirty
                // signal is LEFT in the queue, so `has_pending()` stays true and
                // the normal `Soon → paint → flush` path services it unchanged;
                // only the genuine orphan is removed, so a settled app parks at
                // `Idle`. This arm is the pure idle/signal decision
                // (`earliest == None` ⇒ no animation, no armed timer), so it
                // cannot perturb the `Some(_)` carve-outs. Pinned by
                // `openapp-widgets/tests/behav_idle_wake_no_spin_on_subscriberless_signal.rs`
                // (spin dies) + `behav_orphan_drain_preserves_real_repaints.rs`
                // (real repaints survive) + `seam_about_to_wait_nextwake_matrix.rs`.
                if SignalRuntime::has_pending() {
                    SignalRuntime::drain_orphan_signals();
                }
                // Classify the one-state Soon by which channel woke us. A
                // written-this-cycle signal (or the trace-ring paint-dirty wake)
                // is `signal`; queued async main-thread work / a pending
                // AccessKit action is `event`. Written as a nested fall-through
                // rather than a hoisted `let has_pending` so the canonical
                // `SignalRuntime::has_pending()` keystone stays INLINE in the
                // OR-fold — the T4 one-state-wake audit
                // (`tests/ap15_repaint_trigger_production_path_audit.rs`) pins
                // `... || SignalRuntime::has_pending() || ...` literally. Short-
                // circuit still evaluates the (pure) query at most once, so this
                // preserves the no-double-read intent.
                // An ATTRIBUTED owed repaint with no signal behind it — a
                // partial-repaint request (`MountedNode::damage_rect`) from a
                // timer or an async completion, resolved into the window's
                // paint-need by the drain above — owes a frame too, exactly as
                // the deadline arm already treats it. Without this arm the
                // loop parked `Idle` and the requested region stayed stale on
                // screen until an unrelated repaint. `owed_windows` excludes
                // occluded windows, so an owed repaint that cannot be served
                // never answers `Soon` forever.
                if devtools_ring_wake.is_some() || SignalRuntime::has_pending() || owed_paint {
                    // The DevTools window (a ring wake) and the windows the
                    // pending write owes a frame; an unowned write is the app's.
                    let mut wakers: Vec<WindowId> = devtools_ring_wake.into_iter().collect();
                    if SignalRuntime::has_pending() || owed_paint {
                        wakers.extend(owed_windows.iter().copied());
                        if owed_windows.is_empty() {
                            wakers.extend(self.app_owner_window());
                        }
                    }
                    self.emit_wake_for(&wakers, "signal", Some(0));
                    NextWake::Soon
                } else if openapp_async::has_queued_main_thread_work()
                    || self.runtimes.values().any(|rt| rt.has_pending_ax_actions())
                    // smoke-round-7 — an armed scroll-settle countdown must
                    // keep frames flowing until it fires the ONE
                    // focused-element re-read; without this term an idle app
                    // parks after the last scroll frame and the AT cursor
                    // never re-anchors.
                    || self.runtimes.values().any(|rt| rt.has_pending_ax_scroll_settle())
                    // Lazy-publish activation (paged-keystroke perf, phase 2)
                    // — an AT client that just activated sits on a bare
                    // placeholder until the next frame forwards a full tree
                    // (`AdapterDemand::FullTree`); this arm turns the
                    // activation handler's no-op main-thread ping into that
                    // frame (the ping alone dirties nothing, and the
                    // frameless drain above would swallow it).
                    || self.runtimes.values().any(|rt| rt.has_pending_ax_activation())
                {
                    // The windows with a pending AccessKit action / settle /
                    // activation; queued async main-thread work is the app's.
                    let mut wakers: Vec<WindowId> = self
                        .runtimes
                        .iter()
                        .filter(|(_, rt)| {
                            rt.has_pending_ax_actions()
                                || rt.has_pending_ax_scroll_settle()
                                || rt.has_pending_ax_activation()
                        })
                        .map(|(id, _)| *id)
                        .collect();
                    if wakers.is_empty() {
                        wakers.extend(self.app_owner_window());
                    }
                    self.emit_wake_for(&wakers, "event", Some(0));
                    NextWake::Soon
                } else {
                    // Idle: no window armed a wake, so no `wake::next` is
                    // emitted (w5-78 — a wake record always has a window
                    // origin; an idle decision has no subject).
                    NextWake::Idle
                }
            }
        }
    }

    /// **Flameflood fix — window-scope the `NextWake::Soon` redraw fan-out.**
    ///
    /// On a `Soon` wake the platform asks each owned window whether it owes
    /// a frame and redraws ONLY those that do. A window owes a frame iff:
    ///
    /// 1. THIS window's OWN attributed `pending_paint` is set
    ///    (`SignalRuntime::owner_has_pending_paint(window.raw().get())`) — the
    ///    pseudo-state HOVER/PRESS/FOCUS + model-mutation channel that
    ///    `Runtime::mark_paint_dirty` feeds. The runtime attributes
    ///    that mark per-window: a transition in window X inserts X's owner
    ///    token into `PENDING_PAINT_OWNERS`, so this arm wakes window X ALONE
    ///    rather than force-waking every window through the old un-attributed
    ///    global flag. The conservative GLOBAL-broadcast fallback (a bare
    ///    `mark_pending_paint` fired outside any layout/paint/dispatch scope —
    ///    a timer/async callback) still wakes EVERY window, so no genuinely-
    ///    unattributable owed paint is silently dropped (the old BINDING
    ///    SAFETY CONSTRAINT A is preserved for that residual case, now ONLY
    ///    for it instead of for every mark); OR
    /// 2. THIS window's OWN runtime reports `needs_redraw()` — its arena has
    ///    a `paint_dirty`/`layout_dirty` widget (its own reactive
    ///    `Signal::set` propagated here) OR it has an active animation/
    ///    overlay tick (BINDING SAFETY CONSTRAINT B: the
    ///    animation race the all-windows fan-out originally guarded).
    ///
    /// Both arms now key on the per-window owner token, so they are symmetric
    /// and collision-immune.
    ///
    /// **Why this stops the cross-window flood at the SOURCE** (band-aid-
    /// immune): a DevTools-only `flame_mode.set(mode)` is a scope-local
    /// Signal whose subscribers live in the DevTools window's arena ONLY.
    /// The cross-window peek below
    /// (`apply_pending_signal_dirty` →
    /// `propagate_signal_write_to_widget_dirty`) flips dirty bits ONLY in
    /// the DevTools arena, so MAIN's `runtime.needs_redraw()` reads `false`;
    /// and because a DevTools pseudo-state/model paint now attributes its
    /// `pending_paint` to the DevTools window (Option A), arm(1) for MAIN
    /// reads `false` too — MAIN is never woken, never ticks, and never emits
    /// its spurious unguarded frame into the shared ring. The DevTools
    /// window's own arena/owner IS dirty, so it is still woken (no
    /// over-correction). This closes the leak at the WAKE source, not by
    /// filtering records downstream.
    ///
    /// Mirrors the cross-window peek `WidgetApp::draw` does before the
    /// per-window tick: it peek-applies pending signal-dirty on EVERY
    /// runtime so each arena's bits reflect any just-written signal before
    /// this predicate reads them. The peek is idempotent (it does not clear
    /// the thread-local queue — the next `draw`'s drain does), so repeatedly
    /// asking `window_needs_redraw` across windows on one `Soon` wake is
    /// safe and consistent.
    fn window_needs_redraw(&self, window: WindowId) -> bool {
        if self.runtimes.get(&window).is_some_and(Runtime::is_occluded) {
            return false;
        }
        // (1) **P4.7c Option A — THIS window's OWN attributed pending_paint.**
        // The pseudo-state HOVER/PRESS/FOCUS + model-mutation one-state
        // channel (`Runtime::mark_paint_dirty`) now attributes its owed paint
        // to the window it fired in (`mark_pending_paint_for` /
        // `mark_pending_paint` under the dispatch/layout/paint owner scope),
        // so this arm wakes only the owing window — NOT every window via an
        // un-attributed global flag (the cross-window spurious wake the
        // flameflood bug exhibited). `owner_has_pending_paint` ALSO returns
        // true while the conservative GLOBAL-broadcast fallback bit is set
        // (a genuinely-unattributable bare `mark_pending_paint` from a
        // timer/async callback outside any scope), so no owed paint is ever
        // silently dropped — that residual all-windows wake is exactly the
        // old BINDING SAFETY CONSTRAINT A, now confined to the unattributable
        // case. `about_to_wait`'s `has_pending()` NextWake gate stays on the
        // GLOBAL flag (unchanged), so `Soon` still schedules while any window
        // owes a paint.
        if SignalRuntime::owner_has_pending_paint(window.raw().get()) {
            return true;
        }
        let Some(runtime) = self.runtimes.get(&window) else {
            return false;
        };
        // Card `w5-89` — a locale switch flipped this window's resolved
        // direction: the next frame (`App::draw`) pushes it into the runtime.
        if self.resolve_direction(window) != runtime.direction() {
            return true;
        }
        // (2) This window owes a frame from its OWN reactive state iff its
        // bucket of the pending widget-dirty queue (or the unattributed one)
        // holds an entry (w5-140: each entry carries the owner of the
        // subscriber it marks, so a write to another window's signal lands in
        // THAT window's bucket, even when the two windows share a colliding
        // `WidgetId`), OR this window's arena already carries a
        // dirty bit (set by its own dispatch/tick), OR it is animating
        // (BINDING SAFETY CONSTRAINT B — the ARCH §12.4 animation race).
        //
        // We do NOT peek-apply the global pending queue onto every arena
        // here: `WidgetId`s collide across per-window arenas, so applying a
        // DevTools-window signal write to the inspected MAIN arena would
        // spuriously mark MAIN's colliding widget. The owner-keyed bucket
        // query sidesteps the collision at the source.
        let owner = window.raw().get();
        SignalRuntime::owner_has_pending_widget_dirty(owner)
            || runtime.needs_redraw()
            // Accessibility can request a tree or action while the visual tree
            // is idle. The wake predicate and this per-window gate must agree.
            || runtime.has_pending_ax_activation()
            || runtime.has_pending_ax_actions()
    }

    /// Advance every per-window runtime's in-flight animations by an
    /// EXPLICIT `delta` — the deterministic-step counterpart to the
    /// wall-clock animation arm of [`Self::about_to_wait`].
    ///
    /// `about_to_wait` samples `Instant::now()` and feeds the (clamped)
    /// wall-clock delta to the SAME per-window `advance_animations` loop
    /// this method runs (factored into
    /// [`Self::advance_all_window_animations`]). In a fast headless loop
    /// that wall-clock delta is ~0, so an `Animated<f32>`-backed widget
    /// (e.g. `CrossFade`) never progresses between bare `tick`s. This hook
    /// — driven by `HeadlessHarness::advance(delta)` — instead applies the
    /// caller's explicit `delta`, so a test can land an animation at a
    /// deterministic fraction of its duration.
    ///
    /// The harness has already moved the frame clock
    /// (`openapp_platform::clock::now()`) forward by `delta` when it calls
    /// this, so the tracks are re-baselined to that instant: the `tick`
    /// that follows runs `about_to_wait` with a zero delta and advances
    /// nothing a second time. The production path never calls this hook,
    /// so `about_to_wait`'s own clock-delta arm is unchanged there.
    #[cfg(any(test, feature = "__test-support"))]
    fn advance_animations(&mut self, delta: std::time::Duration) {
        let _ = self.advance_all_window_animations(delta);
        self.last_animation_tick = Some(openapp_platform::clock::now());
    }

    #[cfg(any(test, feature = "__test-support"))]
    fn advance_intervals(&mut self, now: Instant) {
        // Drive every per-window interval registry to the synthetic `now` the
        // harness accumulated — the SAME fold `about_to_wait` runs at
        // `Instant::now()`, here time-injected so the focus-gated caret blink
        // (a 500 ms interval) fires deterministically under `advance(delta)`.
        for runtime in self.runtimes.values() {
            let _ = runtime.advance_intervals_at(now);
        }
    }

    // The bounds snapshot this delegates to is itself `__test-support`-gated, and
    // the sole consumer (`HeadlessHarness`) only exists under `__test-support`, so
    // the override tracks that gate; off it, the `App::widget_bounds` default
    // (`None`) applies.
    #[cfg(any(test, feature = "__test-support"))]
    fn widget_bounds(
        &self,
        window: WindowId,
        widget_id: openapp_geo::WidgetId,
    ) -> Option<Option<Rect>> {
        // A `WidgetApp` IMPLEMENTS the probe (D7): the outer `Some` is
        // unconditional; the inner `Option` carries the laid-out answer (`None`
        // when the window has no runtime or the widget is not laid out).
        Some(self.runtime(window).and_then(|r| {
            r.bounds_snapshot_for_test()
                .into_iter()
                .find(|(id, _)| *id == widget_id)
                .map(|(_, rect)| r.map_content_rect_to_window(widget_id, rect))
        }))
    }

    #[cfg(any(test, feature = "__test-support"))]
    fn focused_widget(&self, window: WindowId) -> Option<openapp_geo::WidgetId> {
        self.runtime(window)?
            .focus()
            .focused()
            .map(|handle| handle.id())
    }

    /// CARD A9 / G87 — delegates to the per-window runtime's deduped resolved
    /// cursor cell ([`Runtime::last_resolved_cursor`]). Returns
    /// [`openapp_geo::CursorIcon::Default`] when the window has no runtime (a
    /// pre-`window_created` query). Test-support gated like
    /// [`Self::focused_widget`].
    #[cfg(any(test, feature = "__test-support"))]
    fn last_resolved_cursor(&self, window: WindowId) -> openapp_geo::CursorIcon {
        self.runtime(window)
            .map(|r| r.last_resolved_cursor())
            .unwrap_or(openapp_geo::CursorIcon::Default)
    }

    /// Delegates to the per-window runtime's popup-stack depth — the robust
    /// "a popup/overlay is open" signal `HeadlessHarness::open_popup_count`
    /// surfaces. Reflects the arena's currently-mounted popup subtrees
    /// (MenuButton dropdowns, picker popovers, the command palette, self-managed
    /// picker popups). Returns `0` when the window has no runtime (e.g. a
    /// pre-`window_created` query). Test-support gated like `focused_widget`;
    /// the underlying `Runtime::popup_stack_depth` is always compiled.
    #[cfg(any(test, feature = "__test-support"))]
    fn open_popup_count(&self, window: WindowId) -> usize {
        self.runtime(window)
            .map(|r| r.popup_stack_depth())
            .unwrap_or(0)
    }

    /// Delegates to the per-window runtime's popup-stack id enumeration — the
    /// naming companion to [`Self::open_popup_count`]
    /// (`HeadlessHarness::mounted_popup_ids`). Topmost LAST.
    #[cfg(any(test, feature = "__test-support"))]
    fn mounted_popup_ids(&self, window: WindowId) -> Option<Vec<openapp_geo::WidgetId>> {
        // A `WidgetApp` IMPLEMENTS the probe (D7) — outer `Some` unconditional;
        // the inner `Vec` is empty when the window has no runtime.
        Some(
            self.runtime(window)
                .map(|r| r.mounted_popup_ids())
                .unwrap_or_default(),
        )
    }

    /// Delegates to the per-window runtime's AX-hit walk
    /// ([`Runtime::ax_hits`]) — the label/role lookup seam
    /// `HeadlessHarness::find_by_label` reads. Empty when the window has no
    /// runtime (e.g. a pre-`window_created` query). Test-support gated like
    /// [`Self::focused_widget`]; the underlying walk is a pure arena read
    /// over always-compiled state.
    #[cfg(any(test, feature = "__test-support"))]
    fn ax_hits(&self, window: WindowId) -> Option<Vec<openapp_platform::AxHit>> {
        // A `WidgetApp` IMPLEMENTS the probe (D7) — outer `Some` unconditional.
        Some(
            self.runtime(window)
                .map(|r| r.ax_hits())
                .unwrap_or_default(),
        )
    }

    /// Delegates to the per-window runtime's hit-test walk
    /// ([`Runtime::hit_chain`]), the transparency seam
    /// `HeadlessHarness::hit_chain` reads. Empty when the window has no runtime
    /// (a pre-`window_created` query). Gated like [`Runtime::descendants`]: the
    /// only consumer is the headless harness.
    #[cfg(any(test, feature = "__test-support"))]
    fn hit_chain(
        &self,
        window: WindowId,
        pos: openapp_geo::Point,
    ) -> Option<Vec<openapp_platform::HitEntry>> {
        // A `WidgetApp` IMPLEMENTS the probe (D7) — outer `Some` unconditional.
        Some(
            self.runtime(window)
                .map(|r| r.hit_chain(pos))
                .unwrap_or_default(),
        )
    }

    /// Delegates to the per-window runtime's focus-ring snapshot
    /// ([`Runtime::tab_order`]), the seam `HeadlessHarness::tab_order` reads.
    #[cfg(any(test, feature = "__test-support"))]
    fn tab_order(&self, window: WindowId) -> Option<Vec<openapp_geo::WidgetId>> {
        // A `WidgetApp` IMPLEMENTS the probe (D7) — outer `Some` unconditional.
        Some(
            self.runtime(window)
                .map(|r| r.tab_order())
                .unwrap_or_default(),
        )
    }

    /// Delegates to the per-window runtime's ancestor walk
    /// ([`Runtime::focus_path`]), the seam `HeadlessHarness::focus_path` reads.
    #[cfg(any(test, feature = "__test-support"))]
    fn focus_path(
        &self,
        window: WindowId,
        id: openapp_geo::WidgetId,
    ) -> Option<Vec<openapp_geo::WidgetId>> {
        // A `WidgetApp` IMPLEMENTS the probe (D7) — outer `Some` unconditional.
        Some(
            self.runtime(window)
                .map(|r| r.focus_path(id))
                .unwrap_or_default(),
        )
    }

    /// Enqueues the equivalent inbound AccessKit `ActionRequest` on the
    /// per-window action router ([`Runtime::ax_enqueue_action`]), so the next
    /// `Runtime::tick` step-1a drain routes the screen-reader action through
    /// the production inbound path. Returns `false` (no route) when the window
    /// has no runtime or the target does not resolve. The seam
    /// `HeadlessHarness::{ax_press,ax_set_value,ax_focus}` drive. The router
    /// itself is production code compiled in every feature world; only this
    /// hook is test-support gated.
    #[cfg(any(test, feature = "__test-support"))]
    fn ax_perform(
        &mut self,
        window: WindowId,
        target: openapp_platform::AxTarget,
        action: openapp_platform::AxGesture,
    ) -> bool {
        self.runtime_mut(window)
            .map(|r| r.ax_enqueue_action(target, action))
            .unwrap_or(false)
    }

    fn configure_window(&self, window: WindowId, config: &mut WindowConfig) {
        if let Some(id) = openapp_platform_services::app_identity::current() {
            // The app owns the identity (one id for both stores); a window config
            // that names another one is corrected, never a reason to abort.
            if let Some(window_id) = &config.app_id
                && window_id.as_str() != id.as_ref()
            {
                log::warn!(
                    "window {window:?} declared app id {window_id:?}; the application identity {id:?} owns both stores and wins"
                );
            }
            config.app_id = Some(id.to_string());
        }
        // RESTORE is automatic: a remembered window of an app
        // with an id opens at the frame saved under its key, with no app code.
        if config.remember_frame {
            *config = self.restored_window_config(window, std::mem::take(config));
        }
    }

    fn create_window(&mut self, config: WindowConfig) -> WindowId {
        let _ = config; // Config is consumed by the platform layer when it
                        // materializes the OS window; the orchestrator
                        // only allocates the id + per-window runtime.
        let id = self.allocate_window_id();
        let mut runtime = Runtime::new(id);
        self.install_find_bar(&mut runtime);
        if let Some(factory) = self.menu_bar_factory() {
            runtime.set_menu_bar_factory(factory);
        }
        self.runtimes.insert(id, runtime);
        id
    }

    fn on_window_close(&mut self, window: WindowId) -> bool {
        if self.last_drag_window == Some(window)
            || self
                .drag_source_owner
                .is_some_and(|(owner, _)| owner == window)
        {
            self.cancel_forwarded_drag();
        }
        // Every close path (the user's, the app's own, a committed quit) writes
        // the persisted signals' changes still inside their debounce, before the
        // window's timers go away with its runtime.
        crate::reactive::flush_pending_persists();
        #[cfg(debug_assertions)]
        crate::a11y_audit::debug_forget_window(window);
        // **Phase 6.1 B3 (p61-10) — SAVE arm.**
        //
        // When window-geometry persistence is enabled, persist this window's
        // LIVE frame to `Preferences` BEFORE the per-window runtime is dropped
        // below — the window still exists, so the frame is readable. Read the
        // live frame off the handle stashed in `window_created`
        // (`outer_position()` + `size()`, card p61-09); when `outer_position()`
        // is `Some` (a live / reportable window), encode the 16-byte frame
        // record and write it through the services-layer
        // `openapp_platform_services::Preferences::set_bytes` (atomic flush via
        // C3's `write_file`). When the handle is stale / the origin is
        // unreportable (`outer_position()` is `None`) we SKIP the write rather
        // than persist a bogus origin. Then drop the stashed handle alongside
        // the runtime. Gated on the hook, so a non-persisting app does no IO.
        // api-frame-key: the window saves under the key recorded at
        // `window_created` — `None` for an opted-out window and for a secondary
        // window without `WindowConfig::frame_key`. A window this hook never saw
        // created is keyed as if unconfigured (the primary's `main`, else none).
        let key = self
            .frame_keys
            .remove(&window)
            .unwrap_or_else(|| Self::window_geometry_key(self.primary, window, None));
        if let (Some(app_id), Some(key)) = (self.app_id.clone(), key) {
            if let Some(handle) = self.window_handles.borrow().get(&window) {
                // Both ordinary and native committed quits use this close hook.
                Self::save_window_geometry(&app_id, &key, window, handle);
            }
        }
        self.window_handles.borrow_mut().remove(&window);

        // Default policy: actually close. Drop the per-window runtime; its
        // `Drop` impl scrubs this window owner's widget-subscription rows and
        // its owed paint in one owner-scoped pass (`SignalRuntime::forget_owner`,
        // A1-01 + w5-187) — there
        // is no per-widget "slotmap drop-handler" path (the arena has no
        // `Drop`), so the owner-scoped scrub in `Runtime::drop` is what retires
        // the dead window's `(owner, WidgetId)` rows.
        //
        // Note that `WindowId::MAIN` is treated like any other window:
        // closing the last window causes `OpenAppHandler` to exit the
        // event loop per ARCH §11.2 / P0.5's runtime contract.
        self.window_visibility.remove(&window);
        #[cfg(feature = "devtools-bridge")]
        crate::devtools_bridge::forget_window_publication(window);
        if let Some(closed) = self.runtimes.remove(&window) {
            // A timer or an animation made outside every window goes on in a
            // window that stays open.
            let next = self.runtimes.values().find(|rt| !rt.is_occluded());
            closed.rehome_outside_work(next.or_else(|| self.runtimes.values().next()));
            // Also drop any pending body for this window.
            self.pending_bodies.remove(&window);
        }
        // **A1-16 — reset the menu-focus routing target when its window
        // closes.** Drained predefined-role menu keystrokes (`about_to_wait`)
        // route to `menu_focused_window` — set on `FocusGained`, never reset.
        // A window that gained menu focus and then closed left this id
        // dangling at a removed runtime, so every edit-role menu action
        // (`Cut`/`Copy`/`Paste`/…) was silently dropped by the `get_mut` miss
        // until the next `FocusGained` re-pointed it. Fall back to the app's
        // own window (card `w6-06a`; `MAIN` unless built with `new_as` — the
        // window `OpenAppHandler` keeps alive until the app exits).
        if self.menu_focused_window == window {
            self.menu_focused_window = self.primary;
        }
        true
    }

    /// **Headless device-scale injection** (round-to-pixel snapping
    /// support). The production scale source is the live-window pull
    /// installed in [`Self::window_created`]; the headless harness has no
    /// live window, so it calls this hook (from
    /// `HeadlessHarness::with_scale_factor`) to pin `window`'s [`Runtime`]
    /// to a CONSTANT scale. The per-frame `MeasureCtx` scale factor /
    /// `PaintCtx.scale_factor` then carry the same `scale` the harness
    /// magnified its canvas by (the live scale reaches the
    /// custom-leaf measure path too), so scale-dependent layout and
    /// paint-time transforms (snapping) compute against the right grid.
    ///
    /// The pin sits ABOVE the pull-model provider: a later `window_created`
    /// (which installs the registry-backed `WindowHandle::scale_factor`
    /// forwarder, 1.0 for a window no registry knows) does not displace it.
    /// Before the pin existed the harness installed a plain provider and
    /// that forwarder replaced it, so a Retina witness read scale 1.0
    /// whenever the test had also created the window.
    /// No-op if `window` has no registered runtime.
    #[cfg(any(test, feature = "__test-support"))]
    fn set_headless_scale_factor(&mut self, window: WindowId, scale: f32) -> HeadlessAnswer<()> {
        if let Some(runtime) = self.runtimes.get_mut(&window) {
            runtime.set_headless_scale_factor(Some(scale));
        }
        HeadlessAnswer::Value(())
    }

    /// **G75** — install a demand-reporting AccessKit adapter on `window`'s
    /// runtime so the headless harness models the production AX phase.
    ///
    /// Builds a [`crate::test_support::MockAccessKitAdapter`] reporting the
    /// mapped [`crate::adapter_handle::AdapterDemand`] and installs it via the
    /// genuine [`Runtime::set_adapter_handle`] production seam, so the tick's
    /// publish step consults its demand and builds exactly what a live adapter
    /// in that phase would (nothing under `Inactive`). Re-installing replaces
    /// any prior modelling adapter for that window. The build count is read
    /// straight off the runtime by [`Self::headless_ax_publish_count`], so no
    /// reader-side handle is retained here.
    // w5-180: the door exists only where it is built — no discard arm; without
    // `__test-support` the App trait's default answers (a panic naming the fix, or
    // a typed no-facility answer the harness machinery skips).
    #[cfg(any(test, feature = "__test-support"))]
    fn set_headless_ax_demand(
        &mut self,
        window: WindowId,
        demand: openapp_platform::HeadlessAxDemand,
    ) -> HeadlessAnswer<()> {
        use crate::adapter_handle::AdapterDemand;
        // The demand classifies itself at home (api-h2 lane E2).
        let mapped = if !demand.builds_tree() {
            AdapterDemand::Inactive
        } else if demand.needs_full_tree() {
            AdapterDemand::FullTree
        } else {
            AdapterDemand::Incremental
        };
        let mock = crate::test_support::MockAccessKitAdapter::new();
        mock.set_demand(mapped);
        if let Some(runtime) = self.runtimes.get_mut(&window) {
            runtime.set_adapter_handle(mock.into_adapter_handle());
        }
        HeadlessAnswer::Value(())
    }

    /// **G75** — the cumulative number of frames whose publish gate BUILT an
    /// AccessKit tree on `window`'s runtime (the perf-cost observable). `0`
    /// while the modelled demand is `Inactive`; climbs one per built frame
    /// under `Incremental` / `FullTree`. Reads the runtime's build counter
    /// directly, so it registers a no-adapter runtime's wasted implicit
    /// builds too.
    // w5-180: the door exists only where it is built — no discard arm; without
    // `__test-support` the App trait's default answers (a panic naming the fix, or
    // a typed no-facility answer the harness machinery skips).
    #[cfg(any(test, feature = "__test-support"))]
    fn headless_ax_publish_count(&self, window: WindowId) -> usize {
        self.runtimes
            .get(&window)
            .map(|r| r.ax_publish_build_count_for_test() as usize)
            .unwrap_or(0)
    }

    /// **Headless system-theme injection.**
    ///
    /// Drive every window's runtime through the PRODUCTION
    /// [`Runtime::subscribe_theme`] cascade seam — the same one
    /// [`WidgetApp::appearance`] installs and a live NSAppearance KVO
    /// change re-fires — by re-subscribing each runtime to a constant signal of
    /// `theme`. The subscription's effect re-resolves the cascade root, flips
    /// the whole-window paint-dirty bit, and the next frame's
    /// [`Runtime::clear_color`] carries the new `theme.background` token. This
    /// is NOT a shortcut into `ComputedStyle`: the pixel changes only because
    /// the genuine subscribe_theme effect ran. Each fresh signal is minted
    /// inside the runtime's own `SignalScope` (`scope_run`) so it outlives the
    /// effect that reads it.
    #[cfg(any(test, feature = "__test-support"))]
    fn set_headless_system_theme(&mut self, theme: Theme) {
        for runtime in self.runtimes.values_mut() {
            let signal = runtime.scope_run(|| Signal::new(theme.clone()));
            runtime.subscribe_theme(signal.read_only());
        }
    }

    /// **Headless accessibility-preferences injection.**
    ///
    /// Install `prefs` as the process-global accessibility snapshot through the
    /// SAME `openapp_style::__install_backend` seam
    /// the constructors' `follow_system_accessibility` uses in production, so both
    /// the animation `reduce_motion` gate (`animation::current_reduce_motion`
    /// reads `AccessibilityPreferences::signal().peek()`) and the theme
    /// cascade's `adapted_for_accessibility` ingestion edge observe the flip
    /// within one frame. `__install_backend` pushes the value into the live
    /// signal (set_if_changed), so an already-subscribed runtime re-fires.
    // w5-180: the door exists only where it is built — no discard arm; without
    // `__test-support` the App trait's default answers (a panic naming the fix, or
    // a typed no-facility answer the harness machinery skips).
    #[cfg(any(test, feature = "__test-support"))]
    fn set_headless_accessibility_prefs(&mut self, prefs: openapp_style::AccessibilityPreferences) {
        install_fixed_accessibility_backend(prefs);
    }

    /// **Headless occlusion injection.** Forward to the matching
    /// window's [`Runtime::set_occluded`] — the exact production seam
    /// `WindowEvent::Occluded(bool)` reaches — so its animation +
    /// interval clocks freeze / resume on that axis.
    #[cfg(any(test, feature = "__test-support"))]
    fn set_headless_occluded(&mut self, window: WindowId, occluded: bool) {
        self.on_window_occluded(window, occluded);
    }

    /// **Headless power-pause injection.** Flip the matching window's
    /// [`Runtime`] power-pause flag (the independent second pause axis) via the
    /// [`Runtime::set_power_paused`] seam, whose downstream effect on
    /// `advance_animations` / `advance_intervals_at` is identical to a
    /// `PowerService` `WillSleep` / `DidWake` notification.
    // w5-180: the door exists only where it is built — no discard arm; without
    // `__test-support` the App trait's default answers (a panic naming the fix, or
    // a typed no-facility answer the harness machinery skips).
    #[cfg(any(test, feature = "__test-support"))]
    fn set_headless_power_paused(&mut self, window: WindowId, paused: bool) {
        if let Some(runtime) = self.runtimes.get(&window) {
            runtime.set_power_paused(paused);
        }
    }

    /// **Restore the process-global accessibility snapshot on harness
    /// drop.** Reinstall the default (all-off) [`AccessibilityPreferences`](openapp_style::AccessibilityPreferences)
    /// through the same `__install_backend` seam, so a headless env's
    /// `reduce_motion` flip does not bleed into the next test on the shared
    /// worker thread.
    ///
    /// Built with the prefs door it restores through — without
    /// `__test-support` the trait's no-op default stands (nothing was installed).
    #[cfg(any(test, feature = "__test-support"))]
    fn reset_headless_env(&mut self) {
        self.set_headless_accessibility_prefs(openapp_style::AccessibilityPreferences::default());
    }

    /// **Drain queued main-thread async work.** Runs the process-global
    /// `openapp-async` main-thread queue — the SAME drain
    /// [`Runtime::tick`](crate::Runtime) runs at top-of-frame — so a worker's
    /// `main_thread_post` continuation lands on the main thread before the
    /// settle loop's next frame. The queue is process-global, so `window` is
    /// advisory (the drain is not per-window); it is accepted for signature
    /// symmetry with the other per-window hooks.
    #[cfg(any(test, feature = "__test-support"))]
    fn drain_main_thread(&mut self, _window: WindowId) -> HeadlessAnswer<()> {
        openapp_async::try_drain_main_thread_queue();
        HeadlessAnswer::Value(())
    }

    /// The drain hold is process-global on the async proxy, exactly
    /// like the queue it guards.
    #[cfg(any(test, feature = "__test-support"))]
    fn set_headless_async_hold(&mut self, held: bool) -> HeadlessAnswer<()> {
        openapp_async::set_main_thread_drain_hold(held);
        HeadlessAnswer::Value(())
    }

    /// **The settle notifier a fixture waits on.** The process-global
    /// latch every `main_thread_post` signals, wrapped in the platform crate's
    /// `MainThreadNotifier`, so a fixture wakes the
    /// instant a worker completes.
    ///
    /// Headless harnesses are supplied by __test-support builds.
    #[cfg(any(test, feature = "__test-support"))]
    fn main_thread_notifier(&self) -> Option<openapp_platform::MainThreadNotifier> {
        Some(openapp_platform::__private::main_thread_notifier(
            openapp_async::main_thread_notifier(),
        ))
    }

    /// **Damage introspection** — the exact logical-pixel damage rects (with
    /// position) `window`'s last paint pass computed, mirroring
    /// [`Runtime::last_damage_rects_for_test`]. Empty when the window is
    /// unknown or nothing has been painted yet.
    // w5-180: the door exists only where it is built — no discard arm; without
    // `__test-support` the App trait's default answers (a panic naming the fix, or
    // a typed no-facility answer the harness machinery skips).
    // D7: under `__test-support` the probe is IMPLEMENTED (outer `Some`, inner
    // empty before the first frame); off it the recording machinery is
    // compiled out, so this build genuinely does NOT implement the probe
    // (outer `None`) and the harness accessor panics legibly rather than
    // reading a vacuous empty.
    #[cfg(any(test, feature = "__test-support"))]
    fn last_damage_rects(&self, window: WindowId) -> Option<Vec<openapp_geo::Rect>> {
        Some(
            self.runtimes
                .get(&window)
                .map(|r| r.last_damage_rects_for_test())
                .unwrap_or_default(),
        )
    }

    /// The focused caret's current blink `visible` state in
    /// `window`, mirroring [`Runtime::focused_caret_visible_for_test`]. `None`
    /// when the window is unknown, no caret-bearing widget is focused, or in a
    /// non-test build.
    // w5-180: the door exists only where it is built — no discard arm; without
    // `__test-support` the App trait's default answers (a panic naming the fix, or
    // a typed no-facility answer the harness machinery skips).
    #[cfg(any(test, feature = "__test-support"))]
    fn focused_caret_visible(&self, window: WindowId) -> Option<bool> {
        self.runtimes
            .get(&window)
            .and_then(|r| r.focused_caret_visible_for_test())
    }

    /// Every laid-out widget's `(id, bounds)` in `window`, logical
    /// pixels, mirroring [`Runtime::bounds_snapshot_for_test`]. Empty when the
    /// window is unknown or nothing is laid out. The grey widget-bounds layer
    /// of an annotated frame dump reads from this.
    // w5-180: the door exists only where it is built — no discard arm; without
    // `__test-support` the App trait's default answers (a panic naming the fix, or
    // a typed no-facility answer the harness machinery skips).
    // D7: implemented under `__test-support` (outer `Some`); off it the probe
    // machinery is compiled out and the build does NOT implement it (`None`).
    #[cfg(any(test, feature = "__test-support"))]
    fn bounds_snapshot(&self, window: WindowId) -> Option<Vec<(openapp_geo::WidgetId, Rect)>> {
        Some(
            self.runtimes
                .get(&window)
                .map(|r| {
                    r.bounds_snapshot_for_test()
                        .into_iter()
                        .map(|(id, rect)| (id, r.map_content_rect_to_window(id, rect)))
                        .collect()
                })
                .unwrap_or_default(),
        )
    }

    /// The `Widget::type_name` of `widget_id` in `window`, read
    /// from the arena, for the harness's panic-time `layout.txt` dump. `None`
    /// when the window is unknown, the widget is not mounted, or in a non-test
    /// build. Test-support-gated (the sole consumer is the harness Drop, itself
    /// test-support-only), tracking the `bounds_snapshot` / `widget_bounds`
    /// gate; off it the `App::widget_type_name` default (`None`) applies.
    #[cfg(any(test, feature = "__test-support"))]
    fn widget_type_name(
        &self,
        window: WindowId,
        widget_id: openapp_geo::WidgetId,
    ) -> Option<&'static str> {
        let rt = self.runtime(window)?;
        // `type_name()` is `&'static str`, so the returned value does not
        // borrow the arena `Ref` guard (dropped at the end of this statement).
        rt.arena().get(widget_id).map(|w| w.type_name())
    }

    /// Install or remove the headless frame probe on `window`'s
    /// runtime (see [`Runtime::set_frame_probe`]). No-op when the window is
    /// unknown or in a non-test build.
    // w5-180: the door exists only where it is built — no discard arm; without
    // `__test-support` the App trait's default answers (a panic naming the fix, or
    // a typed no-facility answer the harness machinery skips).
    #[cfg(any(test, feature = "__test-support"))]
    fn set_headless_frame_probe(&mut self, window: WindowId, enabled: bool) -> HeadlessAnswer<()> {
        if let Some(runtime) = self.runtimes.get(&window) {
            runtime.set_frame_probe(enabled);
        }
        HeadlessAnswer::Value(())
    }

    /// Drain `window`'s frame report (events + this frame's
    /// signal-flush / layout / damage / AX-build facts). `None` when the window
    /// is unknown, no probe is installed, or in a non-test build.
    ///
    /// When the inspection bridge is active it is the SINGLE per-frame
    /// drain: it drained the probe at the end of the inspected frame and stashed
    /// the report, so this hook returns that SAME report (the harness and the
    /// bridge ring cannot see divergent probe facts). Absent a stash (no bridge
    /// demand — the harness path), it drains the runtime directly.
    // w5-180: no discard arm — the frame probe answers where it is built, and
    // past it the D7 answer `None` ("this App records no frame report").
    #[cfg(any(test, feature = "__test-support"))]
    fn take_frame_report(&mut self, window: WindowId) -> Option<openapp_platform::FrameReport> {
        #[cfg(feature = "devtools-bridge")]
        if let Some(mut report) = crate::devtools_bridge::take_stashed_frame_report(window) {
            report.owes = self.frame_debt(window);
            return Some(report);
        }
        let mut report = self
            .runtimes
            .get(&window)
            .and_then(|r| r.take_frame_report())?;
        report.owes = self.frame_debt(window);
        Some(report)
    }

    /// The total layout-node count of `window`: the live nodes in the
    /// connected shadow tree ([`Runtime::shadow_total_node_count_for_test`],
    /// one node per committed widget), the independent denominator a frame
    /// report's `layout_solved` is cross-checked against. `0` when the window
    /// is unknown or in a non-test build.
    // w5-180: the door exists only where it is built — no discard arm; without
    // `__test-support` the App trait's default answers (a panic naming the fix, or
    // a typed no-facility answer the harness machinery skips).
    // D7: implemented under `__test-support` (outer `Some`); off it the probe
    // machinery is compiled out and the build does NOT implement it (`None`).
    #[cfg(any(test, feature = "__test-support"))]
    fn layout_node_count(&self, window: WindowId) -> Option<usize> {
        Some(
            self.runtimes
                .get(&window)
                .map(|r| r.shadow_total_node_count_for_test())
                .unwrap_or(0),
        )
    }

    fn window_created(&mut self, id: WindowId, config: &WindowConfig, handle: &WindowHandle) {
        // **Phase 6.1 B3 (p61-10) — per-window handle stash.**
        //
        // Stash a cheap `handle.clone()` so the SAVE arm in `on_window_close`
        // (which receives only a `WindowId`, never a `&WindowHandle`) can read
        // the live frame off the handle before dropping the runtime. This reuses
        // the same registry-backed `handle.clone()` capture idiom the IME /
        // cursor / scale seams below already use (`WindowHandle: Clone`); a
        // stale-handle read on close gracefully returns `None`/default.
        // Native popups and geometry saving share the same live, weak-backed
        // handle registry. Native presentation must not require opting into persistence.
        self.window_handles.borrow_mut().insert(id, handle.clone());
        // Record the key this window saves under (`None`: never).
        let key = if config.remember_frame {
            Self::window_geometry_key(self.primary, id, config.frame_key.as_deref())
        } else {
            None
        };
        self.frame_keys.insert(id, key);
        // The window's direction intent is set at open: an
        // explicit `Ltr` / `Rtl` on its config becomes its override (`Auto` keeps
        // the locale default). Resolution stays per frame (`resolve_direction`,
        // re-pushed at the top of `App::draw`); the handle reads the raw intent.
        if config.layout_direction != LayoutDirection::Auto {
            self.window_directions.insert(id, config.layout_direction);
        }
        openapp_platform::window_intents::publish_layout_direction(id, self.direction_intent(id));
        // The window's theme intent is set at open: a config
        // intent becomes this window's entry; without one the app default applies
        // (the existing resolution — an explicit entry wins, otherwise the default).
        if let Some(intent) = config.theme.clone() {
            self.window_intents.insert(id, intent);
        }
        // An eagerly-allocated runtime (the primary window) takes the resolved
        // direction now, before its first frame; a fresh runtime is seeded below.
        let resolved_direction = self.resolve_direction(id);
        if let Some(runtime) = self.runtimes.get_mut(&id) {
            runtime.set_direction(resolved_direction);
        }

        // P1.13-fix1 hook: the platform pre-allocated `id` when user code
        // called `WindowHandle::open(config)`, then materialized the OS
        // window on the next event-loop tick. Allocate the per-window
        // [`Runtime`] for `id` so subsequent events / paints route
        // correctly. Idempotent: re-calling for an already-registered id
        // (e.g., test paths that staged the runtime via `create_window`)
        // is a no-op for runtime allocation, but the per-window factory
        // (Phase 1.5) is still invoked the FIRST time the runtime is
        // allocated. Subsequent re-fires are full no-ops.
        let runtime_was_present = self.runtimes.contains_key(&id);
        if !runtime_was_present {
            let mut runtime = Runtime::new(id);
            self.install_find_bar(&mut runtime);
            if let Some(factory) = self.menu_bar_factory() {
                runtime.set_menu_bar_factory(factory);
            }
            self.runtimes.insert(id, runtime);
            // Bump the local `next_id` counter past `id` so any
            // subsequent framework-driven `WidgetApp::create_window`
            // call (Phase 4 menu path; not used in v0.1) does not
            // collide with platform-pre-allocated ids.
            let raw = id.raw().get();
            if raw >= self.next_id {
                self.next_id = raw.checked_add(1).expect("WindowId counter overflow");
            }
            // P5.0-i18n C6/B2a (`p5i18n-19`) — seed the freshly-allocated
            // runtime with this window's RESOLVED base direction (override `>`
            // locale-default), mirroring the per-window theme-intent recording
            // below. `App::draw` re-pushes it authoritatively each frame; this
            // ensures `runtime.direction()` is correct from allocation onward.
            let resolved_direction = self.resolve_direction(id);
            if let Some(runtime) = self.runtimes.get_mut(&id) {
                runtime.set_direction(resolved_direction);
            }
        }

        // Bind once on every creation callback, including runtime replacement.
        if let Some(runtime) = self.runtimes.get_mut(&id) {
            runtime.bind_window_sink(Rc::new(handle.clone()));
            // The reactive title travels with the window's config, so every
            // window — the primary and any opened later — follows its own.
            if let Some(title) = config.title_binding().cloned() {
                runtime.bind_title(title);
            }
        }
        #[cfg(target_os = "linux")]
        if let Some(menu) = openapp_platform_services::menu::registry::get_menu_bar(id) {
            openapp_platform_services::linux::menu::install(id, &menu);
        }

        // A body exists by its actual root or its queued builder, not by
        // allocation alone. Repeated callbacks keep both, so the factory
        // mounts exactly once in either world.
        let needs_body = self
            .runtimes
            .get(&id)
            .is_some_and(|runtime| runtime.root().is_none())
            && !self.pending_bodies.contains_key(&id);
        if needs_body {
            // D-01: the DevTools window's body is the framework's (registered
            // by `install_devtools`), checked BEFORE the app's per-window body
            // so the app needs no routing arm and is never asked for it. A body
            // parked with the open request (a splash screen) is likewise the
            // window's own, mounted once, before the app's per-window body.
            let devtools = crate::runtime::devtools_window_body_for(id);
            let parked = if devtools.is_none() {
                crate::runtime::take_parked_window_body(id)
            } else {
                None
            };
            // Only a body the app's own factory builds takes the app's
            // per-window presenters; the DevTools and splash windows do not.
            let app_body = devtools.is_none() && parked.is_none();
            let factory: Option<PerWindowBodyFactory> = match devtools {
                Some(devtools_body) => Some(Rc::new(move |_| devtools_body())),
                None if parked.is_some() => None,
                None => self.per_window_body_factory.as_ref().map(Rc::clone),
            };
            if let Some(body) = parked {
                self.runtimes
                    .get_mut(&id)
                    .expect("window_created: runtime allocated above")
                    .mount_parked_body(body);
            } else if let Some(factory) = factory {
                let runtime = self
                    .runtimes
                    .get_mut(&id)
                    .expect("window_created: runtime allocated above");
                // Build the body inside the per-window scope so any
                // `Signal::new` calls inside the factory closure route
                // through this window's scope (state-isolation per ARCH
                // §11.2:2499). `scope_run` also installs the per-window
                // animation scope so any `animated(...)` call made DURING
                // body construction registers with this window's runtime.
                // (The text Caret is NOT minted here — it is allocated lazily
                // by `register_text_model` at the INSERT below, so the insert
                // path must re-establish the animation scope too; see
                // `insert_dyn_scoped`.) The closure body does NOT borrow
                // `runtime` — it only calls `factory(id)` — so the
                // `runtime.scope_run` borrow is released by the time
                // `.run()` returns and the subsequent `arena_mut()` is
                // free to take a fresh mutable borrow.
                // caret-blink-prod-fix + reactive-swap-prod-fix (D9): mount the
                // INSERT (not `scope_run`, which wrapped only construction) through
                // the full per-window ambient scope set via `insert_dyn_scoped`, so
                // - a factory-built reactive root self-installs its rebuild trigger
                //   at `insert_dyn` (arena.rs D4) against THIS window's queue —
                //   WITHOUT it every factory/secondary window's reactive subtree
                //   stays frozen even if MAIN (D8) works, the factory-trap the
                //   mandatory two-window witness
                //   (`behav_react_two_window_no_cross_rebuild`) gates; AND
                // - a factory-built TextField's caret registers its blink driver
                //   (the animation scope `scope_run` installed for construction is
                //   gone by the insert, and the Caret is minted at insert).
                // The helper clones the scope handles OUT first (the `scope_run`
                // `&self` borrow is already released and `arena_mut` needs
                // `&mut self`), keeping the reborrow borrow-safe.
                // `mount_body` builds the factory body under `scope_run` and
                // keeps it, so a hot-reload rebuild runs it again.
                runtime.mount_body(WindowBody::Widget(Rc::new(move || factory(id))));
                if app_body {
                    for install in &self.per_window_detached {
                        install(runtime, handle);
                    }
                }
            }

            // Phase 4.3 TC.1a (D1): the per-window theme-intent resolution
            // that subscribes (or not) each freshly-allocated runtime now
            // lives in the dedicated block at the END of `window_created`
            // (search "per-window theme-intent resolution"). It sits outside
            // this `!runtime_was_present` block so a `FollowSystem` MAIN —
            // eagerly allocated in `WidgetApp::new`, hence
            // `runtime_was_present == true` — still resolves its intent. Each
            // window's `Runtime` owns its own `EffectHandle`, so theme writes
            // fan out per-window while preserving per-window FocusManager /
            // SignalScope / clipboard-scope independence (V-21 criterion 21).
        }

        // P4.8-fix1 — register the orchestrator-stashed menu-bar def for
        // the freshly-created window so multi-window apps that installed
        // via `WidgetApp::with_menu_bar` see the strip in EVERY open
        // window (mirrors the palette-handler fan-out shape above).
        //
        // **HOISTED OUT of the `!runtime_was_present` block (native-menu
        // buildout, 2026-07-06 — the same A1/ledger-#2 hoist the AccessKit
        // adapter below needed).** The MAIN runtime is allocated EAGERLY
        // in `WidgetApp::new`, so `window_created(MAIN, ..)` always fires
        // with `runtime_was_present == true` and a gated re-install NEVER
        // ran for MAIN. That silently worked for the default in-canvas
        // policy (the construction-time `with_menu_bar` registry write
        // survives launch) but broke `MenuPolicy::Native`: the
        // construction-time `NSApp.setMainMenu` install is CLOBBERED by
        // winit's default menu during app launch, and with no post-launch
        // re-install the native menu bar silently reverted to winit's.
        // Re-firing here is idempotent on both arms (registry insert
        // replaces; the NSMenu path re-installs the same def — see
        // `set_app_global_menu`'s idempotence note). Witnessed by
        // `openapp/tests/seam_menu_bar_reinstalls_on_window_created.rs`.
        #[cfg(windows)]
        if let Err(e) = openapp_platform_services::windows::menu::register_menu_window(handle) {
            log::warn!("native menu window binding failed: {e}");
        }
        if let Some(def) = self.menu_bar_def.as_ref() {
            if let Err(e) = openapp_platform_services::set_menu_bar(id, def) {
                let window_str = format!("{:?}", id);
                let err_str = format!("{e:?}");
                openapp_trace::event!(
                    "menu::set_menu_bar::error",
                    "window" => window_str.as_str(),
                    "error" => err_str.as_str(),
                );
            }
        }

        #[cfg(windows)]
        if let Some(runtime) = self.runtimes.get_mut(&id) {
            if !runtime.has_adapter_handle() {
                if let Some(hwnd) = handle.hwnd() {
                    let router = std::sync::Arc::new(
                        crate::accessibility_publish::register_action_handler(|_| {}),
                    );
                    runtime.set_adapter_handle(
                        crate::adapter_handle::AdapterHandle::windows_from_hwnd(hwnd, router),
                    );
                    runtime.set_ax_window_label(config.title.clone());
                }
            }
        }

        #[cfg(target_os = "linux")]
        if let Some(runtime) = self.runtimes.get_mut(&id) {
            if !runtime.has_adapter_handle() && handle.accessibility_window_bounds().is_some() {
                let router = std::sync::Arc::new(
                    crate::accessibility_publish::register_action_handler(|_| {}),
                );
                runtime.set_adapter_handle(crate::adapter_handle::AdapterHandle::unix(
                    handle.clone(),
                    router,
                ));
                runtime.set_ax_window_label(config.title.clone());
            }
        }

        // **P4.4-fix1 Sub-deliverable A — install the per-window
        // AccessKit `AdapterHandle` (phase5.0-a11y A1 / ledger #2: HOISTED
        // OUT of the `!runtime_was_present` block).**
        //
        // On macOS: extract the NSView pointer via
        // `WindowHandle::ns_view_ptr()` and construct an `AdapterHandle`
        // wrapping a live `accesskit_macos::SubclassingAdapter`. The handle
        // goes onto the per-window runtime's `adapter_handle:
        // Option<AdapterHandle>` slot; the `Runtime::tick` post-paint arm
        // forwards every `publish_ax()` `TreeUpdate` through it, and the
        // `SubclassingAdapter` dynamically subclasses the live `NSView` to
        // inject the NSAccessibility overrides that are the adapter's only
        // activation path (so VoiceOver actually wakes).
        //
        // **Why this sits OUTSIDE the `!runtime_was_present` block
        // (phase5.0-a11y A1 / ledger #2).** The MAIN runtime is allocated
        // EAGERLY in `WidgetApp::new` — by the time `window_created(MAIN, ...)`
        // fires, `runtime_was_present == true` and the inner block is
        // skipped. The pre-A1 code installed the adapter INSIDE that gate, so
        // MAIN — the one window that always carries the real app content and
        // the live `NSView` — never got its view subclassed: every per-frame
        // `publish_ax` `TreeUpdate` was binned and VoiceOver was inert
        // end-to-end (the behavioral RED the `pumped-ax-activation-probe`
        // observed at exit 3). Hoisting the install here — mirroring the
        // per-window theme-intent resolution block just below, which had to
        // move out of the same gate for the same eager-MAIN reason —
        // installs the adapter on MAIN's live view.
        //
        // **Idempotency via `has_adapter_handle()`.** Re-fires of
        // `window_created` for the same id (Pitfall 5) — and secondary
        // windows whose runtime already carries an adapter — must NOT
        // re-install: `accesskit_macos`'s `SubclassingAdapter::new`
        // (`subclass.rs:154`) PANICS on a double dynamic-subclass of the
        // same `NSView`. The `!has_adapter_handle()` probe fires the install
        // exactly once per runtime (mirrors the `!has_theme_subscription()`
        // probe in the theme block below). A test that injected a
        // `MockAccessKitAdapter` via `Runtime::set_adapter_handle` already
        // has `has_adapter_handle() == true` → the production install is
        // skipped, leaving the mock in place.
        //
        // When `ns_view_ptr()` returns `None` (test-mode bare
        // `WindowHandle` minted via `empty_window_handle_for_test_support`;
        // non-macOS platforms; future raw_window_handle regressions) the
        // adapter is NOT installed — the runtime keeps `adapter_handle =
        // None` and `Runtime::tick` skips the forward. Tests that need the
        // AT-consumer side install a `MockAccessKitAdapter` via
        // `Runtime::set_adapter_handle` directly (see
        // `crate::test_support::MockAccessKitAdapter`).
        //
        // **AP#18 revert-replay.** Re-nesting this install back inside the
        // `if !runtime_was_present` block makes `window_created(MAIN)` skip
        // it (eager-MAIN), so MAIN's `NSView` is never subclassed → the
        // `pumped-ax-activation-probe` re-REDs at exit 3
        // (`view_is_accesskit_subclass=false`,
        // `accessibility_children_count=0`).
        #[cfg(target_os = "macos")]
        {
            let already_installed = self
                .runtimes
                .get(&id)
                .map(|r| r.has_adapter_handle())
                .unwrap_or(false);
            if !already_installed {
                if let Some(ns_view_ptr) = handle.ns_view_ptr() {
                    let router = std::sync::Arc::new(
                        crate::accessibility_publish::register_action_handler(|_req| {
                            // P4.11.18b (Entry 18): this AT-thread
                            // closure is a QUEUE-FEEDER only. It runs on
                            // the AccessKit AT thread (no `&mut Runtime`
                            // here), so it merely lets the request flow
                            // into the per-window channel; the
                            // SPEC-MANDATED routing ("the next frame's
                            // step 1 dispatches the action through the
                            // normal event system", ARCH §12.6:5293-5299)
                            // happens on the MAIN thread in
                            // `Runtime::tick` step 1a, where the drained
                            // `ActionRequest`s are reverse-looked-up to
                            // their target `WidgetId` and dispatched via
                            // `dispatch_event`. The closure body stays
                            // empty by design — all inbound widget
                            // routing lives at the drain site.
                        }),
                    );
                    // TESTED-BY: openapp-widget::native_window_macos::window_view_carries_the_accesskit_subclass
                    // SAFETY: ns_view_ptr was just returned by
                    // `WindowHandle::ns_view_ptr()` which extracts the
                    // pointer from the per-window `winit::Window`
                    // owned by `OpenAppHandler::OwnedWindow.inner`.
                    // That `Rc<winit::Window>` outlives the
                    // `AdapterHandle` (which lives on the per-window
                    // `Runtime` dropped at `App::on_window_close`
                    // BEFORE the platform drops the winit window).
                    #[allow(unsafe_code)]
                    let adapter_handle = unsafe {
                        crate::adapter_handle::AdapterHandle::macos_from_ns_view(
                            ns_view_ptr,
                            router,
                        )
                    };
                    let runtime = self
                        .runtimes
                        .get_mut(&id)
                        .expect("window_created: runtime allocated above");
                    runtime.set_adapter_handle(adapter_handle);
                    // a11y smoke-round-2 — name the AX window root from the
                    // window title (VoiceOver's empty-space fallback).
                    runtime.set_ax_window_label(config.title.clone());
                }
                // No-NSView fallback: leave adapter_handle = None.
                // The runtime's publish_ax still runs to drain
                // ax_state for cross-frame correctness, but the
                // TreeUpdate is dropped at the runtime level (no AT
                // consumer to forward to).
            }
        }

        // **Phase 4.3 TC.1a (D1 BINDING) — per-window theme-intent
        // resolution.**
        //
        // This is THE foundation rework: theme intent is resolved PER WINDOW
        // from the `window_id → ThemeIntent` map, not from the two v0.1
        // process-global `App` fields (`theme_signal` /
        // `theme_explicitly_disabled`) this card deletes. Each window resolves
        // its OWN intent here, independently of every other window (the §8.5
        // "Window scope — theme intent is PER-WINDOW" contract; macOS
        // `NSWindow.appearance` is per-window in reality).
        //
        // **Why this sits OUTSIDE the `!runtime_was_present` block.** The
        // MAIN runtime is allocated eagerly in `WidgetApp::new` — by the time
        // `window_created(MAIN, ...)` fires, `runtime_was_present == true` and
        // the inner block is skipped. `.theme(...)` subscribes pre-existing
        // runtimes at builder time (Pitfall 6); but a `FollowSystem` default
        // (un-chained `WidgetApp::new`) needs to subscribe MAIN even with no
        // builder chain, so this resolution lives outside that gate.
        //
        // **Idempotency via `has_theme_subscription`.** Re-fires of
        // `window_created` for the same id (Pitfall 5) must remain no-ops; the
        // `!runtime.has_theme_subscription()` probe ensures the resolution
        // fires exactly once per runtime. An `.theme(signal)` caller already
        // subscribed MAIN at builder time → `has_theme_subscription() == true`
        // → skip; a `FollowSystem` MAIN first-fire → false → subscribe.
        //
        // **The intent-resolution table (replaces the v0.1 two-field gate).**
        //
        //   | resolved ThemeIntent | behavior                                  |
        //   |----------------------|-------------------------------------------|
        //   | Explicit(sig)        | subscribe to `sig`                        |
        //   | FollowSystem         | auto-install `Theme::system_signal()`,    |
        //   |                      |   subscribe, RECORD it back as Explicit   |
        //   |                      |   in THIS window's map entry              |
        //   | Disabled             | skip (root_default / TRANSPARENT) …       |
        //   |                      |   UNLESS the window is framework chrome    |
        //   |                      |   (`WindowKind::FrameworkChrome`, see      |
        //   |                      |   below)                                  |
        //
        // Each window records its own resolved intent/subscription. FollowSystem
        // reuses the shared read-only OS source, while Explicit and Disabled
        // remain independent per-window decisions.
        //
        // **AP#18 revert-replay arm (AC-9).** Reverting this per-window read
        // back to a process-global field read collapses the two trybuild
        // per-window-independence windows into one shared intent → the TC.0b
        // `p4_3_tc0b_per_window_theme_intent_independence_pass` differential
        // (window A themed ∧ window B not, in ONE app) goes RED. The assertion
        // is the two-window differential, not a single-window palette proxy
        // (the Entry 2 §D2.5 overclaim antidote).
        //
        // **WindowKind framework-chrome override (Phase 4.3 TC.1b / D2 — M-4).**
        // The DevTools window is FRAMEWORK chrome, not inspected-app content;
        // `open_devtools_window` opens it with
        // `.kind(WindowKind::FrameworkChrome)`. The inspected app's
        // `.no_theme()` is a statement about the APP's own content — it must
        // NOT silence theming on the framework's own DevTools chrome. So a
        // `FrameworkChrome` window themes REGARDLESS of a resolved `Disabled`
        // intent. This is the **principled replacement for the v0.1
        // title-string band-aid** (the deleted `config.title == <devtools
        // title>` check, `60913e8`), which over-matched any app-content window
        // that merely shared the "DevTools" title. The discriminator is now the structural
        // `config.kind`, keyed off the crate-cycle-neutral `WindowKind` enum in
        // `openapp-platform` (`openapp-widget` cannot depend on
        // `openapp-devtools`, which is *why* the band-aid had to key on a
        // string). Deleting the band-aid flips C2 GREEN
        // (`seam_p4_3_red_no_theme_app_window_titled_devtools_is_overmatched`:
        // an app-content `.no_theme()` window titled "DevTools" is
        // `WindowKind::AppContent` → honors `.no_theme()` → no subscribe).
        // AP#18 revert-replay: routing this back to the title path (or dropping
        // the `FrameworkChrome` arm) turns the TC.0b `windowkind` `pass` case
        // RED (a `FrameworkChrome` window NOT titled "DevTools" stops theming).
        let resolved_intent = self.resolved_theme_intent(id);
        let is_framework_chrome =
            matches!(config.kind, openapp_platform::WindowKind::FrameworkChrome);
        let should_theme = !matches!(resolved_intent, ThemeIntent::Disabled) || is_framework_chrome;
        // An intent the window was OPENED with (its config)
        // wins over a subscription the app default already installed on an
        // eagerly-allocated runtime (the primary window): `Disabled` returns it to
        // the unthemed root default, any other intent re-subscribes below.
        let opened_with_intent = config.theme.is_some();
        if !should_theme && opened_with_intent {
            if let Some(runtime) = self.runtimes.get_mut(&id) {
                runtime.unsubscribe_theme();
            }
        }
        if should_theme {
            // Cheap idempotency probe — re-fires for the same id are
            // no-ops; first-fire wires the resolved subscription.
            let needs_subscribe = self
                .runtimes
                .get(&id)
                .map(|r| opened_with_intent || !r.has_theme_subscription())
                .unwrap_or(false);
            if needs_subscribe {
                // **Framework-chrome cascade-root override (DevTools Graphite).**
                // A `WindowKind::FrameworkChrome` window (canonically the
                // DevTools inspector) is a SELF-CONTAINED dark "instrument" — it
                // must read as one cohesive dark tool regardless of the inspected
                // app's theme OR the host OS appearance. Routing it to
                // `Theme::system_signal()` made the cascade ROOT follow the OS,
                // so on a LIGHT host the shared widgets nested in the chrome
                // (e.g. `TabPanel`, whose bar derives from `ctx.app_theme().surface`)
                // rendered LIGHT and clashed with the chrome's fixed-dark panes.
                // Pinning the chrome's cascade root to `Theme::devtools_graphite`
                // makes EVERY descendant — including the shared widgets —
                // inherit coherent dark Graphite chrome (the `surface` / `error`
                // / `color` / `background` cascade-inherited fields all resolve
                // to the Graphite tokens). The chrome theme is FIXED (not a
                // following signal), so it overrides the resolved intent entirely
                // for framework chrome. This preserves the TC.1b contract — a
                // framework-chrome window still ALWAYS themes (subscription
                // installed, opaque non-root_default `ctx.theme`) — it just
                // themes to the fixed dark instrument palette rather than the
                // OS-following system theme.
                //
                // AP#18 revert-replay: drop this `is_framework_chrome` arm
                // (route chrome back to `Theme::system_signal()`) → on a LIGHT
                // host the chrome's `ctx.app_theme().surface` resolves LIGHT and the
                // nested `TabPanel` bar renders light-on-dark (the user-reported
                // clash this fix closes).
                let signal: ReadSignal<Theme> = if is_framework_chrome {
                    Signal::new(Theme::devtools_graphite()).read_only()
                } else {
                    // The intent resolves itself at home (api-h2 lane E2):
                    // `.theme(sig)` / `.appearance(Appearance::Auto)` / a recorded
                    // `FollowSystem` resolution / an explicit per-window override
                    // subscribes to the supplied signal; `FollowSystem` (default,
                    // un-chained `WidgetApp::new`) auto-installs
                    // `Theme::system_signal()` for THIS window, recorded back into
                    // this window's OWN map entry as `Explicit` (NOT a shared
                    // process-global stash — that is deleted per AC-5), so each
                    // `FollowSystem` window resolves its own signal independently.
                    // `Disabled` reaching here without `is_framework_chrome` is
                    // unreachable (the `should_theme` gate only admits a
                    // `Disabled` intent when the window IS framework chrome,
                    // which the branch above handles); kept as a defensive
                    // fall-through that still themes coherently.
                    let signal = resolved_intent
                        .theme_signal()
                        .unwrap_or_else(|| Signal::new(Theme::devtools_graphite()).read_only());
                    if resolved_intent.follows_system() {
                        self.window_intents
                            .insert(id, ThemeIntent::Explicit(signal.clone()));
                    }
                    signal
                };
                let runtime = self
                    .runtimes
                    .get_mut(&id)
                    .expect("window_created: runtime allocated above");
                runtime.subscribe_theme(signal);
            }
        }
        // The handle's debug read-back: this window's RESOLVED
        // intent (a `FollowSystem` window reads the `Explicit` signal it resolved to).
        openapp_platform::window_intents::publish_theme_intent(id, self.resolved_theme_intent(id));
    }
}

/// A pair of `(WidgetApp, dispatcher)` constructed for tests.
///
/// Returned by [`WidgetApp::install_for_test_support`]. The dispatcher
/// must be installed via
/// [`openapp_platform::window::install_window_open_dispatcher_for_test_support`]
/// (re-exported under the `__test-support` feature on `openapp-platform`)
/// to wire `WindowHandle::open` through the orchestrator. The
/// orchestrator itself lives behind the returned [`Rc<RefCell<...>>`] so
/// the dispatcher closure can borrow it mutably.
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub type WidgetAppCell = Rc<RefCell<WidgetApp>>;

impl WidgetApp {
    /// **Why `window` owes another frame**, one field per
    /// arm of [`App::window_needs_redraw`] (read with the SAME calls, so
    /// [`openapp_platform::FrameDebt::window_owes`] is its answer) plus the
    /// thread's `Soon` gate. Filled into every drained frame report.
    #[cfg(any(test, feature = "__test-support"))]
    fn frame_debt(&self, window: WindowId) -> openapp_platform::FrameDebt {
        let owner = window.raw().get();
        let runtime = self.runtimes.get(&window);
        let paint_owners = SignalRuntime::pending_paint_owners();
        let owed_paint = paint_owners.contains(&owner);
        let mut debt = openapp_platform::FrameDebt::default();
        debt.occluded = runtime.is_some_and(Runtime::is_occluded);
        debt.owed_paint = owed_paint;
        // `owner_has_pending_paint` is "own entry OR the wake-all bit".
        debt.broadcast_paint = !owed_paint && SignalRuntime::owner_has_pending_paint(owner);
        debt.widget_dirty =
            runtime.is_some() && SignalRuntime::owner_has_pending_widget_dirty(owner);
        debt.direction_change =
            runtime.is_some_and(|rt| self.resolve_direction(window) != rt.direction());
        debt.runtime_dirty = runtime.is_some_and(Runtime::needs_redraw);
        debt.pending_work = SignalRuntime::has_pending();
        debt.paint_gate = SignalRuntime::has_pending_paint();
        debt.paint_owners = paint_owners;
        debt.pending_observers = SignalRuntime::read_observers()
            .into_iter()
            .filter(|observer| observer.revision != observer.served)
            .map(|observer| format!("{observer:?}"))
            .collect();
        debt
    }

    /// Wrap `self` in [`Rc<RefCell<...>>`] and produce a dispatcher
    /// closure that routes [`openapp_platform::WindowHandle::open`] calls
    /// through the orchestrator's [`App::create_window`].
    ///
    /// Test-support entry point. Production callers do not invoke this —
    /// the platform's `OpenAppHandler` installs an equivalent dispatcher
    /// internally during `run_app`. The __test-support shape exists so
    /// integration tests in this crate can exercise the
    /// `WindowHandle::open` ↔ `App::create_window` interplay without
    /// booting winit.
    ///
    /// The returned cell holds the orchestrator. The returned closure
    /// closes over a clone of that cell. Callers pass the closure to
    /// [`openapp_platform::window::install_window_open_dispatcher_for_test_support`]
    /// and pass the cell as the `App` to `run_app` (or to
    /// `run_synthetic`).
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn install_for_test_support(
        self,
    ) -> (
        WidgetAppCell,
        openapp_platform::window::WindowOpenDispatcher,
    ) {
        let cell: WidgetAppCell = Rc::new(RefCell::new(self));
        let cell_for_dispatch = cell.clone();
        let dispatcher: Box<dyn Fn(WindowConfig) -> Result<WindowHandle, PlatformError>> =
            Box::new(move |config: WindowConfig| {
                if let Some(owner) = config.owner
                    && !cell_for_dispatch.borrow().has_runtime(owner)
                {
                    return Err(PlatformError::MissingWindowOwner { owner });
                }
                let id = cell_for_dispatch.borrow_mut().create_window(config);
                // For the __test-support dispatcher we don't need a real
                // runtime windows registry — the orchestrator owns the
                // per-window state directly. Mint a handle that carries the
                // right id but whose backing registry is empty (so subsequent
                // operations like `set_title` gracefully no-op).
                Ok(openapp_platform::window::empty_window_handle_for_test_support(id))
            });
        (cell, dispatcher)
    }
}

/// `AccessibilityBackend` installed by every production
/// [`WidgetApp`] constructor (`follow_system_accessibility`): seeds
/// `openapp_style::AccessibilityPreferences::signal()` with the
/// OS state read once at startup, and (the live-update half) wires
/// the platform change observer through `install_change_callback` so
/// subsequent System Settings → Accessibility toggles reach the signal
/// live.
///
/// The struct is private to this module; the bridge constructs it
/// directly and hands it to `openapp_style::__install_backend`.
struct SnapshotAccessibilityBackend {
    snapshot: openapp_platform::accessibility::AccessibilityPreferencesSnapshot,
}

/// Convert the platform snapshot into the style-side preferences.
///
/// The two types are kept separate by design (foreign-type discipline —
/// neither crate depends on the other), bridged by this ONE hand copy.
/// To make the lockstep COMPILER-ENFORCED rather than silent, the
/// snapshot is destructured EXHAUSTIVELY: adding a field to
/// `AccessibilityPreferencesSnapshot` breaks THIS bridge until the new
/// field is carried across. The style-side direction is guarded by
/// `accessibility::tests::accessibility_preferences_fields_pinned_for_cross_crate_parity`
/// in openapp-style (same-crate exhaustive destructure of the
/// `#[non_exhaustive]` `AccessibilityPreferences`).
fn snapshot_to_prefs(
    snapshot: openapp_platform::accessibility::AccessibilityPreferencesSnapshot,
) -> openapp_style::AccessibilityPreferences {
    let openapp_platform::accessibility::AccessibilityPreferencesSnapshot {
        increase_contrast,
        reduce_motion,
        reduce_transparency,
        text_scale,
        chosen_system_colors,
    } = snapshot;

    // `AccessibilityPreferences` is `#[non_exhaustive]`, so it cannot be
    // built with a cross-crate struct literal; assign onto the Default.
    // The fields are `pub`, so this stays shipped-API correct.
    let mut prefs = openapp_style::AccessibilityPreferences::default();
    prefs.increase_contrast = increase_contrast;
    prefs.reduce_motion = reduce_motion;
    prefs.reduce_transparency = reduce_transparency;
    prefs.text_scale = text_scale;
    prefs.chosen_system_colors = chosen_system_colors;
    prefs
}

/// The style-side accessibility change callback stashed in
/// [`A11Y_CHANGE_FORWARD`] (an alias to keep the thread-local
/// declaration under clippy's `type_complexity` threshold).
type A11yForwardCallback = Box<dyn Fn(openapp_style::AccessibilityPreferences)>;

thread_local! {
    /// Live-update forward slot — the style-side change callback
    /// (`openapp_style`'s sanitizing signal-writer) installed by
    /// [`SnapshotAccessibilityBackend::install_change_callback`].
    ///
    /// A `thread_local!` on the MAIN thread (the install path is
    /// the constructors' `follow_system_accessibility`): the platform
    /// observer guarantees main-thread delivery, so the trampoline
    /// reading this slot always finds it populated in production. The
    /// callback is `!Send` (it writes the main-thread-affine
    /// `Signal<AccessibilityPreferences>`), which is exactly why the
    /// trampoline handed to the platform (which must be `Send + Sync`)
    /// reaches it through this slot instead of capturing it.
    static A11Y_CHANGE_FORWARD: std::cell::RefCell<Option<A11yForwardCallback>> =
        const { std::cell::RefCell::new(None) };
}

/// The `Send + Sync` trampoline handed to
/// `openapp_platform::accessibility::install_change_observer`: forwards
/// a freshly-delivered platform snapshot into the style-side change
/// callback stashed in [`A11Y_CHANGE_FORWARD`].
///
/// Delivery-thread contract: the platform observer always delivers on
/// the main thread (off-main triggers are re-posted to the main runloop
/// — see `openapp-platform::macos::accessibility`), so the thread-local
/// read finds the callback. If a future platform regression ever
/// delivered off-main, the slot reads empty on that foreign thread and
/// this logs LOUDLY instead of silently dropping the update or
/// panicking inside an ObjC callback frame (the accessibility promise
/// is "actually works" — a dropped update must at minimum be visible).
#[cfg_attr(debug_assertions, inline(never))]
fn a11y_change_trampoline(
    snapshot: openapp_platform::accessibility::AccessibilityPreferencesSnapshot,
) {
    A11Y_CHANGE_FORWARD.with(|slot| match slot.borrow().as_ref() {
        Some(callback) => callback(snapshot_to_prefs(snapshot)),
        None => log::error!(
            "openapp-widget: accessibility change delivered on a thread \
             with no forward slot (platform delivery-thread contract \
             violation?) — update {snapshot:?} NOT applied"
        ),
    });
}

impl openapp_style::AccessibilityBackend for SnapshotAccessibilityBackend {
    fn current(&self) -> openapp_style::AccessibilityPreferences {
        snapshot_to_prefs(self.snapshot)
    }

    #[cfg_attr(debug_assertions, inline(never))]
    fn install_change_callback(
        &self,
        callback: Box<dyn Fn(openapp_style::AccessibilityPreferences)>,
    ) {
        // SA72 live-update half: stash the style-side callback in the
        // main-thread forward slot (replacing any prior one — the
        // style install path re-invokes this on backend re-install),
        // then (re-)install the platform observer with the static
        // trampoline. The platform side is also last-write-wins, so a
        // re-install can never leave two observers double-firing.
        A11Y_CHANGE_FORWARD.with(|slot| {
            *slot.borrow_mut() = Some(callback);
        });
        openapp_platform::accessibility::install_change_observer(Box::new(a11y_change_trampoline));
    }
}

/// **Install the application's async
/// [`openapp_async::Spawner`] with the REAL main-thread waker.**
///
/// The runtime-side half of the spawner install contract: forwards to
/// [`openapp_async::install_spawner_with_waker`], supplying
/// [`openapp_platform::wake_event_loop`] as the waker — the cross-thread
/// event-loop ping ([`run_app`][openapp_platform::run_app]'s winit
/// `EventLoopProxy`). The full wake chain this completes:
///
/// 1. a worker thread `main_thread_post`s (enqueue, then waker fires);
/// 2. `wake_event_loop` unparks the winit loop (quiet no-op headless);
/// 3. [`WidgetApp`]'s `about_to_wait` observes
///    [`openapp_async::has_queued_main_thread_work`] and answers
///    [`NextWake::Soon`] (the one-state wake path);
/// 4. the scheduled frame's [`Runtime::tick`] runs
///    [`openapp_async::try_drain_main_thread_queue`] at the top — the
///    posted closures run, and `spawn_local` futures are polled forward
///    (their drive ticks ride the same queue; awaits resume there).
///
/// Must run on the main (runtime) thread BEFORE any `spawn_local` /
/// `spawn_blocking` call — the canonical caller is the umbrella
/// `openapp::WidgetApp::new` (default spawner) and its `with_spawner`
/// builder. Re-installable: a later call re-records the
/// thread-local `Spawner` slot; the process-global proxy (and its waker)
/// is first-install-wins per `install_spawner_with_waker`'s contract.
pub fn install_async_spawner(spawner: std::sync::Arc<dyn openapp_async::Spawner>) {
    openapp_async::install_spawner_with_waker(spawner, openapp_platform::wake_event_loop);
}

/// The opener behind [`open_link_url`]: a function that hands a URL to the
/// operating system's default handler.
type UrlOpener = Rc<dyn Fn(&str) -> Result<(), openapp_platform::PlatformError>>;

thread_local! {
    /// The installed URL door (main thread; `None` until the platform layer
    /// installs one).
    static URL_OPENER: std::cell::RefCell<Option<UrlOpener>> = const { std::cell::RefCell::new(None) };
}

/// **Install the runtime URL door** — the function a link's `Url` target is
/// opened through ([`open_link_url`]).
///
/// Widgets live below the platform layer, so they cannot call the OS URL
/// service themselves: the platform layer installs it here instead. The
/// umbrella `openapp::WidgetApp::new` installs `openapp::open_url` (the
/// OS hand-off); a test installs a recording fake. Re-installable — the last
/// install wins. Call on the main thread, like every UI action.
///
/// ```no_run
/// openapp_widget::install_url_opener(|url: &str| {
///     println!("open {url}");
///     Ok(())
/// });
/// ```
pub fn install_url_opener(
    opener: impl Fn(&str) -> Result<(), openapp_platform::PlatformError> + 'static,
) {
    // The thread-local is named only in the non-generic fn below
    // (tests/misc_12/conf_tls_outside_hot_patches.rs).
    #[cfg_attr(debug_assertions, inline(never))]
    fn install(opener: UrlOpener) {
        URL_OPENER.with(|slot| *slot.borrow_mut() = Some(opener));
    }
    install(Rc::new(opener));
}

/// **Open `url` through the runtime URL door** ([`install_url_opener`]).
///
/// A link (a `Text` link run, a link `Button`) calls this when the user
/// activates a `Url` target. With no door installed — a bare
/// `openapp_widget::WidgetApp`, a headless test that installed none — the
/// answer is an honest [`PlatformError::Unsupported`](openapp_platform::PlatformError::Unsupported)
/// (`capability: "url"`, `backend: "none"`), never a silent `Ok`.
#[cfg_attr(debug_assertions, inline(never))]
pub fn open_link_url(url: &str) -> Result<(), openapp_platform::PlatformError> {
    // Clone the door out of the slot before calling it, so an opener that
    // re-installs (or opens again) never meets a held borrow.
    let opener = URL_OPENER.with(|slot| slot.borrow().clone());
    match opener {
        Some(open) => open(url),
        None => Err(openapp_platform::PlatformError::Unsupported {
            capability: "url",
            backend: "none",
        }),
    }
}

/// Reset the URL door between tests that share a worker thread.
#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn register_url_door_reset(
    registry: &mut openapp_trace::__test_reset::Resets,
) -> Result<(), openapp_trace::__test_reset::Refused> {
    use openapp_trace::__test_reset::{Affinity, Reset};
    registry.register(Reset::new(
        "openapp_widget::app::url_door",
        Affinity::OwnerThread,
        &["openapp_widget::app::URL_OPENER"][..],
        || URL_OPENER.with(|slot| *slot.borrow_mut() = None),
    ))
}

/// `AccessibilityBackend` that bridges from a user-supplied
/// [`Signal<AccessibilityPreferences>`][acc] back into the
/// `openapp_style::AccessibilityPreferences::signal()`
/// process-global handle.
///
/// Used by [`WidgetApp::accessibility_preferences`]: apps install
/// their own custom signal (e.g., a test-injected one) and this
/// backend pulls values out of it on demand.
///
/// # Thread affinity
///
/// `Signal<T>` is `!Send`. The
/// [`openapp_style::AccessibilityBackend`] trait does NOT require
/// `Send + Sync` (per its rustdoc rationale — the trait is
/// main-thread-only), so this wrapper compiles cleanly without an
/// unsafe `Send`/`Sync` impl. `Signal::peek` asserts main-thread at
/// runtime; cross-thread misuse panics.
///
/// [acc]: openapp_style::AccessibilityPreferences
struct AppInjectedAccessibilityBackend {
    signal: openapp_signals::ReadSignal<openapp_style::AccessibilityPreferences>,
}

impl AppInjectedAccessibilityBackend {
    fn new(signal: openapp_signals::ReadSignal<openapp_style::AccessibilityPreferences>) -> Self {
        Self { signal }
    }
}

impl openapp_style::AccessibilityBackend for AppInjectedAccessibilityBackend {
    fn current(&self) -> openapp_style::AccessibilityPreferences {
        // `Signal<T>::peek()` asserts main-thread.
        self.signal.peek()
    }

    fn install_change_callback(
        &self,
        _callback: Box<dyn Fn(openapp_style::AccessibilityPreferences)>,
    ) {
        // Intentional no-op — NOT a deferral: for the app-injected
        // backend the user-supplied signal IS the source of truth;
        // there is no OS change source to observe. (The OS-tracked
        // path is the constructors' `follow_system_accessibility`, whose
        // SnapshotAccessibilityBackend installs the live platform
        // observer; `accessibility_preferences` detaches it.)
    }
}

#[cfg(any(test, feature = "__test-support"))]
impl openapp_platform::query::QueryableApp for WidgetApp {
    fn query(
        &self,
        window: WindowId,
        query: openapp_platform::query::Query<'_>,
    ) -> Vec<openapp_platform::query::QueryMatch> {
        self.runtime(window)
            .map(|runtime| runtime.query_matches(query))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    //! Inline unit tests for the orchestrator helpers that don't require
    //! constructing a [`Runtime`] (and therefore don't trip the singleton
    //! main-thread requirement). Cross-runtime tests live in
    //! `tests/multi_window_handle_open.rs`.

    use super::*;

    #[test]
    fn first_fresh_window_id_const_is_two() {
        assert_eq!(FIRST_FRESH_WINDOW_ID, 2);
    }
}
