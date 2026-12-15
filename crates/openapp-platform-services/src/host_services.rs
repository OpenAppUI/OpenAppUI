//! The host's production services, one newtype each, the same on every host.
//!
//! Each `Platform*` type here is a newtype over a private, cfg-selected
//! backend. Its constructor has ONE signature on every host:
//!
//! | service | constructor | `None` means |
//! |---|---|---|
//! | url, filesystem, mime, tray, print, volume_info, single_instance | `new() -> Self` | — (infallible, `Default`) |
//! | power, locale, notification | `new() -> Option<Self>` | the backend could not register: off the AppKit main thread (macOS), no logind on the system bus (Linux power); the Windows constructors always return `Some` |
//!
//! The notification constructor is crate-private (the OS allows one
//! notification delegate per process): an app reaches the one installed
//! service through `WidgetApp::notifications()`.
//!
//! A host without a native backend wraps the always-present `Noop*` service;
//! [`is_available`](PlatformPrintService::is_available) says so (`false`), so
//! an app asks the type, never a `cfg`. The trait impls delegate one-to-one,
//! so `backend_kind()` still names the real backend
//! ([`ServiceBackendKind::MacosUrl`], [`ServiceBackendKind::Noop`], …).
//!
//! The concrete `Macos*` / `Windows*` / `Linux*` types stay `pub` inside this
//! crate's host modules (`macos`, `windows`, `linux`: crate-path only, like
//! `openapp_platform`'s) for the integration tests that drive them directly;
//! they are not umbrella surface.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use openapp_geo::Locale;
use openapp_platform::{PlatformError, WindowId};
use openapp_signals::{Event, ReadSignal, Signal};

use crate::filesystem::{FileSystemService, FsEntry, FsWatch};
use crate::locale::LocaleSource;
use crate::mime::{MimeService, MimeType};
use crate::notification::{
    Notification, NotificationActionEvent, NotificationId, NotificationService, PermissionState,
};
use crate::power::{PowerService, PowerState};
use crate::print::{PrintOutcome, PrintService};
use crate::single_instance::{InstanceLock, SingleInstanceService};
use crate::tray::{ServiceBackendKind, TrayConfig, TrayHandle, TrayService};
use crate::url::UrlService;
use crate::volume_info::{VolumeInfo, VolumeInfoService};
use crate::Url;

// ── The private per-host backend selection ─────────────────────────────────
//
// One block per host. Each names the ten backends and the three fallible
// constructors; a host without a backend for a service names its `Noop*`.

#[cfg(target_os = "macos")]
mod backend {
    use crate::macos;
    pub(super) type Power = macos::power::MacosPowerService;
    pub(super) type Locale = macos::locale::MacosLocaleSource;
    pub(super) type Mime = macos::mime::MacosMimeService;
    pub(super) type Notification = macos::notification::MacosNotificationService;
    pub(super) type Url = macos::url::MacosUrlService;
    pub(super) type Print = macos::print::MacosPrintService;
    pub(super) type SingleInstance = macos::single_instance::MacosSingleInstanceService;
    pub(super) const SINGLE_INSTANCE_AVAILABLE: bool = true;
    pub(super) type FileSystem = macos::filesystem::MacosFileSystemService;
    pub(super) type VolumeInfo = macos::volume_info::MacosVolumeInfoService;
    pub(super) type Tray = macos::tray::MacosTrayService;
    pub(super) const LOCALE_AVAILABLE: bool = true;
    pub(super) const MIME_AVAILABLE: bool = true;
    pub(super) fn power() -> Option<Power> {
        Power::new()
    }
    pub(super) fn locale() -> Option<Locale> {
        Locale::new()
    }
    pub(super) fn notification() -> Option<Notification> {
        Notification::new()
    }
}

#[cfg(windows)]
mod backend {
    use crate::windows;
    pub(super) type Power = windows::power::WindowsPowerService;
    pub(super) type Locale = windows::locale::WindowsLocaleSource;
    pub(super) type Mime = windows::mime::WindowsMimeService;
    pub(super) type Notification = windows::notification::WindowsNotificationService;
    pub(super) type Url = windows::url::WindowsUrlService;
    pub(super) type Print = windows::print::WindowsPrintService;
    pub(super) type SingleInstance = windows::single_instance::WindowsSingleInstanceService;
    pub(super) const SINGLE_INSTANCE_AVAILABLE: bool = true;
    pub(super) type FileSystem = windows::filesystem::WindowsFileSystemService;
    pub(super) type VolumeInfo = crate::volume_info::NoopVolumeInfoService;
    pub(super) type Tray = windows::tray::WindowsTrayService;
    pub(super) const LOCALE_AVAILABLE: bool = true;
    pub(super) const MIME_AVAILABLE: bool = true;
    pub(super) fn power() -> Option<Power> {
        Power::new()
    }
    pub(super) fn locale() -> Option<Locale> {
        Locale::new()
    }
    pub(super) fn notification() -> Option<Notification> {
        Some(Notification::new())
    }
}

