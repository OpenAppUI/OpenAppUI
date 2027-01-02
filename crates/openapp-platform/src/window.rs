//! Window types — the public types user code uses to create, configure,
//! and operate on platform windows.
//!
//! The **user-facing** window type is
//! [`WindowHandle`] — the opaque handle. Cheap to clone; internally a
//! [`WindowId`] plus a weak reference into the runtime's window registry.
//! Methods like [`WindowHandle::set_title`] forward to the live
//! `winit::window::Window` the platform handler owns (as an
//! `OwnedWindow` — see `crate::app`). [`WindowHandle::set_ime_cursor_area`]
//! is the delegation path that lets text-input widgets report caret rects
//! without going through `App::on_event`.
//!
//! Real OS windows are materialized by the runtime's deferred-creation
//! model: [`WindowHandle::open`] enqueues a pending-creation request and
//! the handler drains it on the next `about_to_wait` tick against the live
//! `&ActiveEventLoop` (the only winit path to create a window — see
//! `crate::app::OpenAppHandler`). There is no synchronous, user-callable
//! window *constructor*: a `Window::new() -> Window` is structurally
//! impossible because `&ActiveEventLoop` is reachable only from inside
//! winit's own callbacks.
//!
//! [`WindowConfig`] is the builder users call directly to describe a new
//! window. [`WindowChrome`] picks default / borderless / custom title-bar
//! styling. [`WindowId`] is an opaque newtype around `NonZeroU64`;
//! `WindowId::MAIN = WindowId(NonZeroU64::new(1).unwrap())` is the
//! single-window default.
//!
//! ## set_ime_cursor_area
//!
//! An app that never calls `winit::window::Window::set_ime_cursor_area`
//! leaves IME candidate windows for CJK input at `(0, 0)`. The framework
//! reports the caret area instead: [`WindowHandle::set_ime_cursor_area`]
//! forwards the provided `Rect` to winit so widgets that hold a handle can
//! report caret rects without round-tripping through `App::on_event`.
//!
//! ## Foreign-type discipline
//!
//! No `winit` or `softbuffer` types appear in any public signature in this
//! module. The internal representation — a `Weak<RefCell<RuntimeWindows>>`
//! for [`WindowHandle`], resolving to the `Rc<winit::window::Window>` the
//! platform handler owns — lives behind crate-private fields.

#![deny(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::num::NonZeroU64;
use std::rc::{Rc, Weak};

use openapp_geo::{LayoutDirection, Point, Rect, Size};

// `Signal` / `ImeState` are used only by the `#[cfg(test)] mod tests` (via
// `use super::*`) now that the public IME/size surfaces return wrapper handles
// (C-9). Gated so the lib build carries no unused import.
use openapp_signals::MaybeSignal;
#[cfg(test)]
use openapp_signals::Signal;
// api-leftovers-5: the app-facing close door is an `Event`.
use openapp_signals::Event;
use openapp_signals::ReadSignal;
use openapp_style::Theme;

use crate::backend::Backend;
use crate::error::PlatformError;
use crate::find_bar::FindBarController;
#[cfg(test)]
use crate::ime::ImeState;
use crate::ime_registry::ImeStateHandle;
use crate::window_size_registry::WindowSizeHandle;
use openapp_geo::CursorIcon;

// ─────────────────────────────────────────────────────────────────────────
// WindowChrome — title-bar / decorations policy
// ─────────────────────────────────────────────────────────────────────────

/// Window chrome (title bar / decorations) policy.
///
/// - [`WindowChrome::Default`]: the OS draws the title bar and the window
///   controls.
/// - [`WindowChrome::None`]: a bare window with no title bar and no controls.
/// - [`WindowChrome::Custom`]: the app draws its own title bar; the framework
///   moves the window from it and keeps the window controls.
///
/// `#[non_exhaustive]`: later releases may add chrome styles.
#[derive(Clone, Debug)]
#[non_exhaustive]
#[derive(Default)]
pub enum WindowChrome {
    /// OS-default chrome — title bar, traffic lights / min-max-close.
    #[default]
    Default,
    /// Bare borderless window (splash screens, popovers, fully-custom apps).
    ///
    /// The OS draws nothing the user could drag, so the app moves the window
    /// itself: a widget reads its window's handle in an event handler
    /// (`EventCtx::window_handle`) and calls
    /// [`WindowHandle::drag_window`] on a primary-button press.
    None,
    /// Custom chrome — the app draws the title bar inside its content.
    ///
    /// The OS draws no title bar: the window's content covers the whole
    /// window, and the top `title_bar_height` logical pixels are the app's
    /// title bar. A primary-button press in that bar
    ///
    /// - on a window control answers it — close (the same request as the OS
    ///   close button), minimize, or zoom;
    /// - on a draggable region moves the window, and the second press of a
    ///   double-click zooms it; the app does not receive these presses;
    /// - anywhere else reaches the app like any other press (a tab, a button
    ///   placed in the bar).
    ///
    /// The window controls sit where the host puts them: the native traffic
    /// lights at the leading edge on macOS, centred in the bar; caption buttons
    /// the framework draws at the trailing edge on Windows and Linux.
    /// [`WindowChrome::window_controls_rect`] reports their rect so the app
    /// can keep its own title-bar content clear of them. A resizable window
    /// stays resizable from its edges on every host.
    ///
    /// Built with [`WindowChrome::custom`]. A non-finite or non-positive
    /// height, or a malformed region, is refused with
    /// [`PlatformError::InvalidChrome`] when the window opens.
    #[non_exhaustive]
    Custom {
        /// Height (logical pixels) of the app's title bar at the top of the
        /// window.
        title_bar_height: f32,
        /// The regions (window coordinates) of the title bar that move the
        /// window. Empty = the entire title bar moves it.
        draggable_regions: Vec<Rect>,
        /// Show the window controls (close / minimize / zoom) in the title
        /// bar, at the host's conventional place.
        show_window_controls: bool,
    },
}

impl WindowChrome {
    /// [`WindowChrome::Custom`] chrome with a title bar `title_bar_height`
    /// logical pixels high, draggable everywhere, with the OS window controls
    /// shown (chain [`Self::with_draggable_regions`] and
    /// [`Self::with_window_controls`]).
    pub const fn custom(title_bar_height: f32) -> Self {
        Self::Custom {
            title_bar_height,
            draggable_regions: Vec::new(),
            show_window_controls: true,
        }
    }

    /// The draggable regions inside a [`WindowChrome::Custom`] title bar
    /// (empty: the whole bar drags); on other chrome it is a bug, caught by a
    /// debug assertion.
    #[must_use]
    pub fn with_draggable_regions(mut self, regions: Vec<Rect>) -> Self {
        match &mut self {
            Self::Custom {
                draggable_regions, ..
            } => *draggable_regions = regions,
            other => debug_assert!(false, "with_draggable_regions on {other:?}"),
        }
        self
    }

    /// Whether a [`WindowChrome::Custom`] title bar shows the OS window
    /// controls; on other chrome it is a bug, caught by a debug assertion.
    #[must_use]
    pub fn with_window_controls(mut self, show: bool) -> Self {
        match &mut self {
            Self::Custom {
                show_window_controls,
                ..
            } => *show_window_controls = show,
            other => debug_assert!(false, "with_window_controls on {other:?}"),
        }
        self
    }

    /// Where the window controls of a [`WindowChrome::Custom`] title bar sit
    /// in a window of `window_size` (window coordinates, logical pixels), so
    /// the app can keep its own title-bar content clear of them. A press in
    /// this rect never reaches the app. `None` when the controls are hidden
    /// and for the other chrome policies (the OS draws its controls outside
    /// the content).
    pub fn window_controls_rect(&self, window_size: Size) -> Option<Rect> {
        crate::chrome::ChromeFrame::new(self, true, crate::chrome::ControlsConvention::host())?
            .controls_rect(window_size)
    }
}

// ─────────────────────────────────────────────────────────────────────────
// WindowKind — app content vs framework chrome (theming discriminator)
// ─────────────────────────────────────────────────────────────────────────

/// **Window kind: app content vs framework chrome.**
///
/// The *structural* discriminator that decides whether a window is the
/// inspected app's own content or framework-owned chrome (DevTools, future
/// inspectors). Theming keys on it, never on a window title.
///
/// # Why it lives in `openapp-platform`
///
/// `openapp-widget` (which owns the `window_created` theme gate) cannot depend
/// on `openapp-devtools` (which opens the DevTools window) — that would be a
/// crate cycle. `openapp-platform` is the shared lower crate both already
/// depend on (the `DEVTOOLS_WINDOW_TITLE` constant lives here too), so
/// `WindowKind` placed here is reachable from both without a cycle.
///
/// # Theming consequence
///
/// - [`WindowKind::AppContent`] windows **honor** the app's `.no_theme()`
///   (`ThemeIntent::Disabled` keeps them at `ComputedStyle::root_default`).
/// - [`WindowKind::FrameworkChrome`] windows **always theme** — regardless of
///   the app's `.no_theme()`. A `.no_theme()` is a statement about the app's
///   own content, never about the framework's own inspector chrome over it.
///
/// `#[non_exhaustive]` mirroring [`WindowChrome`] — a later release may add
/// further kinds (e.g. an OS-popover / tooltip kind) without a breaking
/// change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
#[derive(Default)]
pub enum WindowKind {
    /// The inspected app's own content. **Default.** Honors the app's
    /// `.no_theme()` opt-out (per-window `ThemeIntent::Disabled`).
    #[default]
    AppContent,
    /// Framework-owned chrome (DevTools, future inspectors). Always themes,
    /// regardless of the app's `.no_theme()`. `openapp_devtools::open_devtools_window`
    /// opens its window with this kind.
    FrameworkChrome,
}

/// **Per-window theme intent.**
///
/// A window's *intent* for theming, resolved **per window** when the widget
/// app creates it (`App::window_created`). Theme intent is **window-scoped**:
/// two windows of the same process may legitimately resolve to different theme
/// states (the platform reality this matches: on macOS, `NSWindow.appearance`
/// is per-window). There is NO process-global "the app's theme".
///
/// The app-level builders (`WidgetApp::theme` / `appearance` / `no_theme`)
/// record the **process default** every window without its own intent uses.
/// A window carries its own intent from open with [`WindowConfig::theme`];
/// [`WindowHandle::theme_intent`] reads back the resolved
/// intent as a debug door.
///
/// `#[non_exhaustive]`: later intents (a per-window appearance, say) can be
/// added without a breaking change; a `match` needs a `_` arm.
#[derive(Clone)]
#[non_exhaustive]
pub enum ThemeIntent {
    /// **Default.** This window auto-installs `Theme::system_signal()` when
    /// it is created (the auto-follow default). The resolved signal is
    /// recorded back as this window's own [`ThemeIntent::Explicit`]. Windows
    /// share the OS source while keeping independent intent/subscriptions.
    FollowSystem,
    /// This window tracks the supplied signal (the app-level `.theme(sig)` /
    /// `.appearance(..)` default, or a per-window signal).
    Explicit(ReadSignal<Theme>),
    /// This window opts out of theming and stays at the root default style
    /// (background transparent). App-content windows only: framework chrome
    /// ([`WindowKind::FrameworkChrome`]) always themes.
    Disabled,
}

impl ThemeIntent {
    /// The theme signal this intent follows: the supplied signal of
    /// [`Self::Explicit`], or for [`Self::FollowSystem`] the shared
    /// `Theme::system_signal()`. `None` for [`Self::Disabled`], a window that
    /// stays at the root default style.
    pub fn theme_signal(&self) -> Option<ReadSignal<Theme>> {
        match self {
            Self::FollowSystem => Some(Theme::system_signal()),
            Self::Explicit(signal) => Some(signal.clone()),
            Self::Disabled => None,
        }
    }

    /// Whether this intent follows the OS appearance through a signal it
    /// installs itself ([`Self::FollowSystem`]), which the window records
    /// back as its own [`Self::Explicit`] resolution.
    pub fn follows_system(&self) -> bool {
        match self {
            Self::FollowSystem => true,
            Self::Explicit(_) | Self::Disabled => false,
        }
    }
}

impl std::fmt::Debug for ThemeIntent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::FollowSystem => f.write_str("FollowSystem"),
            Self::Explicit(_) => f.write_str("Explicit(..)"),
            Self::Disabled => f.write_str("Disabled"),
        }
    }
}

/// Canonical title of the framework's DevTools window.
///
/// **Single source of truth shared across crates to avoid a magic
/// string.** The DevTools window is FRAMEWORK chrome (a second winit
/// window the framework opens for the inspected app), NOT inspected-app
/// content. `openapp-devtools::open_devtools_window` builds the window's
/// [`WindowConfig`] with `.title(DEVTOOLS_WINDOW_TITLE)` for the OS title
/// bar.
///
/// The title is NOT the theming discriminator: theming keys on
/// [`WindowKind::FrameworkChrome`] (set by `open_devtools_window` alongside
/// this title) — see [`WindowKind`]. This constant is only the OS-visible
/// window title.
pub const DEVTOOLS_WINDOW_TITLE: &str = "DevTools";

// ─────────────────────────────────────────────────────────────────────────
// WindowConfig — the builder users call to describe a new window
// ─────────────────────────────────────────────────────────────────────────

/// Window configuration. Builder pattern — the type is `#[non_exhaustive]`,
/// so it is never constructed by struct literal.
///
/// Typical use: `WindowConfig::default().title("Hello").size(Size::new(800.0, 600.0))`.
///
/// **Defaults:** `resizable=true`, `decorations=true`,
/// `chrome=WindowChrome::Default` — a default window is a normal
/// OS-decorated, resizable window.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct WindowConfig {
    /// Stable desktop identity. On Linux this is Wayland app_id and X11
    /// WM_CLASS. Use the reverse-DNS basename of the installed .desktop file.
    /// It follows the app-id rule
    /// ([`validate_app_id`](crate::identity::validate_app_id)): ASCII letters,
    /// digits, `.`, `-` and `_`, one path component.
    pub app_id: Option<String>,
    /// Title shown in the OS title bar (or the custom title bar, when
    /// [`WindowChrome::Custom`] is in effect).
    pub title: String,
    /// Initial client-area size in logical pixels. `Size::default()` (zero)
    /// means "let the OS pick a sensible default." A remembered window
    /// ([`remember_frame`](WindowConfig::remember_frame)) with a saved frame
    /// opens at the saved size instead, and a set size is bounded to the
    /// monitor the window opens on.
    pub size: Size,
    /// Initial outer-frame origin in logical pixels (top-left of the
    /// window including OS chrome). `None` means "let the OS place the
    /// window" — the positional twin of a zero [`size`](WindowConfig::size).
    /// Placement is advisory: Wayland does not expose global window origins
    /// and ignores this request. Its persisted geometry restores only size.
    ///
    /// This is also the restore half of window-geometry persistence: a
    /// saved frame's origin is seeded here and applied when the window is
    /// created. Reading and writing the saved frames happens above this
    /// crate, in the widget layer.
    pub position: Option<Point>,
    /// Minimum client-area size. `None` means "no minimum."
    pub min_size: Option<Size>,
    /// Whether the user can resize the window via OS chrome.
    pub resizable: bool,
    /// Whether the OS draws decorations (title bar, borders). Set this
    /// `false` to opt out without setting [`WindowChrome::None`] explicitly.
    pub decorations: bool,
    /// Whether the window background is transparent. The chrome is unchanged:
    /// a transparent window still has the title bar its
    /// [`chrome`](Self::chrome) asks for.
    pub transparent: bool,
    /// Whether the window stays above other windows (palette / tool window).
    pub always_on_top: bool,
    /// Declared owner: this window stays ordered above it; the relation ends
    /// when either window closes. Missing owners are refused by
    /// WindowHandle::open.
    pub owner: Option<WindowId>,
    /// Chrome / title-bar policy. See [`WindowChrome`].
    pub chrome: WindowChrome,
    /// Window kind: app content vs framework chrome. See [`WindowKind`]. Defaults to [`WindowKind::AppContent`].
    /// `openapp_devtools::open_devtools_window` sets
    /// [`WindowKind::FrameworkChrome`]; the `openapp-widget` `window_created`
    /// theme gate keys on this field (not on the title string) to decide
    /// whether the window always themes regardless of `.no_theme()`.
    pub kind: WindowKind,
    /// The render backend this window presents through. See [`Backend`].
    /// Defaults to [`Backend::Auto`]: a zero-config window gets the GPU path
    /// — `Auto` resolves (via [`crate::resolve_backend`]) to Metal on macOS
    /// and Vulkan on Windows and Linux, with Softbuffer as the transparent
    /// fallback when no GPU device comes up. The runtime hands this field to
    /// `resolve_backend` at window creation; the elected backend drives the
    /// per-window present path.
    pub backend: Backend,
    /// Whether this window takes part in frame persistence.
    /// `true` (the default): an app with an id (`with_app_id`) reopens the window
    /// at its last saved frame, applied automatically before native creation,
    /// and saves the frame when the window closes. `false` (a splash, a
    /// transient): the window opens at this config's own frame and nothing is
    /// saved for it. Which windows have a saved frame at all is decided by
    /// [`frame_key`](WindowConfig::frame_key). See [`Self::remember_frame`].
    pub remember_frame: bool,
    /// The name this window's saved frame is stored and restored under. `None` (the default): the app's primary window
    /// persists under the framework's `main` key; a secondary window has no
    /// key and is neither restored nor saved. See [`Self::frame_key`].
    pub frame_key: Option<String>,
    /// The window's base reading direction *intent*:
    /// [`LayoutDirection::Auto`] (the default) follows the active locale's
    /// direction; `Ltr` / `Rtl` pin this window regardless of locale. Set at
    /// open with [`Self::layout_direction`]; read back with
    /// [`WindowHandle::layout_direction`].
    pub layout_direction: LayoutDirection,
    /// The window's own theme intent. `None` (the
    /// default): the app's process default (`WidgetApp::theme` / `appearance`
    /// / `no_theme`) applies. Set at open with [`Self::theme`]; the resolved
    /// intent reads back on [`WindowHandle::theme_intent`].
    pub theme: Option<ThemeIntent>,
    /// The window's close veto (default `ClosePolicy::Allow`): asked when
    /// the user closes the window. Set with [`Self::close_policy`].
    pub close_policy: crate::ClosePolicy,
    /// The reactive title set by [`Self::title_signal`]; `None` for a
    /// static title.
    title_binding: Option<MaybeSignal<String>>,
}

