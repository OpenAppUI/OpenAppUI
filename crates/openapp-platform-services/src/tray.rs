//! System-tray service: the [`TrayService`] trait, the [`TrayConfig`] /
//! [`TrayIcon`] / [`TrayClick`] values, the [`TrayHandle`], the test mock and
//! the no-op service.
//!
//! [`crate::PlatformTrayService`] is a native service on every launch host:
//! an `NSStatusItem` in the macOS menu bar, a notification-area icon
//! (`Shell_NotifyIcon`) on Windows, and a StatusNotifierItem with a
//! `com.canonical.dbusmenu` menu on Linux.
//!
//! [`TrayService::install`] takes a [`TrayConfig`] (icon + tooltip + title +
//! menu) and returns a [`TrayHandle`]. The handle publishes ONE discrete-event
//! stream, [`TrayHandle::click_signal`] → `Signal<Option<TrayClick>>`: the
//! button and the kind of interaction (click, double click, scroll) live in
//! the [`TrayClick`] payload, not in separate handlers. The menu is a
//! [`crate::menu::MenuDef`]. The post-install setters
//! ([`TrayHandle::set_icon`] / `set_tooltip` / `set_title` / `set_menu` /
//! `flash`) update the live entry.
//!
//! [`TrayIcon`] is defined once, here, and used by every host backend.
//!
//! The click routes deliver on the main thread, so a main-thread-only
//! `Signal<Option<TrayClick>>` is the right shape — no channel-poll seam is
//! needed.

use std::sync::{Arc, Mutex};

use openapp_platform::PlatformError;
use openapp_signals::ReadSignal;
use openapp_signals::Signal;

use crate::menu::MenuDef;

// ─────────────────────────────────────────────────────────────────────
// TrayIcon — the one tray-icon type
// ─────────────────────────────────────────────────────────────────────

// The one tray-icon type; the
// `seam_p5ps_tray_reuses_status_item_icon_type` witness pins the identity.
/// Icon source for a tray entry — the same type on every host.
///
/// Three constructors:
///
/// - [`TrayIcon::from_path`] — a lazily-read image file. macOS decodes it
///   with `NSImage::initWithContentsOfFile:` at install; Linux and Windows
///   decode the PNG into their native pixmaps.
/// - [`TrayIcon::from_bytes`] — owned PNG/JPEG/… bytes, shared via `Arc` so
///   cloning is a refcount bump.
/// - [`TrayIcon::system_template`] — a named system icon. macOS reads it as
///   an SF Symbol name (macOS 11+); Linux passes it to the tray host as a
///   freedesktop icon-theme name; Windows has no named-icon catalog and
///   refuses it at install (a typed `Err`, never a silent blank).
///
/// # Template rendering
///
/// A *template image* is a monochrome glyph the host tints for light/dark
/// bars. `SystemTemplate` is always template; custom (path/bytes) icons opt
/// in via [`TrayIcon::template`] — the explicit, portable flag — distinct
/// from the macOS-only filename-ends-in-`Template` convention `from_path`
/// also honors. Decoding is lazy: no constructor touches the disk.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum TrayIcon {
    /// A filesystem path, read at install. Built with [`TrayIcon::from_path`].
    #[non_exhaustive]
    FromPath {
        /// The image file path.
        path: std::path::PathBuf,
        /// Force template rendering regardless of filename (see [`TrayIcon::template`]).
        template: bool,
    },
    /// Owned image bytes (PNG/JPEG/…). Built with [`TrayIcon::from_bytes`].
    #[non_exhaustive]
    FromBytes {
        /// The encoded image bytes.
        bytes: std::sync::Arc<[u8]>,
        /// Force template rendering (see [`TrayIcon::template`]).
        template: bool,
    },
    /// A named system icon (an SF Symbol name on macOS, a freedesktop
    /// icon-theme name on Linux; refused on Windows). Always template.
    SystemTemplate(&'static str),
}

impl TrayIcon {
    /// Construct a [`TrayIcon::FromPath`]; the path is not read until install.
    pub fn from_path(path: impl Into<std::path::PathBuf>) -> Self {
        Self::FromPath {
            path: path.into(),
            template: false,
        }
    }

    /// Construct a [`TrayIcon::FromBytes`] (cheap to clone).
    pub fn from_bytes(bytes: impl Into<std::sync::Arc<[u8]>>) -> Self {
        Self::FromBytes {
            bytes: bytes.into(),
            template: false,
        }
    }

    /// Construct a [`TrayIcon::SystemTemplate`] from a named system icon.
    ///
    /// macOS resolves `name` as an SF Symbol; Linux hands it to the tray host
    /// as a freedesktop icon-theme name (so pick a name that exists in both
    /// catalogs, or choose per host); Windows rejects it at install with a
    /// typed error — supply an image there.
    pub fn system_template(name: &'static str) -> Self {
        Self::SystemTemplate(name)
    }

    /// Force template rendering on a custom (path or bytes) icon; no-op on
    /// [`TrayIcon::SystemTemplate`]. Example: `TrayIcon::from_bytes(png).template(true)`.
    pub fn template(mut self, on: bool) -> Self {
        match &mut self {
            Self::FromPath { template, .. } | Self::FromBytes { template, .. } => *template = on,
            Self::SystemTemplate(_) => {}
        }
        self
    }
}

// ─────────────────────────────────────────────────────────────────────
// TrayClick payload types (Clone + Debug for the Signal bounds)
// ─────────────────────────────────────────────────────────────────────

/// Which mouse button drove a tray click.
///
/// Exhaustive: a new button is a compile error in the app's
/// match. Derives `Clone + Copy + Debug + PartialEq + Eq` — `Clone + Debug` are
/// the `Signal<Option<TrayClick>>` bounds; `PartialEq`
/// lets a witness pin the exact button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayButton {
    /// Middle click (StatusNotifierItem SecondaryActivate on Linux).
    Middle,
    /// Left (primary) mouse button.
    Left,
    /// Right (secondary) mouse button.
    Right,
}

