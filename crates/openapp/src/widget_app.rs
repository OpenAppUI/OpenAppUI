//! The umbrella's [`WidgetApp`]: the application owner an app builds and hands
//! to [`run_app`](crate::run_app).
//!
//! [`WidgetApp`] wraps the widget crate's orchestrator and adds what only the
//! top of the crate graph can wire: the default text-model registry factory and
//! the bundled widget catalog ([`install_default_factories`], run by
//! [`WidgetApp::new`]), the host's platform services, the app-global locale
//! service and its bridge to the OS preferences, the default async spawner,
//! and the inbound launch routes (deep links, opened documents, secondary
//! launches). Every builder returns the umbrella type, so a call chain stays on
//! it; there is no `Deref` to the inner orchestrator.
//!
//! The install hooks are first-installer-wins: an app that wants its own
//! text-model factory or translator installs it before [`WidgetApp::new`], and
//! the defaults leave it in place.

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_i18n::{
    install_locale_service_with_available, installed_translator_locales, negotiation_locales,
    Locale, LocaleService,
};
use openapp_paint::Painter;
use openapp_platform::{App, EventResult, NextWake, UiEvent, WindowConfig, WindowHandle, WindowId};
#[cfg(feature = "__test-support")]
use openapp_platform::{HeadlessAnswer, HeadlessAxDemand};
use openapp_platform_services::{
    install_platform_defaults, InstanceLock, LocaleSource, PlatformNotificationService,
    PlatformPowerService, PlatformServices, SingleInstanceService, Url,
};
use openapp_signals::{guarded_root_effect, EffectHandle, Event, EventSubscription, SignalScope};
use openapp_style::{AccessibilityPreferences, Theme};
use openapp_widget::Widget;

/// Install the framework-side defaults: the text-model +
/// text-model factory ([`openapp_text::install_default_text_model_registry_factory`]), and the
/// compiled-in widget i18n catalog
/// ([`openapp_widgets::install_bundled_widget_catalog_if_absent`]) so the
/// `tr!`-authored built-in widget strings resolve out of the box.
///
/// Idempotent: the factory hooks are `OnceLock`-backed inside
/// `openapp-widget` (see
/// [`openapp_widget::set_text_model_registry_factory`]); the i18n install is
/// guarded on [`openapp_i18n::is_translator_installed`]. Only the first
/// installer wins. Apps that want a custom factory — or their own translator —
/// install it BEFORE this function (or before [`WidgetApp::new`] which invokes
/// this internally), and it is preserved.
///
/// [`WidgetApp::new`] calls this automatically. Apps that
/// construct widget trees outside the [`WidgetApp::new`] entry-point
/// (e.g. a custom [`App`](openapp_platform::App) implementation) may call
/// this explicitly at the top of `main` to mirror the auto-install
/// path.
pub fn install_default_factories() {
    openapp_text::install_default_text_model_registry_factory();

    // i18n default — install the compiled-in widget message catalog as the
    // process translator so the `tr!`-authored built-in widget strings
    // (`FormDialog` Apply/Cancel, `DefaultTextContextMenu` + `FindBar` labels)
    // resolve to real localized text out of the box instead of raw fluent keys.
    // GUARDED: `_if_absent` installs ONLY when no translator is present, so an
    // app that installed its own translator BEFORE `WidgetApp::new` is never
    // clobbered (a first-install-wins default under the REPLACEABLE
    // explicit-install contract). Apps that want app-over-widget layering pass
    // `openapp_widgets::BUNDLED_WIDGET_CATALOGS` as the lowest root of
    // `openapp::FluentTranslator::from_static_roots` and install that instead.
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    // The platform menus' words (macOS supplies no titles for the
    // predefined roles, the standard menus or the application menu): the
    // catalog's `menu-*` words, live. A bare `openapp_widget::WidgetApp` app
    // that skips this bootstrap gets platform-services' English words.
    openapp_widgets::install_menu_word_source();
}

/// The shared OPEN drain: per-turn cross-route dedup and lossless cold batches.
/// Test seams drive this same drain; apps use WidgetApp::opened_documents().
#[doc(hidden)]
pub struct OpenDocsDrain {
    opened: Event<Vec<PathBuf>>,
    pending: RefCell<std::collections::VecDeque<Vec<PathBuf>>>,
    delivered_this_turn: RefCell<HashSet<PathBuf>>,
}
impl OpenDocsDrain {
    /// Construct an empty, listener-free document route.
    pub fn new() -> Self {
        Self {
            opened: Event::new(),
            pending: RefCell::new(std::collections::VecDeque::new()),
            delivered_this_turn: RefCell::new(HashSet::new()),
        }
    }
    /// Co-own the document Event. Subscribe before draining cold batches.
    pub fn opened_documents(&self) -> Event<Vec<PathBuf>> {
        self.opened.clone()
    }
    fn has_listeners(&self) -> bool {
        self.opened.subscriber_count() > 0
    }
    /// Feed one route's batch, suppressing only duplicates within this turn.
    pub fn deliver(&self, paths: Vec<PathBuf>) {
        let fresh: Vec<_> = {
            let mut seen = self.delivered_this_turn.borrow_mut();
            paths
                .into_iter()
                .filter(|path| seen.insert(path.clone()))
                .collect()
        };
        if fresh.is_empty() {
            return;
        }
        self.pending.borrow_mut().push_back(fresh);
        self.drain_pending();
    }
    /// Replay buffered batches after a listener is live, preserving boundaries.
    pub fn drain_pending(&self) {
        if !self.has_listeners() {
            return;
        }
        let pending = std::mem::take(&mut *self.pending.borrow_mut());
        for paths in pending {
            self.opened.fire(paths);
        }
    }
    /// Allow legitimate reopens in the next event-loop turn.
    pub fn end_turn(&self) {
        self.delivered_this_turn.borrow_mut().clear();
    }
}
impl Default for OpenDocsDrain {
    fn default() -> Self {
        Self::new()
    }
}

/// Subscribe the secondary-launch source to the same OPEN drain as native odoc.
/// Production registers this under its app-owned scope, before producers drain.
#[doc(hidden)]
pub fn build_secondary_launch_bridge<S>(source: &S, drain: Rc<OpenDocsDrain>) -> EventSubscription
where
    S: SingleInstanceService,
{
    source.secondary_launches().subscribe(move |args| {
        // Full argv on every platform, through the same URL/path parser as a
        // cold launch.
        let (links, paths) = openapp_platform::launch_routes::scan_launch_args(args);
        for link in links {
            openapp_platform::launch_routes::push_deep_link(link);
        }
        drain.deliver(paths);
        // The launch opened no window of its own, so the running app comes
        // forward: with no URL or document in the argv, that is all the user sees.
        openapp_platform::request_window_op(
            openapp_platform::focused_window().unwrap_or(openapp_platform::WindowId::MAIN),
            openapp_platform::WindowOp::Foreground,
        );
    })
}

/// What a launch is once it has asked for the single-instance lock.
#[doc(hidden)]
pub enum InstanceClaim {
    /// This launch holds the lock: it is the running instance. Dropping the
    /// lock releases it (and stops the forwarding listener).
    Primary(InstanceLock),
    /// Another launch holds the lock and accepted this launch's argv.
    Forwarded,
    /// The lock is held elsewhere (or could not be taken) and the argv could
    /// not be handed over; this launch runs on as a separate instance.
    Unguarded(openapp_platform::PlatformError),
}

/// Ask `service` for the per-app lock; when another launch holds it, hand it
/// `argv` (the full argv, `argv[0]` included). The one decision
/// [`WidgetApp::single_instance`] runs; test seams drive it with a mock service.
#[doc(hidden)]
pub fn claim_single_instance<S>(service: &S, app_id: &str, argv: &[String]) -> InstanceClaim
where
    S: SingleInstanceService + ?Sized,
{
    if let Some(lock) = service.try_acquire(app_id) {
        return InstanceClaim::Primary(lock);
    }
    match service.forward_args_to_primary(argv) {
        Ok(()) => InstanceClaim::Forwarded,
        Err(error) => InstanceClaim::Unguarded(error),
    }
}

/// The single-instance state of one app.
enum InstanceState {
    /// The app did not opt in.
    Off,
    /// Opted in; claimed under the app's identity when the launch runs.
    Requested,
    /// Claimed: the held lock (kept, never read, until the app drops), or
    /// `None` when the launch runs unguarded.
    Claimed { _lock: Option<InstanceLock> },
}

struct InboundLaunches {
    // A separate scope is independent of window/build scopes and drops with the app.
    _scope: Rc<SignalScope>,
    _secondary: EventSubscription,
    _documents: EventSubscription,
    document_input: Event<Vec<PathBuf>>,
    documents: Rc<OpenDocsDrain>,
    links_bound: std::cell::Cell<bool>,
    documents_bound: std::cell::Cell<bool>,
    instance: RefCell<InstanceState>,
    /// The host service a test claims through in place of the platform's.
    #[cfg(feature = "__test-support")]
    instance_service: RefCell<Option<Rc<dyn SingleInstanceService>>>,
}
impl InboundLaunches {
    fn new(source: &impl SingleInstanceService) -> Self {
        let scope = Rc::new(SignalScope::new());
        let documents = Rc::new(OpenDocsDrain::new());
        let input = Event::new();
        let receiver = scope.run(|| {
            let drain = Rc::clone(&documents);
            input.subscribe(move |paths: &Vec<PathBuf>| drain.deliver(paths.clone()))
        });
        let secondary = scope.run(|| build_secondary_launch_bridge(source, Rc::clone(&documents)));
        Self {
            _scope: scope,
            _secondary: secondary,
            _documents: receiver,
            document_input: input,
            documents,
            links_bound: std::cell::Cell::new(false),
            documents_bound: std::cell::Cell::new(false),
            instance: RefCell::new(InstanceState::Off),
            #[cfg(feature = "__test-support")]
            instance_service: RefCell::new(None),
        }
    }
}

/// The apps alive on this thread, in the order they were built, and what the
/// thread published before the first of them.
#[derive(Default)]
struct LiveApps {
    /// The published handles from before any live app was built; handed back
    /// when the last one ends.
    before: Option<openapp_i18n::PublishedLocale>,
    /// One entry per live app, oldest first. An app removes its own entry when
    /// it drops, so no entry outlives its app.
    services: Vec<std::rc::Weak<LocaleService>>,
}

thread_local! {
    /// The locale services of the apps alive on this thread. The last entry is
    /// the published one. Written by [`WidgetApp::new`] before it runs the view
    /// body, and by the app's drop.
    static LIVE_APPS: RefCell<LiveApps> = RefCell::new(LiveApps::default());
}

/// **The app's own locale service, from anywhere on the main thread** —
/// including the view body, which runs inside [`WidgetApp::new`] before the
/// app value exists. It is the service [`WidgetApp::locale_service`] hands out
/// (a handle sharing its signals), so a language switch through it moves the
/// strings and the direction of every `Auto` window:
///
/// ```no_run
/// use openapp::prelude::*;
///
/// let app = WidgetApp::new(|| {
///     // The body runs inside `WidgetApp::new`; the app's service is installed.
///     let language = openapp::app_locale_service().expect("built inside WidgetApp::new");
///     WidgetApp::root(text(format!("{} languages", language.available().len())))
/// });
/// # drop(app);
/// ```
///
/// `None` on a thread where no [`WidgetApp`] has been built, or after the app
/// that built it dropped. With two apps alive on one thread (a test), it is the
/// service of the one built last.
#[cfg_attr(debug_assertions, inline(never))]
pub fn app_locale_service() -> Option<LocaleService> {
    LIVE_APPS
        .with(|apps| {
            apps.borrow()
                .services
                .last()
                .and_then(std::rc::Weak::upgrade)
        })
        .map(|service| LocaleService::clone(&service))
}

/// **One app's place among the thread's published locales.** An app publishes
/// its service when it is built ([`WidgetApp::new`]). When it drops, the
/// publication goes to the app built last among those still alive, or, when it
/// was the only one, to what the thread published before any of them. Apps end
/// in any order (a test that mounts one window beside another): an app that
/// ended is never published again, so a window that outlives it reads a live
/// app's locale. A service published after this app's by other means stays.
struct LocalePublication {
    own: Rc<LocaleService>,
}