impl WindowConfig {
    /// Ask `policy` before the user closes this window — "save before
    /// closing" for a document window. See [`crate::ClosePolicy`]: every
    /// window is asked, the last one before the app's quit policy.
    pub fn close_policy(mut self, policy: crate::ClosePolicy) -> Self {
        self.close_policy = policy;
        self
    }

    /// Supply the stable desktop identity; WidgetApp fills this from with_app_id
    /// when it is otherwise absent. The Linux .desktop basename must match.
    pub fn app_id(mut self, app_id: impl Into<String>) -> Self {
        self.app_id = Some(app_id.into());
        self
    }
    /// Set the window title. A later [`Self::title_signal`] or `title` call
    /// replaces it.
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self.title_binding = None;
        self
    }

    /// Bind the window title to a value that may change: a plain string or a
    /// signal. The value at this call becomes [`Self::title`], the title of the
    /// window's first frame; the window's runtime follows every later change.
    pub fn title_signal(mut self, title: impl Into<MaybeSignal<String>>) -> Self {
        let title = title.into();
        self.title = title.peek();
        self.title_binding = Some(title);
        self
    }

    /// The reactive title bound by [`Self::title_signal`], or `None` when the
    /// title is static.
    pub fn title_binding(&self) -> Option<&MaybeSignal<String>> {
        self.title_binding.as_ref()
    }

    /// Set the initial size (logical pixels).
    pub fn size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }

    /// Set the initial outer-frame origin (logical pixels) — where the
    /// window opens, top-left including OS chrome.
    ///
    /// The positional twin of [`size`](WindowConfig::size), and the
    /// restore half of window-geometry persistence: the runtime seeds a
    /// saved origin here and it is applied at creation. Leaving it unset
    /// (`position == None`, the default) lets the OS place the window.
    pub fn position(mut self, pos: Point) -> Self {
        self.position = Some(pos);
        self
    }

    /// Set the minimum size (logical pixels).
    pub fn min_size(mut self, size: Size) -> Self {
        self.min_size = Some(size);
        self
    }

    /// Set whether the user can resize the window.
    pub fn resizable(mut self, r: bool) -> Self {
        self.resizable = r;
        self
    }

    /// Set whether OS decorations are drawn.
    pub fn decorations(mut self, d: bool) -> Self {
        self.decorations = d;
        self
    }

    /// Set whether the window background is transparent.
    pub fn transparent(mut self, t: bool) -> Self {
        self.transparent = t;
        self
    }

    /// Set whether the window stays above other windows.
    pub fn always_on_top(mut self, a: bool) -> Self {
        self.always_on_top = a;
        self
    }

    /// Own this window by `owner`: ordered above that owner on every host,
    /// the relation ends when either window closes. This is a relation, not
    /// activation.
    /// Creation returns `PlatformError::MissingWindowOwner` when the named
    /// owner is not live; it never chooses another window implicitly.
    pub fn owned_by(mut self, owner: WindowId) -> Self {
        self.owner = Some(owner);
        self
    }

    /// Set the chrome policy (default / none / custom).
    pub fn chrome(mut self, c: WindowChrome) -> Self {
        self.chrome = c;
        self
    }

    /// Set the window kind (app content / framework chrome).
    ///
    /// Mirrors [`Self::chrome`]. Framework chrome
    /// ([`WindowKind::FrameworkChrome`]) always themes regardless of the app's
    /// `.no_theme()`; app content ([`WindowKind::AppContent`], the default)
    /// honors it. The canonical production caller is
    /// `openapp_devtools::open_devtools_window`.
    pub fn kind(mut self, k: WindowKind) -> Self {
        self.kind = k;
        self
    }

    /// Set the render backend for this window.
    ///
    /// Requests a specific [`Backend`] (e.g.
    /// `WindowConfig::default().backend(Backend::Softbuffer)` to force the CPU
    /// fallback). The default is [`Backend::Auto`], which resolves (via
    /// [`crate::resolve_backend`]) to Metal on macOS and Vulkan on Windows and
    /// Linux; Softbuffer is the transparent fallback when no GPU device is
    /// available.
    pub fn backend(mut self, b: Backend) -> Self {
        self.backend = b;
        self
    }

    /// Set whether this window remembers its frame (default `true`).
    ///
    /// With an app id set, a remembered window reopens at its last saved size
    /// and origin with no app code; `remember_frame(false)` opts a window out
    /// of both the restore and the save, so it always opens at the frame this
    /// config describes — a keyed window included. A remembered window still
    /// needs a key to persist: the primary window has the `main` key by
    /// default, a secondary window only the one [`Self::frame_key`] gives it.
    pub fn remember_frame(mut self, remember: bool) -> Self {
        self.remember_frame = remember;
        self
    }

    /// Name the saved frame this window is stored and restored under:
    /// the frame persists as `window-geometry.<key>` in the
    /// app's `Preferences`, so the same window role — an inspector, a
    /// palette — reopens at its last frame in every session, whatever order
    /// the app's windows were opened in. Window ids are handed out in open
    /// order and never name a window across sessions, so a secondary window
    /// WITHOUT a key is neither restored nor saved. The primary window
    /// persists under `main` by default; an explicit key replaces it. Two
    /// live windows sharing one key share one saved frame: the last one to
    /// close is the one that is saved. `remember_frame(false)` still opts a
    /// keyed window out of both halves.
    pub fn frame_key(mut self, key: impl Into<String>) -> Self {
        self.frame_key = Some(key.into());
        self
    }

    /// Set the window's base reading direction (default
    /// [`LayoutDirection::Auto`]: follow the locale). `Ltr` / `Rtl` pin this
    /// window — a debug overlay, a single-language UI — while other windows
    /// keep following the locale. The direction is fixed at open.
    pub fn layout_direction(mut self, direction: LayoutDirection) -> Self {
        self.layout_direction = direction;
        self
    }

    /// Give this window its own theme intent, fixed at open: follow a theme
    /// signal ([`ThemeIntent::Explicit`]), follow the system, or stay unthemed
    /// ([`ThemeIntent::Disabled`]). Without it the window uses the app's
    /// process default.
    pub fn theme(mut self, intent: ThemeIntent) -> Self {
        self.theme = Some(intent);
        self
    }

    /// Whether the OS draws its own title bar and frame for this window,
    /// derived from [`self.chrome`](WindowConfig::chrome) and
    /// [`self.decorations`](WindowConfig::decorations):
    ///
    /// - [`WindowChrome::Default`] — defers to `self.decorations` (the
    ///   OS-chrome opt-out path; `decorations=false` produces a bare
    ///   window without changing the chrome variant).
    /// - [`WindowChrome::None`] — `false` (bare window, ignores the
    ///   `decorations` field).
    /// - [`WindowChrome::Custom { .. }`] — `false`: the app draws the title
    ///   bar (on macOS the native traffic lights stay, over the app's bar).
    pub fn effective_decorations(&self) -> bool {
        match self.chrome {
            WindowChrome::Default => self.decorations,
            WindowChrome::None | WindowChrome::Custom { .. } => false,
        }
    }
}

impl Default for WindowConfig {
    /// Sensible defaults: resizable + decorated + OS chrome.
    fn default() -> Self {
        Self {
            app_id: None,
            title: String::new(),
            size: Size::default(),
            position: None,
            min_size: None,
            resizable: true,
            decorations: true,
            transparent: false,
            always_on_top: false,
            owner: None,
            chrome: WindowChrome::Default,
            kind: WindowKind::AppContent,
            // The default backend is `Auto`: the host's native GPU backend
            // (Metal on macOS, Vulkan on Windows and Linux), with the
            // Softbuffer fallback. A zero-config window gets the GPU path.
            backend: Backend::Auto,
            remember_frame: true,
            frame_key: None,
            layout_direction: LayoutDirection::Auto,
            theme: None,
            close_policy: crate::ClosePolicy::Allow,
            title_binding: None,
        }
    }
}

/// Pre-flight check that the [`WindowChrome`] policy on `config` can lay out
/// a window.
///
/// Every policy opens a window on every host; a [`WindowChrome::Custom`] whose
/// `title_bar_height` is not finite and positive, or whose draggable region is
/// not finite with a non-negative size, returns
/// [`PlatformError::InvalidChrome`].
///
/// Called from `OpenAppHandler::create_window_with_id` BEFORE
/// `build_attributes`, the single live window-creation seam (there is no
/// user-callable window constructor — see the module doc on the
/// deferred-creation model).
pub fn validate_chrome(config: &WindowConfig) -> Result<(), PlatformError> {
    crate::chrome::validate(&config.chrome)
        .map_err(|message| PlatformError::InvalidChrome { message })
}

// ─────────────────────────────────────────────────────────────────────────
// WindowId — opaque newtype around NonZeroU64
// ─────────────────────────────────────────────────────────────────────────

/// Stable id for a window. [`WindowId::MAIN`] is the first/only window
/// for single-window apps. Additional windows get fresh ids from the
/// runtime — a monotonically increasing `NonZeroU64` starting at 2; ids
/// are never reused within a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WindowId(NonZeroU64);

impl WindowId {
    /// The id of the first / only window for single-window apps. Always
    /// `WindowId(NonZeroU64::new(1).unwrap())`.
    pub const MAIN: WindowId = WindowId(match NonZeroU64::new(1) {
        Some(v) => v,
        // unreachable: 1 is non-zero
        None => panic!("WindowId::MAIN: 1 is non-zero"),
    });

    /// Construct a `WindowId` from a raw non-zero `u64`. Reserved for
    /// runtime internals — user code does not call this.
    #[doc(hidden)]
    pub fn from_raw(v: NonZeroU64) -> Self {
        Self(v)
    }

    /// Return the raw non-zero `u64` underlying this id. Reserved for
    /// runtime internals.
    #[doc(hidden)]
    pub fn raw(self) -> NonZeroU64 {
        self.0
    }
}

/// Translate an OpenApp [`CursorIcon`] to a winit `CursorIcon`. Lives
/// here (not in `event_translate.rs`) because the mapping is a
/// window concern, not an event-translation one.
fn translate_cursor(icon: CursorIcon) -> winit::window::CursorIcon {
    use winit::window::CursorIcon as Wi;
    // One entry per `CursorIcon` variant; the match lives in `openapp-geo`
    // (the enum's home), so a new icon is a missing field here rather than
    // a silent platform default.
    openapp_geo::__private::CursorIconTable {
        default: Wi::Default,
        pointer: Wi::Pointer,
        i_beam: Wi::Text,
        crosshair: Wi::Crosshair,
        e_resize: Wi::EResize,
        n_resize: Wi::NResize,
        ne_resize: Wi::NeResize,
        nw_resize: Wi::NwResize,
        s_resize: Wi::SResize,
        se_resize: Wi::SeResize,
        sw_resize: Wi::SwResize,
        w_resize: Wi::WResize,
        ew_resize: Wi::EwResize,
        ns_resize: Wi::NsResize,
        nesw_resize: Wi::NeswResize,
        nwse_resize: Wi::NwseResize,
        r#move: Wi::Move,
        copy: Wi::Copy,
        grabbing: Wi::Grabbing,
        not_allowed: Wi::NotAllowed,
        help: Wi::Help,
        wait: Wi::Wait,
        progress: Wi::Progress,
    }
    .pick(icon)
}

// ─────────────────────────────────────────────────────────────────────────
// WindowHandle — opaque user-facing handle
// ─────────────────────────────────────────────────────────────────────────

/// User-facing handle for opening, focusing, and closing windows
/// imperatively. Cheap to clone; internally a [`WindowId`] plus a weak
/// reference into the runtime's window registry.
///
/// **Thread-Send is NOT guaranteed** — winit windows are main-thread-only
/// on macOS. Cloning a handle and passing it to a worker thread is undefined
/// behavior; the type intentionally does not implement `Send`/`Sync` (the
/// runtime store is `Rc<RefCell<…>>`, both of which are `!Send`).
#[derive(Clone)]
pub struct WindowHandle {
    /// The id this handle resolves through.
    id: WindowId,
    /// Weak reference into the runtime's window registry. The runtime
    /// owns a strong `Rc` inside [`crate::app::OpenAppHandler`]; handles
    /// borrow weakly so dropping the runtime invalidates them
    /// gracefully (operations become no-ops, never use-after-free).
    runtime: Weak<RefCell<RuntimeWindows>>,
}

impl std::fmt::Debug for WindowHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WindowHandle")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// The runtime's window registry. Owned by [`crate::app::OpenAppHandler`]
/// inside an `Rc<RefCell<…>>` so [`WindowHandle`]s can hold weak refs.
///
/// The `HashMap<WindowId, …>` holds one entry per open window, so events
/// and window operations route by [`WindowId`].
#[cfg(target_os = "linux")]
pub(crate) type NativeWindow = std::sync::Arc<winit::window::Window>;
#[cfg(not(target_os = "linux"))]
pub(crate) type NativeWindow = Rc<winit::window::Window>;

pub(crate) struct RuntimeWindows {
    pub(crate) windows: HashMap<WindowId, NativeWindow>,
}

impl RuntimeWindows {
    pub(crate) fn new() -> Self {
        Self {
            windows: HashMap::new(),
        }
    }
}

impl WindowHandle {
    /// Physical outer and client bounds for accessibility adapters. Wayland
    /// uses a zero origin because the compositor does not expose screen position.
    pub fn accessibility_window_bounds(&self) -> Option<(Rect, Rect)> {
        let runtime = self.runtime.upgrade()?;
        let registry = runtime.borrow();
        let window = registry.windows.get(&self.id)?;
        let outer = window.outer_position().unwrap_or_default();
        let inner = window.inner_position().unwrap_or_default();
        let outer_size = window.outer_size();
        let inner_size = window.inner_size();
        Some((
            Rect::new(
                outer.x as f32,
                outer.y as f32,
                outer_size.width as f32,
                outer_size.height as f32,
            ),
            Rect::new(
                inner.x as f32,
                inner.y as f32,
                inner_size.width as f32,
                inner_size.height as f32,
            ),
        ))
    }