/// The kind of click/scroll interaction on a tray item.
///
/// Part of the single [`TrayClick`] payload: a double click is
/// [`TrayClickKind::Double`], a scroll is [`TrayClickKind::Scroll`] carrying its
/// delta. Exhaustive: a new interaction kind is a compile error in the app's
/// match. `Scroll` carries an `f64` so the
/// enum is `PartialEq` (NOT `Eq`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TrayClickKind {
    /// Horizontal tray scrolling in Linux desktop shells.
    ScrollHorizontal {
        /// Horizontal scroll amount supplied by the host.
        delta: f64,
    },
    /// A single click.
    Single,
    /// A double click.
    Double,
    /// A scroll-wheel event with its vertical delta (part of the click
    /// stream — NOT a separate signal).
    Scroll {
        /// The scroll delta (positive = up / away from the user, AppKit
        /// convention). Carried so the app can react to scroll magnitude.
        delta: f64,
    },
}

/// A discrete tray-item interaction — the [`TrayHandle::click_signal`] payload.
///
/// `#[non_exhaustive]` so a later field stays non-breaking. Derives
/// `Clone + Debug` (the `Signal<Option<TrayClick>>` bounds) + `PartialEq` (so a witness pins both button AND kind).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct TrayClick {
    /// Which mouse button drove the interaction.
    pub button: TrayButton,
    /// The kind of interaction (single / double / scroll).
    pub kind: TrayClickKind,
}

impl TrayClick {
    /// Construct a [`TrayClick`] from a button + kind.
    pub fn new(button: TrayButton, kind: TrayClickKind) -> Self {
        Self { button, kind }
    }
}

// ─────────────────────────────────────────────────────────────────────
// TrayConfig — the install/update input
// ─────────────────────────────────────────────────────────────────────

/// The install/update input: a named-field struct carrying the icon +
/// tooltip + menu + title. `menu` is a [`crate::menu::MenuDef`].
/// `#[non_exhaustive]` so a later field is non-breaking.
/// Derives `Clone + Debug + Default` — `Default` works because every field
/// is an `Option` (`None` regardless of the inner type's `Default`).
///
/// `PartialEq` is intentionally NOT derived: `menu: Option<MenuDef>` carries
/// `Rc<dyn Fn()>` callbacks (no `PartialEq`). Witnesses assert config-payload
/// identity field-by-field (icon variant / tooltip string / `menu.label`), the
/// same shape the op-sequence seams use.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct TrayConfig {
    /// The tray icon, if any. `None` installs an icon-less entry (title/menu
    /// only on the real backend).
    pub icon: Option<TrayIcon>,
    /// Optional hover tooltip.
    pub tooltip: Option<String>,
    /// Optional click-to-open menu (the in-crate [`MenuDef`]).
    pub menu: Option<MenuDef>,
    /// Optional text beside the icon. A typed capability on the one tray
    /// type: the macOS status item shows it as the button title
    /// and the Linux StatusNotifierItem publishes it as its `Title`; the
    /// Windows notification area has no text slot, so it is ignored there
    /// (the tooltip is the label).
    pub title: Option<String>,
}

impl TrayConfig {
    /// Construct an empty [`TrayConfig`] (all fields `None`) — equivalent to
    /// [`TrayConfig::default`]. The `with_*` builder methods set fields; this is
    /// the public constructor external callers use because [`TrayConfig`] is
    /// `#[non_exhaustive]` (a struct literal is rejected outside this crate).
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the tray icon (builder style).
    pub fn with_icon(mut self, icon: TrayIcon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Set the hover tooltip (builder style).
    pub fn with_tooltip(mut self, tooltip: impl Into<String>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }

    /// Set the click-to-open menu (builder style).
    pub fn with_menu(mut self, menu: MenuDef) -> Self {
        self.menu = Some(menu);
        self
    }

    /// Set the text beside the icon (see [`TrayConfig::title`]).
    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }
}

// ─────────────────────────────────────────────────────────────────────
// ServiceBackendKind — the cross-service backend-identity discriminant
// ─────────────────────────────────────────────────────────────────────

/// Backend-identity discriminant returned by every service trait's
/// `backend_kind()`: which backend a service is (e.g.
/// `ServiceBackendKind::MacosTray`), as a typed value rather than a `bool`.
///
/// Exhaustive: a backend a later release adds is a compile error in
/// the caller's match. Every variant is a backend an app can be handed: the
/// native backend of a service the umbrella exports, or [`Noop`](Self::Noop).
/// A test double reports `Noop` too (it drives no platform), and a service the
/// umbrella does not export has no variant here (pinned by
/// `tests/misc_4/conf_backend_kind_names_only_app_world_backends.rs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServiceBackendKind {
    /// Linux file-system backend.
    LinuxFileSystem,
    /// Linux URL and desktop-entry backend.
    LinuxUrl,
    /// Linux StatusNotifierItem backend.
    LinuxTray,
    /// Linux desktop notification backend.
    LinuxNotification,
    /// Linux mounted-volume backend.
    LinuxVolumeInfo,
    /// Linux print backend.
    LinuxPrint,
    /// Linux logind sleep / wake backend.
    LinuxPower,
    /// The macOS real [`crate::NotificationService`]
    /// (`macos::notification::MacosNotificationService`).
    MacosNotification,
    /// The macOS real [`crate::FileSystemService`]
    /// (`macos::filesystem::MacosFileSystemService`).
    MacosFileSystem,
    /// The macOS real [`crate::UrlService`] (`macos::url::MacosUrlService`).
    MacosUrl,
    /// The macOS real [`TrayService`] (`macos::tray::MacosTrayService`).
    MacosTray,
    /// The macOS real [`crate::VolumeInfoService`]
    /// (`macos::volume_info::MacosVolumeInfoService`).
    MacosVolumeInfo,
    /// The macOS real [`crate::PrintService`] (`macos::print::MacosPrintService`).
    MacosPrint,
    /// The macOS real [`crate::PowerService`] (workspace sleep / wake).
    MacosPower,
    /// No platform backend: a `Noop*` service (a host without a native backend
    /// for the service), or a test double.
    Noop,
    /// The Windows real [`crate::FileSystemService`].
    WindowsFileSystem,
    /// The Windows real [`crate::UrlService`].
    WindowsUrl,
    /// The Windows real [`TrayService`].
    WindowsTray,
    /// The Windows real [`crate::NotificationService`].
    WindowsNotification,
    /// The Windows real [`crate::PrintService`].
    WindowsPrint,
    /// The Windows real [`crate::PowerService`] (power broadcast messages).
    WindowsPower,
}