impl LocalePublication {
    /// Record `own`, just published, as the thread's newest app (outside
    /// [`WidgetApp::new`]'s generic body:
    /// tests/misc_12/conf_tls_outside_hot_patches.rs).
    #[cfg_attr(debug_assertions, inline(never))]
    fn enter(own: Rc<LocaleService>, before: openapp_i18n::PublishedLocale) -> Self {
        LIVE_APPS.with(|apps| {
            let mut apps = apps.borrow_mut();
            if apps.services.is_empty() {
                apps.before = Some(before);
            }
            apps.services.push(Rc::downgrade(&own));
        });
        Self { own }
    }
}

impl Drop for LocalePublication {
    #[cfg_attr(debug_assertions, inline(never))]
    fn drop(&mut self) {
        // This app leaves the list; if it was the newest, the publication goes
        // to the newest app left, or to what preceded them all.
        // `try_with`: an app can drop during thread teardown, after the list
        // is gone; nothing is published then.
        let successor = LIVE_APPS.try_with(|apps| {
            let mut apps = apps.borrow_mut();
            let own = Rc::as_ptr(&self.own);
            let position = apps
                .services
                .iter()
                .position(|service| std::ptr::eq(service.as_ptr(), own))?;
            let was_newest = position + 1 == apps.services.len();
            apps.services.remove(position);
            if !was_newest {
                return None;
            }
            match apps.services.last().and_then(std::rc::Weak::upgrade) {
                Some(newest) => Some(openapp_i18n::PublishedLocale::of(&newest)),
                None => apps.before.take(),
            }
        });
        // Outside the borrow: dropping the replaced handles may re-enter.
        if let Ok(Some(successor)) = successor {
            successor.restore_over(&self.own);
        }
    }
}

/// **The negotiation set of an app that declared no catalogs.**
///
/// ONE function with ONE call site ([`WidgetApp::new`]): the only place the
/// umbrella decides which locales an app that neither installed its own
/// translator nor called [`WidgetApp::translations`] negotiates against.
///
/// Following the native convention, such an app negotiates its
/// DEVELOPMENT LANGUAGE only — the source language of the framework's widget
/// catalogs, i.e. the first row of [`openapp_widgets::BUNDLED_WIDGET_CATALOGS`],
/// in negotiation form. A German, Japanese or Arabic system therefore leaves the
/// interface in that one language (its bundled dialog buttons included), while a
/// region of that language is still served (an en-GB system keeps British dates).
/// Every other bundled language is ONE line away:
/// `.translations(&[openapp::BUNDLED_WIDGET_CATALOGS])`.
///
/// No locale is written here: the language is read from the table.
fn undeclared_app_locales() -> Vec<Locale> {
    let development_language: Vec<Locale> = openapp_i18n::static_root_locales(BUNDLED_LAYER)
        .into_iter()
        .take(1)
        .collect();
    negotiation_locales(&development_language)
}

/// The framework's widget catalogs — the layer every app's catalogs sit on
/// ([`WidgetApp::translations`]).
const BUNDLED_LAYER: &[&[(&str, &str)]] = &[
    openapp_widgets::BUNDLED_WIDGET_CATALOGS,
    openapp_scene::BUNDLED_SCENE_CATALOGS,
];

/// **Where an app's catalogs come from** — the one argument of
/// [`WidgetApp::translations`].
///
/// A slice or array of static tables converts into [`Catalogs::Static`], so
/// `app.translations(&[APP_CATALOGS])` needs no wrapper.
///
/// The enum has the same shape on every host and feature set
/// (`#[non_exhaustive]`): [`Catalogs::Watched`] exists
/// without the `hot-reload` feature too — it then loads the directory
/// once (a no-op watcher) instead of following edits.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum Catalogs<'a> {
    /// Compiled-in `(bcp47 tag, ftl source)` tables, highest priority first (the
    /// [`openapp_i18n::FluentTranslator::from_static_roots`] shape).
    Static(&'a [&'a [(&'a str, &'a str)]]),
    /// A catalog directory `<dir>/<bcp47>/*.ftl`. With the `hot-reload`
    /// feature it is watched: an edited `.ftl` applies on the next event-loop
    /// turn (the runtime drains the one reload queue). Without the feature the
    /// directory is loaded ONCE at [`WidgetApp::translations`] — the same
    /// catalogs, no live reload (the documented no-op watcher).
    /// `locales` are the directory's catalog tags in table order — the order
    /// that picks a language's default region (see
    /// [`openapp_i18n::negotiation_locales`]). Built with [`Catalogs::watched`].
    #[non_exhaustive]
    Watched {
        /// The catalog root.
        dir: PathBuf,
        /// The catalog tags, in table order.
        locales: Vec<Locale>,
    },
}

impl Catalogs<'static> {
    /// A watched catalog directory (see [`Catalogs::Watched`]); available on
    /// every feature set.
    pub fn watched(dir: impl Into<PathBuf>, locales: impl IntoIterator<Item = Locale>) -> Self {
        Catalogs::Watched {
            dir: dir.into(),
            locales: locales.into_iter().collect(),
        }
    }
}

impl<'a> From<&'a [&'a [(&'a str, &'a str)]]> for Catalogs<'a> {
    fn from(roots: &'a [&'a [(&'a str, &'a str)]]) -> Self {
        Catalogs::Static(roots)
    }
}

impl<'a, const N: usize> From<&'a [&'a [(&'a str, &'a str)]; N]> for Catalogs<'a> {
    fn from(roots: &'a [&'a [(&'a str, &'a str)]; N]) -> Self {
        Catalogs::Static(roots)
    }
}

/// **The default async [`Spawner`] [`WidgetApp::new`] installs.**
///
/// Under the umbrella's `async-tokio` feature this is [`openapp_async::tokio_spawner`] — and
/// `async-tokio` is now in the umbrella `default` set (see the umbrella
/// `Cargo.toml`), so a stock `WidgetApp::new` gets the REAL off-thread
/// executor out of the box and `spawn_blocking` actually runs off the UI
/// thread. With `async-smol` alone it selects smol; Tokio takes precedence
/// when both are enabled. Only a build with neither runtime falls back
/// to [`openapp_async::noop_spawner`] — whose `spawn_blocking` runs
/// synchronously INLINE on the caller (warning once) and whose `spawn_local`
/// panics with its documented diagnostic until the app opts into a real
/// executor via [`WidgetApp::with_spawner`]. Either way the install wires the
/// process-global `MainThreadProxy` + the REAL event-loop waker (through
/// [`openapp_widget::install_async_spawner`]), so
/// [`main_thread_post`](openapp_async::main_thread_post) and the per-frame
/// drain work for EVERY `openapp::WidgetApp` app out of the box.
///
/// [`Spawner`]: openapp_async::Spawner
#[cfg(feature = "async-tokio")]
fn default_async_spawner() -> std::sync::Arc<dyn openapp_async::Spawner> {
    openapp_async::tokio_spawner()
}

/// Non-`async-tokio` arm of [`default_async_spawner`] — see the gated
/// sibling above for the full contract.
#[cfg(all(not(feature = "async-tokio"), feature = "async-smol"))]
fn default_async_spawner() -> std::sync::Arc<dyn openapp_async::Spawner> {
    openapp_async::smol_spawner()
}

/// No async feature: retain the explicit, diagnostic no-executor fallback.
#[cfg(not(any(feature = "async-tokio", feature = "async-smol")))]
fn default_async_spawner() -> std::sync::Arc<dyn openapp_async::Spawner> {
    openapp_async::noop_spawner()
}

/// Auto-installing wrapper around [`openapp_widget::WidgetApp`].
///
/// The app owner every umbrella app builds: it installs the framework
/// defaults (see [`install_default_factories`]) before the first widget is
/// built, so text-bearing widgets work without app-side setup.
///
/// # Construction
///
/// [`Self::new`] is the canonical entry-point. It calls
/// [`install_default_factories`] BEFORE forwarding `body` to
/// [`openapp_widget::WidgetApp::new`]. Apps that want a custom
/// factory install it BEFORE calling [`Self::new`] (the install
/// hooks are `OnceLock`-backed; only the first installer wins).
///
/// # Surface
///
/// Every method an app calls is written on this type; nothing is reached
/// through the inner orchestrator (there is no `Deref`). Per-window
/// configuration rides the window's
/// [`WindowConfig`](openapp_platform::WindowConfig) (frame restore, layout
/// direction, theme intent) and reads back on its
/// [`WindowHandle`](openapp_platform::WindowHandle); the menu bar's
/// presentation is [`Self::menu_bar_presentation`].
///
/// Framework tests reach the inner orchestrator (its per-window runtimes)
/// through the doc-hidden, __test-support `inner()` / `inner_mut()` doors.
///
/// # App trait
///
/// [`openapp_platform::App`] is implemented for this newtype by
/// forwarding every method to the inner [`openapp_widget::WidgetApp`].
/// [`openapp_platform::run_app`] accepts the newtype unchanged.
///
/// # Platform services
///
/// The newtype owns the host's service bundle, installed once at
/// [`Self::new`]. The three services that register with the OS (power, locale,
/// notification) are `None` where they cannot be constructed — off the macOS
/// main thread, which is where a headless test builds its app; Linux power is
/// also `None` without logind. Single instance constructs on every thread. The app reaches the installed
/// notification and power services through [`Self::notifications`] and
/// [`Self::power`], and opts into single-instance with
/// [`Self::single_instance`].
///
/// The power service pauses animations: it is installed on the main window's
/// runtime at [`Self::new`] and on every later window's runtime as it opens —
/// one shared service, one subscription per window.
///
/// The locale source feeds ONE app-global [`LocaleService`] through one bridge
/// effect: the ordered OS preference list is re-negotiated against the app's
/// catalogs and written to the active-locale signal. Locale is process-global,
/// so the bridge is installed once, not per window.
///
/// Inbound launch Events are app-global. URL payloads are buffered by the platform
/// routes until listeners are live; document routes converge in one deduplicating
/// drain. Internal subscriptions use an app-owned scope, independent of windows.
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct WidgetApp {
    /// Inner orchestrator from `openapp-widget`. Owns the per-window
    /// arena + signal scope + runtime registry. Drops first per the
    /// type-level rustdoc Drop-ordering contract.
    inner: openapp_widget::WidgetApp,
    /// The host's platform services, installed once at [`Self::new`] through
    /// [`openapp_platform_services::install_platform_defaults`]. The umbrella's bridges (power →
    /// animation pause, locale → `LocaleService`, url → inbound Events,
    /// single-instance → secondary launch) read their sources from this owned bundle.
    /// The three main-thread-affine services (power, locale, notification)
    /// are `None` off the macOS main thread (see `PlatformServices`).
    services: PlatformServices,
    /// The one app-global locale bridge effect.
    /// Reads the locale source's `locales_signal()` and pushes the ordered
    /// OS preference list into `locale_service.set_system_preferences`.
    /// `Some` whenever a locale source was constructed (always, except the
    /// macOS off-main path), until the first simulated locale input detaches it.
    /// During native use, drops AFTER `inner`/`power` and BEFORE `locale_service` /
    /// `locale` per the Drop-ordering contract.
    locale_bridge: Option<EffectHandle>,
    // The first simulated locale input detaches native forwarding and clears its region seed.
    locale_inputs_simulated: bool,
    /// The app-global active-locale service.
    /// `Rc`-shared with the bridge effect (the effect captures a clone).
    /// Owns the active-locale `Signal<Locale>` + derived layout-direction
    /// signal that translator / formatters / `LayoutDirection` subscribe to.
    /// Drops after `locale_bridge`, before `locale`.
    locale_service: Rc<LocaleService>,
    /// Hands the thread's published locale back when the app drops.
    locale_publication: LocalePublication,
    /// App-lifetime inbound subscriptions, cold batches and dedup state.
    launches: InboundLaunches,
    /// The startup splash ([`Self::with_splash`]).
    splash: StartupSplash,
}

/// The startup splash of one app: pending until `run_app` configures the
/// app's own window, then open until that window's first frame.
#[derive(Default)]
struct StartupSplash {
    pending: RefCell<Option<openapp_widgets::SplashScreen>>,
    shown: RefCell<Option<openapp_widgets::SplashHandle>>,
}