    /// Whether the native window currently has keyboard focus.
    pub fn has_native_focus(&self) -> bool {
        self.runtime.upgrade().is_some_and(|runtime| {
            runtime
                .borrow()
                .windows
                .get(&self.id)
                .is_some_and(|window| window.has_focus())
        })
    }
    #[cfg(any(target_os = "linux", windows))]
    pub(crate) fn native_window(&self) -> Option<NativeWindow> {
        self.runtime
            .upgrade()?
            .borrow()
            .windows
            .get(&self.id)
            .cloned()
    }
    /// Construct a [`WindowHandle`] from the runtime's registry.
    /// Crate-private — only [`crate::app::OpenAppHandler`] and the Phase
    /// 1 multi-window dispatch path inside this crate mint handles.
    /// External crates that need a handle for testing use
    /// [`empty_window_handle_for_test_support`].
    ///
    /// Production callers: `OpenAppHandler::drain_pending_windows`
    /// mints one per materialized deferred-creation request and passes
    /// it to [`crate::app::App::window_created`] (the canonical
    /// per-window callback-registration seam, e.g.,
    /// `openapp_widget::WidgetApp` captures a clone to wire the IME
    /// cursor-area callback). Production callers within this crate
    /// also use this constructor for the production `OPEN_DISPATCHER`
    /// closure ([`make_production_dispatcher`]).
    pub(crate) fn new(id: WindowId, runtime: &Rc<RefCell<RuntimeWindows>>) -> Self {
        Self {
            id,
            runtime: Rc::downgrade(runtime),
        }
    }

    /// Open a new window with the given config.
    ///
    /// The new window's widget tree comes from the app, not from this call:
    /// a multi-window app registers a per-window body factory with
    /// `WidgetApp::with_per_window_body`, which builds the body for each
    /// window as it is created.
    ///
    /// # Asynchronous creation
    ///
    /// `WindowHandle::open` is deferred-by-design. The returned handle's
    /// [`WindowHandle::id()`] resolves **synchronously** (the platform
    /// pre-allocates a [`WindowId`] before this call returns), but the
    /// **real OS-level winit window does not appear until the next event-
    /// loop tick** — specifically, the next
    /// `winit::application::ApplicationHandler::about_to_wait` callback
    /// drains the deferred-creation queue and calls
    /// `winit::event_loop::ActiveEventLoop::create_window(...)` for each
    /// pending request.
    ///
    /// Why deferred: winit's `&ActiveEventLoop` (the only path to materialize
    /// a window) is reachable only from inside winit-supplied callbacks
    /// (`resumed`, `window_event`, `about_to_wait`). The dispatcher closure
    /// installed for `WindowHandle::open` runs from inside `App::on_event`
    /// where `&ActiveEventLoop` is unreachable, so the production
    /// install enqueues a `(WindowId, WindowConfig)` pair onto a thread-
    /// local deferred queue and returns the handle. The next
    /// `about_to_wait` tick (≤ ~16 ms wall-clock — invisible) drains the
    /// queue against the live `&ActiveEventLoop`.
    ///
    /// User-visible consequences:
    ///
    /// - `handle.id()` is valid immediately; the per-window body factory
    ///   receives the same id when the window is created.
    /// - `handle.set_title(...)` / `handle.request_redraw()` /
    ///   `handle.focus()` may silently no-op until the OS window has been
    ///   materialized on the next event-loop tick — they look up the
    ///   handle's id in the runtime registry; until the OS window is
    ///   inserted, the lookup misses and the no-op path runs.
    /// - **Apps must wait at least one event-loop tick before inserting
    ///   widgets into the new window's per-window arena.** The framework's
    ///   `WidgetApp` allocates the per-window [`Runtime`][rt] via
    ///   `App::window_created` during the `about_to_wait` drain — querying
    ///   `WidgetApp::runtime_mut(handle.id())` before that drain returns
    ///   `None`.
    ///
    /// [rt]: crate
    ///
    /// # Errors
    ///
    /// Everything that can be checked without the OS is checked here, before
    /// anything is queued: a malformed [`WindowChrome::Custom`] returns
    /// [`PlatformError::InvalidChrome`] and an
    /// [`app_id`](WindowConfig::app_id) that
    /// [`validate_app_id`](crate::identity::validate_app_id) refuses returns
    /// [`PlatformError::InvalidIdentity`]. A failure the OS reports when the
    /// window is created on the next tick retires the window instead: the
    /// handle's operations no-op, [`window_closed`] fires for its id, a trace
    /// event records the error, and debug builds write it to stderr.
    ///
    /// Returns [`PlatformError::RuntimeNotStarted`] if called before
    /// [`crate::run_app`] has bound the multi-window dispatcher on the
    /// current thread.
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn open(config: WindowConfig) -> Result<WindowHandle, PlatformError> {
        validate_chrome(&config)?;
        if let Some(app_id) = config.app_id.as_deref() {
            crate::identity::validate_app_id(app_id)?;
        }
        OPEN_DISPATCHER.with(|cell| match cell.borrow().as_ref() {
            Some(dispatcher) => dispatcher(config),
            None => Err(PlatformError::RuntimeNotStarted {
                message: "WindowHandle::open: no multi-window dispatcher bound \
                          on this thread; call run_app(config, app) first or \
                          install a __test-support dispatcher"
                    .to_string(),
            }),
        })
    }

    /// Close the window the handle points at. The runtime drops the
    /// underlying `winit::window::Window` and `softbuffer::Surface`; if
    /// this was the last window, the close becomes a quit attempt
    /// ([`crate::QuitReason::LastWindow`]) that the app's
    /// [`crate::QuitPolicy`] decides.
    ///
    /// **Cross-component close channel.** Removing the
    /// `RuntimeWindows` registry entry alone does NOT close the OS
    /// window: the handler-owned `OwnedWindow` (the
    /// `Rc<winit::window::Window>` + softbuffer `Surface`) keeps the
    /// NSWindow alive, and winit closes the NSWindow only when
    /// `winit::window::Window` is dropped. So `close()` cannot just drop
    /// the registry entry — it must signal the winit-side handler
    /// (`crate::app::OpenAppHandler`) to drop the `OwnedWindow`. Mirroring
    /// the deferred-open pattern (`OPEN_DEFERRED_QUEUE`), it enqueues a
    /// `CloseRequest` onto the per-thread `CLOSE_DEFERRED_QUEUE`; the
    /// handler drains it on the next `about_to_wait` tick
    /// (`OpenAppHandler::drain_pending_closes`), running the SAME teardown
    /// the OS-initiated `WindowEvent::CloseRequested` arm does
    /// (`owned_windows.remove` + `winit_to_our.remove` +
    /// `runtime_windows` removal + the last-window `event_loop.exit()`
    /// check + the cached `sb_context` release).
    ///
    /// The registry entry is removed at DRAIN time (the handler's
    /// canonical `teardown_window`), deliberately NOT eagerly here:
    /// the drain first runs the App's `on_window_close` hook, whose
    /// geometry SAVE arm reads the live frame off a stashed handle —
    /// an eager removal blinded that read (`outer_position()` → `None`)
    /// so `WindowHandle::close`-initiated closes silently skipped the
    /// save while `request_window_close` ones persisted. Between this
    /// call and the next `about_to_wait` tick the handle keeps
    /// resolving, which matches reality: the OS window is factually
    /// alive until the drain drops its `OwnedWindow`.
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn close(self) {
        if self.runtime.upgrade().is_none() {
            // Runtime gone: the windows already shut down with it. No
            // OwnedWindow remains to drop, so skip the close dispatch.
            return;
        }
        // Signal the winit-side handler to drop the OwnedWindow keeping
        // the NSWindow alive. Enqueued unconditionally on the per-thread
        // queue the handler drains in `about_to_wait`; a stale id (the
        // window already torn down) is a no-op at drain time.
        CLOSE_DEFERRED_QUEUE.with(|q| {
            q.borrow_mut().push_back(CloseRequest {
                id: self.id,
                user: false,
            })
        });
        crate::wake_event_loop();
    }

    /// Bring the window to the foreground. A minimized window is restored first.
    pub fn focus(&self) {
        if let Some(rt) = self.runtime.upgrade() {
            if let Some(w) = rt.borrow().windows.get(&self.id) {
                bring_to_foreground(w);
            }
        }
    }

    /// Begin a native window drag from a pointer press (needed without decorations).
    /// Returns an error if the compositor rejects the request or the window closed.
    pub fn drag_window(&self) -> Result<(), crate::PlatformError> {
        let rt = self
            .runtime
            .upgrade()
            .ok_or(crate::PlatformError::Unsupported {
                capability: "window-drag",
                backend: "closed",
            })?;
        let windows = rt.borrow();
        let window = windows
            .windows
            .get(&self.id)
            .ok_or(crate::PlatformError::Unsupported {
                capability: "window-drag",
                backend: "closed",
            })?;
        window
            .drag_window()
            .map_err(|_| crate::PlatformError::Unsupported {
                capability: "window-drag",
                backend: "compositor",
            })
    }

    /// Tell the OS whether the focused input in this window is a password
    /// field. The widget runtime calls it as focus moves (`password(true)`
    /// fields); what each host does with it:
    ///
    /// - **macOS** — secure event input (`EnableSecureEventInput`) is on
    ///   while a password field has focus in the focused window, and off
    ///   when focus moves to another field, the window loses focus or closes:
    ///   other processes cannot read the keystrokes typed into it.
    /// - **Windows** — the OS has no application-level keystroke protection;
    ///   the hint has no effect (input methods are turned off separately
    ///   through [`Self::set_ime_allowed`]).
    /// - **Linux** — Wayland passes the password purpose to the input method
    ///   (text-input content purpose); X11 has no equivalent.
    pub fn set_ime_purpose(&self, password: bool) {
        note_secure_input_request(self.id, password);
        if let Some(rt) = self.runtime.upgrade() {
            if let Some(window) = rt.borrow().windows.get(&self.id) {
                window.set_ime_purpose(if password {
                    winit::window::ImePurpose::Password
                } else {
                    winit::window::ImePurpose::Normal
                });
            }
        }
    }

    /// Set the title shown in the OS title bar. Forwards to the live
    /// `winit::window::Window` for this handle's id.
    pub fn set_title(&self, title: &str) {
        if let Some(rt) = self.runtime.upgrade() {
            if let Some(w) = rt.borrow().windows.get(&self.id) {
                w.set_title(title);
            }
        }
    }

    /// The id of the window this handle points at.
    pub fn id(&self) -> WindowId {
        self.id
    }

    /// Set the OS pointer cursor icon. Forwards to the live
    /// `winit::window::Window` for this handle's id. The widget runtime
    /// calls this from its cursor-resolution walk:
    /// `MouseMove` resolves the innermost `Widget::cursor_icon`
    /// along the hit-test path and hands the result here so the OS
    /// pointer updates (resize handles, I-beams, link pointers).
    ///
    /// Mirrors [`Self::set_ime_cursor_area`] — the `WidgetApp`
    /// orchestrator captures a clone of this handle inside
    /// `App::window_created` and installs a forwarding closure on the
    /// per-window `Runtime` (`Runtime::set_cursor_icon_request`).
    pub fn set_cursor_icon(&self, icon: CursorIcon) {
        let _ = self.try_set_cursor_icon(icon);
    }

    /// Apply to a live native target. False means no application occurred.
    /// Winit supplies no additional operating-system acknowledgement.
    pub fn try_set_cursor_icon(&self, icon: CursorIcon) -> bool {
        if let Some(rt) = self.runtime.upgrade() {
            if let Some(w) = rt.borrow().windows.get(&self.id) {
                w.set_cursor(translate_cursor(icon));
                return true;
            }
        }
        false
    }

    /// Report the IME cursor-area rect to the OS. Forwards to the live
    /// `winit::window::Window` for this handle's id. The widget runtime
    /// calls this from its post-layout `set_ime_cursor_area`
    /// step; widgets that hold a [`WindowHandle`]
    /// can also call it directly to report caret rects without going
    /// through `App::on_event`.
    ///
    /// `rect` is in window-logical coordinates.
    pub fn set_ime_cursor_area(&self, rect: Rect) {
        if let Some(rt) = self.runtime.upgrade() {
            if let Some(w) = rt.borrow().windows.get(&self.id) {
                let position = winit::dpi::LogicalPosition::new(
                    f64::from(rect.origin.x),
                    f64::from(rect.origin.y),
                );
                let size = winit::dpi::LogicalSize::new(
                    f64::from(rect.size.width),
                    f64::from(rect.size.height),
                );
                w.set_ime_cursor_area(position, size);
            }
        }
    }

    /// Allow or forbid OS IME composition for this window. Forwards to the
    /// live `winit::window::Window::set_ime_allowed` for this handle's id.
    ///
    /// **The runtime→platform IME enablement seam.** winit defaults IME
    /// to `false` and never toggles it; the
    /// framework instead tracks it to focus. The widget runtime's per-window
    /// focus effect resolves the newly-focused widget's
    /// `Widget::accepts_text_input()` on every focus transition and drives
    /// this through the injected `Runtime::set_ime_allowed_request` closure
    /// (installed by `WidgetApp::window_created`, which captures a clone of
    /// this handle) — `true` for an editable field (incl. a G18 custom
    /// editor), `false` for a non-text widget or blur-to-nothing. Mirrors
    /// [`Self::set_ime_cursor_area`] / [`Self::set_cursor_icon`].
    ///
    /// No-op when the window is absent (runtime dropped, or the id is not in
    /// the registry — e.g. a handle minted via
    /// `empty_window_handle_for_test_support`); never panics on a stale
    /// handle.
    pub fn set_ime_allowed(&self, allowed: bool) {
        if let Some(rt) = self.runtime.upgrade() {
            if let Some(w) = rt.borrow().windows.get(&self.id) {
                w.set_ime_allowed(allowed);
            }
        }
    }

    /// **Tell the input method the composition is OVER** — discard whatever
    /// marked text it is still showing for this window.
    ///
    /// The framework ends a composition from its own side whenever an
    /// ordinary edit lands in one ([`crate::ImeStateMachine::end_composition`]:
    /// the preedit is committed in place, so the user keeps the text they
    /// saw). The input method does not know that, and will keep delivering
    /// for the composition it still believes in — on macOS it sends a
    /// trailing `Ime::Commit` of the very preedit we already committed. This
    /// is how the framework closes that gap at the source; the state machine's
    /// [`crate::ImeTransition::Superseded`] answer is the backstop for when it
    /// cannot (see the TODO below).
    ///
    /// The mechanism is winit's IME enablement toggle: dropping IME and
    /// immediately re-allowing it resets the window's input context, which on
    /// macOS is `discardMarkedText` on the `NSTextInputClient`. The toggle is
    /// deliberately not deduped against the focus-driven enablement the
    /// runtime tracks — it ends with IME allowed, which is what a focused
    /// editable field wants, and the focus effect re-publishes on the next
    /// transition either way.
    ///
    /// TODO (windows-port, `#[cfg(not(target_os = "macos"))]`): confirm what
    /// the winit Windows backend does with this toggle under IMM32 / TSF. If
    /// it does NOT discard the composition string there, this needs the
    /// platform-specific call instead, and until then the Windows build leans
    /// entirely on the `Superseded` backstop. NOT guessed here.
    ///
    /// No-op when the window is absent (runtime dropped, or the id is not in
    /// the registry); never panics on a stale handle.
    pub fn discard_ime_composition(&self) {
        if let Some(rt) = self.runtime.upgrade() {
            if let Some(w) = rt.borrow().windows.get(&self.id) {
                w.set_ime_allowed(false);
                w.set_ime_allowed(true);
            }
        }
    }