// ─────────────────────────────────────────────────────────────────────
// TrayOp — the op recorded by MockTrayBackend
// ─────────────────────────────────────────────────────────────────────

/// Operation recorded by the `MockTrayService` op-log.
///
/// The `seam_p5ps_tray_mock_backend_op_sequence` witness drives
/// `install` → `update` → `remove` and asserts the recorded sequence
/// `[Install(cfg1), Update(cfg2), Remove]` with config-payload identity. Carries
/// `TrayConfig` by value (cheap clone — `Icon` / `Option<String>` / `MenuDef`
/// payloads). Derives `Clone + Debug` (NOT `PartialEq` — `TrayConfig.menu`
/// carries `Rc<dyn Fn()>`; witnesses assert field-by-field via `matches!`).
#[derive(Clone, Debug)]
pub enum TrayOp {
    /// `install(config)` — initial install with the accumulated config.
    Install(TrayConfig),
    /// `update(&handle, config)` — config update post-install.
    Update(TrayConfig),
    /// `remove(handle)` — tray entry removed.
    Remove,
    /// `set_title(title)` — the text beside the icon set (`Some`) or cleared
    /// (`None`) after install (its own op, so a title clear is not
    /// the all-`None` `Update` a tooltip clear records).
    SetTitle(Option<String>),
    /// `flash()` — attention indication requested.
    Flash,
}

// ─────────────────────────────────────────────────────────────────────
// TrayService trait
// ─────────────────────────────────────────────────────────────────────

/// System-tray service: install / update / remove a menu-bar tray entry, plus
/// the [`ServiceBackendKind`] discriminant.
///
/// [`crate::PlatformTrayService`] is native on every launch host (see the
/// module docs). `MockTrayService` (test support) records a [`TrayOp`] op-log
/// and returns a [`TrayHandle`] whose [`click_signal`](TrayHandle::click_signal)
/// its `trigger` method drives. [`NoopTrayService`] backs a target without a
/// native backend: `install` returns `Err(PlatformError::Unsupported {
/// capability: "tray", backend: "noop" })`.
///
/// `: 'static` so trait objects / aliases need no lifetime parameter (mirrors
/// [`SingleInstanceService`](crate::SingleInstanceService)).
///
/// Sealed: the framework provides the host, mock and no-op services.
pub trait TrayService: crate::service_sealed::Sealed + 'static {
    /// Install a tray entry with the given [`TrayConfig`] (icon + tooltip + menu).
    ///
    /// Returns a live [`TrayHandle`] carrying the click [`Signal`] + the
    /// post-install setters.
    ///
    /// # Errors
    ///
    /// Returns `Err(PlatformError::Unsupported { .. })` on a backend with no tray
    /// support (e.g. [`NoopTrayService`] — no silent failure).
    fn install(&self, config: TrayConfig) -> Result<TrayHandle, PlatformError>;

    /// Update the installed tray entry's config (icon + tooltip + menu).
    ///
    /// The icon-only narrow path is also available via
    /// [`TrayHandle::set_icon`]; this is the whole-config update.
    fn update(&self, handle: &TrayHandle, config: TrayConfig) -> Result<(), PlatformError>;

    /// Remove the installed tray entry. Consumes the [`TrayHandle`].
    fn remove(&self, handle: TrayHandle);

    /// The backend-identity discriminant: which backend this service is (e.g.
    /// `ServiceBackendKind::MacosTray`).
    fn backend_kind(&self) -> ServiceBackendKind;
}

// ─────────────────────────────────────────────────────────────────────
// TrayHandle — the install return carrying the click Signal + setters (D2/D3)
// ─────────────────────────────────────────────────────────────────────