impl WidgetApp {
    /// Insert `widget` as a ROOT-candidate into the live build session and
    /// return its typed [`openapp_widget::build_arena::Child`] id — the
    /// façade delegate of [`openapp_widget::WidgetApp::root`], so umbrella consumers write
    /// `WidgetApp::new(|| WidgetApp::root(...))` without importing the
    /// inner type.
    ///
    /// # Panics
    ///
    /// Panics when called OUTSIDE a build session — see the inner method.
    pub fn root(widget: impl Widget + 'static) -> openapp_widget::build_arena::Child {
        openapp_widget::WidgetApp::root(widget)
    }

    /// Build a fresh orchestrator whose [`WindowId::MAIN`] window's widget
    /// tree is CONSTRUCTED by `build` under a live build session, mirroring
    /// the inner [`openapp_widget::WidgetApp::new`]. Auto-installs the default
    /// `TextModelRegistry` factory BEFORE the inner `new` runs the build
    /// closure. Once the build has run, it gives every window the framework's
    /// find bar ([`crate::find_bar_surface`]; [`Self::with_find_bar`] replaces
    /// it) and the framework's drawn menu bar.
    ///
    /// Also auto-installs the default async spawner with the real
    /// event-loop waker:
    /// `tokio_spawner()` under `async-tokio` (including when both runtimes
    /// are enabled), `smol_spawner()` under `async-smol` alone, and
    /// [`noop_spawner`](crate::noop_spawner) with neither. The no-runtime
    /// `spawn_local` refusal names both features; [`Self::with_spawner`]
    /// can also install a custom executor.
    ///
    /// The window keeps `build` and runs it again for a hot-reload rebuild
    /// (`request_rebuild`, `hot-reload` feature): state created inside resets,
    /// state created outside and moved in survives.
    pub fn new(build: impl Fn() -> openapp_widget::build_arena::Child + 'static) -> Self {
        Self::assemble(|| openapp_widget::WidgetApp::new(build))
    }

    /// Test-support: [`Self::new`] with a one-shot body that is never kept,
    /// so the window never rebuilds — for tests that mount a widget value or
    /// a borrowing closure.
    #[cfg(feature = "__test-support")]
    #[doc(hidden)]
    pub fn new_once(build: impl FnOnce() -> openapp_widget::build_arena::Child) -> Self {
        Self::assemble(|| openapp_widget::WidgetApp::new_once(build))
    }

    /// The shared setup around the inner app `mount` builds.
    fn assemble(mount: impl FnOnce() -> openapp_widget::WidgetApp) -> Self {
        // Class E #24 closure: auto-install the default factories
        // before the inner `WidgetApp::new` walks `body` through
        // `WidgetArena::insert_dyn`. Without this call, text-bearing
        // widgets (e.g., `TextField` inside `FormDialog`) call
        // `TextModelId::from_token` on a `NoopTextModelRegistry`'s
        // zero-token and panic. Both installs are idempotent
        // (`OnceLock::set`-backed) so apps that pre-installed a
        // custom factory before reaching this constructor still win.
        //
        // P3.3.14b mechanism-witness audit hook: when the environment
        // variable `OPENAPP_DISABLE_AUTO_INSTALL_DEFAULT_FACTORIES` is
        // set to `1`, the auto-install line is SKIPPED. This exposes
        // the Class E #24 fix1 mechanism to the
        // `cargo xtask audit-mechanism-witness --strict` audit step:
        // under simulated revert the sibling diagnostic test
        // (`widget_app_new_auto_installs_default_factories`) panics
        // at `TextModelId::from_token` exactly as it did pre-fix1,
        // proving the auto-install line IS the load-bearing mechanism.
        // Production-side cost: a single `std::env::var` lookup at
        // `WidgetApp::new` time. The check is gated to release builds
        // as well as debug; the env var is namespaced `OPENAPP_` to
        // avoid collision with arbitrary host environments.
        let skip = openapp_env::env_flag(
            "OPENAPP_DISABLE_AUTO_INSTALL_DEFAULT_FACTORIES",
            openapp_env::Default::Off,
        );
        if !skip {
            install_default_factories();
        }

        // Async-audit-fix 2026-06-10 (deficiency A2,
        // docs/openapp-async-deficiency.md): install the default async
        // spawner + the REAL main-thread waker (ARCH §13.2 "one-line
        // setup" — the umbrella's `WidgetApp::new` IS the line). Runs on
        // the constructing (main) thread, before any widget body code
        // could spawn. `install_async_spawner` re-records the
        // thread-local `Spawner` slot on every call, so a subsequent
        // `.with_spawner(...)` chain replaces this default; the
        // process-global `MainThreadProxy` (and its waker) is
        // first-install-wins, which keeps `main_thread_post` + the
        // per-frame drain stable across re-installs.
        openapp_widget::install_async_spawner(default_async_spawner());

        // Launch lane C: the runtime URL door a link's `Url` target opens
        // through — the OS hand-off (`crate::open_url`), installed here by
        // the platform layer so openapp-widgets never names the umbrella.
        openapp_widget::install_url_opener(crate::open_url);

        // Card `w5-85` (defect 2): the platform services, the locale service and
        // its bridge are installed BEFORE the inner build. The build runs
        // eagerly (`scope_run(build)`), and every locale-derived label
        // subscribes to `strings_locale_signal()` while it is built — a service
        // installed afterwards published a NEW slot the labels never saw, so no
        // label followed the live locale (and the next app in a process
        // inherited the previous one's).
        // The platform services are installed HERE, once, through the
        // cross-platform bundle — one arm on every host; the per-platform
        // decision lives in
        // `openapp_platform_services::install_platform_defaults`. The three
        // main-thread-affine services are `None` off the macOS main thread
        // (headless tests); each bridge below is built only when its service
        // exists. Apps reach the installed notification and power services
        // through [`Self::notifications`] / [`Self::power`].
        let services = install_platform_defaults();

        // C7 (`p5i18n-13`) closure — construct the platform locale source and
        // install the ONE app-global bridge effect (DD6: app-global ONCE, NOT
        // a per-Runtime fan-out like power — locale is process-global state).
        //
        // The app-global `LocaleService` is owned HERE (seeded EN_US + the
        // negotiation form of the installed catalogs, card `w5-85`) and
        // `Rc`-shared with
        // the bridge effect. The bridge effect reads the source's
        // `locales_signal()` (subscribing) and forwards the ordered OS
        // preference list into `LocaleService::set_system_preferences`, which
        // re-negotiates (RFC-4647) and writes the active-locale signal. The
        // effect's registration run fires once, negotiating the source's
        // initial OS list into the active locale immediately.
        //
        // The bridge effect uses the process-global main-thread signal runtime
        // (the same one `install_power_service` uses); the service signals +
        // the effect live in the thread-local default scope (never disposed),
        // so they persist for the app's lifetime while the `WidgetApp` owns the
        // source, service, and `EffectHandle`.
        //
        // **P5.3-02 (D1) — `root_effect()` makes the app-lifetime intent
        // EXPLICIT.** Under the scope-owned-by-default semantics a plain
        // `effect()` is swept when its owning scope drops. This bridge is
        // app-global (outlives every window/build), so it is registered via
        // `root_effect()`, which homes it in the never-disposed root/default
        // scope regardless of any active scope — robust even if `WidgetApp::new`
        // is ever constructed inside a `SignalScope`. The returned
        // `EffectHandle` (held in `locale_bridge`) still allows explicit early
        // dispose.
        // Card `w5-85`: an app that installed its own translator negotiates its
        // catalogs; otherwise (the framework default filled the slot, or no
        // translator at all) the undeclared default applies. Keyed on the
        // installed translator's origin, never on "a translator is present" —
        // that also holds for the framework default a previous app installed.
        let app_declared_catalogs = openapp_i18n::is_translator_installed()
            && !openapp_i18n::installed_translator_is_default();
        let available = if app_declared_catalogs {
            negotiation_locales(&installed_translator_locales())
        } else {
            undeclared_app_locales()
        };
        // This app becomes the thread's published one until it drops; what
        // was published before it is captured ahead of the install. The view
        // body below reaches the service through `app_locale_service`.
        let before = openapp_i18n::PublishedLocale::current();
        let locale_service = Rc::new(install_locale_service_with_available(
            Locale::EN_US,
            available,
        ));
        let locale_publication = LocalePublication::enter(Rc::clone(&locale_service), before);
        let locale_bridge = services.locale.as_ref().map(|src| {
            let locales = src.locales_signal();
            let region = src.region_signal();
            let service = Rc::clone(&locale_service);
            guarded_root_effect(move || {
                // Subscribe to the source signals (read them) and forward the
                // user's region setting (card `w5-87`) and the ordered
                // preference list into the service intakes — the genuine bridge
                // hop driving re-negotiation NOW.
                let prefs = locales.get();
                let reported = region.get();
                service.set_system_region(reported.as_deref());
                service.set_system_preferences(&prefs);
            })
        });

        // w5-148 — every window opens the framework's find bar on ⌘F (find is
        // a window capability; `Self::with_find_bar` replaces it).
        let mut inner = mount().with_find_bar(openapp_widgets::find_bar_surface);
        // api-deref-removal: the framework's drawn bar (`MenuBarPresentation::Drawn`,
        // the default; `Native`'s stand-in where no native bar exists).
        if !skip {
            inner = inner.with_drawn_menu_bar(openapp_widget::MenuBarFactory::new(|_, _| {
                Box::new(openapp_widgets::MenuBar::auto())
            }));
        }
        // Card `w5-89` — an `Auto` window follows the locale service's reading
        // direction: the service is the ONE producer, the inner app reads it.
        inner.follow_locale_direction(locale_service.layout_direction_signal());

        // P3.5.14 closure — construct the platform power service and
        // install it on the freshly-allocated MAIN runtime. The
        // service is OWNED by this newtype so its lifetime spans the
        // whole app run; per-window subscriptions (one per Runtime)
        // are reactive `effect` closures inside
        // `Runtime::install_power_service` that clone the
        // `Signal<PowerState>` out of the service into their capture
        // set — see `crates/openapp-widget/src/runtime.rs:939-979`.
        //
        // Idempotency: `Runtime::install_power_service` documents
        // "calling more than once replaces the prior effect handle"
        // (runtime.rs:916-920); the orchestrator never double-installs
        // on the same Runtime — the MAIN install runs exactly once here
        // and subsequent windows install exactly once each in
        // `App::create_window` / `App::window_created`.
        //
        // P3.5.14 mechanism-witness audit hook: when the environment
        // variable `OPENAPP_DISABLE_POWER_SERVICE_INSTALL` is set to
        // `1`, the per-runtime install is SKIPPED but the
        // `PlatformPowerService` is still constructed and owned
        // (Drop-order discipline unchanged). This exposes the
        // P3.5.14 F-1 mechanism to the
        // `cargo xtask audit-mechanism-witness --strict` audit step:
        // under simulated revert the sibling D2 ship-gate test
        // (`seam_p3_5_14_d2_axis_independence_four_transition`) is
        // unaffected because that test installs its own
        // `MockPowerService` via `runtime.install_power_service(&power)`
        // explicitly — the env-var gate only bypasses the orchestrator-
        // owned install path. The audit hook keeps the env-var
        // surface uniform with the Class E #24 fix1 pattern above.
        // The ONE bundle, installed before the build, is the one every bridge
        // reads and the one this app owns.
        let skip_power = openapp_env::env_flag(
            "OPENAPP_DISABLE_POWER_SERVICE_INSTALL",
            openapp_env::Default::Off,
        );
        if !skip_power {
            if let Some(service) = services.power.as_ref() {
                // The app's own window (card w6-06a): the inner app declares it.
                let primary = inner.primary_window();
                if let Some(runtime) = inner.runtime_mut(primary) {
                    runtime.install_power_service(service);
                }
            }
        }

        let launches = InboundLaunches::new(&services.single_instance);

        Self {
            inner,
            services,
            locale_bridge,
            locale_inputs_simulated: false,
            locale_service,
            locale_publication,
            launches,
            splash: StartupSplash::default(),
        }
    }