    /// Request a redraw on the next frame. Forwards to the live
    /// `winit::window::Window` for this handle's id; the runtime delivers
    /// a `RedrawRequested` event to the next `App::draw` call.
    pub fn request_redraw(&self) {
        if let Some(rt) = self.runtime.upgrade() {
            if let Some(w) = rt.borrow().windows.get(&self.id) {
                w.request_redraw();
            }
        }
    }

    /// Return the OS-reported scale factor (HiDPI). On a Retina-class
    /// display this is typically `2.0`; on a non-HiDPI display, `1.0`.
    ///
    /// Reads the LIVE handle — a registry-backed
    /// forward to the underlying `Rc<winit::window::Window>` (mirrors
    /// [`Self::set_title`] / [`Self::focus`]). winit reports `f64`; the
    /// public surface is `f32` (the truncation is safe for all real-world
    /// scale factors, ≤ 8.0).
    ///
    /// **Fallback:** returns `1.0` when the window is absent (runtime
    /// dropped, or the id is not in the registry — e.g. a handle minted via
    /// `empty_window_handle_for_test_support`); `1.0` is the historical
    /// default and never panics on a stale handle.
    pub fn scale_factor(&self) -> f32 {
        if let Some(rt) = self.runtime.upgrade() {
            if let Some(w) = rt.borrow().windows.get(&self.id) {
                return w.scale_factor() as f32;
            }
        }
        1.0
    }

    /// Return the current client-area size in logical pixels.
    ///
    /// Reads the LIVE handle — a registry-backed forward
    /// that reads the underlying `Rc<winit::window::Window>` physical size
    /// and divides by the OS scale. winit types never escape the
    /// signature; the result is the OpenApp [`Size`].
    ///
    /// **Fallback:** returns `Size::default()` (`{ width: 0.0, height: 0.0
    /// }`) when the window is absent (runtime dropped, or the id is not in
    /// the registry); never panics on a stale handle.
    pub fn size(&self) -> Size {
        if let Some(rt) = self.runtime.upgrade() {
            if let Some(w) = rt.borrow().windows.get(&self.id) {
                let physical = w.inner_size();
                let scale = w.scale_factor();
                let logical = physical.to_logical::<f32>(scale);
                return Size {
                    width: logical.width,
                    height: logical.height,
                };
            }
        }
        // Phase 6.1 B3 (p61-10) — __test-support fallback: no live winit
        // window for this id, but a test may have seeded a frame so it can
        // drive the SAVE arm headlessly. A live window above ALWAYS wins, so
        // production behavior is unchanged.
        #[cfg(any(test, feature = "__test-support"))]
        if let Some(size) = TEST_WINDOW_FRAMES.with(|m| m.borrow().get(&self.id).map(|f| f.1)) {
            return size;
        }
        Size::default()
    }

    /// Return the current outer-frame origin in logical pixels (the
    /// top-left of the window INCLUDING OS chrome), or `None` if it
    /// cannot be read.
    ///
    /// This is the SAVE half of the window-geometry
    /// hook: the runtime reads the live origin here to persist it. The
    /// positional twin of [`size()`](WindowHandle::size) — a
    /// registry-backed forward that reads the underlying
    /// `Rc<winit::window::Window>` physical outer position and divides by
    /// the OS scale. winit types never escape the signature; the result
    /// is the OpenApp [`Point`].
    ///
    /// **Fallback (returns `None`):** when the window is absent (runtime
    /// dropped, or the id is not in the registry), OR when the platform
    /// cannot report the origin (`winit::window::Window::outer_position`
    /// returns `Err(NotSupportedError)` on a few backends — some Wayland
    /// compositors / web). Never panics on a stale handle — the same
    /// fallback doctrine as [`size()`](WindowHandle::size), which returns
    /// `Size::default()` for the absent-window case; here the natural
    /// "absent / unreportable" value is `None`.
    ///
    /// `outer_position` (window-origin including chrome) is the correct
    /// frame anchor for save/restore: it pairs with the chrome-inclusive
    /// origin `WindowConfig::position` applies via
    /// `WindowAttributes::with_position`, so a saved-then-restored frame
    /// lands where the user left it.
    pub fn outer_position(&self) -> Option<Point> {
        if let Some(rt) = self.runtime.upgrade() {
            if let Some(w) = rt.borrow().windows.get(&self.id) {
                if let Ok(physical) = w.outer_position() {
                    let scale = w.scale_factor();
                    let logical = physical.to_logical::<f32>(scale);
                    return Some(Point::new(logical.x, logical.y));
                }
            }
        }
        // Phase 6.1 B3 (p61-10) — __test-support fallback: a test may have
        // seeded a frame for this id so it can drive the SAVE arm headlessly
        // (no live winit window under cargo test, Q29). A live window above
        // ALWAYS wins, so production behavior is unchanged.
        #[cfg(any(test, feature = "__test-support"))]
        if let Some(origin) = TEST_WINDOW_FRAMES.with(|m| m.borrow().get(&self.id).map(|f| f.0)) {
            return Some(origin);
        }
        None
    }

    /// Whether the window shows its own frame now: it is open and neither
    /// maximized, in full screen nor minimized.
    #[doc(hidden)]
    pub fn shows_normal_frame(&self) -> bool {
        if let Some(rt) = self.runtime.upgrade()
            && let Some(w) = rt.borrow().windows.get(&self.id)
        {
            return !w.is_maximized() && w.fullscreen().is_none() && w.is_minimized() != Some(true);
        }
        #[cfg(any(test, feature = "__test-support"))]
        if let Some(normal) = TEST_WINDOW_FRAMES.with(|m| m.borrow().get(&self.id).map(|f| f.2)) {
            return normal;
        }
        false
    }