/// A live tray-entry handle returned by [`TrayService::install`].
///
/// Holds the click signal ([`click_signal`](Self::click_signal) returns a
/// read-only view of it) and the host entry, so the post-install setters
/// ([`flash`](Self::flash) / [`set_tooltip`](Self::set_tooltip) /
/// [`set_icon`](Self::set_icon) / [`set_menu`](Self::set_menu)) update the
/// live entry; on the mock each records a [`TrayOp`].
#[must_use = "Dropping this owner removes its live registration; retain it for the registration lifetime"]
pub struct TrayHandle {
    #[cfg(windows)]
    pub(crate) windows: Option<std::rc::Rc<crate::windows::tray::WindowsTrayInner>>,
    #[cfg(target_os = "linux")]
    pub(crate) linux: Option<std::rc::Rc<crate::linux::tray::NativeTray>>,
    /// Backing click signal. `trigger` (on the mock) / the host click route
    /// writes THIS signal and `click_signal()` returns a view of it, so a
    /// subscribed effect observes the write inside its body. A `Signal<T>` is
    /// an owning handle (the value lives in the signal graph) — no `RefCell`
    /// indirection.
    click: Signal<Option<TrayClick>>,
    /// Shared backend op-log for the mock path. `Some` for a
    /// `MockTrayService`-issued handle (the post-install setters record into
    /// it); `None` for a [`NoopTrayService`]-issued handle (the setters are
    /// inert). The macOS handle carries the real `NSStatusItem` retain
    /// instead (the `item` field below).
    backend_ops: Option<Arc<Mutex<Vec<TrayOp>>>>,
    /// The retained `NSStatusItem` (macOS production handle only).
    ///
    /// `Some(item)` for a [`crate::macos::tray::MacosTrayService`]-issued handle:
    /// the handle OWNS the `Retained<NSStatusItem>` for its lifetime (the natural
    /// owner — dropping the handle, or `remove(handle)` which consumes it after
    /// calling `NSStatusBar::removeStatusItem:`, releases the retain). `None` for a
    /// mock / noop handle (and the `MenuDef` / `flash` setters route through the
    /// retained item, while still recording on the mock op-log path).
    ///
    /// macOS-only, private, additive: the cross-platform [`TrayHandle`] public
    /// surface (`click_signal` / `flash` / `set_*`) is unchanged; off-macOS this
    /// field does not exist. `Retained<NSStatusItem>` is `!Send + !Sync` (AppKit
    /// objects release on their retaining thread).
    #[cfg(target_os = "macos")]
    item: Option<objc2::rc::Retained<objc2_app_kit::NSStatusItem>>,
    /// The retained click/scroll action target (macOS production handle only).
    ///
    /// `Some(target)` for a [`crate::macos::tray::MacosTrayService`]-issued
    /// handle: the [`crate::macos::tray::OpenAppTrayClickTarget`] is the
    /// `declare_class!` object wired onto the status button via `setTarget:` +
    /// `setAction:(performAction:)` + a `scrollWheel:` override; it `Signal::set`s
    /// the handle's click signal on every real OS click/scroll. The HANDLE is the
    /// natural owner of this target's retain for the handle's lifetime (a
    /// deliberate divergence from `menu_action_helper.rs`'s process-global
    /// `TARGET_REGISTRY`: a tray entry has a clear "definitively gone" signal —
    /// the handle drop / `remove(handle)` — unlike a menu item that outlives its
    /// `MenuDef`, so a per-handle retain is the cleaner choice). Dropping the
    /// handle (or `remove(handle)`, which consumes it) releases the target's
    /// retain alongside the `NSStatusItem`. `None` for a mock / noop handle.
    ///
    /// macOS-only, private, additive — the public surface is unchanged.
    /// `Retained<OpenAppTrayClickTarget>` is `!Send + !Sync` (it holds a
    /// `Signal<T>` ivar, which is `!Send`, and AppKit objects release on their
    /// retaining thread). The `dead_code` allowance covers the field's pure
    /// lifetime-anchor role: it is never read after construction — it exists
    /// solely so the target outlives the status button it is attached to.
    #[cfg(target_os = "macos")]
    #[allow(dead_code)]
    target: Option<objc2::rc::Retained<crate::macos::tray::OpenAppTrayClickTarget>>,
    /// The installed menu's re-install effect: a live label,
    /// a predefined row's word under a live language switch, an enabled /
    /// checked flip re-applies the menu (the native `NSMenu` is rebuilt).
    /// `None` without a menu; dropped with the handle.
    menu_follow: std::cell::RefCell<Option<openapp_signals::EffectHandle>>,
}

impl TrayHandle {
    #[cfg(windows)]
    pub(crate) fn from_windows(
        click: Signal<Option<TrayClick>>,
        tray: std::rc::Rc<crate::windows::tray::WindowsTrayInner>,
    ) -> Self {
        Self {
            click,
            windows: Some(tray),
            backend_ops: None,
            menu_follow: std::cell::RefCell::new(None),
        }
    }
    #[cfg(target_os = "linux")]
    pub(crate) fn from_linux(
        click: Signal<Option<TrayClick>>,
        tray: std::rc::Rc<crate::linux::tray::NativeTray>,
    ) -> Self {
        Self {
            click,
            linux: Some(tray),
            backend_ops: None,
            menu_follow: std::cell::RefCell::new(None),
        }
    }
    /// The click [`Signal<Option<TrayClick>>`] the app subscribes to. Each
    /// `Some(click)` is one discrete tray interaction (single / double / scroll);
    /// `None` is the no-click-yet / consumed latest-value slot.
    ///
    /// Returns a co-owning `.clone()` of the inner [`Signal`]; the subscriber
    /// reads it inside an `effect()` exactly as the runtime subscribes to
    /// [`PowerService::state_signal`](crate::PowerService::state_signal).
    pub fn click_signal(&self) -> ReadSignal<Option<TrayClick>> {
        self.click.read_only()
    }

    /// Request the tray entry flash for attention. On macOS it highlights the
    /// status button (AppKit has no dedicated status-item attention API); on
    /// Linux it sets the StatusNotifierItem's attention status. Windows has no
    /// notification-area attention state, so there it does nothing. A no-op on
    /// [`NoopTrayService`]; records a [`TrayOp::Flash`] on `MockTrayService`.
    pub fn flash(&self) {
        self.record(TrayOp::Flash);
        #[cfg(target_os = "linux")]
        if let Some(tray) = &self.linux {
            tray.flash();
        }
        #[cfg(target_os = "macos")]
        self.flash_macos();
    }

    /// macOS attention indication for the production handle: highlight the status
    /// button. A no-op when the handle owns no `NSStatusItem` (mock / noop) or
    /// off the AppKit main thread (no panic — attention is best-effort).
    #[cfg(target_os = "macos")]
    fn flash_macos(&self) {
        let Some(item) = self.item.as_ref() else {
            return;
        };
        let Some(mtm) = objc2_foundation::MainThreadMarker::new() else {
            return;
        };
        // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::t1_tray_handle_setters_reach_the_button
        // SAFETY: `button(mtm)` returns the status button (or `None`); the
        // main-thread invariant is upheld by the `mtm` obtained above. `highlight:`
        // is the documented NSButton attention affordance — a simple boolean
        // draw-state setter requiring only the main-thread context.
        let button_opt = unsafe { item.button(mtm) };
        if let Some(button) = &button_opt {
            // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::t1_tray_handle_setters_reach_the_button
            // SAFETY: `highlight:` is a simple draw-state setter on NSButton
            // (NSStatusBarButton's super); main-thread upheld by `mtm`.
            unsafe {
                button.highlight(true);
            }
        }
    }