    /// Build the app's observable state once, then the window body that
    /// borrows it, both in the app's real mount session. A hot-reload rebuild
    /// reruns `body` with the same state, so the returned handle stays the one
    /// the window reads.
    ///
    /// # What owns the state
    ///
    /// `state` runs inside the main window's scope: not the body's scope,
    /// which a rebuild replaces, and not an application-wide one. What the
    /// closure registers there (an [`effect`](crate::effect), an
    /// [`Event::listen`](crate::Event::listen), a scoped task or resource, a
    /// timer) is owned by the main window. It survives a hot-reload rebuild,
    /// and it ends when the main window closes, even while other windows of
    /// the application stay open. The values in `S` are handles: a signal
    /// `S` holds stays readable and writable as long as a handle exists;
    /// only what was registered to run stops.
    ///
    /// State whose effects must outlive the main window is registered under
    /// an owner the application keeps: a [`SignalScope`](crate::SignalScope)
    /// held in `S` (`scope.run(|| ..)`), or
    /// [`root_effect`](crate::root_effect).
    ///
    /// # Panics
    ///
    /// As [`Self::new`]: its build session runs `state`, then `body`, before it returns.
    pub fn build<S: Clone + 'static>(
        state: impl FnOnce() -> S,
        body: impl Fn(&S) -> openapp_widget::build_arena::Child + 'static,
    ) -> (Self, S) {
        let mut kept = None;
        let app = Self::assemble(|| {
            let (inner, value) = openapp_widget::WidgetApp::build(state, body);
            kept = Some(value);
            inner
        });
        (app, kept.expect("app build ran"))
    }

    /// Apply the app's live Light / Dark / Auto choice.
    pub fn appearance(
        self,
        appearance: impl Into<openapp_widget::MaybeSignal<openapp_widget::Appearance>>,
    ) -> Self {
        Self {
            inner: self.inner.appearance(appearance),
            ..self
        }
    }

    /// Brand the resolved appearance; the inner owner retains the projection.
    pub fn brand(self, brand: impl Fn(&mut Theme) + 'static) -> Self {
        Self {
            inner: self.inner.brand(brand),
            ..self
        }
    }

    /// **Install a custom async [`Spawner`](openapp_async::Spawner),
    /// replacing the default [`Self::new`] installed.**
    ///
    /// ```ignore
    /// let app = openapp::WidgetApp::new(body)
    ///     .with_spawner(openapp::tokio_spawner());
    /// openapp::run_app(openapp::WindowConfig::default(), app)?;
    /// ```
    ///
    /// Forwards to [`openapp_widget::install_async_spawner`], which wires
    /// the REAL event-loop waker (`openapp_platform::wake_event_loop`)
    /// through `openapp_async::install_spawner_with_waker`. Only the
    /// thread-local `Spawner` slot is re-recorded by a repeat install;
    /// the process-global `MainThreadProxy` + waker from [`Self::new`]'s
    /// default install stay in place (first-install-wins, per the
    /// openapp-async install contract).
    ///
    /// Returns `self` so the chain stays on the newtype (mirrors
    /// [`Self::theme`] / [`Self::with_detached`]).
    pub fn with_spawner(self, spawner: std::sync::Arc<dyn openapp_async::Spawner>) -> Self {
        openapp_widget::install_async_spawner(spawner);
        self
    }

    /// **Declare the app's catalogs** — the one door to the
    /// locales an app ships, whether its catalogs are compiled in or watched on
    /// disk ([`Catalogs`]).
    ///
    /// ```ignore
    /// // compiled in: (bcp47 tag, ftl source) tables, highest priority first
    /// app.translations(&[APP_CATALOGS]);
    /// // on disk, hot-reloaded: <dir>/<bcp47>/*.ftl, the tags in table order
    /// app.translations(Catalogs::watched("i18n", [Locale::EN_US, "de".parse()?]));
    /// ```
    ///
    /// Both sources layer the framework's widget catalogs
    /// ([`openapp_widgets::BUNDLED_WIDGET_CATALOGS`]) UNDER the app's — an app key
    /// wins, a widget key the app does not define still resolves — and a watched
    /// directory rebuilds the SAME layering on every reload. The translator follows
    /// the active locale.
    ///
    /// The negotiation set is the APP's catalogs — there is no second list: it is
    /// [`openapp_i18n::negotiation_locales`] of the app's catalog locales (a
    /// directory's and the same catalogs as static tables negotiate the same set).
    /// An app declaring `[en-US, de]` negotiates `fr-FR` to English and `de-AT` to
    /// `de-AT` (the bundled German widget strings fill the keys the app does not
    /// define). The OS preference list already received is re-negotiated against
    /// the new set, and every locale-derived label re-resolves against the new
    /// translator.
    ///
    /// **Every bundled language, one line.** An app with no catalogs of its own
    /// stays in its development language (see [`WidgetApp::new`]); passing the
    /// framework's own table opts it into every language the framework ships a
    /// widget catalog for, and makes that table its negotiation set:
    ///
    /// ```no_run
    /// use openapp::{WidgetApp, BUNDLED_WIDGET_CATALOGS};
    ///
    /// let app = WidgetApp::new(|| WidgetApp::root(openapp::text("Hello")))
    ///     .translations(&[BUNDLED_WIDGET_CATALOGS]);
    /// # drop(app);
    /// ```
    ///
    /// Replaces any translator installed before (the REPLACEABLE
    /// [`openapp_i18n::install_translator`] contract).
    ///
    /// # Panics
    ///
    /// On a malformed compiled-in catalog (as
    /// [`openapp_i18n::FluentTranslator::from_static_roots`]), and — for a watched
    /// directory — when its initial `.ftl` set fails to parse or the watcher cannot
    /// start: a missing or broken catalog directory at startup is a programmer
    /// error, like a broken compiled-in one. Without the `hot-reload`
    /// feature a [`Catalogs::Watched`] directory is loaded once here, with the
    /// same panics for a broken set, and never watched.
    pub fn translations<'a>(self, catalogs: impl Into<Catalogs<'a>>) -> Self {
        let app_locales = match catalogs.into() {
            Catalogs::Static(roots) => {
                let mut layered: Vec<&[(&str, &str)]> = roots.to_vec();
                // The bundled layer once: an app opting into the framework's
                // catalogs passes the table itself.
                for layer in BUNDLED_LAYER {
                    if !layered.contains(layer) {
                        layered.push(layer);
                    }
                }
                openapp_i18n::install_translator(std::rc::Rc::new(
                    openapp_i18n::FluentTranslator::from_static_roots(&layered),
                ));
                openapp_i18n::static_root_locales(roots)
            }
            #[cfg(feature = "hot-reload")]
            Catalogs::Watched { dir, locales } => {
                openapp_i18n::watch_translator(
                    &locales,
                    std::slice::from_ref(&dir),
                    BUNDLED_LAYER,
                    &self.locale_service,
                )
                .unwrap_or_else(|e| {
                    panic!(
                        "WidgetApp::translations: the catalogs at {} did not load: {e}",
                        dir.display()
                    )
                });
                locales
            }
            // The no-op watcher (api-host-neutral): the same directory, loaded
            // once, on top of the bundled layer; edits are not followed.
            #[cfg(not(feature = "hot-reload"))]
            Catalogs::Watched { dir, locales } => {
                let translator = openapp_i18n::FluentTranslator::from_layers(
                    &locales,
                    std::slice::from_ref(&dir),
                    BUNDLED_LAYER,
                )
                .unwrap_or_else(|e| {
                    panic!(
                        "WidgetApp::translations: the catalogs at {} did not load: {e}",
                        dir.display()
                    )
                });
                openapp_i18n::install_translator(std::rc::Rc::new(translator));
                locales
            }
        };
        self.locale_service
            .set_available(negotiation_locales(&app_locales));
        self
    }

    /// Install an app-wide [`openapp_text::FontCollection`] consulted
    /// by EVERY text tier — Text, TextField/TextArea, RichDocArea, menus, and
    /// the widget measure memo.
    ///
    /// Build `fc` with app-bundled faces
    /// ([`openapp_text::FontCollection::register_font`]) and, where a document
    /// names a font the host may lack, family aliases
    /// ([`openapp_text::FontCollection::set_family_alias`], e.g.
    /// `("Calibri", "Carlito")`). After this call, naming a bundled / aliased
    /// family in [`crate::TextStyle::font_family`] shapes against the installed
    /// face across the whole app — so the live editor and an export driven from
    /// the same collection agree on line breaks. The alias is a shaper-side
    /// substitution only; it never leaks into a document model.
    ///
    /// Call it in the builder chain, before the app is handed to
    /// [`run_app`](crate::run_app) — e.g.
    /// `run_app(config, WidgetApp::new(body).with_font_collection(fc))`. The install is
    /// honoured even though [`Self::new`] eagerly ran the build closure (which
    /// may already have shaped text): a late install bumps the measure memo's
    /// install generation, so the memo drops any pre-install measurement and the
    /// live tier re-shapes against the installed collection (see
    /// [`openapp_text::install_font_collection`]). This builder returns `Self`
    /// unchanged (the collection lives in the process-thread font registry, not
    /// on the app), so the newtype chain stays intact like [`Self::with_spawner`].
    ///
    /// Apps that build their widget tree OUTSIDE this constructor (a custom
    /// [`App`](openapp_platform::app::App) impl) install the same
    /// collection through the umbrella-root [`crate::install_font_collection`]
    /// free function.
    pub fn with_font_collection(self, fc: openapp_text::FontCollection) -> Self {
        openapp_text::install_font_collection(&fc);
        self
    }

    /// Register a per-window body factory. Wraps
    /// [`openapp_widget::WidgetApp::with_per_window_body`] so the
    /// builder chain stays on the newtype.
    pub fn with_per_window_body<F>(self, factory: F) -> Self
    where
        F: Fn(WindowId) -> Box<dyn Widget> + 'static,
    {
        Self {
            inner: self.inner.with_per_window_body(factory),
            services: self.services,
            locale_bridge: self.locale_bridge,
            locale_inputs_simulated: self.locale_inputs_simulated,
            locale_service: self.locale_service,
            locale_publication: self.locale_publication,
            launches: self.launches,
            splash: self.splash,
        }
    }

    /// Set the one app ID for persisted values and window-geometry save/restore.
    /// Wraps [`openapp_widget::WidgetApp::with_app_id`].
    ///
    /// **Why the façade must mirror this builder.** Every app-facing method
    /// is written on the façade (there is no `Deref` to the inner type), and a
    /// consuming builder must return the façade type. Without this wrapper, a
    /// caller chaining `openapp::WidgetApp::new(..).with_app_id(..)` would
    /// receive the inner `openapp_widget::WidgetApp` type, breaking
    /// subsequent façade-typed chains. See the inner method's rustdoc for
    /// the TLS-priming semantics + the `app_data_dir(app_id)` root it
    /// persists under.
    ///
    /// # Errors
    /// See [`openapp_widget::WidgetApp::with_app_id`].
    pub fn with_app_id(self, app_id: &str) -> Result<Self, openapp_platform::PlatformError> {
        Ok(Self {
            inner: self.inner.with_app_id(app_id)?,
            services: self.services,
            locale_bridge: self.locale_bridge,
            locale_inputs_simulated: self.locale_inputs_simulated,
            locale_service: self.locale_service,
            locale_publication: self.locale_publication,
            launches: self.launches,
            splash: self.splash,
        })
    }

    /// Install a theme signal. Wraps
    /// [`openapp_widget::WidgetApp::theme`].
    pub fn theme(self, signal: impl Into<openapp_signals::ReadSignal<Theme>>) -> Self {
        Self {
            inner: self.inner.theme(signal),
            services: self.services,
            locale_bridge: self.locale_bridge,
            locale_inputs_simulated: self.locale_inputs_simulated,
            locale_service: self.locale_service,
            locale_publication: self.locale_publication,
            launches: self.launches,
            splash: self.splash,
        }
    }

    /// Opt out of theme installation. Wraps
    /// [`openapp_widget::WidgetApp::no_theme`].
    ///
    /// **Why the façade must mirror this builder.** Every app-facing method
    /// is written on the façade (there is no `Deref` to the inner type), and a
    /// consuming builder must return the façade type. Without this wrapper, a
    /// caller chaining `openapp::WidgetApp::new(..).no_theme()` would
    /// receive the inner `openapp_widget::WidgetApp` type, breaking
    /// subsequent façade-typed chains.
    pub fn no_theme(self) -> Self {
        Self {
            inner: self.inner.no_theme(),
            services: self.services,
            locale_bridge: self.locale_bridge,
            locale_inputs_simulated: self.locale_inputs_simulated,
            locale_service: self.locale_service,
            locale_publication: self.locale_publication,
            launches: self.launches,
            splash: self.splash,
        }
    }

    /// Set the application-wide synchronous quit policy.
    /// Cancel to confirm or save with windows alive, then request quit again.
    pub fn quit_policy(mut self, policy: openapp_platform::QuitPolicy) -> Self {
        self.inner = self.inner.quit_policy(policy);
        self
    }

    /// Register one-shot final cleanup for a committed deliberate quit.
    /// Runs after all window/runtime teardown while the app scope remains alive.
    /// Session query approval and cancellation do not run cleanup. The last hook wins.
    pub fn on_final_teardown<F>(self, teardown: F) -> Self
    where
        F: FnOnce() + 'static,
    {
        Self {
            inner: self.inner.on_final_teardown(teardown),
            services: self.services,
            locale_bridge: self.locale_bridge,
            locale_inputs_simulated: self.locale_inputs_simulated,
            locale_service: self.locale_service,
            locale_publication: self.locale_publication,
            launches: self.launches,
            splash: self.splash,
        }
    }

    /// Inbound deep links, once per occurrence in FIFO order at reactive flush.
    /// Subscribe before running the app. Cold payloads remain buffered until a
    /// listener is live; a subscriber added after a fire does not replay it.
    ///
    /// Every host delivers the same set: a URL the OS opens with this app, and
    /// every URL in the launch arguments of this or a forwarded later launch,
    /// whatever its scheme and whether or not this run called
    /// [`UrlService::register_scheme`](crate::UrlService::register_scheme) (an
    /// app usually registers its scheme at install time). A `file:` URL arrives
    /// on [`Self::opened_documents`] instead. Match the scheme you handle and
    /// ignore the rest.
    ///
    /// This is the one inbound door: the stream is owned by the installed
    /// service bundle; no constructible URL handle carries one.
    pub fn deep_links(&self) -> Event<Url> {
        self.services.deep_links()
    }

    /// Inbound document gestures. Each Vec remains one ordered event, with
    /// duplicate paths suppressed across native/secondary routes in one turn.
    /// `listen` keeps the listener for the life of the current scope, with
    /// nothing to hold; `subscribe` returns a guard for an earlier end. Late
    /// listeners receive buffered cold batches on the next app pump, not
    /// occurrences already fired.
    pub fn opened_documents(&self) -> Event<Vec<PathBuf>> {
        self.launches.documents.opened_documents()
    }

    /// **Run as the one instance of this app (opt-in).** Keyed on the app's
    /// identity ([`Self::with_app_id`]), which is read when the launch runs, so
    /// the two builders go in either order:
    ///
    /// ```ignore
    /// let app = WidgetApp::new(body).with_app_id("com.example.notes")?.single_instance();
    /// openapp::run_app(WindowConfig::default(), app)?;
    /// ```
    ///
    /// When [`run_app`](crate::run_app) starts — before any window opens — the
    /// launch asks the host for the per-app lock:
    ///
    /// - **First launch:** it takes the lock and keeps it until the app exits,
    ///   and the host starts listening for later launches.
    /// - **A later launch:** it hands its full argv to the running instance, and
    ///   `run_app` returns `Ok(())` without opening a window; the app value is
    ///   dropped, so its destructors run and `main` returns normally. The
    ///   running instance receives the argv's URLs on [`Self::deep_links`] and
    ///   its document paths on [`Self::opened_documents`], the same events a
    ///   native open uses, and comes to the foreground.
    /// - **A later launch whose argv cannot be handed over** (no forwarding on
    ///   this host, or the running instance did not answer): it reports the
    ///   error on stderr and runs on as a separate instance, rather than exit
    ///   with the user's documents unopened.
    /// - **An app with no identity** when the launch runs: it reports that on
    ///   stderr and runs unguarded.
    ///
    /// The lock is taken only by a real run: a headless harness never runs
    /// `run_app`, so a test that builds the same app never locks or forwards.
    pub fn single_instance(self) -> Self {
        *self.launches.instance.borrow_mut() = InstanceState::Requested;
        self
    }

    /// Test-support: claim the single-instance lock through `service` instead
    /// of the host's.
    #[cfg(feature = "__test-support")]
    #[doc(hidden)]
    pub fn single_instance_service_for_test(self, service: Rc<dyn SingleInstanceService>) -> Self {
        *self.launches.instance_service.borrow_mut() = Some(service);
        self
    }

    /// **Show `splash` at startup.** [`run_app`](crate::run_app) opens it when
    /// it configures the app's own window, before that window appears, and
    /// closes it after the app's window has drawn its first frame; the app
    /// writes no dismiss call. The last call wins.
    ///
    /// [`SplashScreen::show`](crate::SplashScreen::show) is the door for a
    /// splash the app opens itself once `run_app` is running; before `run_app`
    /// it is refused, which is why the startup splash is declared here.
    pub fn with_splash(self, splash: crate::SplashScreen) -> Self {
        *self.splash.pending.borrow_mut() = Some(splash);
        self
    }

    /// The OS notification service this app installed: post, cancel, ask for
    /// permission and observe action clicks through it. A clone shares the one
    /// installed service — the OS allows one notification delegate per process,
    /// so post through this handle rather than construct another.
    ///
    /// `None` where the host service could not be constructed: off the macOS
    /// main thread (a headless test builds its app there). On every other host
    /// it is `Some`; a host without native notifications answers with the
    /// fallback service, whose
    /// [`is_available`](PlatformNotificationService::is_available) is `false`.
    pub fn notifications(&self) -> Option<PlatformNotificationService> {
        self.services.notification.clone()
    }

    /// The sleep/wake service this app installed — the one every window's
    /// animations pause on. Read its state through
    /// [`state_signal`](openapp_platform_services::PowerService::state_signal),
    /// a read-only signal. A clone shares the one installed service.
    ///
    /// `None` where the host service could not be constructed: off the macOS
    /// main thread (a headless test builds its app there), or on Linux without
    /// logind on the system bus.
    pub fn power(&self) -> Option<PlatformPowerService> {
        self.services.power.clone()
    }

    /// **The app's own locale service** — the door for an in-app language
    /// switch.
    ///
    /// [`Self::new`] builds the app-global [`LocaleService`]: the translator,
    /// `tr!` strings and formatters follow its locale, every window whose
    /// direction is `Auto` follows its reading direction, and the OS
    /// preferred-language list is negotiated into it. The returned handle shares
    /// that service's signals, so a switch through it reaches all of them at
    /// once:
    ///
    /// ```no_run
    /// use openapp::{Locale, WidgetApp};
    ///
    /// let app = WidgetApp::new(|| WidgetApp::root(openapp::text("Hello")));
    /// let language = app.locale_service();
    /// // Later, from a menu action or a settings pane:
    /// language.set_locale(Locale::AR); // strings in Arabic, `Auto` windows right-to-left
    /// # drop(app);
    /// ```
    ///
    /// A later change of the OS language list still re-negotiates into the
    /// same service and so replaces an in-app choice, as on every host.
    /// Installing a different service with [`crate::install_locale_service`]
    /// does not rebind window direction or the OS bridge; under a `WidgetApp`,
    /// switch through this handle.
    pub fn locale_service(&self) -> LocaleService {
        LocaleService::clone(&self.locale_service)
    }

    /// **Install the app's menu-bar definition.** Wraps
    /// [`openapp_widget::WidgetApp::with_menu_bar`]. The wrapped method
    /// writes `def` into the per-window menu-bar registry for
    /// `WindowId::MAIN` synchronously and stashes the def so every
    /// future window opened via `App::window_created` ALSO receives
    /// the registration. The per-window
    /// [`openapp_widget::Runtime::paint`] overlay pass reads the
    /// registry on every frame and renders the strip via the
    /// `openapp-widgets`-installed paint implementor (registered at
    /// `install_default_factories` time via
    /// the receiving Runtime's menu-bar factory).
    ///
    /// # Idempotency
    ///
    /// Calling this method a second time REPLACES the prior def
    /// (last-write-wins semantics). The registry's `register_menu_bar`
    /// overwrites by design.
    ///
    pub fn with_menu_bar(self, def: openapp_platform_services::MenuDef) -> Self {
        Self {
            inner: self.inner.with_menu_bar(def),
            services: self.services,
            locale_bridge: self.locale_bridge,
            locale_inputs_simulated: self.locale_inputs_simulated,
            locale_service: self.locale_service,
            locale_publication: self.locale_publication,
            launches: self.launches,
            splash: self.splash,
        }
    }

    /// Replace the find bar every window opens on ⌘F — wraps
    /// [`openapp_widget::WidgetApp::with_find_bar`]. [`Self::new`] already
    /// sets the framework's ([`crate::find_bar_surface`]); an app whose
    /// custom findable ships its own bar names it here. A consuming
    /// pass-through for the same reason as [`Self::no_theme`].
    pub fn with_find_bar(self, factory: crate::FindBarFactory) -> Self {
        Self {
            inner: self.inner.with_find_bar(factory),
            services: self.services,
            locale_bridge: self.locale_bridge,
            locale_inputs_simulated: self.locale_inputs_simulated,
            locale_service: self.locale_service,
            locale_publication: self.locale_publication,
            launches: self.launches,
            splash: self.splash,
        }
    }

    /// Style the find bar every window opens on ⌘F: its panel, fields,
    /// buttons and match counter ([`FindBarStyles`](crate::FindBarStyles)).
    /// Applies to the app's windows and to every window created later; a bar
    /// opened later starts styled. Unset parts keep the bar's defaults. Last
    /// write wins. A consuming pass-through for the same reason as
    /// [`Self::no_theme`].
    pub fn find_bar_styles(self, styles: crate::FindBarStyles) -> Self {
        Self {
            inner: self.inner.find_bar_styles(styles),
            services: self.services,
            locale_bridge: self.locale_bridge,
            locale_inputs_simulated: self.locale_inputs_simulated,
            locale_service: self.locale_service,
            locale_publication: self.locale_publication,
            launches: self.launches,
            splash: self.splash,
        }
    }

    /// **The one menu-bar presentation door.** Present the
    /// model installed with [`Self::with_menu_bar`] as the platform's bar
    /// ([`MenuBarPresentation::Native`](crate::MenuBarPresentation::Native)), the
    /// framework's drawn strip (`Drawn`, the default) or the app's own drawn bar
    /// (`Custom(factory)`, a [`MenuBarFactory`](crate::MenuBarFactory) closure
    /// built per window from the same model; it may capture app state):
    ///
    /// ```ignore
    /// WidgetApp::new(body).with_menu_bar(def).menu_bar_presentation(MenuBarPresentation::Native)
    /// ```
    ///
    /// The framework sets the process-global menu policy and the drawn-bar slot
    /// together from this builder; there is no other door to either. Wraps
    /// [`openapp_widget::WidgetApp::menu_bar_presentation`], which documents the
    /// per-host behavior and policy conflicts.
    ///
    /// # Production caller
    ///
    /// `examples/statusbar-demo::build_app` under `STATUSBAR_DEMO_NATIVE_MENU=1`.
    pub fn menu_bar_presentation(self, presentation: openapp_widget::MenuBarPresentation) -> Self {
        Self {
            inner: self.inner.menu_bar_presentation(presentation),
            ..self
        }
    }

    /// The initially constructed window's identity, unchanged after it closes.
    pub fn primary_window(&self) -> WindowId {
        self.inner.primary_window()
    }

    /// Audit `window` for unnamed interactive controls: every published
    /// control an assistive technology can focus whose accessible name is
    /// missing or empty, as `(widget, role)`. Structural nodes (separators,
    /// groups, headings) are never listed, and a control named through a
    /// label association is named. A window the app does not have yields an
    /// empty list. Order is unspecified.
    ///
    /// Two calls reach it: before [`run_app`](crate::run_app), where it audits
    /// the initial mount of the app's own window ([`Self::new`] mounts the body
    /// eagerly; nothing has laid out yet), and from a test harness, after a
    /// tick. `run_app` takes the app by value, so a running app has no call to
    /// it; there, a debug build reports each unnamed control on stderr.
    pub fn a11y_audit(&self, window: WindowId) -> Vec<(crate::WidgetId, crate::AxRole)> {
        self.inner
            .runtime(window)
            .map(openapp_widget::a11y_audit)
            .unwrap_or_default()
    }

    /// Install an ordinary detached widget built in the selected receiving window.
    /// See [`openapp_widget::WidgetApp::with_detached`] for origin and lifetime.
    ///
    /// This serves the windows alive before [`run_app`](crate::run_app), which
    /// takes the app by value: the app's own window, which [`Self::new`] creates.
    /// A window opened later takes [`Self::with_per_window_detached`].
    ///
    /// # Panics
    /// A missing window or a Node origin not live in that runtime is refused
    /// before the factory runs, in every build, with the window in the diagnostic.
    pub fn with_detached<W: openapp_widget::Widget + 'static>(
        mut self,
        window: WindowId,
        origin: openapp_widget::OverlayOrigin,
        build: impl FnOnce() -> W + 'static,
    ) -> Self {
        self.inner.install_detached(window, origin, build);
        self
    }

    /// Install a detached widget in every window opened after startup: each
    /// window the [per-window body factory](Self::with_per_window_body) builds
    /// a body for. This is where a later window gets its own
    /// [`TooltipOverlay`](crate::TooltipOverlay) or
    /// [`ToastQueue`](crate::ToastQueue) presenter; the app's own window takes
    /// [`Self::with_detached`].
    ///
    /// ```no_run
    /// use openapp::{text, ToastQueue, TooltipOverlay, WidgetApp};
    ///
    /// let app = WidgetApp::new(|| WidgetApp::root(text("Main")))
    ///     .with_per_window_body(|_| Box::new(text("Document")))
    ///     .with_per_window_detached(|_| TooltipOverlay::new())
    ///     .with_per_window_detached(ToastQueue::for_window);
    /// # drop(app);
    /// ```
    ///
    /// `build` runs once per such window, right after its body mounts, inside
    /// that window's signal, timer, animation and arena scopes, and receives
    /// the new window's handle. The widget is installed at
    /// [`OverlayOrigin::Window`](crate::OverlayOrigin::Window) and lives until
    /// the window closes. Each call adds one presenter; they install in call
    /// order. The DevTools window and a splash window get none.
    pub fn with_per_window_detached<W: openapp_widget::Widget + 'static>(
        self,
        build: impl Fn(&WindowHandle) -> W + 'static,
    ) -> Self {
        Self {
            inner: self.inner.with_per_window_detached(build),
            ..self
        }
    }

    /// Supply the app's own accessibility preferences instead of the OS's: a
    /// [`Signal`](crate::Signal), or any read signal such as a `derived(..)`
    /// projection of the app's settings. Wraps
    /// [`openapp_widget::WidgetApp::accessibility_preferences`].
    pub fn accessibility_preferences(
        self,
        signal: impl Into<openapp_signals::ReadSignal<AccessibilityPreferences>>,
    ) -> Self {
        Self {
            inner: self.inner.accessibility_preferences(signal),
            services: self.services,
            locale_bridge: self.locale_bridge,
            locale_inputs_simulated: self.locale_inputs_simulated,
            locale_service: self.locale_service,
            locale_publication: self.locale_publication,
            launches: self.launches,
            splash: self.splash,
        }
    }

    /// Opt out of following the OS accessibility preferences, which an app
    /// follows by default.
    /// Wraps [`openapp_widget::WidgetApp::ignore_system_accessibility`].
    pub fn ignore_system_accessibility(self) -> Self {
        Self {
            inner: self.inner.ignore_system_accessibility(),
            services: self.services,
            locale_bridge: self.locale_bridge,
            locale_inputs_simulated: self.locale_inputs_simulated,
            locale_service: self.locale_service,
            locale_publication: self.locale_publication,
            launches: self.launches,
            splash: self.splash,
        }
    }

    /// Borrow the inner [`openapp_widget::WidgetApp`] — the __test-support door
    /// framework tests use to reach the per-window runtimes
    /// (`app.inner().runtime(window)`). api-plumbing-drop: the inner app is
    /// framework plumbing, off the release surface; production code uses this
    /// type's own methods.
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn inner(&self) -> &openapp_widget::WidgetApp {
        &self.inner
    }

    /// Mutably borrow the inner [`openapp_widget::WidgetApp`] — the
    /// __test-support door for `app.inner_mut().runtime_mut(window)` and the
    /// other `&mut` framework-test seams. See [`Self::inner`].
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn inner_mut(&mut self) -> &mut openapp_widget::WidgetApp {
        &mut self.inner
    }

    fn bind_launch_events(&self) {
        if !self.launches.links_bound.replace(true) {
            openapp_platform::launch_routes::bind_deep_links(self.deep_links());
        }
        // The internal receiver is already live. Delay its upstream cold drain
        // until the public document Event has a listener, or it would consume
        // the platform queue before the caller can subscribe.
        if self.launches.documents.has_listeners() && !self.launches.documents_bound.replace(true) {
            openapp_platform::launch_routes::bind_opened_documents(
                self.launches.document_input.clone(),
            );
        }
        openapp_platform::launch_routes::drain_launch_events();
        self.launches.documents.drain_pending();
    }

    /// Claim the single-instance lock once, if the app opted in (see
    /// [`Self::single_instance`]). `true` when the running instance accepted
    /// this launch's argv: the launch has been handed over and must end.
    pub(crate) fn claim_instance(&self) -> bool {
        if !matches!(*self.launches.instance.borrow(), InstanceState::Requested) {
            return false;
        }
        let Some(app_id) = openapp_platform_services::app_identity::current() else {
            eprintln!(
                "[openapp] single instance: the app has no identity (call with_app_id); \
                 this launch runs unguarded"
            );
            *self.launches.instance.borrow_mut() = InstanceState::Claimed { _lock: None };
            return false;
        };
        // The full argv, argv[0] included, as every host's forward expects.
        let argv: Vec<String> = std::env::args_os()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        #[cfg(feature = "__test-support")]
        let substitute = self.launches.instance_service.borrow().clone();
        #[cfg(not(feature = "__test-support"))]
        let substitute: Option<Rc<dyn SingleInstanceService>> = None;
        let claim = match substitute {
            Some(service) => claim_single_instance(&*service, &app_id, &argv),
            None => claim_single_instance(&self.services.single_instance, &app_id, &argv),
        };
        let (held, forwarded) = match claim {
            InstanceClaim::Primary(lock) => (Some(lock), false),
            InstanceClaim::Forwarded => (None, true),
            InstanceClaim::Unguarded(error) => {
                eprintln!(
                    "[openapp] single instance: this launch of {app_id:?} runs unguarded ({error})"
                );
                (None, false)
            }
        };
        *self.launches.instance.borrow_mut() = InstanceState::Claimed { _lock: held };
        forwarded
    }

    /// Open the startup splash, once: `run_app` has bound the window dispatcher
    /// by the time it configures the app's own window.
    fn open_startup_splash(&self) {
        let Some(splash) = self.splash.pending.borrow_mut().take() else {
            return;
        };
        match splash.show() {
            Ok(handle) => *self.splash.shown.borrow_mut() = Some(handle),
            Err(error) => {
                eprintln!("[openapp] splash: the startup splash could not open ({error})");
            }
        }
    }

    /// The headless locale hooks take the OS locale inputs over from the live
    /// bridge (test-support builds only).
    #[cfg(feature = "__test-support")]
    fn use_simulated_locale_inputs(&mut self) {
        if !self.locale_inputs_simulated {
            self.locale_inputs_simulated = true;
            drop(self.locale_bridge.take());
            self.locale_service.set_system_region(None);
        }
    }
}