    /// Live native position mutation for pumped window integration tests.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn set_native_outer_position_for_test_support(&self, position: Point) {
        if let Some(rt) = self.runtime.upgrade() {
            if let Some(window) = rt.borrow().windows.get(&self.id) {
                window.set_outer_position(winit::dpi::LogicalPosition::new(position.x, position.y));
            }
        }
    }

    /// Enumerate actual native monitor scale factors for DPI integration probes.
    #[cfg(any(test, feature = "__test-support"))]
    // AP#11-DEFERRED: the live caller is the crate-level example `pointer_native_probe` (crates/openapp-platform/examples/pointer_native_probe.rs:118 prints the actual monitor scale factors — see docs/pointer-native-validation.md §"Source probes awaiting their serialized run"), which the audit's `examples/*/src/**` reference glob cannot see (workspace-root examples only). The physical mixed-scale DPI transition it enables is a manual, serialized, hardware-dependent probe (the doc records only [2.0] available on this host), so no CI/staff whole-target leg exercises it. Mirrors the headless.rs:1158 "consumed by globs outside the audit ref-scan" deferral.
    pub fn native_monitor_scales_for_test_support(&self) -> Vec<f64> {
        let Some(rt) = self.runtime.upgrade() else {
            return Vec::new();
        };
        let registry = rt.borrow();
        let Some(window) = registry.windows.get(&self.id) else {
            return Vec::new();
        };
        window
            .available_monitors()
            .map(|monitor| monitor.scale_factor())
            .collect()
    }

    /// Read focus from the live native window, never the headless focus ledger.
    #[cfg(any(test, feature = "__test-support"))]
    // AP#11-DEFERRED: a live caller the audit does not scan — the crate example `crates/openapp-platform/examples/pointer_native_probe.rs` (ap11 scans top-level examples/ only); its former test caller, the devtools focus probe, was retired as host-dependent (w5-68).
    pub fn native_has_focus_for_test_support(&self) -> Option<bool> {
        let rt = self.runtime.upgrade()?;
        let registry = rt.borrow();
        Some(registry.windows.get(&self.id)?.has_focus())
    }

    /// Programmatic FindBar controller for this window.
    ///
    /// Returns a [`FindBarController`] bound to the per-window FindBar
    /// overlay state. The controller's `show` / `hide` / `toggle`
    /// methods drive the same internal toggle path as the Cmd+F
    /// keybinding, so user-visible behavior is identical whether the user
    /// types Cmd+F or calls `window.find_bar().toggle()`.
    ///
    /// `visible_signal()` returns a `ReadSignal<bool>` that updates
    /// reactively when the FindBar surfaces or dismisses via any path
    /// (Cmd+F, Esc, programmatic). `search_text_signal()` returns a
    /// `ReadSignal<String>` mirroring the FindBar's search-input contents;
    /// `set_search_text` sets it programmatically.
    ///
    /// # Per-window scope
    ///
    /// Each window has an independent FindBar overlay; calling
    /// `find_bar()` on two different `WindowHandle`s returns
    /// controllers that toggle independent overlays.
    ///
    /// # Lifetime
    ///
    /// The controller is cheap to clone (`Clone`-only, NOT `Copy`): it
    /// holds only the [`crate::WindowId`] and re-resolves the per-window
    /// state through the registry on every call, so a
    /// controller minted before the window materializes recovers once
    /// its runtime registers, and gracefully no-ops once the runtime
    /// drops. Outstanding controllers gracefully no-op when the bound
    /// runtime has dropped — operations never panic on a stale handle.
    /// The reactive handles it hands out (`is_visible()` /
    /// `search_text_signal()`) are likewise stale-safe: they are
    /// default-scope facade signals that read their identity value
    /// (`false` / `""`) after the window closes rather than panicking on
    /// a disposed scope cell.
    pub fn find_bar(&self) -> FindBarController {
        FindBarController::new(self.id)
    }

    /// The base reading direction *intent* this window was opened with
    /// ([`WindowConfig::layout_direction`]): `Auto`, `Ltr` or `Rtl`, unresolved.
    /// An `Auto` window's concrete direction follows the active locale and is
    /// resolved by the framework per frame. A window that no widget app has
    /// opened (or one already closed) reads `Auto`.
    pub fn layout_direction(&self) -> LayoutDirection {
        crate::window_intents::layout_direction(self.id)
    }

    /// Debug read-back: the theme intent this window RESOLVED to when it was
    /// created — its [`WindowConfig::theme`] or else the app default, with a
    /// `FollowSystem` window reading the `Explicit` system signal it installed.
    /// A window that no widget app has opened (or one already closed) reads
    /// [`ThemeIntent::FollowSystem`].
    pub fn theme_intent(&self) -> ThemeIntent {
        crate::window_intents::theme_intent(self.id)
    }

    /// Reactive [`ImeState`](crate::ImeState) handle for this window.
    ///
    /// Returns an [`ImeStateHandle`] mirroring the per-window IME
    /// state machine state owned by `openapp_widget::Runtime`. The
    /// handle updates whenever the runtime drives an IME transition
    /// (preedit / commit / disabled / focus change) — user code reads
    /// via [`ImeStateHandle::get`] for `derived` subscribers, or pulls the
    /// current value with [`ImeStateHandle::peek`] (no subscription). The
    /// handle deliberately exposes no bare `Signal<ImeState>` (C-9): it can
    /// never outlive its cell and panic.
    ///
    /// # Callback indirection
    ///
    /// `WindowHandle` lives in `openapp-platform`; the runtime that
    /// drives IME transitions lives in `openapp-widget` (which
    /// depends on `openapp-platform`). The wrong-direction reach
    /// would cycle. Resolution mirrors the
    /// [`crate::find_bar::FindBarController`] pattern: the
    /// runtime registers a per-window signal in the
    /// [`crate::ime_registry`] thread-local on construction and
    /// writes the latest state on every transition; this method
    /// reads back through the same registry.
    ///
    /// # Per-window scope
    ///
    /// Each window has its own [`crate::ime::ImeStateMachine`]; calling
    /// `ime_state()` on two different `WindowHandle`s returns handles
    /// that observe independent state machines.
    ///
    /// # No-runtime fallback
    ///
    /// If no runtime has registered for this handle's window id (e.g.
    /// the handle was minted via
    /// `empty_window_handle_for_test_support` without booting a
    /// `WidgetApp`), this method returns a handle over the shared,
    /// immortal process-global sentinel (reads always observe `Idle`, no
    /// per-call allocation). This matches the
    /// `FindBarController::visible_signal` no-runtime semantic: tests that
    /// hold a bare `WindowHandle` see the type's identity value.
    ///
    /// # Stale-safe after window close
    ///
    /// When a runtime IS registered, this returns a handle over the
    /// per-window **reclaimable facade** owned by [`crate::ime_registry`]
    /// (a `SharedDisposableSignal`)
    /// — NOT the runtime's scope-bound IME cell. A handle stashed here (e.g.
    /// captured into a long-lived `derived` label like the example below)
    /// therefore survives the window closing: after the per-window runtime
    /// drops, the facade is parked at `ImeState::Idle` by the unregister path
    /// and reads return `Idle` gracefully rather than panicking `invalid
    /// SlotMap key used` on a disposed cell. Because the handle owns its
    /// signal, the cell frees by reachability once the last stashed
    /// handle drops — zero unreachable cells. This upholds the `find_bar`
    /// rustdoc's "operations never panic on a stale handle" doctrine for the
    /// IME surface too.
    ///
    /// # Cheap-to-clone
    ///
    /// [`ImeStateHandle`] is `Clone` (it holds one owning signal handle;
    /// a clone shares the cell). Two clones read the same underlying cell — both observe the
    /// same updates regardless of which clone `derived(...)` subscribed
    /// through.
    ///
    /// # Examples
    ///
    /// ```ignore
    /// use openapp::*;
    /// // Status-bar reactive label:
    /// let ime = window_handle.ime_state();
    /// text(derived(move || match ime.get() {
    ///     ImeState::Idle => "IME: idle".to_string(),
    ///     ImeState::Composing { preedit_text, .. } =>
    ///         format!("IME: composing {preedit_text}"),
    /// }));
    /// ```
    pub fn ime_state(&self) -> ImeStateHandle {
        // fix61 #14 + C-9: delegate to `ime_registry::ime_state_for`, which
        // resolves the per-window reclaimable facade or the SHARED
        // process-global fallback sentinel. Routing both entry points through
        // one path keeps them coherent and stops the no-runtime fallback from
        // leaking a fresh cell on every read of a closed/unbooted window.
        crate::ime_registry::ime_state_for(self.id)
    }

    /// Reactive [`WindowSizeHandle`] of this window's client-area viewport in
    /// LOGICAL pixels.
    ///
    /// The handle updates whenever the per-window `openapp_widget::Runtime`
    /// observes a new viewport (an OS resize, or the initial size) — the
    /// runtime mirror-writes the size into the platform-side
    /// [`crate::window_size_registry`] every changed tick (RS-1 producer site,
    /// guarded so an unchanged size does not re-fire). Read via
    /// [`WindowSizeHandle::get`] for `derived` subscribers, or
    /// [`WindowSizeHandle::peek`] for a non-subscribing pull. The handle exposes
    /// no bare `Signal<Size>` (C-9): it can never outlive its cell and panic.
    ///
    /// This is the REACTIVE counterpart to [`Self::size`], which is a one-shot
    /// eager pull. Prefer this for responsive layout (drive `dynamic` off
    /// it, or — to collapse per-pixel churn — off the `size_class()` derived
    /// breakpoint surfaces).
    ///
    /// # Cross-crate bridge (mirror `ime_state`)
    ///
    /// `WindowHandle` lives in `openapp-platform`; the runtime that owns the
    /// viewport signal lives in `openapp-widget` (which depends on this crate —
    /// the wrong-direction reach would cycle). Resolution mirrors
    /// [`Self::ime_state`] / [`crate::find_bar::FindBarController`]: the runtime
    /// registers a per-window facade in [`crate::window_size_registry`] on
    /// construction and mirror-writes the latest viewport every changed tick;
    /// this method reads back through the same registry.
    ///
    /// # No-runtime fallback / stale-safe after close
    ///
    /// If no runtime has registered for this window id (a handle minted via
    /// `empty_window_handle_for_test_support` without a `WidgetApp`), returns
    /// a fresh, reclaimable `Size::default()` handle. When a runtime IS
    /// registered, returns a handle over the per-window reclaimable facade, so a
    /// stashed handle survives the window closing — after close it reads
    /// `Size::default()` (parked by the unregister path), never panicking on a
    /// disposed cell, and the cell reclaims once the last handle drops.
    // AP#11-DEFERRED: RS-3 public reactive-viewport reader; the registry backend (window_size_for) is wired+tested, this handle accessor awaits a user app observing size from a stashed WindowHandle.
    pub fn window_size(&self) -> WindowSizeHandle {
        crate::window_size_registry::window_size_for(self.id)
    }

    /// **macOS only** — opaque raw `NSView *` pointer for
    /// this window, for `accesskit_macos::Adapter::new` consumption.
    ///
    /// Returns `Some(ptr)` when the runtime registry resolves the
    /// `winit::Window` for this handle's id AND the platform's
    /// `raw_window_handle` adapter returns an `AppKit` variant. Returns
    /// `None` when the registry has no live window for the id (handle
    /// minted pre-creation or post-close, or under
    /// `empty_window_handle_for_test_support`).
    ///
    /// # Lifetime contract
    ///
    /// The returned pointer aliases the `NSView` owned by the per-
    /// window `winit::Window` held in the platform's
    /// `OwnedWindow.inner: Rc<winit::Window>`. The pointer is valid for
    /// the duration of the window's lifetime — the platform drops the
    /// `winit::Window` only at `App::on_window_close`, by which point
    /// the consuming `accesskit_macos::Adapter` (constructed in
    /// `openapp-widget`) has been dropped by `Runtime`'s destructor.
    /// Callers must not retain the pointer past the window's close.
    ///
    /// # Why opaque `*mut c_void`
    ///
    /// `openapp-widget`'s `AdapterHandle::macos_from_ns_view` accepts
    /// the raw NSView pointer because `openapp-widget` does NOT depend
    /// on `raw_window_handle` (and cannot — adding `raw_window_handle`
    /// to widget would pull `winit` transitively into the dependency
    /// closure of every downstream consumer that uses the widget crate
    /// without ever booting the platform). The pointer is the minimal
    /// FFI seam across the crate boundary.
    #[cfg(target_os = "macos")]
    pub fn ns_view_ptr(&self) -> Option<*mut std::ffi::c_void> {
        let rt = self.runtime.upgrade()?;
        let registry = rt.borrow();
        let window = registry.windows.get(&self.id)?;
        crate::macos::accesskit_adapter::ns_view_ptr_from_winit(window)
    }

    /// Non-macOS shim — always returns `None`. Mirrors the macOS arm so
    /// platform-agnostic callers (e.g.,
    /// `openapp_widget::WidgetApp::window_created`) can compile
    /// unconditionally.
    #[cfg(not(target_os = "macos"))]
    pub fn ns_view_ptr(&self) -> Option<*mut std::ffi::c_void> {
        None
    }

    /// Native `HWND` of this window as its numeric value — the Windows
    /// sibling of [`Self::ns_view_ptr`].
    ///
    /// `None` when the registry has no live window for the id (handle
    /// minted pre-creation or post-close, or under
    /// `empty_window_handle_for_test_support`) and on every non-Windows
    /// host, where the winit handle is not a `Win32` handle. Compiled
    /// unconditionally so platform-neutral callers (the per-window
    /// `accesskit_windows::Adapter` construction in `openapp-widget`, the
    /// tray/notification services) need no `cfg` arms.
    ///
    /// # Lifetime contract
    ///
    /// The value aliases the `HWND` owned by the per-window `winit::Window`
    /// held in `OwnedWindow.inner`; it is valid until the platform drops
    /// that window at `App::on_window_close`. Callers must not retain it
    /// past the window's close.
    ///
    /// # Why `isize` and not `HWND`
    ///
    /// `openapp-widget` does not depend on `windows-rs` on non-Windows
    /// graphs and must not (see `ns_view_ptr`'s rationale for the opaque
    /// pointer); the numeric value is the minimal FFI seam across the crate
    /// boundary and converts to `HWND(ptr as _)` on the Windows side.
    pub fn hwnd(&self) -> Option<isize> {
        let rt = self.runtime.upgrade()?;
        let registry = rt.borrow();
        let window = registry.windows.get(&self.id)?;
        crate::windows::window_handle::hwnd_from_winit(window)
    }

    /// Current native visibility; absent or closed windows return `None`.
    #[cfg(feature = "__test-support")]
    #[doc(hidden)]
    pub fn is_visible_for_test_support(&self) -> Option<bool> {
        let rt = self.runtime.upgrade()?;
        let registry = rt.borrow();
        registry.windows.get(&self.id)?.is_visible()
    }

    /// Sample the production native pointer backend for this registered window.
    /// Closed windows return `None`; this hook does not use winit event fallback.
    #[cfg(feature = "__test-support")]
    #[doc(hidden)]
    pub fn sample_native_pointer_for_test(&self) -> Option<crate::PointerFacts> {
        let rt = self.runtime.upgrade()?;
        let registry = rt.borrow();
        crate::pointer::sample(registry.windows.get(&self.id)?)
    }

    /// Whether this native backend delivers file drops through winit.
    ///
    /// Winit 0.30 has no Wayland file-drop bridge. X11 supports XDND; other
    /// native desktop backends retain their existing support. Closed handles
    /// report false.
    pub fn file_drop_supported(&self) -> bool {
        let Some(rt) = self.runtime.upgrade() else {
            return false;
        };
        if !rt.borrow().windows.contains_key(&self.id) {
            return false;
        }
        #[cfg(target_os = "linux")]
        {
            if self.wayland_surface().is_some() {
                openapp_trace::event!("window::file_drop::unsupported", "backend" => "wayland-winit-0.30");
                return false;
            }
            self.x11_window().is_some()
        }
        #[cfg(not(target_os = "linux"))]
        {
            true
        }
    }

    /// Native X11 window ID (Xlib or Xcb), or `None` for another backend or
    /// an absent/closed native window. Available on every host.
    ///
    /// The ID borrows the native window's lifetime. Do not retain it after
    /// that window closes or use it with a different X11 display.
    pub fn x11_window(&self) -> Option<u64> {
        use winit::raw_window_handle::HasWindowHandle as _;
        let rt = self.runtime.upgrade()?;
        let registry = rt.borrow();
        let window = registry.windows.get(&self.id)?;
        let raw = window.window_handle().ok()?.as_raw();
        crate::linux::window_handle::x11_window_from_raw_handle(raw)
    }

    /// Borrowed native `wl_surface`, or `None` for another backend or an
    /// absent/closed native window. Available on every host.
    ///
    /// The pointer confers no ownership and must not outlive the native
    /// window. Use it only on the owning event-loop thread and display.
    pub fn wayland_surface(&self) -> Option<std::ptr::NonNull<std::ffi::c_void>> {
        use winit::raw_window_handle::HasWindowHandle as _;
        let rt = self.runtime.upgrade()?;
        let registry = rt.borrow();
        let window = registry.windows.get(&self.id)?;
        let raw = window.window_handle().ok()?.as_raw();
        crate::linux::window_handle::wayland_surface_from_raw_handle(raw)
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Multi-window dispatcher (Phase 1 / P1.13 + P1.13-fix1)
// ─────────────────────────────────────────────────────────────────────────
//
// `WindowHandle::open(config)` looks up a per-thread dispatcher closure
// installed by the active runtime. Two install paths exist:
//
// - **Production:** the runtime (`OpenAppHandler` in `crate::app`) binds
//   the dispatcher inside its `Resumed` callback via
//   [`make_production_dispatcher`]. The dispatcher pre-allocates a
//   [`WindowId`] from [`OPEN_NEXT_ID`], enqueues a [`PendingWindow`]
//   onto [`OPEN_DEFERRED_QUEUE`], and returns a [`WindowHandle`]. The
//   real winit window is materialized on the next
//   `ApplicationHandler::about_to_wait` callback (≤ one frame).
// - **Test-support:** integration tests in `openapp-widget` install a
//   synthetic dispatcher via
//   [`install_window_open_dispatcher_for_test_support`] — useful for
//   unit tests that exercise the orchestrator without booting winit.
//   This path is gated behind `cfg(test)` OR the `__test-support` feature.
//
// Per Q18 (`docs/build/README.md` §"Public API discipline" — __test-support
// exemption), exposing `pub fn` install helpers under the __test-support
// gate is sanctioned.

/// Dispatcher signature for [`WindowHandle::open`].
///
/// Boxed so the runtime can swap implementations without rebuilding.
/// Crate-private; the __test-support entry points use a documented
/// re-export ([`WindowOpenDispatcher`]).
pub(crate) type OpenDispatcher = Box<dyn Fn(WindowConfig) -> Result<WindowHandle, PlatformError>>;

/// Test-support re-export of the dispatcher type alias.
///
/// Used by [`install_window_open_dispatcher_for_test_support`] /
/// [`clear_window_open_dispatcher_for_test_support`]. Production code
/// never names this type — `WindowHandle::open` is the canonical entry
/// point.
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub type WindowOpenDispatcher = OpenDispatcher;

/// A queued window-creation request awaiting the next event-loop tick
/// for materialization. Constructed by the production dispatcher (which
/// pre-allocates the [`WindowId`] from [`OPEN_NEXT_ID`]) and drained by
/// `OpenAppHandler::about_to_wait` against the live `&ActiveEventLoop`.
///
/// Crate-private; the __test-support drain helper
/// [`drain_deferred_queue_for_test_support`] returns the public
/// `(WindowId, WindowConfig)` projection so tests do not depend on this
/// struct's shape.
#[derive(Debug)]
pub(crate) struct PendingWindow {
    pub(crate) id: WindowId,
    pub(crate) config: WindowConfig,
}

/// A queued window-CLOSE request awaiting the next event-loop tick for
/// teardown. Constructed by [`WindowHandle::close`] and
/// drained by `OpenAppHandler::drain_pending_closes` against the live
/// `&ActiveEventLoop`, mirroring [`PendingWindow`] on the open side.
///
/// Why deferred (same constraint as deferred-open): `close()` runs from
/// arbitrary user code (often inside `App::on_event`) where the winit
/// handler's `owned_windows` / `winit_to_our` maps and `&ActiveEventLoop`
/// are unreachable. The handler owns the `OwnedWindow` whose drop closes
/// the NSWindow, so the close must be routed there. Crate-private; the
/// __test-support drain helper [`drain_close_queue_for_test_support`]
/// returns the public `WindowId` projection so tests do not depend on
/// this struct's shape.
#[derive(Debug)]
pub(crate) struct CloseRequest {
    pub(crate) id: WindowId,
    /// The user asked (a Close Window menu item or its shortcut): the
    /// window's [`ClosePolicy`](crate::ClosePolicy) decides at drain time.
    /// `false` for the app's own close, which is never asked.
    pub(crate) user: bool,
}

/// **Every window close, as an [`Event`]**.
///
/// Fires with the closed window's [`WindowId`] once per teardown — BOTH the
/// OS-initiated close (the title-bar close / `WindowEvent::CloseRequested`) and
/// the programmatic [`WindowHandle::close`] / [`request_window_close`] drain
/// route through the same canonical teardown, which fires this AFTER the
/// platform has removed the window from its registries and after the
/// framework's own per-window state for it is evicted. Each subscription sees
/// each close exactly once, in close order (the `Event` broadcast contract);
/// subscribing twice holds two subscriptions, there is no dedup to rely on.
///
/// Delivery rides the signal flush, never the teardown itself: handlers run in
/// the next flush's effect phase, so a handler may call [`WindowHandle::open`]
/// or [`request_window_close`] — both defer through the per-thread queues. The
/// close of the last window is delivered before the app's final teardown runs.
///
/// Per thread (windows are main-thread-only): every call on a thread returns a
/// handle to the same event. Dropping the returned `EventSubscription`
/// unsubscribes.
#[cfg_attr(debug_assertions, inline(never))]
pub fn window_closed() -> Event<WindowId> {
    WINDOW_CLOSED.with(|cell| cell.get_or_init(Event::new).clone())
}

/// A framework subsystem's synchronous close hook (`__private`): `hook` runs
/// inside the canonical teardown, before [`window_closed`] fires, so per-window
/// framework state is evicted before any app code observes the close.
/// Idempotent per fn pointer (subsystems register from install paths that
/// re-run); fn-item addresses are not language-guaranteed unique, so every
/// in-tree hook is an idempotent removal and tolerates a repeated call.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn register_window_close_hook(hook: fn(WindowId)) {
    WINDOW_CLOSE_HOOKS.with(|cell| {
        let mut hooks = cell.borrow_mut();
        if !hooks.contains(&hook) {
            hooks.push(hook);
        }
    });
}

/// Run every framework close hook for `id`, then fire [`window_closed`].
/// Called by `OpenAppHandler::teardown_window` (the canonical close site)
/// after the platform maps are cleaned.
///
/// The hook list is CLONED out of the cell before invocation so a hook that
/// registers another hook (or re-enters the window system) cannot deadlock the
/// `RefCell`. The event is fired only when some code has asked for it.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn notify_window_close_observers(id: WindowId) {
    forget_secure_input(id);
    let hooks: Vec<fn(WindowId)> = WINDOW_CLOSE_HOOKS.with(|cell| cell.borrow().clone());
    for hook in hooks {
        hook(id);
    }
    WINDOW_CLOSED.with(|cell| {
        if let Some(event) = cell.get() {
            event.fire(id);
        }
    });
}

/// Deliver queued [`window_closed`] payloads now. The canonical quit path calls
/// this after its last teardown and before the app's final teardown: no frame
/// follows, so without it the last window's close would never reach a
/// subscriber.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn deliver_window_closed() {
    let listening = WINDOW_CLOSED.with(|cell| cell.get().is_some_and(|e| e.subscriber_count() > 0));
    if listening && openapp_signals::SignalRuntime::has_pending() {
        openapp_signals::SignalRuntime::flush();
    }
}

/// The [`WindowId`] of the window that currently holds OS focus, or
/// `None` when no owned window does (the app is deactivated, or the
/// focused window was just closed). Per-thread, updated from winit's
/// `WindowEvent::Focused` stream by the platform handler and cleared
/// by the canonical teardown when the focused window closes.
///
/// This is the framework's "CURRENT window" for multi-window
/// resolution: subsystems that keep per-window state (e.g. the Toast
/// per-window queues) consult it to route "current window" requests
/// before falling back to their single-window defaults.
#[must_use]
#[cfg_attr(debug_assertions, inline(never))]
pub fn focused_window() -> Option<WindowId> {
    FOCUSED_WINDOW.with(|c| c.get())
}

/// Record a focus transition for `id`. `gained == true` makes `id` the
/// focused window; `gained == false` clears the cell ONLY if `id` is
/// still the recorded holder (macOS delivers the loser's
/// `Focused(false)` and the winner's `Focused(true)` in either order —
/// an unconditional clear could erase the new holder).
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn note_focus_event(id: WindowId, gained: bool) {
    FOCUSED_WINDOW.with(|c| {
        if gained {
            c.set(Some(id));
        } else if c.get() == Some(id) {
            c.set(None);
        }
    });
    reconcile_secure_input();
}

/// Test-support: force the focused-window cell (headless harnesses
/// have no winit focus stream). Gated like the other seams.
#[cfg(any(test, feature = "__test-support"))]
pub fn set_focused_window_for_test_support(id: Option<WindowId>) {
    FOCUSED_WINDOW.with(|c| c.set(id));
    reconcile_secure_input();
}

// ─────────────────────────────────────────────────────────────────────────
// Secure keyboard input — on while a password field has focus in the
// focused window (macOS secure event input; see `WindowHandle::set_ime_purpose`)
// ─────────────────────────────────────────────────────────────────────────

/// Which windows' focused input is a password field, and whether this process
/// has secure keyboard input on.
struct SecureInput {
    requested: Vec<WindowId>,
    on: bool,
}

thread_local! {
    static SECURE_INPUT: RefCell<SecureInput> = const { RefCell::new(SecureInput { requested: Vec::new(), on: false }) };
}

/// Record whether `window`'s focused input is a password field.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn note_secure_input_request(window: WindowId, password: bool) {
    SECURE_INPUT.with(|state| {
        let mut state = state.borrow_mut();
        state.requested.retain(|&id| id != window);
        if password {
            state.requested.push(window);
        }
    });
    reconcile_secure_input();
}