    /// Update only the tray entry's tooltip (the narrow per-field path alongside
    /// the whole-config [`TrayService::update`]). Records a config-carrying
    /// [`TrayOp::Update`] on the mock (tooltip set; icon/menu cleared) AND, on the
    /// macOS production handle, applies ONLY the tooltip natively onto the live
    /// `NSStatusItem` — leaving the icon and menu untouched. `None` clears the
    /// tooltip (the `None`-clears-this-aspect contract).
    pub fn set_tooltip(&self, tooltip: Option<String>) {
        self.record(TrayOp::Update(TrayConfig {
            icon: None,
            tooltip: tooltip.clone(),
            menu: None,
            title: None,
        }));
        #[cfg(windows)]
        if let Some(tray) = &self.windows {
            tray.set_tooltip(tooltip.clone());
        }
        #[cfg(target_os = "macos")]
        self.set_tooltip_macos(tooltip);
        #[cfg(target_os = "linux")]
        if let Some(tray) = &self.linux {
            tray.set_tooltip(tooltip);
        }
    }

    /// Set the text beside the icon (see [`TrayConfig::title`]); `None`
    /// clears it. Ignored by the Windows backend, which has no text slot.
    pub fn set_title(&self, title: Option<String>) {
        self.record(TrayOp::SetTitle(title.clone()));
        #[cfg(target_os = "macos")]
        self.set_title_macos(title);
        #[cfg(target_os = "linux")]
        if let Some(tray) = &self.linux {
            tray.set_title(title);
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        drop(title);
    }

    /// Update only the tray entry's icon. Records a config-carrying
    /// [`TrayOp::Update`] on the mock AND, on the macOS production handle, applies
    /// ONLY the icon natively onto the live `NSStatusItem` — leaving the tooltip
    /// and menu untouched. `None` clears the icon (the `None`-clears-this-aspect
    /// contract).
    pub fn set_icon(&self, icon: Option<TrayIcon>) {
        self.record(TrayOp::Update(TrayConfig {
            icon: icon.clone(),
            tooltip: None,
            menu: None,
            title: None,
        }));
        #[cfg(windows)]
        if let Some(tray) = &self.windows {
            if let Err(e) = tray.set_icon(icon.clone()) {
                log::warn!("Windows tray icon: {e}");
            }
        }
        #[cfg(target_os = "macos")]
        self.set_icon_macos(icon);
        #[cfg(target_os = "linux")]
        if let Some(tray) = &self.linux {
            if let Err(error) = tray.set_icon(icon.as_ref()) {
                log::warn!("Linux tray icon: {error}");
            }
        }
    }

    /// Update only the tray entry's click-to-open menu. Records a config-carrying
    /// [`TrayOp::Update`] on the mock AND, on the macOS production handle, applies
    /// ONLY the menu natively onto the live `NSStatusItem` — leaving the icon and
    /// tooltip untouched. `None` clears the menu (the `None`-clears-this-aspect
    /// contract).
    pub fn set_menu(&self, menu: Option<MenuDef>) {
        (self.menu_applier())(menu.as_ref());
        self.follow_menu(menu.as_ref());
    }

    /// The menu-only apply [`Self::set_menu`] performs — record a
    /// config-carrying [`TrayOp::Update`] on the mock, set ONLY the menu on the
    /// macOS production handle — detached from `&self`, so the menu's
    /// re-install effect ([`Self::follow_menu`]) can run it.
    fn menu_applier(&self) -> impl Fn(Option<&MenuDef>) + 'static {
        let ops = self.backend_ops.clone();
        #[cfg(windows)]
        let windows = self.windows.as_ref().map(std::rc::Rc::downgrade);
        #[cfg(target_os = "linux")]
        let linux = self.linux.as_ref().map(std::rc::Rc::downgrade);
        #[cfg(target_os = "macos")]
        let item = self.item.clone();
        move |menu| {
            if let Some(ops) = &ops {
                ops.lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .push(TrayOp::Update(TrayConfig {
                        icon: None,
                        tooltip: None,
                        menu: menu.cloned(),
                        title: None,
                    }));
            }
            #[cfg(windows)]
            if let Some(tray) = windows.as_ref().and_then(std::rc::Weak::upgrade) {
                tray.set_menu(menu);
            }
            #[cfg(target_os = "macos")]
            Self::apply_menu_macos(item.as_ref(), menu);
            #[cfg(target_os = "linux")]
            if let Some(tray) = linux.as_ref().and_then(std::rc::Weak::upgrade) {
                tray.set_menu(menu);
            }
        }
    }

    /// (Re)start the installed menu's re-install effect for
    /// `menu` (replacing the previous one; `None` stops following). Every
    /// service's `install` / `update` and [`Self::set_menu`] call it.
    pub(crate) fn follow_menu(&self, menu: Option<&MenuDef>) {
        let apply = self.menu_applier();
        *self.menu_follow.borrow_mut() =
            menu.map(|def| crate::menu::follow_menu(def.clone(), move |def| apply(Some(def))));
    }

    /// macOS per-field tooltip apply for the production handle: set ONLY the
    /// status button's tooltip, leaving the live icon and menu intact. A no-op
    /// when the handle owns no `NSStatusItem` (mock / noop) or off the AppKit main
    /// thread. `None` clears the tooltip — matching the `set_tooltip` contract.
    ///
    /// Deliberately per-field (NOT routed through
    /// [`MacosTrayService::apply_config`](crate::macos::tray)), whose whole-config
    /// apply would treat the two `None` siblings as clear-those-aspects and WIPE
    /// the live icon and menu. The handle stores no accumulated `TrayConfig`
    /// (only `item` / `target`), so the apply MUST be single-field.
    #[cfg(target_os = "macos")]
    fn set_tooltip_macos(&self, tooltip: Option<String>) {
        let Some(item) = self.item.as_ref() else {
            return;
        };
        let Some(mtm) = objc2_foundation::MainThreadMarker::new() else {
            return;
        };
        // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::t1_tray_handle_setters_reach_the_button
        // SAFETY: `button(mtm)` returns the status button (or `None`); the
        // main-thread invariant is upheld by the `mtm` obtained above.
        let button_opt = unsafe { item.button(mtm) };
        if let Some(button) = &button_opt {
            let tooltip_ns = tooltip.as_deref().map(objc2_foundation::NSString::from_str);
            // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::t1_tray_handle_setters_reach_the_button
            // SAFETY: `setToolTip:` accepts `Option<&NSString>` (None clears); the
            // NSString (if any) was just built. `setToolTip:` reaches the button
            // via the NSView super; main-thread upheld by `mtm`.
            unsafe {
                button.setToolTip(tooltip_ns.as_deref());
            }
        }
    }