impl App for WidgetApp {
    fn prepare_quit_input(&mut self) -> bool {
        self.inner.prepare_quit_input()
    }
    fn quit_input_is_settled(&self) -> bool {
        self.inner.quit_input_is_settled()
    }
    fn quit_window_ids(&self) -> Vec<WindowId> {
        self.inner.quit_window_ids()
    }
    fn quit_policy(&self) -> openapp_platform::QuitPolicy {
        App::quit_policy(&self.inner)
    }
    fn take_final_teardown(&mut self) -> Option<Box<dyn FnOnce()>> {
        self.inner.take_final_teardown()
    }

    /// Forwarded: the umbrella wraps the widget crate's app,
    /// whose window this is.
    fn primary_window(&self) -> WindowId {
        self.inner.primary_window()
    }

    fn on_event(&mut self, window: WindowId, event: &UiEvent) -> EventResult {
        self.inner.on_event(window, event)
    }

    /// Forwards the frame; the app's own window's first frame also closes the
    /// startup splash ([`WidgetApp::with_splash`]).
    fn draw(&mut self, window: WindowId, painter: &mut dyn Painter, size: Size) {
        self.inner.draw(window, painter, size);
        if window == self.inner.primary_window() {
            if let Some(splash) = self.splash.shown.get_mut().take() {
                splash.dismiss();
            }
        }
    }