/// Secure input is on exactly while the focused window's focused input is a
/// password field; switch the OS state on a real transition only, so every
/// enable has exactly one matching disable.
#[cfg_attr(debug_assertions, inline(never))]
fn reconcile_secure_input() {
    let focused = FOCUSED_WINDOW.with(Cell::get);
    let turn = SECURE_INPUT.with(|state| {
        let mut state = state.borrow_mut();
        let want = focused.is_some_and(|id| state.requested.contains(&id));
        (want != state.on).then(|| {
            state.on = want;
            want
        })
    });
    if let Some(on) = turn {
        set_os_secure_input(on);
    }
}

/// The host's keystroke protection. macOS: secure event input. Windows has no
/// application-level equivalent and Linux carries the password hint through
/// the input method (`WindowHandle::set_ime_purpose`), so only the state is kept.
fn set_os_secure_input(on: bool) {
    #[cfg(target_os = "macos")]
    crate::macos::secure_input::set(on);
    #[cfg(not(target_os = "macos"))]
    let _ = on;
}

/// A closed window holds no password field.
#[cfg_attr(debug_assertions, inline(never))]
fn forget_secure_input(window: WindowId) {
    SECURE_INPUT.with(|state| state.borrow_mut().requested.retain(|&id| id != window));
    reconcile_secure_input();
}

/// Test-support: whether this process has secure keyboard input on (the
/// platform's own state, on every host).
#[cfg(any(test, feature = "__test-support"))]
pub fn secure_keyboard_input_active_for_test_support() -> bool {
    SECURE_INPUT.with(|state| state.borrow().on)
}

/// Test-support: the OS's own answer where it gives one — macOS
/// `IsSecureEventInputEnabled` (session-wide: another process may hold it on);
/// `None` on hosts without an application-level keystroke protection.
#[cfg(any(test, feature = "__test-support"))]
pub fn os_secure_keyboard_input_for_test_support() -> Option<bool> {
    #[cfg(target_os = "macos")]
    {
        Some(crate::macos::secure_input::is_enabled())
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

#[cfg(any(test, feature = "__test-support"))]
fn reset_secure_input_for_test() {
    SECURE_INPUT.with(|state| state.borrow_mut().requested.clear());
    reconcile_secure_input();
}

/// Request that the window with `id` be closed — the close-BY-ID
/// companion to [`WindowHandle::close`] for callers that hold a
/// [`WindowId`] but no live handle (e.g. the DevTools hotkey toggle,
/// which records only the opened window's id).
///
/// Enqueues a `CloseRequest` on the same per-thread deferred queue
/// `WindowHandle::close` uses; `OpenAppHandler::drain_pending_closes`
/// runs the canonical teardown on the next `about_to_wait` tick. A
/// stale id (window already gone) is a no-op at drain time. Unlike
/// `WindowHandle::close`, this cannot eagerly remove the
/// `RuntimeWindows` registry entry (no runtime reference) — the drain
/// removes it a tick later.
#[cfg_attr(debug_assertions, inline(never))]
pub fn request_window_close(id: WindowId) {
    CLOSE_DEFERRED_QUEUE.with(|q| q.borrow_mut().push_back(CloseRequest { id, user: false }));
    // A main-thread callback may run after this cycle's close drain. Wake the
    // next cycle even if the app has no visual state left to repaint.
    crate::wake_event_loop();
}

/// The user's close of `id` from a menu (the Close Window role or its
/// shortcut), queued like [`request_window_close`] but decided at drain time
/// by the window's [`ClosePolicy`](crate::ClosePolicy) — the same decision
/// the native close button takes.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn request_user_window_close(id: WindowId) {
    CLOSE_DEFERRED_QUEUE.with(|q| q.borrow_mut().push_back(CloseRequest { id, user: true }));
    crate::wake_event_loop();
}

/// Restore `window` when it is minimized, then ask for the keyboard focus. No
/// backend focuses a window that is still minimized.
pub(crate) fn bring_to_foreground(window: &winit::window::Window) {
    if window.is_minimized() == Some(true) {
        window.set_minimized(false);
    }
    #[cfg(target_os = "linux")]
    {
        use winit::raw_window_handle::HasWindowHandle as _;
        let wayland = window.window_handle().ok().is_some_and(|handle| {
            crate::linux::window_handle::wayland_surface_from_raw_handle(handle.as_raw()).is_some()
        });
        if wayland {
            window.request_user_attention(Some(winit::window::UserAttentionType::Informational));
        }
    }
    #[cfg(windows)]
    crate::windows::focus::focus_window(window);
    #[cfg(not(windows))]
    window.focus_window();
}

/// A window-state operation a menu role or an app requests programmatically.
/// Drained by the platform loop at the end
/// of the event burst, after the close drain; a stale id is skipped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum WindowOp {
    /// Request a client-area size in logical pixels. The compositor may constrain it.
    Resize {
        /// Requested logical client width; zero requests are ignored.
        width: u32,
        /// Requested logical client height; zero requests are ignored.
        height: u32,
    },
    /// Minimise (iconify) the window — the `Minimize` menu role.
    Minimize,
    /// Toggle maximised ("zoom") — the `Zoom` menu role.
    ToggleZoom,
    /// Bring the window to the foreground, restoring it when it is minimized —
    /// what a later launch of a single-instance app asks for. When the window
    /// has closed, the oldest window still open comes forward instead.
    Foreground,
}

thread_local! {
    pub(crate) static WINDOW_OP_QUEUE: RefCell<VecDeque<(WindowId, WindowOp)>> =
        const { RefCell::new(VecDeque::new()) };
}

/// Queue a [`WindowOp`] for `id`; the platform applies it on the next drain
/// (`winit::Window::set_minimized` / `set_maximized`). Under the headless
/// harness nothing drains the queue — a witness reads it with
/// `take_pending_window_ops_for_test_support`.
#[cfg_attr(debug_assertions, inline(never))]
pub fn request_window_op(id: WindowId, op: WindowOp) {
    WINDOW_OP_QUEUE.with(|q| q.borrow_mut().push_back((id, op)));
    crate::wake_event_loop();
}

/// Drain the pending window ops (the headless observable for window-state
/// operations).
#[cfg(any(test, feature = "__test-support"))]
pub fn take_pending_window_ops_for_test_support() -> Vec<(WindowId, WindowOp)> {
    WINDOW_OP_QUEUE.with(|q| q.borrow_mut().drain(..).collect())
}

thread_local! {
    /// Per-thread dispatcher for [`WindowHandle::open`]. `None` means the
    /// runtime has not bound a dispatcher on this thread; `WindowHandle::open`
    /// returns [`PlatformError::RuntimeNotStarted`] in that case.
    pub(crate) static OPEN_DISPATCHER: RefCell<Option<OpenDispatcher>> =
        const { RefCell::new(None) };

    /// The registry of the running event loop, bound when the production
    /// dispatcher is built; [`live_window_handle`] mints handles against it.
    static LIVE_REGISTRY: RefCell<Weak<RefCell<RuntimeWindows>>> =
        const { RefCell::new(Weak::new()) };

    /// Per-thread monotonic counter for non-`MAIN` [`WindowId`]s allocated
    /// by either the production dispatcher (on `WindowHandle::open`) or
    /// `OpenAppHandler::next_window_id` (on the framework-driven path).
    /// Starts at 2 (`WindowId::MAIN` is `1`); the counter is the source of
    /// truth so the platform's pre-allocated id always matches the id the
    /// `WindowHandle` carries back to user code.
    pub(crate) static OPEN_NEXT_ID: Cell<u64> = const { Cell::new(2) };

    /// Per-thread deferred-creation queue. The production dispatcher
    /// pushes onto the back; `OpenAppHandler::about_to_wait` drains the
    /// front with `&ActiveEventLoop` in scope. Empty when no
    /// `WindowHandle::open` calls are pending.
    pub(crate) static OPEN_DEFERRED_QUEUE: RefCell<VecDeque<PendingWindow>> =
        const { RefCell::new(VecDeque::new()) };

    /// Per-thread deferred-CLOSE queue. [`WindowHandle::close`]
    /// pushes onto the back; `OpenAppHandler::about_to_wait` drains the
    /// front with `&ActiveEventLoop` in scope (via
    /// `OpenAppHandler::drain_pending_closes`) and drops the matching
    /// `OwnedWindow`. Empty when no `WindowHandle::close` calls are
    /// pending. Mirrors [`OPEN_DEFERRED_QUEUE`] on the open side.
    pub(crate) static CLOSE_DEFERRED_QUEUE: RefCell<VecDeque<CloseRequest>> =
        const { RefCell::new(VecDeque::new()) };

    /// Framework window-close hooks. Subsystems that key per-window
    /// state on a [`WindowId`] outside the handler's own maps (the
    /// DevTools opened-window cell, the Toast per-window queue registry,
    /// future per-window caches) register a plain `fn(WindowId)` via
    /// `__private::register_window_close_hook`; the handler's canonical
    /// teardown (`OpenAppHandler::teardown_window` — shared by the
    /// OS-initiated `CloseRequested` arm AND the programmatic
    /// [`WindowHandle::close`] drain) notifies every observer AFTER the
    /// window's platform state is gone, so an observer that re-opens a
    /// window from the callback observes a consistent registry.
    ///
    /// Per-thread (windows are main-thread-only); `fn` pointers (not
    /// boxed closures) keep the registry `const`-initializable and make
    /// registration idempotent by pointer identity.
    pub(crate) static WINDOW_CLOSE_HOOKS: RefCell<Vec<fn(WindowId)>> =
        const { RefCell::new(Vec::new()) };

    /// The app-facing close event behind [`window_closed`], created on first
    /// request.
    static WINDOW_CLOSED: std::cell::OnceCell<Event<WindowId>> = const { std::cell::OnceCell::new() };

    /// The window that most recently reported OS focus
    /// (`WindowEvent::Focused(true)`), or `None` when no owned window
    /// holds focus (app deactivated / focused window closed). Updated
    /// by the handler BEFORE event translation, so by the time an app
    /// handler runs for any event the cell already reflects the focus
    /// state that produced it. The multi-window "CURRENT window"
    /// resolution seam (e.g. `Toast::show` picking the focused
    /// window's queue) reads it via [`focused_window`].
    pub(crate) static FOCUSED_WINDOW: Cell<Option<WindowId>> = const { Cell::new(None) };

    /// Per-thread counter of `WindowHandle::open` calls. The
    /// production dispatcher AND the __test-support dispatcher both bump
    /// this counter every time they mint a new `WindowHandle` so V-23
    /// tests can assert "the App requested a second window" via
    /// [`open_window_request_count_for_test_support`] without coupling
    /// to the deferred-creation queue's drain shape.
    pub(crate) static OPEN_REQUEST_COUNT: Cell<u64> = const { Cell::new(0) };

    /// **__test-support live-frame override.**
    ///
    /// `cargo test` on macOS may NOT construct a real winit window
    /// (Q29), so [`WindowHandle::size`] / [`WindowHandle::outer_position`]
    /// — which read the underlying `Rc<winit::window::Window>` — have no
    /// live window to read in a headless unit test. The window-geometry SAVE arm
    /// (`WidgetApp::on_window_close`) reads the live frame off a stashed
    /// handle (`outer_position()` + `size()`), so to exercise that REAL
    /// production wiring headlessly a test seeds the per-window frame here
    /// via [`set_window_frame_for_test_support`]; `size()` /
    /// `outer_position()` consult this map ONLY as a fallback when the
    /// live-window lookup misses (so production behavior is unchanged —
    /// a registered live window always wins). Gated behind
    /// `cfg(any(test, feature = "__test-support"))`, so it does not exist in
    /// a production build.
    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) static TEST_WINDOW_FRAMES: RefCell<HashMap<WindowId, (Point, Size, bool)>> =
        RefCell::new(HashMap::new());
}

// The event-loop handler is generic over the app (`OpenAppHandler<A>`), so a
// hot patch compiles its methods into the app crate: the queues above are
// read through these non-generic fns (tests/misc_12/conf_tls_outside_hot_patches.rs).

/// Whether an app-content window is waiting in the deferred open queue.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn app_content_open_pending() -> bool {
    OPEN_DEFERRED_QUEUE.with(|q| {
        q.borrow()
            .iter()
            .any(|p| p.config.kind == WindowKind::AppContent)
    })
}

/// Take every deferred window open, in request order.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn take_pending_opens() -> Vec<PendingWindow> {
    OPEN_DEFERRED_QUEUE.with(|q| q.borrow_mut().drain(..).collect())
}

/// Take every deferred window close, in request order.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn take_pending_closes() -> Vec<CloseRequest> {
    CLOSE_DEFERRED_QUEUE.with(|q| q.borrow_mut().drain(..).collect())
}

/// Take every queued window operation, in request order.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn take_pending_window_ops() -> Vec<(WindowId, WindowOp)> {
    WINDOW_OP_QUEUE.with(|q| q.borrow_mut().drain(..).collect())
}

/// A handle for the live window `id`: a native window of the running event
/// loop, or a window whose runtime is registered (a headless app window).
/// `None` for an id that is not live. Main thread.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn live_window_handle(id: WindowId) -> Option<WindowHandle> {
    let runtime = LIVE_REGISTRY.with(|live| live.borrow().clone());
    let native = runtime
        .upgrade()
        .is_some_and(|registry| registry.borrow().windows.contains_key(&id));
    (native || crate::window_size_registry::window_is_registered(id))
        .then_some(WindowHandle { id, runtime })
}

/// Retire a window whose deferred OS creation failed: the error is a trace
/// event and, in debug builds, a stderr line; the close fan-out runs for `id`
/// so [`window_closed`] reports it and per-window state is evicted. The handle
/// [`WindowHandle::open`] returned resolves to no window from here on.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn retire_failed_open(id: WindowId, error: &PlatformError) {
    let message = error.to_string();
    openapp_trace::event!(
        "window::open_failed",
        "window" => id.raw().get(),
        "error" => message.as_str(),
    );
    #[cfg(debug_assertions)]
    eprintln!(
        "[openapp] window: opening window {} failed: {message}",
        id.raw().get()
    );
    notify_window_close_observers(id);
}

/// Test-support door onto the failed-open retirement the event loop runs when
/// the OS refuses a deferred window.
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub fn retire_failed_open_for_test_support(id: WindowId, error: &PlatformError) {
    retire_failed_open(id, error);
}

/// Install the open dispatcher `WindowHandle::open` routes through.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn install_open_dispatcher(dispatcher: OpenDispatcher) {
    OPEN_DISPATCHER.with(|cell| {
        let _ = cell.borrow_mut().replace(dispatcher);
    });
}

/// Seed the live outer-frame (`origin`, `size`) a __test-support
/// [`WindowHandle`] reports for `id` when there is no live winit window
/// backing it. After this call, [`WindowHandle::outer_position`] returns
/// `Some(origin)` and [`WindowHandle::size`] returns `size` for `id` —
/// letting a headless test drive the window-geometry SAVE arm
/// (`WidgetApp::on_window_close` reads the live frame off the stashed
/// handle) against a REAL frame without booting winit (Q29).
///
/// A live winit window in the registry ALWAYS takes precedence; this is
/// consulted only as the absent-window fallback, so it cannot perturb
/// production paths. Test-support entry point (gated `#[cfg(any(test,
/// feature = "__test-support"))]`).
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub fn set_window_frame_for_test_support(id: WindowId, origin: Point, size: Size) {
    TEST_WINDOW_FRAMES.with(|m| {
        m.borrow_mut().insert(id, (origin, size, true));
    });
}

/// The same for a window that is maximized, in full screen or minimized, so
/// that `origin` and `size` are not the frame it goes back to.
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub fn set_maximized_frame_for_test_support(id: WindowId, origin: Point, size: Size) {
    TEST_WINDOW_FRAMES.with(|m| {
        m.borrow_mut().insert(id, (origin, size, false));
    });
}