    /// macOS per-field icon apply for the production handle: set ONLY the status
    /// button's image, leaving the live tooltip and menu intact. A no-op when the
    /// handle owns no `NSStatusItem` (mock / noop) or off the AppKit main thread.
    /// `None` clears the icon — matching the `set_icon` contract.
    ///
    /// Per-field by the same anti-clobber rationale as [`Self::set_tooltip_macos`]
    /// (never route a single-field setter through the whole-config
    /// `apply_config`). Reuses `macos::tray::icon_to_nsimage`.
    #[cfg(target_os = "macos")]
    fn set_title_macos(&self, title: Option<String>) {
        let Some(item) = self.item.as_ref() else {
            return;
        };
        let Some(mtm) = objc2_foundation::MainThreadMarker::new() else {
            return;
        };
        // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::t1_tray_handle_setters_reach_the_button
        // SAFETY: `item` is the live `NSStatusItem` this tray owns; `button` is a main-thread
        // getter and `mtm` proves the main thread.
        let button_opt = unsafe { item.button(mtm) };
        if let Some(button) = &button_opt {
            let title_ns = objc2_foundation::NSString::from_str(title.as_deref().unwrap_or(""));
            // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::t1_tray_handle_setters_reach_the_button
            // SAFETY: `button` is the item's live `NSStatusBarButton`, set on the main thread
            // (`mtm` above); `title_ns` stays alive across the call.
            unsafe {
                button.setTitle(&title_ns);
            }
        }
    }

    #[cfg(target_os = "macos")]
    fn set_icon_macos(&self, icon: Option<TrayIcon>) {
        let Some(item) = self.item.as_ref() else {
            return;
        };
        let Some(mtm) = objc2_foundation::MainThreadMarker::new() else {
            return;
        };
        // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::t1_tray_handle_setters_reach_the_button
        // SAFETY: `button(mtm)` returns the status button (or `None`); main-thread
        // invariant upheld by `mtm`.
        let button_opt = unsafe { item.button(mtm) };
        if let Some(button) = &button_opt {
            // `TrayIcon` is the one icon type (hunt U5-8), so the
            // icon is handed straight into the reused translator with no
            // conversion. `None` → `setImage(None)` clears.
            let img = match icon
                .as_ref()
                .map(crate::macos::tray::icon_to_nsimage)
                .transpose()
            {
                Ok(img) => img,
                Err(error) => {
                    log::warn!("macOS tray icon: {error}");
                    return;
                }
            };
            // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::t1_tray_handle_setters_reach_the_button
            // SAFETY: `setImage:` is the documented modern status-button image
            // setter; `as_deref()` passes `Option<&NSImage>` (None clears).
            // Main-thread upheld by `mtm`.
            unsafe {
                button.setImage(img.as_deref());
            }
        }
    }

    /// macOS per-field menu apply for the production handle: set ONLY the status
    /// item's click-to-open menu, leaving the live icon and tooltip intact. A
    /// no-op when the handle owns no `NSStatusItem` (mock / noop) or off the
    /// AppKit main thread. `None` clears the menu (makes the click inert) —
    /// matching the `set_menu` contract.
    ///
    /// Per-field by the same anti-clobber rationale as [`Self::set_tooltip_macos`]
    /// (never route a single-field setter through the whole-config
    /// `apply_config`). Reuses `macos::tray::build_nsmenu`;
    /// `build_nsmenu` returns a non-`Option` `Retained<NSMenu>`, so the `Option`
    /// is built via `.map(...)` exactly as `apply_config` does.
    #[cfg(target_os = "macos")]
    fn apply_menu_macos(
        item: Option<&objc2::rc::Retained<objc2_app_kit::NSStatusItem>>,
        menu: Option<&MenuDef>,
    ) {
        let Some(item) = item else {
            return;
        };
        let Some(mtm) = objc2_foundation::MainThreadMarker::new() else {
            return;
        };
        let ns_menu = menu.map(|def| crate::macos::tray::build_nsmenu(def, mtm));
        // TESTED-BY: openapp-platform-services::native_menu_macos_smoke::t1_tray_handle_setters_reach_the_button
        // SAFETY: `setMenu:` accepts `Option<&NSMenu>` (None clears); the menu (if
        // any) was just built via the reused `build_nsmenu`. Main-thread upheld by
        // `mtm`.
        unsafe {
            item.setMenu(ns_menu.as_deref());
        }
    }

    /// Record an op into the shared backend op-log if this handle carries one
    /// (the mock path); a no-op otherwise (the noop path).
    fn record(&self, op: TrayOp) {
        if let Some(ops) = &self.backend_ops {
            ops.lock().unwrap_or_else(|p| p.into_inner()).push(op);
        }
    }

    /// Construct a mock-path handle carrying a click signal and a shared op-log.
    /// Centralizes the `#[cfg]`-gated `item` field so the mock construction site
    /// stays platform-agnostic. Test-support only — production handles are macOS
    /// (`from_macos_item`) or never issued (the noop `install` returns `Err`).
    #[cfg(any(test, feature = "__test-support"))]
    fn from_signal_and_ops(
        click: Signal<Option<TrayClick>>,
        backend_ops: Option<Arc<Mutex<Vec<TrayOp>>>>,
    ) -> Self {
        Self {
            #[cfg(windows)]
            windows: None,
            #[cfg(target_os = "linux")]
            linux: None,
            click,
            backend_ops,
            #[cfg(target_os = "macos")]
            item: None,
            #[cfg(target_os = "macos")]
            target: None,
            menu_follow: std::cell::RefCell::new(None),
        }
    }