#[cfg(target_os = "linux")]
mod backend {
    use crate::linux;
    pub(super) type Power = linux::power::LinuxPowerService;
    pub(super) type Locale = linux::locale::LinuxLocaleSource;
    pub(super) type Mime = linux::mime::LinuxMimeService;
    pub(super) type Notification = linux::notification::LinuxNotificationService;
    pub(super) type Url = linux::url::LinuxUrlService;
    pub(super) type Print = linux::print::LinuxPrintService;
    pub(super) type SingleInstance = linux::single_instance::LinuxSingleInstanceService;
    pub(super) const SINGLE_INSTANCE_AVAILABLE: bool = true;
    pub(super) type FileSystem = linux::filesystem::LinuxFileSystemService;
    pub(super) type VolumeInfo = linux::volume_info::LinuxVolumeInfoService;
    pub(super) type Tray = linux::tray::LinuxTrayService;
    pub(super) const LOCALE_AVAILABLE: bool = true;
    pub(super) const MIME_AVAILABLE: bool = true;
    pub(super) fn power() -> Option<Power> {
        Power::new()
    }
    pub(super) fn locale() -> Option<Locale> {
        Some(Locale::new())
    }
    pub(super) fn notification() -> Option<Notification> {
        Some(Notification::new())
    }
}

#[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
mod backend {
    pub(super) type Power = crate::power::NoopPowerService;
    pub(super) type Locale = crate::locale::NoopLocaleSource;
    pub(super) type Mime = crate::mime::NoopMimeService;
    pub(super) type Notification = crate::notification::NoopNotificationService;
    pub(super) type Url = crate::url::NoopUrlService;
    pub(super) type Print = crate::print::NoopPrintService;
    pub(super) type SingleInstance = crate::single_instance::NoopSingleInstanceService;
    pub(super) const SINGLE_INSTANCE_AVAILABLE: bool = false;
    pub(super) type FileSystem = crate::filesystem::NoopFileSystemService;
    pub(super) type VolumeInfo = crate::volume_info::NoopVolumeInfoService;
    pub(super) type Tray = crate::tray::NoopTrayService;
    pub(super) const LOCALE_AVAILABLE: bool = false;
    pub(super) const MIME_AVAILABLE: bool = false;
    pub(super) fn power() -> Option<Power> {
        Some(Power::new())
    }
    pub(super) fn locale() -> Option<Locale> {
        Some(Locale::new())
    }
    pub(super) fn notification() -> Option<Notification> {
        Some(Notification::new())
    }
}

/// A `Noop*` backend reports [`ServiceBackendKind::Noop`].
fn kind_is_native(kind: ServiceBackendKind) -> bool {
    kind != ServiceBackendKind::Noop
}

// ── Power ───────────────────────────────────────────────────────────────────

/// The host's production [`PowerService`] (sleep / wake), the same type on
/// every host. `new()` is `None` when the backend cannot register — off the
/// AppKit main thread on macOS, without logind on Linux. A host without a
/// native backend wraps [`NoopPowerService`](crate::NoopPowerService) and
/// reports `is_available() == false`.
///
/// A clone is another handle to the SAME registered backend (one set of OS
/// observers): the app holds the one its `WidgetApp` installed.
#[derive(Clone)]
pub struct PlatformPowerService {
    inner: Rc<backend::Power>,
}

impl PlatformPowerService {
    /// Construct the host backend; `None` when it cannot register (see the type docs).
    pub fn new() -> Option<Self> {
        backend::power().map(|inner| Self {
            inner: Rc::new(inner),
        })
    }

    /// Whether this host has a native power backend (`false`: the no-op fallback).
    pub fn is_available(&self) -> bool {
        kind_is_native(self.backend_kind())
    }
}

impl crate::service_sealed::Sealed for PlatformPowerService {}
impl PowerService for PlatformPowerService {
    fn state_signal(&self) -> ReadSignal<PowerState> {
        self.inner.state_signal()
    }

    fn backend_kind(&self) -> ServiceBackendKind {
        self.inner.backend_kind()
    }
}

// ── Locale ──────────────────────────────────────────────────────────────────