/// Clear all __test-support live-frame overrides on the current thread
/// (see [`set_window_frame_for_test_support`]). Test-support entry point;
/// call in per-test teardown so a seeded frame does not leak to a sibling
/// test on the same singleton-worker thread.
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub(crate) fn clear_window_frames_for_test_support() {
    TEST_WINDOW_FRAMES.with(|m| m.borrow_mut().clear());
}

/// Allocate the next non-`MAIN` [`WindowId`] from the per-thread
/// monotonic counter [`OPEN_NEXT_ID`]. Used by the production dispatcher
/// (on `WindowHandle::open`) and `OpenAppHandler::next_window_id` (on the
/// initial-window path).
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn allocate_next_window_id() -> WindowId {
    OPEN_NEXT_ID.with(|c| {
        let v = c.get();
        let next = v
            .checked_add(1)
            .expect("OPEN_NEXT_ID: WindowId counter overflowed u64");
        c.set(next);
        WindowId::from_raw(NonZeroU64::new(v).expect("OPEN_NEXT_ID is non-zero by construction"))
    })
}

/// Reserve the app's declared initial id in the same mint as later opens.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn reserve_window_id(id: WindowId) {
    let next = id
        .raw()
        .get()
        .checked_add(1)
        .expect("declared primary WindowId exhausts the window mint");
    OPEN_NEXT_ID.with(|counter| counter.set(counter.get().max(next)));
}

/// Build the production dispatcher closure.
///
/// The closure pre-allocates a [`WindowId`] via [`allocate_next_window_id`],
/// pushes a [`PendingWindow`] onto [`OPEN_DEFERRED_QUEUE`], and mints a
/// [`WindowHandle`] backed by `runtime_windows`. The real OS-level winit
/// window is materialized on the next `about_to_wait` tick by the
/// platform handler (`OpenAppHandler::drain_pending_windows`).
///
/// Crate-private — `crate::app::run_app` invokes this from inside
/// `OpenAppHandler::resumed`. The __test-support
/// [`install_production_dispatcher_for_test_support`] entry point
/// re-exposes the same construction so integration tests can verify the
/// production install path without booting winit.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn make_production_dispatcher(
    runtime_windows: Rc<RefCell<RuntimeWindows>>,
) -> OpenDispatcher {
    LIVE_REGISTRY.with(|live| *live.borrow_mut() = Rc::downgrade(&runtime_windows));
    Box::new(
        move |config: WindowConfig| -> Result<WindowHandle, PlatformError> {
            if let Some(owner) = config.owner {
                let native_live = runtime_windows.borrow().windows.contains_key(&owner);
                // The existing viewport registry represents a real headless
                // app window in __test-support, not a guessed MAIN or new registry.
                #[cfg(any(test, feature = "__test-support"))]
                let native_live =
                    native_live || crate::window_size_registry::window_is_registered(owner);
                if !native_live {
                    return Err(PlatformError::MissingWindowOwner { owner });
                }
            }
            let id = allocate_next_window_id();
            OPEN_DEFERRED_QUEUE.with(|q| q.borrow_mut().push_back(PendingWindow { id, config }));
            // P4.26a — bump the open-request counter so __test-support
            // consumers (`HeadlessHarness::open_window_count`) can
            // measure how many `WindowHandle::open` calls the App made.
            OPEN_REQUEST_COUNT.with(|c| c.set(c.get() + 1));
            Ok(WindowHandle::new(id, &runtime_windows))
        },
    )
}

/// Read the per-thread count of `WindowHandle::open` requests since
/// the most recent reset.
///
/// Test-support accessor used by
/// [`crate::headless::HeadlessHarness::open_window_count`]: returns
/// the count incremented by the production dispatcher each time
/// `WindowHandle::open` mints a
/// handle. Does NOT include the inspected (root) `WindowId::MAIN`
/// window the harness owns implicitly.
///
/// Test-support entry point (gated `#[cfg(any(test, feature =
/// "__test-support"))]` per Q18).
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub fn open_window_request_count_for_test_support() -> u64 {
    OPEN_REQUEST_COUNT.with(|c| c.get())
}

/// Run the window-close fan-out for `id` (every framework hook, then the
/// [`window_closed`] event), exactly as `OpenAppHandler::teardown_window`
/// does when the platform tears the window down. Test-support entry point: headless harnesses have no
/// winit event loop, so the real teardown never runs — this lets a
/// seam test drive the observer fan-out (DevTools opened-window reset,
/// Toast registry eviction) deterministically.
///
/// Test-support entry point (gated `#[cfg(any(test, feature =
/// "__test-support"))]`).
#[cfg(any(test, feature = "__test-support"))]
pub fn notify_window_close_observers_for_test_support(id: WindowId) {
    notify_window_close_observers(id);
}

/// Number of `CloseRequest`s currently pending on the per-thread
/// deferred-close queue. Lets a seam test observe that a programmatic
/// close ([`WindowHandle::close`] / [`request_window_close`] — e.g. the
/// DevTools hotkey toggle's close arm) was enqueued, without a winit
/// event loop to drain it.
///
/// Test-support entry point (gated `#[cfg(any(test, feature =
/// "__test-support"))]`).
#[cfg(any(test, feature = "__test-support"))]
pub fn pending_close_count_for_test_support() -> usize {
    CLOSE_DEFERRED_QUEUE.with(|q| q.borrow().len())
}

/// The [`WindowId`]s currently pending on the per-thread deferred-close
/// queue, in enqueue order. Lets a seam test assert WHICH window a
/// programmatic close targeted (e.g. the DevTools hotkey toggle must
/// enqueue the OPEN DevTools window's id, not just "some close").
///
/// Test-support entry point (gated `#[cfg(any(test, feature =
/// "__test-support"))]`).
#[cfg(any(test, feature = "__test-support"))]
pub fn pending_close_ids_for_test_support() -> Vec<WindowId> {
    CLOSE_DEFERRED_QUEUE.with(|q| q.borrow().iter().map(|cr| cr.id).collect())
}

/// Reset the per-thread `WindowHandle::open` counter to zero.
///
/// Test-support entry point. Mirrors the existing
/// [`reset_deferred_creation_for_test_support`] reset pattern so V-23
/// tests can sandbox per-test state.
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub(crate) fn reset_open_window_request_count_for_test_support() {
    OPEN_REQUEST_COUNT.with(|c| c.set(0));
}

/// Install a dispatcher for [`WindowHandle::open`] on the current thread.
///
/// Test-support entry point (gated `#[cfg(any(test, feature = "__test-support"))]`
/// per Q18). Production code installs through the runtime's internal
/// path; this helper exists so integration tests in `openapp-widget` can
/// route `WindowHandle::open` through a synthetic dispatcher without
/// booting winit.
///
/// Returns the previous dispatcher (if any) so callers can stack and
/// restore.
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub fn install_window_open_dispatcher_for_test_support(
    dispatcher: WindowOpenDispatcher,
) -> Option<WindowOpenDispatcher> {
    OPEN_DISPATCHER.with(|cell| cell.borrow_mut().replace(dispatcher))
}

/// Clear the [`WindowHandle::open`] dispatcher on the current thread.
///
/// Test-support entry point. After this call, `WindowHandle::open`
/// returns [`PlatformError::RuntimeNotStarted`] until another dispatcher
/// is installed.
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub(crate) fn clear_window_open_dispatcher_for_test_support() {
    OPEN_DISPATCHER.with(|cell| {
        let _ = cell.borrow_mut().take();
    });
}

/// Construct an empty [`WindowHandle`] bound to `id` with no real
/// runtime backing. Operations on the returned handle (`set_title`,
/// `focus`, etc.) gracefully no-op because the registry is empty.
///
/// Test-support entry point. Used by `openapp-widget`'s `WidgetApp`
/// `install_for_test_support` path to mint handles for newly-allocated
/// `WindowId`s without booting winit.
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub fn empty_window_handle_for_test_support(id: WindowId) -> WindowHandle {
    let registry = Rc::new(RefCell::new(RuntimeWindows::new()));
    WindowHandle::new(id, &registry)
}

/// Opaque keep-alive token returned by
/// [`install_production_dispatcher_for_test_support`]. Holds an `Rc` to
/// the runtime-windows registry the production dispatcher closes over;
/// dropping the token also drops the registry (handles minted by the
/// dispatcher then gracefully no-op via the weak-ref upgrade path).
///
/// Test-support type. The inner registry shape is `pub(crate)` and is
/// not reachable through the token.
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub struct ProductionDispatcherGuard {
    _registry: Rc<RefCell<RuntimeWindows>>,
}

/// Install the **production** [`WindowHandle::open`] dispatcher (the same
/// closure `OpenAppHandler::resumed` installs in production) and return
/// an opaque [`ProductionDispatcherGuard`] keep-alive token.
///
/// Test-support entry point — exists so an integration test
/// can verify the production install path without booting winit. The
/// returned guard is owned by the caller; dropping it releases the
/// runtime-windows registry the dispatcher closed over, after which any
/// [`WindowHandle`]s minted by the dispatcher gracefully no-op (their
/// weak ref fails to upgrade). The thread-local counter
/// [`OPEN_NEXT_ID`] and queue [`OPEN_DEFERRED_QUEUE`] are NOT reset by
/// this helper — call [`reset_deferred_creation_for_test_support`] before
/// installing if you need a fresh state.
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub fn install_production_dispatcher_for_test_support() -> ProductionDispatcherGuard {
    let registry = Rc::new(RefCell::new(RuntimeWindows::new()));
    let dispatcher = make_production_dispatcher(registry.clone());
    let _ = install_window_open_dispatcher_for_test_support(dispatcher);
    ProductionDispatcherGuard {
        _registry: registry,
    }
}

/// Drain the deferred-creation queue and return the pending requests as
/// `(WindowId, WindowConfig)` pairs. Test-support entry point — used by
/// an integration test to assert the production dispatcher
/// enqueued the correct entry. Production drain happens inside
/// `OpenAppHandler::about_to_wait` and goes through
/// `winit::event_loop::ActiveEventLoop::create_window`.
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub fn drain_deferred_queue_for_test_support() -> Vec<(WindowId, WindowConfig)> {
    OPEN_DEFERRED_QUEUE.with(|q| {
        q.borrow_mut()
            .drain(..)
            .map(|pw| (pw.id, pw.config))
            .collect()
    })
}

/// Drain the deferred-CLOSE queue and return the pending [`WindowId`]s.
/// Test-support entry point — used to assert
/// `WindowHandle::close()` enqueued a close request for the right window
/// without coupling to the [`CloseRequest`] struct shape. Production
/// drain happens inside `OpenAppHandler::about_to_wait` (via
/// `OpenAppHandler::drain_pending_closes`) and drops the matching
/// `OwnedWindow`.
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub fn drain_close_queue_for_test_support() -> Vec<WindowId> {
    CLOSE_DEFERRED_QUEUE.with(|q| q.borrow_mut().drain(..).map(|cr| cr.id).collect())
}

/// Reset the per-thread deferred-creation state: clears any installed
/// dispatcher, drains the queue, and rewinds [`OPEN_NEXT_ID`] back to 2.
/// Test-support entry point — tests that exercise the production install
/// path on a singleton-worker thread call this in setup so prior tests'
/// state does not leak.
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub(crate) fn reset_deferred_creation_for_test_support() {
    clear_window_open_dispatcher_for_test_support();
    OPEN_DEFERRED_QUEUE.with(|q| q.borrow_mut().clear());
    CLOSE_DEFERRED_QUEUE.with(|q| q.borrow_mut().clear());
    OPEN_NEXT_ID.with(|c| c.set(2));
    LIVE_REGISTRY.with(|live| *live.borrow_mut() = Weak::new());
}

#[cfg(test)]
mod tests {
    use super::*;
    use openapp_geo::Point;

    #[test]
    fn window_id_main_is_one() {
        // ARCH §11.2:2483 — `WindowId::MAIN` is the canonical first id.
        assert_eq!(WindowId::MAIN.raw().get(), 1);
    }

    #[test]
    fn window_id_round_trips_through_raw() {
        let v = NonZeroU64::new(42).unwrap();
        let id = WindowId::from_raw(v);
        assert_eq!(id.raw(), v);
    }

    #[test]
    fn window_config_builder_sets_fields() {
        let big = Size {
            width: 320.0,
            height: 240.0,
        };
        let small = Size {
            width: 200.0,
            height: 150.0,
        };
        let cfg = WindowConfig::default()
            .title("x")
            .size(big)
            .min_size(small)
            .resizable(true)
            .decorations(true)
            .transparent(false)
            .always_on_top(false)
            .chrome(WindowChrome::None)
            .kind(WindowKind::FrameworkChrome);
        assert_eq!(cfg.title, "x");
        assert_eq!(cfg.size, big);
        assert_eq!(cfg.min_size, Some(small));
        assert!(cfg.resizable);
        assert!(cfg.decorations);
        assert!(!cfg.transparent);
        assert!(!cfg.always_on_top);
        assert!(matches!(cfg.chrome, WindowChrome::None));
        assert_eq!(cfg.kind, WindowKind::FrameworkChrome);
    }

    #[test]
    fn window_chrome_default_is_default_variant() {
        assert!(matches!(WindowChrome::default(), WindowChrome::Default));
    }

    #[test]
    fn window_kind_default_is_app_content() {
        // M-1 / M-2 artifact: the new `kind` field defaults to `AppContent`
        // (both via `WindowKind::default()` and via `WindowConfig::default()`),
        // so existing `WindowConfig::default()`-based constructions remain
        // source-compatible and app windows honor `.no_theme()` by default.
        assert_eq!(WindowKind::default(), WindowKind::AppContent);
        assert_eq!(WindowConfig::default().kind, WindowKind::AppContent);
    }

    /// [`WindowConfig::effective_decorations`] for [`WindowChrome::Custom`]:
    /// the OS draws no title bar, whatever the `decorations` field says.
    #[test]
    fn effective_decorations_custom_chrome_draws_no_os_title_bar() {
        for decorations in [true, false] {
            let cfg = WindowConfig::default()
                .decorations(decorations)
                .chrome(WindowChrome::custom(28.0));
            assert!(
                !cfg.effective_decorations(),
                "Custom chrome: the app draws the title bar"
            );
        }
    }

    #[test]
    fn window_handle_open_returns_runtime_not_started_when_unbound() {
        // Make sure no dispatcher is bound on this thread. The other tests
        // in this module never install one; clearing here is belt-and-braces
        // in case a prior test in the same binary did.
        clear_window_open_dispatcher_for_test_support();
        let cfg = WindowConfig::default();
        match WindowHandle::open(cfg) {
            Err(PlatformError::RuntimeNotStarted { message }) => {
                assert!(
                    message.contains("multi-window dispatcher"),
                    "expected RuntimeNotStarted with descriptive message, got {message}"
                );
            }
            Err(other) => panic!("expected RuntimeNotStarted, got {other}"),
            Ok(_) => panic!("expected RuntimeNotStarted, got Ok(WindowHandle)"),
        }
    }

    #[test]
    fn window_handle_open_routes_through_installed_dispatcher() {
        // Install a synthetic dispatcher that mints a handle for id=42.
        let rt = Rc::new(RefCell::new(RuntimeWindows::new()));
        let rt_for_dispatch = rt.clone();
        let dispatcher: Box<dyn Fn(WindowConfig) -> Result<WindowHandle, PlatformError>> =
            Box::new(move |_cfg: WindowConfig| {
                let id = WindowId::from_raw(NonZeroU64::new(42).expect("non-zero"));
                Ok(WindowHandle::new(id, &rt_for_dispatch))
            });
        let _prev = install_window_open_dispatcher_for_test_support(dispatcher);
        let handle = WindowHandle::open(WindowConfig::default()).expect("dispatcher returned Ok");
        assert_eq!(handle.id().raw().get(), 42);
        // Restore so subsequent tests in this binary see no dispatcher.
        clear_window_open_dispatcher_for_test_support();
    }