    /// Construct a macOS production handle owning a retained `NSStatusItem` plus
    /// the click signal and the retained click/scroll action
    /// target. The handle is the natural owner of BOTH retains for
    /// its lifetime; `MacosTrayService::remove` consumes the handle and releases
    /// them after `NSStatusBar::removeStatusItem:`. Crate-internal: only
    /// [`crate::macos::tray::MacosTrayService`] constructs this.
    ///
    /// `target` is `Some` once the [`OpenAppTrayClickTarget`] is wired
    /// onto the status button (the live click/scroll producer); a handle holding
    /// the target keeps it alive as long as the status button it is attached to.
    ///
    /// [`OpenAppTrayClickTarget`]: crate::macos::tray::OpenAppTrayClickTarget
    #[cfg(target_os = "macos")]
    pub(crate) fn from_macos_item(
        click: Signal<Option<TrayClick>>,
        item: objc2::rc::Retained<objc2_app_kit::NSStatusItem>,
        target: Option<objc2::rc::Retained<crate::macos::tray::OpenAppTrayClickTarget>>,
    ) -> Self {
        Self {
            click,
            backend_ops: None,
            item: Some(item),
            target,
            menu_follow: std::cell::RefCell::new(None),
        }
    }

    /// The retained `NSStatusItem` this handle owns, if any (macOS production
    /// path). Crate-internal accessor used by
    /// [`crate::macos::tray::MacosTrayService`]'s `update` (re-apply the
    /// icon/tooltip/menu setters onto the live item) and `remove`
    /// (`NSStatusBar::removeStatusItem:` then drop the retain).
    #[cfg(target_os = "macos")]
    pub(crate) fn macos_item(&self) -> Option<&objc2::rc::Retained<objc2_app_kit::NSStatusItem>> {
        self.item.as_ref()
    }

    /// Remove the host entry, once: the one removal path behind both
    /// [`TrayService::remove`] and dropping the handle. Records
    /// [`TrayOp::Remove`] on a mock handle; removes the status item on macOS
    /// (main thread), the notification-area icon on Windows, and the
    /// StatusNotifierItem on Linux. Every later call finds nothing to remove.
    fn remove_entry(&mut self) {
        if let Some(ops) = self.backend_ops.take() {
            ops.lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(TrayOp::Remove);
        }
        #[cfg(target_os = "macos")]
        if let Some(item) = self.item.take() {
            crate::macos::tray::remove_status_item(item);
        }
        #[cfg(windows)]
        if let Some(tray) = self.windows.take() {
            tray.remove();
        }
        #[cfg(target_os = "linux")]
        drop(self.linux.take());
    }
}

/// Dropping the handle removes its tray entry (the `#[must_use]` promise),
/// through the same path as [`TrayService::remove`].
impl Drop for TrayHandle {
    fn drop(&mut self) {
        self.remove_entry();
    }
}

// ─────────────────────────────────────────────────────────────────────
// MockTrayService + MockTrayBackend + MockTrayHandle (__test-support gated)
// ─────────────────────────────────────────────────────────────────────

/// Test-driven mock for the [`TrayService`] trait.
///
/// Backed by an inner `Signal<Option<TrayClick>>` seeded to `None` +
/// a shared `MockTrayBackend` op-log (`Arc<Mutex<Vec<TrayOp>>>`):
///
/// - [`install`](TrayService::install) records [`TrayOp::Install`] + returns a
///   [`TrayHandle`] whose [`click_signal`](TrayHandle::click_signal) IS the mock's
///   inner click signal AND whose post-install setters record into the SHARED
///   op-log;
/// - [`update`](TrayService::update) / [`remove`](TrayService::remove) record
///   [`TrayOp::Update`] / [`TrayOp::Remove`];
/// - [`trigger`](Self::trigger) calls `Signal::set(Some(click))` on the inner
///   signal — subscribers re-fire on the next `SignalRuntime::flush()` (the
///   write-now / observe-next-frame contract, `power.rs:168` / `locale.rs:135`);
/// - [`handle`](Self::handle) hands back a [`MockTrayHandle`] sharing the same
///   op-log so the op-sequence witness can read [`MockTrayHandle::ops`].
///
/// # Test-support visibility gate
///
/// Gated `#[cfg(any(test, feature = "__test-support"))]` per Q18, mirroring
/// [`MockPowerService`](crate::MockPowerService) / `MockLocaleSource` /
/// `MockSingleInstanceService`. The mock is not part of the stable
/// user-facing surface.
#[cfg(any(test, feature = "__test-support"))]
pub struct MockTrayService {
    /// Backing click signal seeded to `None`. `trigger` writes THIS signal and
    /// every [`TrayHandle`] returned from [`install`](TrayService::install)
    /// carries THIS signal, so the mock→signal seam observes the write inside a
    /// subscribed effect.
    click: Signal<Option<TrayClick>>,
    /// The shared recording backend op-log. `install` / `update` / `remove` and
    /// the post-install setters all push into this `Arc<Mutex<Vec>>`; a
    /// [`MockTrayHandle`] cloned from [`Self::handle`] reads it (the op-sequence
    /// observable, mirroring `MockStatusItemBackend` sharing one `Arc`).
    ops: Arc<Mutex<Vec<TrayOp>>>,
}