/// The host's production [`LocaleSource`] (the OS preference list), the same
/// type on every host. `new()` is `None` when the backend cannot register
/// (off the AppKit main thread on macOS). A host without a native backend
/// wraps [`NoopLocaleSource`](crate::NoopLocaleSource) (pinned to `en-US`)
/// and reports `is_available() == false`.
pub struct PlatformLocaleSource {
    inner: backend::Locale,
}

impl PlatformLocaleSource {
    /// Construct the host backend; `None` when it cannot register (see the type docs).
    pub fn new() -> Option<Self> {
        backend::locale().map(|inner| Self { inner })
    }

    /// Whether this host has a native locale backend (`false`: the no-op fallback).
    pub fn is_available(&self) -> bool {
        backend::LOCALE_AVAILABLE
    }
}

impl LocaleSource for PlatformLocaleSource {
    fn locales_signal(&self) -> Signal<Vec<Locale>> {
        self.inner.locales_signal()
    }

    fn region_signal(&self) -> Signal<Option<String>> {
        self.inner.region_signal()
    }
}

// ── Mime ────────────────────────────────────────────────────────────────────

/// The host's production [`MimeService`], the same type on every host. A host
/// without a native backend wraps [`NoopMimeService`](crate::NoopMimeService)
/// (`None` for every query) and reports `is_available() == false`.
pub struct PlatformMimeService {
    inner: backend::Mime,
}

impl PlatformMimeService {
    /// Construct the host backend.
    pub fn new() -> Self {
        Self {
            inner: backend::Mime::new(),
        }
    }

    /// Whether this host has a native MIME backend (`false`: the no-op fallback).
    pub fn is_available(&self) -> bool {
        backend::MIME_AVAILABLE
    }
}

impl Default for PlatformMimeService {
    fn default() -> Self {
        Self::new()
    }
}

impl crate::service_sealed::Sealed for PlatformMimeService {}
impl MimeService for PlatformMimeService {
    fn from_extension(&self, ext: &str) -> Option<MimeType> {
        self.inner.from_extension(ext)
    }

    fn from_path(&self, path: &Path) -> Option<MimeType> {
        self.inner.from_path(path)
    }

    fn default_app_for(&self, mime: &MimeType) -> Option<PathBuf> {
        self.inner.default_app_for(mime)
    }
}

// ── Notification ────────────────────────────────────────────────────────────

/// The host's production [`NotificationService`], the same type on every
/// host. A host without a native backend wraps
/// [`NoopNotificationService`](crate::NoopNotificationService) (`post`
/// returns `Unsupported`) and reports `is_available() == false`.
///
/// A clone is another handle to the SAME registered backend: the OS allows one
/// notification delegate per process, so there is no public constructor; the
/// app posts through the one its `WidgetApp` installed
/// (`WidgetApp::notifications()`). That door answers `None` when the backend
/// could not register (off the AppKit main thread on macOS).
#[derive(Clone)]
pub struct PlatformNotificationService {
    inner: Rc<backend::Notification>,
}

impl PlatformNotificationService {
    /// Construct the host backend; `None` when it cannot register (see the
    /// type docs). The platform defaults build the process's one service.
    pub(crate) fn new() -> Option<Self> {
        backend::notification().map(|inner| Self {
            inner: Rc::new(inner),
        })
    }

    /// Test-support door onto the host backend constructor.
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn new_for_test_support() -> Option<Self> {
        Self::new()
    }

    /// Whether this host has a native notification backend (`false`: the no-op fallback).
    pub fn is_available(&self) -> bool {
        kind_is_native(self.backend_kind())
    }
}

impl crate::service_sealed::Sealed for PlatformNotificationService {}
impl NotificationService for PlatformNotificationService {
    fn post(&self, notification: Notification) -> Result<NotificationId, PlatformError> {
        self.inner.post(notification)
    }

    fn cancel(&self, id: NotificationId) {
        self.inner.cancel(id)
    }

    fn request_permission(&self) -> impl Future<Output = PermissionState> {
        self.inner.request_permission()
    }

    fn action_signal(&self) -> ReadSignal<Option<NotificationActionEvent>> {
        self.inner.action_signal()
    }

    fn backend_kind(&self) -> ServiceBackendKind {
        self.inner.backend_kind()
    }
}

// ── Url ─────────────────────────────────────────────────────────────────────

/// The host's production [`UrlService`] (open, scheme registration, inbound
/// deep links), the same type on every host. A host without a native backend
/// wraps [`NoopUrlService`](crate::NoopUrlService) (`open` / `register_scheme`
/// return `Unsupported`) and reports `is_available() == false`.
pub struct PlatformUrlService {
    inner: backend::Url,
}