    fn about_to_wait(&mut self) -> NextWake {
        self.bind_launch_events();
        // The one hot-reload engine's drain
        // (`openapp_async::pump_pending_reloads`) runs in the inner
        // `about_to_wait`, before its wake decision, so a catalog reload
        // schedules its repaint THIS turn.
        let wake = self.inner.about_to_wait();
        // Preserve the existing per-event-loop-turn dedup boundary. Event
        // occurrences remain queued for the next reactive flush.
        self.launches.documents.end_turn();
        wake
    }

    /// Forwards the per-window redraw gate to the inner
    /// [`openapp_widget::WidgetApp::window_needs_redraw`] (per-window wake
    /// attribution: only the window that actually owes a paint is redrawn on a
    /// `Soon` wake). The umbrella `WidgetApp` WRAPS (not
    /// re-exports) the widget-crate type, so without this explicit forward the
    /// always-`true` `App::window_needs_redraw` trait DEFAULT shadows the inner
    /// override — every owned window would redraw on every `Soon` wake, so a
    /// DevTools-only repaint spuriously redraws the inspected window (the
    /// cross-window churn). Same forwarding obligation the `advance_animations`
    /// note below documents.
    fn window_needs_redraw(&self, window: WindowId) -> bool {
        self.inner.window_needs_redraw(window)
    }

    /// Forwards the explicit-delta animation driver to the inner
    /// `openapp_widget::WidgetApp::advance_animations`. The umbrella
    /// `WidgetApp` wraps (not re-exports) the widget-crate type, so it must
    /// forward each `App` method explicitly — without this the default
    /// no-op trait method would shadow the inner override and
    /// `HeadlessHarness::advance(delta)` over an `openapp::WidgetApp` would
    /// silently fail to tick any animation (the wall-clock `about_to_wait`
    /// arm would be the only driver). The demo render-test
    /// (`tests/v23_crossfade_demo_user_binary.rs`) is the consumer that
    /// drives the real cross-fade through this forwarder.
    #[cfg(feature = "__test-support")]
    fn advance_animations(&mut self, delta: std::time::Duration) {
        self.inner.advance_animations(delta);
    }

    /// Forwards to the inner `openapp_widget::WidgetApp` so a consumer driving
    /// the umbrella app through `HeadlessHarness` can click a widget by
    /// identity (`HeadlessHarness::click`) / read its bounds.
    #[cfg(feature = "__test-support")]
    fn widget_bounds(
        &self,
        window: WindowId,
        widget_id: openapp_geo::WidgetId,
    ) -> Option<Option<openapp_geo::Rect>> {
        self.inner.widget_bounds(window, widget_id)
    }