#[cfg(any(test, feature = "__test-support"))]
impl MockTrayService {
    /// Constructs a new mock with the click signal seeded to `None` (no click
    /// yet) and an empty op-log.
    ///
    /// The inner `Signal<Option<TrayClick>>` is allocated via `Signal::new`,
    /// which auto-resolves to the currently-active `SignalScope` (or the
    /// per-thread default scope when none is active).
    pub fn new() -> Self {
        Self {
            click: Signal::new(None),
            // `TrayOp` is `!Send` (it carries `TrayConfig` → `MenuDef`'s
            // `Rc<dyn Fn>` callbacks), so the `Arc<Mutex<…>>` is not itself
            // `Send`+`Sync` (clippy 1.96 arc_with_non_send_sync). The `Arc` is
            // intentional: it mirrors the production handle's shared-ownership
            // shape so the mock is a faithful stand-in; these tray operations
            // never cross threads, so the missing `Send`+`Sync` is benign here
            // (verbatim the `MockStatusItemHandle::new` rationale, `mock.rs:101`).
            #[allow(clippy::arc_with_non_send_sync)]
            ops: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// Drives ONE tray click/scroll interaction. Calls `Signal::set(Some(click))`
    /// on the inner signal — subscribers re-fire on the next
    /// `SignalRuntime::flush()` per the write-now / observe-next-frame contract.
    /// The click is written **verbatim** (no coalescing), so a subscribed effect
    /// observes the EXACT [`TrayClick`] (button AND kind) — the band-aid-immune
    /// payload contract `seam_p5ps_tray_mock_click_signal_to_effect` pins.
    pub fn trigger(&self, click: TrayClick) {
        self.click.set(Some(click));
    }

    /// A [`MockTrayHandle`] sharing this mock's op-log, for the op-sequence
    /// witness to read [`MockTrayHandle::ops`].
    pub fn handle(&self) -> MockTrayHandle {
        MockTrayHandle {
            ops: Arc::clone(&self.ops),
        }
    }

    /// Record an op into the shared op-log.
    fn record(&self, op: TrayOp) {
        self.ops.lock().unwrap_or_else(|p| p.into_inner()).push(op);
    }
}

#[cfg(any(test, feature = "__test-support"))]
impl Default for MockTrayService {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(any(test, feature = "__test-support"))]
impl crate::service_sealed::Sealed for MockTrayService {}
#[cfg(any(test, feature = "__test-support"))]
impl TrayService for MockTrayService {
    fn install(&self, config: TrayConfig) -> Result<TrayHandle, PlatformError> {
        // Record the genuine production-path side effect (mirrors
        // `MockStatusItemBackend::install`, `mock.rs:49`). A no-op install that
        // skips this leaves the op-log short — the no-op-install trap the
        // op-sequence witness catches.
        let menu = config.menu.clone();
        self.record(TrayOp::Install(config));
        // The handle's click signal IS the mock's inner signal (so `trigger`
        // → `click_signal()` round-trips); the handle's op-log IS the mock's
        // shared op-log (so the post-install setters record where `ops()`
        // reads). The macOS retain field is `None` (the mock holds no
        // `NSStatusItem`).
        let handle =
            TrayHandle::from_signal_and_ops(self.click.clone(), Some(Arc::clone(&self.ops)));
        // Card `w5-164` — the installed menu follows its live state.
        handle.follow_menu(menu.as_ref());
        Ok(handle)
    }

    fn update(&self, handle: &TrayHandle, config: TrayConfig) -> Result<(), PlatformError> {
        // Card `w5-164` — the updated menu (or none) is the one followed.
        handle.follow_menu(config.menu.as_ref());
        self.record(TrayOp::Update(config));
        Ok(())
    }

    fn remove(&self, handle: TrayHandle) {
        // Dropping the handle records the one `TrayOp::Remove`.
        drop(handle);
    }

    fn backend_kind(&self) -> ServiceBackendKind {
        ServiceBackendKind::Noop
    }
}

/// Handle exposing a [`MockTrayService`]'s recorded operation log to the test
/// body (`__test-support` only).
///
/// Cloned from [`MockTrayService::handle`]; shares the same `Arc<Mutex<Vec<TrayOp>>>`
/// so reads see every write the service made.
#[cfg(any(test, feature = "__test-support"))]
#[derive(Clone)]
pub struct MockTrayHandle {
    ops: Arc<Mutex<Vec<TrayOp>>>,
}

#[cfg(any(test, feature = "__test-support"))]
impl MockTrayHandle {
    /// Read the recorded operation log as a snapshot — the band-aid-immune
    /// op-sequence observable.
    pub fn ops(&self) -> Vec<TrayOp> {
        self.ops.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }
}

// ─────────────────────────────────────────────────────────────────────
// NoopTrayService (fallback for a target without a native backend)
// ─────────────────────────────────────────────────────────────────────

/// No-op [`TrayService`]: the fallback for a target without a native tray
/// backend.
///
/// [`install`](TrayService::install)
/// returns `Err(PlatformError::Unsupported { capability: "tray", backend: "noop"
/// })` — **NOT `Ok`**: an app that believes it installed a tray entry when it did
/// not would fail silently. The click signal is pinned to `None`.
///
/// macOS, Windows and Linux each have a native service behind
/// [`crate::PlatformTrayService`]; this type backs it only on a target
/// without one.
pub struct NoopTrayService {
    /// Pinned-to-`None` click signal. Initialized once at construction; never
    /// written. `install` returns `Unsupported`, so no handle is ever issued
    /// in practice; the signal exists so the type is well-formed.
    click: Signal<Option<TrayClick>>,
}

impl NoopTrayService {
    /// Construct a new no-op service. Initializes the inner click signal to
    /// `None` under the currently-active `SignalScope`.
    pub fn new() -> Self {
        Self {
            click: Signal::new(None),
        }
    }
}

impl Default for NoopTrayService {
    fn default() -> Self {
        Self::new()
    }
}

impl crate::service_sealed::Sealed for NoopTrayService {}
impl TrayService for NoopTrayService {
    fn install(&self, _config: TrayConfig) -> Result<TrayHandle, PlatformError> {
        // No tray support on non-macOS v0.1: return `Unsupported` rather than
        // pretending the install succeeded (no silent failure, D4/D5). The
        // `click` field is unused on this path but keeps the type well-formed
        // (the signal is pinned to `None`).
        let _ = self.click;
        Err(PlatformError::Unsupported {
            capability: "tray",
            backend: "noop",
        })
    }

    fn update(&self, _handle: &TrayHandle, _config: TrayConfig) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported {
            capability: "tray",
            backend: "noop",
        })
    }

    fn remove(&self, _handle: TrayHandle) {
        // No-op: the noop never issued a real handle.
    }

    fn backend_kind(&self) -> ServiceBackendKind {
        ServiceBackendKind::Noop
    }
}

// w3-17 retirement (2026-09-23): u1_native_apply_tests was ignored and
// returned without assertions off the AppKit main thread. Its missing operator
// harness is not claimed as CI coverage; mock/apply and typed-error tests remain.