    /// Behavioral (producer half): `WindowHandle::close()` on a
    /// live-runtime handle ENQUEUES a `CloseRequest` for its id onto
    /// `CLOSE_DEFERRED_QUEUE` — the cross-component signal the winit-side
    /// handler drains to actually drop the `OwnedWindow` (and thus close
    /// the NSWindow). The handler-drain half (the real `OwnedWindow` drop)
    /// needs the live macOS loop and is exercised via `run_app_pumped` /
    /// the xtask subprocess probe; this test pins the headless-reachable
    /// dispatch so a regression that silently stops enqueuing is caught.
    #[test]
    fn close_enqueues_a_close_request_for_the_window_id() {
        reset_deferred_creation_for_test_support();
        let id = WindowId::from_raw(NonZeroU64::new(73).expect("non-zero"));

        // Live runtime (so `runtime.upgrade()` succeeds — the close-dispatch
        // precondition) with no real window entry: close() does not need a
        // registry window because the OwnedWindow it actually drops lives on
        // the handler side. It removes whatever registry entry exists (none
        // here) and still enqueues the close request.
        let rt = Rc::new(RefCell::new(RuntimeWindows::new()));
        let h = WindowHandle::new(id, &rt);
        h.close();
        let queued = drain_close_queue_for_test_support();
        assert_eq!(
            queued,
            vec![id],
            "WindowHandle::close() must enqueue exactly one CloseRequest for \
             its own id so the handler can drop the OwnedWindow (ledger #3)"
        );

        // A handle whose runtime has been dropped enqueues NOTHING — the
        // windows already shut down with the runtime, so no OwnedWindow
        // remains to drop and a queued request would be a stale no-op.
        let rt2 = Rc::new(RefCell::new(RuntimeWindows::new()));
        let h2 = WindowHandle::new(id, &rt2);
        drop(rt2);
        h2.close();
        assert!(
            drain_close_queue_for_test_support().is_empty(),
            "close() on a dropped-runtime handle must NOT enqueue a request"
        );
        reset_deferred_creation_for_test_support();
    }

    #[test]
    fn cursor_application_reports_missing_native_targets() {
        let rt = Rc::new(RefCell::new(RuntimeWindows::new()));
        let handle = WindowHandle::new(WindowId::MAIN, &rt);
        assert!(!handle.try_set_cursor_icon(CursorIcon::Pointer));
        drop(rt);
        assert!(!handle.try_set_cursor_icon(CursorIcon::Pointer));
    }

    /// Multi-window "current window" tracking: gained-focus sets the
    /// holder; lost-focus clears ONLY if the loser still holds (macOS
    /// delivers loser/winner transitions in either order).
    #[test]
    fn note_focus_event_tracks_holder_with_out_of_order_transitions() {
        let a = WindowId::from_raw(NonZeroU64::new(81).expect("non-zero"));
        let b = WindowId::from_raw(NonZeroU64::new(82).expect("non-zero"));
        set_focused_window_for_test_support(None);

        note_focus_event(a, true);
        assert_eq!(focused_window(), Some(a));

        // Winner-first ordering: B gains BEFORE A's loss arrives — the
        // stale loss must NOT erase the new holder.
        note_focus_event(b, true);
        note_focus_event(a, false);
        assert_eq!(
            focused_window(),
            Some(b),
            "a stale Focused(false) from the previous holder must not \
             clear the new holder"
        );

        // The holder's own loss clears.
        note_focus_event(b, false);
        assert_eq!(focused_window(), None);
        set_focused_window_for_test_support(None);
    }

    /// `WindowHandle::find_bar()` returns a
    /// [`FindBarController`] bound to the same window id. Idempotent —
    /// two calls return controllers driving the same per-window state.
    #[test]
    fn window_handle_find_bar_returns_controller_bound_to_window() {
        use crate::find_bar::tests_support::on_main;
        use crate::find_bar::{register_find_bar_state, unregister_find_bar_state};
        use openapp_signals::Signal;

        on_main(|| {
            let id = WindowId::from_raw(NonZeroU64::new(7).unwrap());
            let visible = Signal::new(false);
            let search_text: Signal<String> = Signal::new(String::new());
            let _queue = register_find_bar_state(id, visible, search_text);

            let rt = Rc::new(RefCell::new(RuntimeWindows::new()));
            let h = WindowHandle::new(id, &rt);
            let c1 = h.find_bar();
            let c2 = h.find_bar();
            assert_eq!(c1.window_id(), id);
            assert_eq!(c2.window_id(), id);

            // The two controllers share the same underlying state — a
            // `show()` on c1 is observable on c2's signal.
            c1.show();
            assert!(c2.visible_signal().get());

            unregister_find_bar_state(id);
        });
    }

    /// `WindowHandle` is constructible from a runtime registry, exposes
    /// its id, and gracefully no-ops when the runtime has dropped.
    #[test]
    fn window_handle_constructs_and_handles_dropped_runtime() {
        let rt = Rc::new(RefCell::new(RuntimeWindows::new()));
        let h = WindowHandle::new(WindowId::MAIN, &rt);
        assert_eq!(h.id(), WindowId::MAIN);

        // `set_title` / `request_redraw` / `focus` / `set_ime_cursor_area`
        // all silently no-op when the registry is empty (no windows
        // installed). They MUST NOT panic.
        h.set_title("ignored");
        h.request_redraw();
        h.focus();
        h.set_ime_cursor_area(Rect {
            origin: Point::new(0.0, 0.0),
            size: Size {
                width: 1.0,
                height: 1.0,
            },
        });

        // After dropping the runtime, the handle's weak ref upgrades
        // to None and operations are still no-ops.
        drop(rt);
        h.set_title("still ignored");
        let h2 = h.clone();
        h2.close(); // must not panic
    }

    /// `WindowHandle::ime_state()` returns a Signal handle.
    /// When no runtime has registered the window, returns a fresh
    /// `Signal::new(ImeState::Idle)` (no panic; observable as Idle).
    #[test]
    fn window_handle_ime_state_returns_signal() {
        use crate::find_bar::tests_support::on_main;
        on_main(|| {
            let rt = Rc::new(RefCell::new(RuntimeWindows::new()));
            let id = WindowId::from_raw(NonZeroU64::new(201).unwrap());
            let h = WindowHandle::new(id, &rt);
            let sig = h.ime_state();
            // No runtime registered → fresh signal, value is Idle.
            assert_eq!(sig.peek(), ImeState::Idle);
        });
    }

    /// `WindowHandle::ime_state()` reflects writes through
    /// the per-window registry. Mirrors the callback-indirection
    /// pattern: `register_window` + `write_state` from the runtime side
    /// → `WindowHandle::ime_state` reads the same Signal cell.
    #[test]
    fn window_handle_ime_state_signal_reflects_runtime_state() {
        use crate::find_bar::tests_support::on_main;
        use crate::ime_registry::{register_window, unregister_window, write_state};
        use openapp_signals::SignalRuntime;

        on_main(|| {
            let rt = Rc::new(RefCell::new(RuntimeWindows::new()));
            let id = WindowId::from_raw(NonZeroU64::new(202).unwrap());
            let h = WindowHandle::new(id, &rt);

            // Simulate the runtime registering a fresh signal.
            let runtime_signal: Signal<ImeState> = Signal::new(ImeState::Idle);
            register_window(id, runtime_signal);

            // Reader picks up the registered signal — same cell.
            let reader = h.ime_state();
            // Driver writes a transition.
            write_state(
                id,
                ImeState::Composing {
                    preedit_text: "こん".to_string(),
                    cursor_range: (6, 6),
                },
            );
            SignalRuntime::flush();
            match reader.get() {
                ImeState::Composing { preedit_text, .. } => {
                    assert_eq!(preedit_text, "こん");
                }
                other => panic!("expected Composing, got {other:?}"),
            }

            // Subsequent transition observable too.
            write_state(id, ImeState::Idle);
            SignalRuntime::flush();
            assert_eq!(reader.get(), ImeState::Idle);

            unregister_window(id);
        });
    }

    /// **Audit Rank 14c** — pins [`translate_cursor`] (window.rs:511–537),
    /// the ~22-arm `CursorIcon` → winit `CursorIcon` mapping previously
    /// untested. The table asserts representative arms across each family:
    /// the renamed arms whose source/target names diverge (`IBeam→Text`),
    /// the identity-name arms (`Default`, `Pointer`, `Grabbing`,
    /// `NotAllowed`, `Help`), and the axis/edge/diagonal resize arms (where
    /// a copy-paste swap — e.g. `EResize→WResize` — would be a silent,
    /// hard-to-spot mutation). Each row pins that the OpenApp variant maps
    /// to the *specific* winit variant, not merely "some" winit cursor.
    #[test]
    fn translate_cursor_maps_representative_arms() {
        use winit::window::CursorIcon as Wi;

        // 2-tuple rows — no nested tuples, so `clippy::type_complexity`
        // does not fire and no local type alias is needed.
        let cases: &[(CursorIcon, Wi)] = &[
            // Diverging-name arm: the one that is NOT a 1:1 name match.
            (CursorIcon::IBeam, Wi::Text),
            // Identity-name arms.
            (CursorIcon::Default, Wi::Default),
            (CursorIcon::Pointer, Wi::Pointer),
            (CursorIcon::Crosshair, Wi::Crosshair),
            (CursorIcon::Move, Wi::Move),
            (CursorIcon::Copy, Wi::Copy),
            (CursorIcon::Grabbing, Wi::Grabbing),
            (CursorIcon::NotAllowed, Wi::NotAllowed),
            (CursorIcon::Help, Wi::Help),
            (CursorIcon::Wait, Wi::Wait),
            (CursorIcon::Progress, Wi::Progress),
            // Edge-resize arms — copy-paste swaps between these are the
            // classic silent mutation this table guards against.
            (CursorIcon::EResize, Wi::EResize),
            (CursorIcon::NResize, Wi::NResize),
            (CursorIcon::SResize, Wi::SResize),
            (CursorIcon::WResize, Wi::WResize),
            // Corner-resize arms.
            (CursorIcon::NeResize, Wi::NeResize),
            (CursorIcon::NwResize, Wi::NwResize),
            (CursorIcon::SeResize, Wi::SeResize),
            (CursorIcon::SwResize, Wi::SwResize),
            // Axis-resize arms.
            (CursorIcon::EwResize, Wi::EwResize),
            (CursorIcon::NsResize, Wi::NsResize),
            // Diagonal-resize arms.
            (CursorIcon::NeswResize, Wi::NeswResize),
            (CursorIcon::NwseResize, Wi::NwseResize),
        ];

        for (input, expected) in cases {
            assert_eq!(
                translate_cursor(*input),
                *expected,
                "Rank 14c: translate_cursor({input:?}) must map to {expected:?}"
            );
        }
    }
}

#[cfg(any(test, feature = "__test-support"))]
fn reset_focused_window_for_test() {
    FOCUSED_WINDOW.with(|value| value.set(None));
}
#[cfg(any(test, feature = "__test-support"))]
fn reset_pending_window_ops_for_test() {
    let _ = take_pending_window_ops_for_test_support();
}

#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn register_resets(
    registry: &mut openapp_trace::__test_reset::Resets,
) -> Result<(), openapp_trace::__test_reset::Refused> {
    use openapp_trace::__test_reset::{Affinity, Reset};
    registry.register(Reset::new(
        "openapp_platform::window::focused_window",
        Affinity::OwnerThread,
        &["openapp_platform::window::FOCUSED_WINDOW"],
        reset_focused_window_for_test,
    ))?;
    registry.register(Reset::new(
        "openapp_platform::window::secure_input",
        Affinity::OwnerThread,
        &["openapp_platform::window::SECURE_INPUT"],
        reset_secure_input_for_test,
    ))?;
    registry.register(Reset::new(
        "openapp_platform::window::operations",
        Affinity::OwnerThread,
        &["openapp_platform::window::WINDOW_OP_QUEUE"],
        reset_pending_window_ops_for_test,
    ))?;
    registry.register(Reset::new(
        "openapp_platform::window::test_frames",
        Affinity::OwnerThread,
        &["openapp_platform::window::TEST_WINDOW_FRAMES"],
        clear_window_frames_for_test_support,
    ))?;
    registry.register(Reset::new(
        "openapp_platform::window::open_requests",
        Affinity::OwnerThread,
        &["openapp_platform::window::OPEN_REQUEST_COUNT"],
        reset_open_window_request_count_for_test_support,
    ))?;
    registry.register(Reset::new(
        "openapp_platform::window::open_dispatcher",
        Affinity::OwnerThread,
        &["openapp_platform::window::OPEN_DISPATCHER"],
        clear_window_open_dispatcher_for_test_support,
    ))?;
    registry.register(Reset::new(
        "openapp_platform::window::deferred_creation",
        Affinity::OwnerThread,
        &[
            "openapp_platform::window::OPEN_DISPATCHER",
            "openapp_platform::window::OPEN_DEFERRED_QUEUE",
            "openapp_platform::window::CLOSE_DEFERRED_QUEUE",
            "openapp_platform::window::OPEN_NEXT_ID",
            "openapp_platform::window::LIVE_REGISTRY",
        ],
        reset_deferred_creation_for_test_support,
    ))?;
    Ok(())
}

/// Observe actual accumulated work and clear that measurement boundary.
#[cfg(any(test, feature = "__test-support"))]
pub fn take_open_window_request_count_for_test_support() -> u64 {
    OPEN_REQUEST_COUNT.with(|c| c.replace(0))
}

#[cfg(test)]
#[test]
fn w606_registered_window_slots_restore_actual_values() {
    openapp_test_worker::on_main(|| {
        let mut registry = openapp_test_worker::reset_registry::Registry::new();

        FOCUSED_WINDOW.with(|c| c.set(Some(WindowId::MAIN)));
        WINDOW_OP_QUEUE.with(|c| {
            c.borrow_mut()
                .push_back((WindowId::MAIN, WindowOp::Minimize))
        });
        TEST_WINDOW_FRAMES.with(|c| {
            c.borrow_mut().insert(
                WindowId::MAIN,
                (
                    Point::new(0.0, 0.0),
                    Size {
                        width: 17.0,
                        height: 19.0,
                    },
                    true,
                ),
            );
        });
        OPEN_REQUEST_COUNT.with(|c| c.set(23));
        OPEN_NEXT_ID.with(|c| c.set(99));
        OPEN_DISPATCHER.with(|c| {
            *c.borrow_mut() = Some(Box::new(|_| {
                Err(PlatformError::RuntimeNotStarted {
                    message: "fixture".into(),
                })
            }))
        });
        OPEN_DEFERRED_QUEUE.with(|c| {
            c.borrow_mut().push_back(PendingWindow {
                id: WindowId::MAIN,
                config: WindowConfig::default(),
            })
        });
        CLOSE_DEFERRED_QUEUE.with(|c| {
            c.borrow_mut().push_back(CloseRequest {
                id: WindowId::MAIN,
                user: false,
            })
        });
        openapp_test_worker::reset_registry::declare(&mut registry, crate::__test_resets())
            .unwrap();
        registry
            .reset_selected(&[
                "openapp_platform::window::focused_window",
                "openapp_platform::window::operations",
                "openapp_platform::window::test_frames",
                "openapp_platform::window::open_requests",
                "openapp_platform::window::open_dispatcher",
                "openapp_platform::window::deferred_creation",
            ])
            .unwrap();
        assert_eq!(FOCUSED_WINDOW.with(|c| c.get()), None);
        assert!(WINDOW_OP_QUEUE.with(|c| c.borrow().is_empty()));
        assert!(TEST_WINDOW_FRAMES.with(|c| c.borrow().is_empty()));
        assert_eq!(OPEN_REQUEST_COUNT.with(|c| c.get()), 0);
        assert_eq!(OPEN_NEXT_ID.with(|c| c.get()), 2);
        assert!(OPEN_DISPATCHER.with(|c| c.borrow().is_none()));
        assert!(OPEN_DEFERRED_QUEUE.with(|c| c.borrow().is_empty()));
        assert!(CLOSE_DEFERRED_QUEUE.with(|c| c.borrow().is_empty()));
        assert!(LIVE_REGISTRY.with(|c| c.borrow().upgrade().is_none()));
    });
}