impl PlatformUrlService {
    /// Construct the host backend.
    pub fn new() -> Self {
        Self {
            inner: backend::Url::new(),
        }
    }

    /// Whether this host has a native URL backend (`false`: the no-op fallback).
    pub fn is_available(&self) -> bool {
        kind_is_native(self.backend_kind())
    }
}

impl Default for PlatformUrlService {
    fn default() -> Self {
        Self::new()
    }
}

impl crate::service_sealed::Sealed for PlatformUrlService {}
impl UrlService for PlatformUrlService {
    fn open(&self, url: &Url) -> Result<(), PlatformError> {
        self.inner.open(url)
    }

    fn register_scheme(&self, scheme: &str) -> Result<(), PlatformError> {
        self.inner.register_scheme(scheme)
    }

    fn backend_kind(&self) -> ServiceBackendKind {
        self.inner.backend_kind()
    }
}

// ── Print ───────────────────────────────────────────────────────────────────

/// The host's production [`PrintService`], the same type on every host. A
/// host without a native backend wraps
/// [`NoopPrintService`](crate::NoopPrintService) (`print_pdf` reports
/// `Failed(Unsupported)`) and reports `is_available() == false`.
pub struct PlatformPrintService {
    inner: backend::Print,
}

impl PlatformPrintService {
    /// Construct the host backend.
    pub fn new() -> Self {
        Self {
            inner: backend::Print::new(),
        }
    }

    /// Whether this host has a native print backend (`false`: the no-op fallback).
    ///
    /// This names the backend and does not probe the session. On Linux a job
    /// can still end `Failed(`[`PrintFailure::Unsupported`](crate::PrintFailure::Unsupported)`)`
    /// when it runs: inside a Flatpak or Snap sandbox without a print portal,
    /// or outside one with neither a portal nor the CUPS `lp` command.
    pub fn is_available(&self) -> bool {
        kind_is_native(self.backend_kind())
    }
}

impl Default for PlatformPrintService {
    fn default() -> Self {
        Self::new()
    }
}

impl crate::service_sealed::Sealed for PlatformPrintService {}
impl PrintService for PlatformPrintService {
    fn print_pdf(&self, pdf: &[u8], window: Option<WindowId>) -> ReadSignal<PrintOutcome> {
        self.inner.print_pdf(pdf, window)
    }

    fn backend_kind(&self) -> ServiceBackendKind {
        self.inner.backend_kind()
    }
}

// ── SingleInstance ──────────────────────────────────────────────────────────

/// The host's production [`SingleInstanceService`], the same type on every
/// host. `new()` constructs on any thread. A host without a native backend
/// wraps
/// [`NoopSingleInstanceService`](crate::NoopSingleInstanceService)
/// (`try_acquire` returns `None`) and reports `is_available() == false`.
pub struct PlatformSingleInstanceService {
    inner: backend::SingleInstance,
}

impl PlatformSingleInstanceService {
    /// Construct the host backend, on any thread.
    pub fn new() -> Self {
        Self {
            inner: backend::SingleInstance::new(),
        }
    }

    /// Whether this host has a native single-instance backend (`false`: the no-op fallback).
    pub fn is_available(&self) -> bool {
        backend::SINGLE_INSTANCE_AVAILABLE
    }
}

impl Default for PlatformSingleInstanceService {
    fn default() -> Self {
        Self::new()
    }
}

impl crate::service_sealed::Sealed for PlatformSingleInstanceService {}
impl SingleInstanceService for PlatformSingleInstanceService {
    fn try_acquire(&self, app_id: &str) -> Option<InstanceLock> {
        self.inner.try_acquire(app_id)
    }

    fn forward_args_to_primary(&self, args: &[String]) -> Result<(), PlatformError> {
        self.inner.forward_args_to_primary(args)
    }

    fn secondary_launches(&self) -> Event<Vec<String>> {
        self.inner.secondary_launches()
    }
}

// ── FileSystem ──────────────────────────────────────────────────────────────

/// The host's production [`FileSystemService`], the same type on every host.
/// `read_dir` / `read_file` / `write_file` are real `std::fs` on every
/// backend; a host without a native backend wraps
/// [`NoopFileSystemService`](crate::NoopFileSystemService) (trash / reveal
/// return `Unsupported`) and reports `is_available() == false`.
pub struct PlatformFileSystemService {
    inner: backend::FileSystem,
}