    /// Forwards to the inner `openapp_widget::WidgetApp` so an
    /// umbrella-app harness's panic-time `layout.txt` dump names each widget's
    /// type. Same explicit forwarding obligation as [`Self::widget_bounds`] —
    /// the always-`None` `App` trait DEFAULT would otherwise shadow the inner
    /// override.
    #[cfg(feature = "__test-support")]
    fn widget_type_name(
        &self,
        window: WindowId,
        widget_id: openapp_geo::WidgetId,
    ) -> Option<&'static str> {
        self.inner.widget_type_name(window, widget_id)
    }

    /// Forwards to the inner `openapp_widget::WidgetApp` so a consumer driving
    /// the umbrella app through `HeadlessHarness` can assert focus
    /// (`HeadlessHarness::focused_widget`).
    #[cfg(feature = "__test-support")]
    fn focused_widget(&self, window: WindowId) -> Option<openapp_geo::WidgetId> {
        self.inner.focused_widget(window)
    }

    /// Forwards to the inner `openapp_widget::WidgetApp` so a consumer driving
    /// the umbrella app through `HeadlessHarness` can assert "a popup/overlay is
    /// open" (`HeadlessHarness::open_popup_count` / `has_open_popup`) without
    /// pixel-probing. Without this explicit forward the always-`0` `App` trait
    /// DEFAULT shadows the inner override (the umbrella WRAPS, not re-exports,
    /// the widget-crate type — same forwarding obligation as `focused_widget`).
    #[cfg(feature = "__test-support")]
    fn open_popup_count(&self, window: WindowId) -> usize {
        self.inner.open_popup_count(window)
    }

    /// Forwards to the inner `openapp_widget::WidgetApp` — the enumerating
    /// companion to [`Self::open_popup_count`]
    /// (`HeadlessHarness::mounted_popup_ids`).
    #[cfg(feature = "__test-support")]
    fn mounted_popup_ids(&self, window: WindowId) -> Option<Vec<openapp_geo::WidgetId>> {
        self.inner.mounted_popup_ids(window)
    }

    /// Forwards to the inner `openapp_widget::WidgetApp` so a consumer driving
    /// the umbrella app through `HeadlessHarness` can resolve widgets by
    /// accessibility label/role (`HeadlessHarness::find_by_label` /
    /// `find_by_role`) instead of hard-coding pixel constants. Same explicit
    /// forwarding obligation as [`Self::widget_bounds`] — the always-empty
    /// `App` trait DEFAULT would otherwise shadow the inner override.
    #[cfg(feature = "__test-support")]
    fn ax_hits(&self, window: WindowId) -> Option<Vec<openapp_platform::AxHit>> {
        self.inner.ax_hits(window)
    }

    /// Forwards to the inner `openapp_widget::WidgetApp` so an
    /// umbrella-app harness can ask what is under a point
    /// (`HeadlessHarness::hit_chain`). Without this explicit forward the
    /// always-empty `App` trait DEFAULT shadows the inner override (same
    /// forwarding obligation as [`Self::ax_hits`]).
    #[cfg(feature = "__test-support")]
    fn hit_chain(
        &self,
        window: WindowId,
        pos: openapp_geo::Point,
    ) -> Option<Vec<openapp_platform::HitEntry>> {
        self.inner.hit_chain(window, pos)
    }

    /// Forwards to the inner `openapp_widget::WidgetApp` so an
    /// umbrella-app harness can read the keyboard tab order
    /// (`HeadlessHarness::tab_order`).
    #[cfg(feature = "__test-support")]
    fn tab_order(&self, window: WindowId) -> Option<Vec<openapp_geo::WidgetId>> {
        self.inner.tab_order(window)
    }

    /// Forwards to the inner `openapp_widget::WidgetApp` so an
    /// umbrella-app harness can read a widget's ancestor path
    /// (`HeadlessHarness::focus_path`).
    #[cfg(feature = "__test-support")]
    fn focus_path(
        &self,
        window: WindowId,
        id: openapp_geo::WidgetId,
    ) -> Option<Vec<openapp_geo::WidgetId>> {
        self.inner.focus_path(window, id)
    }

    /// Claims the single-instance lock for the app's own window when the app
    /// opted in and has not claimed yet, then forwards to the inner
    /// `openapp_widget::WidgetApp::configure_window`.
    fn configure_window(&self, window: WindowId, config: &mut WindowConfig) {
        // Single instance: `crate::run_app` claims before the loop starts. An app
        // that wraps this one in its own `App` reaches the claim here, when the
        // loop configures the app's own window: a forwarded launch then ends
        // through the quit path. A headless harness never calls this hook.
        if window == self.inner.primary_window() {
            if self.claim_instance() {
                eprintln!(
                    "[openapp] single instance: this launch was handed to the running \
                     instance; quitting"
                );
                openapp_platform::request_quit();
            } else {
                self.open_startup_splash();
            }
        }
        self.inner.configure_window(window, config);
    }

    fn create_window(&mut self, config: WindowConfig) -> WindowId {
        let id = self.inner.create_window(config);
        let skip_power = openapp_env::env_flag(
            "OPENAPP_DISABLE_POWER_SERVICE_INSTALL",
            openapp_env::Default::Off,
        );
        if !skip_power {
            if let Some(service) = self.services.power.as_ref() {
                if let Some(runtime) = self.inner.runtime_mut(id) {
                    runtime.install_power_service(service);
                }
            }
        }
        id
    }

    fn on_window_close(&mut self, window: WindowId) -> bool {
        self.inner.on_window_close(window)
    }

    /// **Per-window power-service install hook.**
    ///
    /// Forwards to the inner `openapp_widget::WidgetApp::window_created`
    /// (which allocates the per-window [`openapp_widget::Runtime`] if
    /// not already present, runs the per-window body factory, and
    /// subscribes the new Runtime to the orchestrator-level theme
    /// signal), then installs the orchestrator-owned
    /// [`openapp_platform_services::PlatformPowerService`] on the freshly-allocated Runtime.
    /// Idempotent against re-fires for the same `id` per
    /// `Runtime::install_power_service` (the prior `EffectHandle`
    /// drops, the new one takes its place).
    ///
    /// **Also connects the inbound launch routes once** (the first post-boot
    /// App hook after `run_app`), wiring the inbound producers to the
    /// bundle-owned `deep_links()` and the opened-documents drain (see the
    /// private `bind_launch_events` helper).
    fn window_created(&mut self, id: WindowId, config: &WindowConfig, handle: &WindowHandle) {
        self.inner.window_created(id, config, handle);
        let skip_power = openapp_env::env_flag(
            "OPENAPP_DISABLE_POWER_SERVICE_INSTALL",
            openapp_env::Default::Off,
        );
        if !skip_power {
            if let Some(service) = self.services.power.as_ref() {
                if let Some(runtime) = self.inner.runtime_mut(id) {
                    runtime.install_power_service(service);
                }
            }
        }
        // p5ps-15 / plat-13 — connect the platform's inbound deep-link route
        // (`openapp_platform::launch_routes`; fed by the macOS Apple-Event
        // handler and the Windows argv/pipe producers) to the service-owned
        // signal, once, now that `run_app` has booted.
        self.bind_launch_events();
        // K6 (Chip A) / plat-13 — connect the inbound open-documents route to
        // the app-registered handler, once.
    }

    /// Delegates to the inner
    /// `openapp_widget::WidgetApp::clear_color` override, which
    /// reads the per-window `Runtime.theme.background` so the
    /// frame clears to the theme-sourced color.
    fn clear_color(&self, window: WindowId) -> openapp_paint::Color {
        self.inner.clear_color(window)
    }

    /// **Headless device-scale injection** (round-to-pixel snapping
    /// support). Forwards to the inner
    /// `openapp_widget::WidgetApp::set_headless_scale_factor`, which
    /// installs a constant-scale source on `window`'s per-window
    /// [`openapp_widget::Runtime`] so the headless harness's per-frame
    /// `PaintCtx.scale_factor` / `MeasureCtx` scale factor carry the same
    /// scale the harness magnified its canvas by. Without this forward the
    /// trait's default no-op would run and the contexts would read `1.0`
    /// (the dispatch reaches the umbrella newtype, not the inner type).
    #[cfg(feature = "__test-support")]
    fn set_headless_scale_factor(&mut self, window: WindowId, scale: f32) -> HeadlessAnswer<()> {
        self.inner.set_headless_scale_factor(window, scale)
    }

    /// Forwards the synthetic-time interval driver to the inner
    /// `openapp_widget::WidgetApp::advance_intervals`.
    /// The sibling of the already-forwarded [`Self::advance_animations`]:
    /// `HeadlessHarness::advance(delta)` calls BOTH, so without this explicit
    /// forward the default no-op trait method shadows the inner override and an
    /// umbrella app's `advance` ticks animations but never fires an interval —
    /// the focus-gated caret blink and any `interval()`/`timeout()` timer stay
    /// frozen under synthetic time (only the ~0 wall-clock `about_to_wait` arm
    /// would drive them). Same forwarding obligation `advance_animations`
    /// documents; the umbrella WRAPS (not re-exports) the widget-crate type.
    #[cfg(feature = "__test-support")]
    fn advance_intervals(&mut self, now: openapp_platform::clock::Instant) {
        self.inner.advance_intervals(now);
    }

    /// Forwards the headless AX-demand install to the inner
    /// `openapp_widget::WidgetApp::set_headless_ax_demand`, which installs a
    /// demand-reporting AccessKit adapter on `window`'s runtime so a headless
    /// perf measurement over the UMBRELLA app models the production AX phase
    /// (`Inactive` = VoiceOver off) or an AX witness opts into `Incremental`.
    /// Without this explicit forward the platform trait's no-op DEFAULT shadows
    /// the inner override (the umbrella WRAPS the widget-crate type — same
    /// obligation as [`Self::ax_hits`] / [`Self::set_headless_scale_factor`]),
    /// so `HeadlessHarness::with_ax_demand` over an `openapp::WidgetApp`
    /// silently fails to install the adapter and the runtime stays on the
    /// no-adapter implicit-`Incremental` path.
    #[cfg(feature = "__test-support")]
    fn set_headless_ax_demand(
        &mut self,
        window: WindowId,
        demand: HeadlessAxDemand,
    ) -> HeadlessAnswer<()> {
        self.inner.set_headless_ax_demand(window, demand)
    }

    /// Forwards the AX-build counter to the inner
    /// `openapp_widget::WidgetApp::headless_ax_publish_count`
    /// (`HeadlessHarness::ax_publish_count`). Without this forward the trait
    /// DEFAULT `0` shadows the inner override, so an umbrella-app AX-demand
    /// witness reads a flat `0` while the runtime underneath really built its
    /// per-frame `TreeUpdate`s — a silently-wrong measurement (a consumer
    /// measured `0` against a real `11`).
    #[cfg(feature = "__test-support")]
    fn headless_ax_publish_count(&self, window: WindowId) -> usize {
        self.inner.headless_ax_publish_count(window)
    }

    /// Forwards the per-window damage set to the inner
    /// `openapp_widget::WidgetApp::last_damage_rects`
    /// (`HeadlessHarness::last_damage_rects`). Without this forward the trait
    /// DEFAULT empty `Vec` shadows the inner override, so an umbrella-app
    /// damage witness reads `[]` — which VACUOUSLY satisfies every upper-bound
    /// damage assertion (silent and passing).
    #[cfg(feature = "__test-support")]
    fn last_damage_rects(&self, window: WindowId) -> Option<Vec<openapp_geo::Rect>> {
        self.inner.last_damage_rects(window)
    }

    /// Forwards the focused-caret blink state to the inner
    /// `openapp_widget::WidgetApp::focused_caret_visible`. Without this forward
    /// the trait DEFAULT `None` shadows the inner value, so the `slow_paint`
    /// witness over an umbrella app could never count caret toggles.
    #[cfg(feature = "__test-support")]
    fn focused_caret_visible(&self, window: WindowId) -> Option<bool> {
        self.inner.focused_caret_visible(window)
    }

    /// Forwards the settle-loop drain to the inner
    /// `openapp_widget::WidgetApp::drain_main_thread`
    /// ([`openapp_async::try_drain_main_thread_queue`]). Without this forward
    /// the trait DEFAULT no-op shadows the inner override, so a `run_until`
    /// over an umbrella app would never drain a worker completion through the
    /// explicit seam (it would still settle via `tick`'s internal drain, but
    /// the App-hook path would be dead — the last_damage_rects lesson).
    #[cfg(feature = "__test-support")]
    fn drain_main_thread(&mut self, window: WindowId) -> HeadlessAnswer<()> {
        self.inner.drain_main_thread(window)
    }

    #[cfg(feature = "__test-support")]
    fn set_headless_async_hold(&mut self, held: bool) -> HeadlessAnswer<()> {
        self.inner.set_headless_async_hold(held)
    }

    /// Forwards the settle notifier to the inner
    /// `openapp_widget::WidgetApp::main_thread_notifier`. Without this forward
    /// the trait DEFAULT `None` shadows the inner `Some(..)`, so a `run_until`
    /// over an umbrella app would fall back to a plain timed park and lose the
    /// wake-at-once completion signal.
    #[cfg(feature = "__test-support")]
    fn main_thread_notifier(&self) -> Option<openapp_platform::MainThreadNotifier> {
        self.inner.main_thread_notifier()
    }

    // ─────────────────────────────────────────────────────────────────────
    //  G89 / G80 CLASS — the remaining inner `App` overrides, forwarded.
    //
    //  Every method the inner `openapp_widget::WidgetApp` overrides MUST be
    //  forwarded here, or the platform `App` trait DEFAULT silently shadows the
    //  real override for every binary built on `openapp::WidgetApp` (a no-op
    //  setter, a `0`, an empty `Vec`, a `CursorIcon::Default`) — the failure is
    //  quiet and a test can be written around it (the G80 `ax_hits` gap, the
    //  three headless hooks, and G89's `last_resolved_cursor`, three times over).
    //
    //  The completeness discipline is ENUMERATION, not this hand-list: the
    //  source-scan gate
    //  `openapp/tests/misc_3/sweep_r_widget_app_forwarding_gate.rs ::
    //  every_inner_app_override_is_forwarded_by_the_umbrella` parses BOTH `impl
    //  App for WidgetApp` blocks and fails the build when an inner override is
    //  not forwarded here. That gate is what makes a new inner override
    //  impossible to leave un-forwarded — a `forward!` macro cannot see the
    //  inner type's override set (Rust macros do not introspect another impl),
    //  and generating these arms via macro would EXPAND them out of the literal
    //  `    fn NAME` source the gate parses, blinding the very enforcement. So
    //  the arms stay as plain literal forwards and the gate stays authoritative.
    //
    //  All of these are UNGATED (no `cfg`) even where the inner override is
    //  `__test-support`-gated: when the inner override is compiled out, the
    //  `self.inner.METHOD(..)` call resolves to the platform `App` trait DEFAULT
    //  (which exists for every one of these), exactly as a bare newtype forward
    //  would — matching the ungated siblings above (`widget_bounds`,
    //  `set_headless_ax_demand`, …). The umbrella has no `__test-support` feature
    //  and needs none here.
    // ─────────────────────────────────────────────────────────────────────

    /// Forwards the last-resolved cursor icon to the
    /// inner `openapp_widget::WidgetApp::last_resolved_cursor`
    /// (`HeadlessHarness::last_resolved_cursor`). Without this forward the `App`
    /// trait DEFAULT `CursorIcon::Default` shadows the inner override for every
    /// umbrella binary, so a hover over an IBeam field reads `Default` — a
    /// silently-wrong shape a witness can be written around (the exact reason
    /// the consumer kept a hand-rolled `set_cursor_icon_request` recorder). This
    /// umbrella accessor REPLACES that recorder.
    #[cfg(feature = "__test-support")]
    fn last_resolved_cursor(&self, window: WindowId) -> openapp_geo::CursorIcon {
        self.inner.last_resolved_cursor(window)
    }

    /// Forwards the AccessKit action enqueue to the inner
    /// `openapp_widget::WidgetApp::ax_perform` (`HeadlessHarness` AX-action
    /// dispatch). Without it the `App` trait DEFAULT (`false`) shadows the inner
    /// override, so an umbrella-app AX-action witness silently reports "no
    /// widget handled the action".
    #[cfg(feature = "__test-support")]
    fn ax_perform(
        &mut self,
        window: WindowId,
        target: openapp_platform::AxTarget,
        action: openapp_platform::AxGesture,
    ) -> bool {
        self.inner.ax_perform(window, target, action)
    }

    /// Forwards the committed widget-bounds snapshot to the inner
    /// `openapp_widget::WidgetApp::bounds_snapshot` (the grey widget-bounds
    /// layer of an annotated frame dump). Without it the `App` trait DEFAULT
    /// (empty `Vec`) shadows the inner override, so an umbrella frame dump draws
    /// no bounds overlay.
    #[cfg(feature = "__test-support")]
    fn bounds_snapshot(
        &self,
        window: WindowId,
    ) -> Option<Vec<(openapp_geo::WidgetId, openapp_geo::Rect)>> {
        self.inner.bounds_snapshot(window)
    }

    /// Forwards the layout-node count to the inner
    /// `openapp_widget::WidgetApp::layout_node_count` (the independent
    /// denominator a frame report's `layout_solved` is cross-checked against).
    /// Without it the `App` trait DEFAULT (`0`) shadows the inner override, so
    /// an umbrella frame-report cross-check divides against a false `0`.
    #[cfg(feature = "__test-support")]
    fn layout_node_count(&self, window: WindowId) -> Option<usize> {
        self.inner.layout_node_count(window)
    }

    /// Forwards the frame-report probe install/remove to the inner
    /// `openapp_widget::WidgetApp::set_headless_frame_probe`. Without it the
    /// `App` trait DEFAULT no-op shadows the inner override, so
    /// `take_frame_report` over an umbrella app always yields `None` (no probe
    /// was ever installed).
    #[cfg(feature = "__test-support")]
    fn set_headless_frame_probe(&mut self, window: WindowId, enabled: bool) -> HeadlessAnswer<()> {
        self.inner.set_headless_frame_probe(window, enabled)
    }

    /// Forwards the per-frame report drain to the inner
    /// `openapp_widget::WidgetApp::take_frame_report`
    /// (`HeadlessHarness::take_frame_report`). Without it the `App` trait
    /// DEFAULT (`None`) shadows the inner override, so an umbrella-app frame
    /// witness reads no facts.
    #[cfg(feature = "__test-support")]
    fn take_frame_report(&mut self, window: WindowId) -> Option<openapp_platform::FrameReport> {
        self.inner.take_frame_report(window)
    }

    /// Forwards the headless accessibility-preferences flip to the
    /// inner `openapp_widget::WidgetApp::set_headless_accessibility_prefs`
    /// (`__install_backend` → live signal). Without it the `App` trait DEFAULT
    /// no-op shadows the inner override, so an umbrella app's a11y-prefs flip
    /// never reaches the style cascade.
    #[cfg(feature = "__test-support")]
    fn set_headless_accessibility_prefs(&mut self, prefs: AccessibilityPreferences) {
        self.inner.set_headless_accessibility_prefs(prefs);
    }

    /// Forwards the headless system-theme flip to the inner
    /// `openapp_widget::WidgetApp::set_headless_system_theme`. Without it the
    /// `App` trait DEFAULT no-op shadows the inner override, so an umbrella
    /// app's theme injection never re-fires the subscribed runtimes.
    #[cfg(feature = "__test-support")]
    fn set_headless_system_theme(&mut self, theme: Theme) {
        self.inner.set_headless_system_theme(theme);
    }

    /// The headless OS preferred-languages list, fed to the app's
    /// `LocaleService` exactly as the production locale bridge effect does
    /// (`set_system_preferences`: RFC-4647 negotiation against the available
    /// set, then the active-locale write), and flushed so the strings that
    /// follow the locale re-derive before the next frame.
    #[cfg(feature = "__test-support")]
    fn set_headless_system_locales(&mut self, locales: Vec<Locale>) {
        self.use_simulated_locale_inputs();
        self.locale_service.set_system_preferences(&locales);
        openapp_signals::SignalRuntime::flush();
    }

    /// The headless OS region setting, fed to the app's
    /// `LocaleService` exactly as the production bridge effect does
    /// (`set_system_region`), and flushed so the formats that follow the region
    /// re-derive before the next frame.
    #[cfg(feature = "__test-support")]
    fn set_headless_system_region(&mut self, region: Option<String>) {
        self.use_simulated_locale_inputs();
        self.locale_service.set_system_region(region.as_deref());
        openapp_signals::SignalRuntime::flush();
    }

    /// Forwards the headless occlusion flip to the inner
    /// `openapp_widget::WidgetApp::set_headless_occluded` (the production
    /// `WindowEvent::Occluded(bool)` seam). Without it the `App` trait DEFAULT
    /// no-op shadows the inner override, so an umbrella app's animation/interval
    /// clocks never freeze/resume on the occlusion axis.
    #[cfg(feature = "__test-support")]
    fn set_headless_occluded(&mut self, window: WindowId, occluded: bool) {
        self.inner.set_headless_occluded(window, occluded);
    }

    /// Forwards the headless power-pause flip to the inner
    /// `openapp_widget::WidgetApp::set_headless_power_paused`
    /// (`Runtime::set_power_paused_for_test`, the `PowerService`
    /// `WillSleep`/`DidWake` analog). Without it the `App` trait DEFAULT no-op
    /// shadows the inner override, so an umbrella app's power-pause has no effect
    /// on `advance_animations`/`advance_intervals`.
    #[cfg(feature = "__test-support")]
    fn set_headless_power_paused(&mut self, window: WindowId, paused: bool) {
        self.inner.set_headless_power_paused(window, paused);
    }

    /// Forwards the headless-env reset to the inner
    /// `openapp_widget::WidgetApp::reset_headless_env` (re-installs default
    /// accessibility prefs so a `reduce_motion` flip does not bleed into the
    /// next test on the shared worker thread). Without it the `App` trait
    /// DEFAULT no-op shadows the inner override, so an umbrella app's headless
    /// env leaks across tests.
    #[cfg(feature = "__test-support")]
    fn reset_headless_env(&mut self) {
        self.inner.reset_headless_env();
    }

    /// Forwards the native pointer-facts update to the inner
    /// `openapp_widget::WidgetApp::pointer_facts_changed` (the pointer-lifecycle
    /// presentation-authority seam). Without this forward the `App` trait
    /// DEFAULT no-op shadows the inner override for every umbrella binary, so
    /// native pointer coordinates / presentation facts never reach the runtime
    /// — a silently-vacuous pointer-presentation witness over an umbrella app.
    fn pointer_facts_changed(&mut self, window: WindowId, facts: openapp_platform::PointerFacts) {
        self.inner.pointer_facts_changed(window, facts);
    }

    /// Forwards the positionless native release to the inner
    /// `openapp_widget::WidgetApp::pointer_released_without_position` (button
    /// bookkeeping when a native release has no trustworthy position). Without
    /// this forward the `App` trait DEFAULT no-op shadows the inner override, so
    /// an umbrella app never terminates the button state on such a release.
    fn pointer_released_without_position(
        &mut self,
        window: WindowId,
        button: openapp_platform::MouseButton,
        modifiers: openapp_platform::Modifiers,
    ) {
        self.inner
            .pointer_released_without_position(window, button, modifiers);
    }

    /// Forwards the window-occlusion flip to the inner
    /// `openapp_widget::WidgetApp::on_window_occluded` (the production
    /// `WindowEvent::Occluded(bool)` visibility seam). Without this forward the
    /// `App` trait DEFAULT no-op shadows the inner override, so an umbrella
    /// app's occlusion never freezes/resumes the runtime clocks or re-paints on
    /// reveal.
    fn on_window_occluded(&mut self, window: WindowId, occluded: bool) {
        self.inner.on_window_occluded(window, occluded);
    }

    /// Forwards the window-minimize flip to the inner
    /// `openapp_widget::WidgetApp::on_window_minimized` (the production
    /// minimize/restore visibility seam). Without this forward the `App` trait
    /// DEFAULT no-op shadows the inner override, so an umbrella app's minimize
    /// never freezes/resumes the runtime clocks or re-paints on restore.
    fn on_window_minimized(&mut self, window: WindowId, minimized: bool) {
        self.inner.on_window_minimized(window, minimized);
    }
}

#[cfg(any(test, feature = "__test-support"))]
impl openapp_platform::query::QueryableApp for WidgetApp {
    fn query(
        &self,
        window: WindowId,
        query: openapp_platform::query::Query<'_>,
    ) -> Vec<openapp_platform::query::QueryMatch> {
        openapp_platform::query::QueryableApp::query(&self.inner, window, query)
    }
}