impl PlatformFileSystemService {
    /// Construct the host backend.
    pub fn new() -> Self {
        Self {
            inner: backend::FileSystem::new(),
        }
    }

    /// Whether this host has a native file-system backend (`false`: the no-op fallback).
    pub fn is_available(&self) -> bool {
        kind_is_native(self.backend_kind())
    }
}

impl Default for PlatformFileSystemService {
    fn default() -> Self {
        Self::new()
    }
}

impl crate::service_sealed::Sealed for PlatformFileSystemService {}
impl FileSystemService for PlatformFileSystemService {
    fn watch(&self, path: &Path, recursive: bool) -> Result<FsWatch, PlatformError> {
        self.inner.watch(path, recursive)
    }

    fn read_dir(&self, path: &Path) -> Result<Vec<FsEntry>, PlatformError> {
        self.inner.read_dir(path)
    }

    fn read_file(&self, path: &Path) -> Result<Vec<u8>, PlatformError> {
        self.inner.read_file(path)
    }

    fn write_file(&self, path: &Path, bytes: &[u8]) -> Result<(), PlatformError> {
        self.inner.write_file(path, bytes)
    }

    fn move_to_trash(&self, path: &Path) -> Result<(), PlatformError> {
        self.inner.move_to_trash(path)
    }

    fn reveal_in_file_manager(&self, path: &Path) -> Result<(), PlatformError> {
        self.inner.reveal_in_file_manager(path)
    }

    fn backend_kind(&self) -> ServiceBackendKind {
        self.inner.backend_kind()
    }
}

// ── VolumeInfo ──────────────────────────────────────────────────────────────

/// The host's production [`VolumeInfoService`], the same type on every host.
/// A host without a native backend (Windows today) wraps
/// [`NoopVolumeInfoService`](crate::NoopVolumeInfoService) (`list_volumes`
/// returns `Err(Unsupported)`) and reports `is_available() == false`.
pub struct PlatformVolumeInfoService {
    inner: backend::VolumeInfo,
}

impl PlatformVolumeInfoService {
    /// Construct the host backend.
    pub fn new() -> Self {
        Self {
            inner: backend::VolumeInfo::new(),
        }
    }

    /// Whether this host has a native volume backend (`false`: the no-op fallback).
    pub fn is_available(&self) -> bool {
        kind_is_native(self.backend_kind())
    }
}

impl Default for PlatformVolumeInfoService {
    fn default() -> Self {
        Self::new()
    }
}

impl crate::service_sealed::Sealed for PlatformVolumeInfoService {}
impl VolumeInfoService for PlatformVolumeInfoService {
    fn list_volumes(&self) -> Result<Vec<VolumeInfo>, PlatformError> {
        self.inner.list_volumes()
    }

    fn backend_kind(&self) -> ServiceBackendKind {
        self.inner.backend_kind()
    }

    fn volume_for_path(&self, path: &Path) -> Result<Option<VolumeInfo>, PlatformError> {
        self.inner.volume_for_path(path)
    }
}

// ── Tray ────────────────────────────────────────────────────────────────────

/// The host's production [`TrayService`] — the one tray door on every host:
/// the macOS `NSStatusItem`, the Windows Shell
/// notification area and the Linux StatusNotifierItem sit behind this one
/// type. A host without a native backend wraps
/// [`NoopTrayService`](crate::NoopTrayService) (`install` returns
/// `Unsupported`) and reports `is_available() == false`.
pub struct PlatformTrayService {
    inner: backend::Tray,
}

impl PlatformTrayService {
    /// Construct the host backend. Installing needs the AppKit main thread on
    /// macOS; `install` reports that as a typed error.
    pub fn new() -> Self {
        Self {
            inner: backend::Tray::new(),
        }
    }

    /// Whether this host has a native tray backend (`false`: the no-op fallback).
    pub fn is_available(&self) -> bool {
        kind_is_native(self.backend_kind())
    }
}

impl Default for PlatformTrayService {
    fn default() -> Self {
        Self::new()
    }
}

impl crate::service_sealed::Sealed for PlatformTrayService {}
impl TrayService for PlatformTrayService {
    fn install(&self, config: TrayConfig) -> Result<TrayHandle, PlatformError> {
        self.inner.install(config)
    }

    fn update(&self, handle: &TrayHandle, config: TrayConfig) -> Result<(), PlatformError> {
        self.inner.update(handle, config)
    }

    fn remove(&self, handle: TrayHandle) {
        self.inner.remove(handle)
    }

    fn backend_kind(&self) -> ServiceBackendKind {
        self.inner.backend_kind()
    }
}
