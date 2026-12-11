//! Per-OS service layer above `openapp-platform`: power, locale, MIME,
//! notifications, URL opening and schemes, single instance, file system,
//! volume info, printing, the system tray, menus and commands, preferences
//! and spell-checking.
//!
//! Each service is a sealed trait with three kinds of implementation:
//!
//! - the host service, reached through one `Platform*` type per service
//!   (e.g. [`PlatformPowerService`], [`PlatformTrayService`]). Its
//!   constructor has the same signature on every host, and its
//!   `is_available()` says whether the running host has a native backend;
//! - a `Noop*` service, always exported, that a host without a native
//!   backend wraps (Windows volume info today);
//! - a `Mock*` service under the `__test-support` feature, which tests drive
//!   directly.
//!
//! Every service trait carries a [`ServiceBackendKind`] `backend_kind()`
//! discriminant naming the backend in use.
//!
//! Services that publish state do so through main-thread signals: the power
//! state, the OS locale list, a tray entry's clicks, notification actions and
//! file-watch events are each a `Signal` an app subscribes to. Off-thread
//! producers (the file watcher, the Windows spell-check worker) send over a
//! channel that a main-thread pump drains into the signal.
//!
//! ```ignore
//! use openapp_platform_services::{PlatformPowerService, PowerService};
//!
//! // `None` when the backend cannot register (off the macOS main thread,
//! // no logind on Linux).
//! if let Some(service) = PlatformPowerService::new() {
//!     let state = service.state_signal();
//! }
//! ```

#![deny(missing_docs)]
#![deny(unsafe_op_in_unsafe_fn)]
#![cfg_attr(docsrs, feature(doc_cfg))]

pub mod app_dir;

// CM-1 (native-context-menu campaign) — the process-global
// `ContextMenuPolicy` cell. DECOUPLED from `menu`'s menu-BAR policy;
// see the module rustdoc.
pub mod context_menu;

mod atomic_file;
pub mod filesystem;
/// Shared pure Windows HMENU planning.
pub mod hmenu_plan;
pub mod locale;
pub mod menu;

// w5-164 — the platform menus' words: one door (`menu_word`), the English
// fallback, and the installable catalog source.
pub mod menu_words;

// Card `w7-20` — the ONE native menu translation (pure; every OS). Private:
// only its test view is reachable, under `__test-support` (below).
mod menu_spec;

/// **Test support** — the native menu translation's pure test
/// view: what a row carries in each host, for the menu-bar / tray parity table.
#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
pub use menu_spec::{native_item_view_for_test, KeyMask, NativeItemView};

// `MemoEq` / `ReflexiveEq` declarations for this crate's public value types —
// what makes them usable as an `openapp_signals::derived` output. Impl-only
// module; nothing to re-export.
mod memo_eq_impls;

// API heat 3 lane T (policy P2): the host service traits are sealed; the
// framework provides the host, mock and no-op implementations.
mod service_sealed {
    /// The seal of the host service traits (`FileSystemService`,
    /// `MimeService`, `NotificationService`, `PowerService`, `PrintService`,
    /// `SingleInstanceService`, `TrayService`, `UrlService`, `VolumeInfoService`).
    pub trait Sealed {}
}
/// **Test support** — the door through which a test fake
/// implements a sealed host service trait. Workspace-only, outside semver.
#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
pub use service_sealed::Sealed as ServiceSealForTest;

// Menu buildout Tier 3a (2026-07-06) — the ARCH §11.3 ActionId action
// registry: define an action once, project it into menus (palette +
// global shortcuts follow in 3b/3c).
pub mod commands;

// Menu buildout Tier 1 (2026-07-06) — the batteries-included standard
// menu-bar builder over `MenuDef` + `MenuRole`.
pub mod mime;

pub mod notification;
pub mod power;
pub mod preferences;
#[cfg(any(windows, test, feature = "__test-support"))]
mod windows_toast_policy;

// G109 — the print seam: `PrintService::print_pdf(&[u8], Option<WindowId>) ->
// Signal<PrintOutcome>`. Hands an already-rendered PDF to the OS print pipeline
// (macOS `NSPrintOperation`) and reports the outcome reactively. Structural twin
// of `url` (per-job `Signal<PrintOutcome>` completion slot).
pub mod print;

pub mod single_instance;
pub mod standard_menus;
pub mod tray;
/// Pure Windows legacy/version-4 tray callback classification.
pub mod tray_decode;
pub mod url;

// Volume-info service (card C4) — the mounted-volume enumeration + per-volume
// capacities + purgeable estimate. Structural twin of `filesystem` (synchronous
// query, no `Signal<T>`); the macOS backend is `macos::volume_info`.
pub mod volume_info;

// The host backend modules are workspace plumbing (the widget runtime and the
// per-host tests reach into them); apps use the `Platform*Service` facades, so
// the host types stay off the public index.
#[doc(hidden)]
#[cfg(target_os = "macos")]
pub mod macos;

// Windows-port Wave 2 (svc-01): the Windows service backends. Empty skeleton
// until the per-service cards land; `install_platform_defaults` (svc-05)
// is the single registration seam.
#[doc(hidden)]
#[cfg(windows)]
pub mod windows;

// Linux service installation and native backends.
#[doc(hidden)]
#[cfg(target_os = "linux")]
pub mod linux;

/// Portable bounded argv/activation-token single-instance wire format.
pub mod single_instance_codec;

/// The UID-authenticated Unix-socket single-instance transport the macOS and
/// Linux services share.
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod unix_socket;

// The host-neutral main-thread proof every `new_on_main_thread` constructor
// takes.
mod main_thread;

pub use main_thread::MainThread;

// Windows-port Wave 2 (svc-05): the cross-platform bundle + installer the
// umbrella `WidgetApp` calls at construction (owner ruling R9).
pub mod platform_defaults;

#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub use platform_defaults::platform_defaults_install_count_for_test;
pub use platform_defaults::{install_platform_defaults, PlatformServices};

// Phase 6.1 App Primitives (card p61-06, DECISIONS §D-C3) — the zero-new-dependency
// app-directory helpers (generalizing the lockfile hand-roll; macOS arm now,
// cfg-shaped for Windows/Linux later), re-exported at the crate root mirroring the
// `pub use power::{..}` / `pub use filesystem::{..}` precedent below.
pub use app_dir::{
    app_cache_dir, app_config_dir, app_data_dir, compose_app_dir, AppDirKind, OsFlavor,
};

// Phase 6.1 App Primitives (card p61-07, DECISIONS §D-B2) — the first-party
// preferences / key-value store (serde-free length-prefixed byte-map persisted
// under `app_data_dir(app_id)`, atomic-flush via the C3 `write_file`; optional
// typed `get::<T>`/`set::<T>` behind the OFF-by-default `serde` feature),
// re-exported at the crate root mirroring the `pub use power::{..}` /
// `pub use crate::url::{..}` precedent.
pub use preferences::{Preferences, PreferencesError};

pub use power::{NoopPowerService, PowerService, PowerState};

#[cfg(any(test, feature = "__test-support"))]
pub use power::MockPowerService;

// Phase 5.0-i18n C7 (card p5i18n-12) — OS-locale source surface. The
// `LocaleSource` trait + `NoopLocaleSource` non-macOS fallback are always
// exported; `MockLocaleSource` is __test-support gated like `MockPowerService`.
pub use locale::{parse_preferred_tags, LocaleSource, NoopLocaleSource};

#[cfg(any(test, feature = "__test-support"))]
pub use locale::MockLocaleSource;

// Phase 5.0-platform-services (card p5ps-01) — Mime cross-platform surface. The
// `MimeService` trait + the `MimeType` newtype + the `NoopMimeService` non-macOS
// fallback are always exported; `MockMimeService` is __test-support gated like
// `MockPowerService` / `MockLocaleSource`. Mime is the ONLY non-reactive service
// of the six (no `Signal<T>` stream — DECISIONS.md D2 has no Mime entry); the
// mock holds a backend lookup table + a query-spy, not a `Signal` + `trigger`.
// The `PlatformMimeService` alias resolves to the macOS
// `UTType::typeWithFilenameExtension` / `preferredMIMEType` impl
// (`macos::mime::MacosMimeService`) on macOS and to `NoopMimeService` elsewhere.
// `default_app_for` lands its trait method here (Noop → `None`; Mock → table);
// the macOS resolution ships via `macos::mime`'s `default_app_via_synth_url`
// (`NSWorkspace::URLForApplicationToOpenURL:` against a synthesized probe file).
pub use mime::{
    static_extension_for_mime, static_mime_for_extension, MimeService, MimeType, NoopMimeService,
};

#[cfg(any(test, feature = "__test-support"))]
pub use mime::MockMimeService;

// Phase 5.0-platform-services (card p5ps-03) — Notification cross-platform
// surface. The `NotificationService` trait + rich `#[non_exhaustive]` structs +
// the `NoopNotificationService` non-macOS fallback are always exported.
// `MockNotificationService` (card p5ps-04 — the post/cancel `Vec` spies + the
// `Signal<Option<NotificationActionEvent>>` + `trigger_action`) is __test-support
// gated like `MockPowerService` / `MockLocaleSource`.
pub use notification::{
    NoopNotificationService, Notification, NotificationAction, NotificationActionEvent,
    NotificationIcon, NotificationId, NotificationParseError, NotificationService,
    NotificationSound, PermissionState,
};

#[cfg(any(test, feature = "__test-support"))]
pub use notification::MockNotificationService;

// Phase 5.0-platform-services (card p5ps-11) — Url & deep-link cross-platform
// surface. The `UrlService` trait + the `NoopUrlService` non-macOS fallback are
// always exported; `MockUrlService` is __test-support gated like `MockPowerService`
// / `MockLocaleSource`. The `url::Url` type is re-exported at the crate root via
// the leading-`::` extern-crate path so callers/witnesses name
// `openapp_platform_services::Url` without the in-crate `pub mod url` shadowing
// the external `url` crate. The macOS real impl (`macos::url::MacosUrlService`)
// + its `open` / `register_scheme` / inbound-route wiring land across cards
// p5ps-12/13/14; this card is pure-Rust, no macOS, no objc2.
pub use crate::url::{scheme_registry_entries, NoopUrlService, RegistryEntry, UrlService};

pub use ::url::Url;

#[cfg(any(test, feature = "__test-support"))]
pub use crate::url::MockUrlService;

// G109 — the print seam. The trait + outcome vocabulary + always-exported
// `NoopPrintService` fallback land at the crate root; the macOS real impl
// (`macos::print::MacosPrintService`) is reached via the `PlatformPrintService`
// alias below. The __test-support `MockPrintService` stays gated (dev-deps may
// name the crate with `__test-support`).
pub use crate::print::{NoopPrintService, PrintFailure, PrintOutcome, PrintService};

#[cfg(any(test, feature = "__test-support"))]
pub use crate::print::MockPrintService;

// Phase 5.0-platform-services (card p5ps-17) — SingleInstance cross-platform
// surface. The `SingleInstanceService` trait + the `InstanceLock` RAII guard +
// the `AlreadyRunning` `#[non_exhaustive]` carrier + the `NoopSingleInstanceService`
// non-macOS fallback are always exported; `MockSingleInstanceService` is
// __test-support gated like `MockPowerService` / `MockLocaleSource` / `MockUrlService`.
// The macOS real impl (`macos::single_instance::MacosSingleInstanceService`)
// takes the std-flock lock and forwards argv over the UID-authenticated Unix
// socket it shares with Linux (`unix_socket`).
pub use single_instance::{
    fallback_instance_lock_dir, try_acquire_instance_lock, AlreadyRunning, InstanceLock,
    NoopSingleInstanceService, SingleInstanceService,
};

#[cfg(any(test, feature = "__test-support"))]
pub use single_instance::MockSingleInstanceService;

/// **Test support** — serve one accepted single-instance connection the way
/// the primary's listener serves it, with the peer's effective uid supplied by
/// the caller (`None`: the uid could not be read). Returns the delivered argv,
/// or why the connection was refused or its frame rejected.
#[doc(hidden)]
#[cfg(all(
    any(target_os = "macos", target_os = "linux"),
    any(test, feature = "__test-support")
))]
pub fn serve_single_instance_connection_for_test(
    stream: &mut std::os::unix::net::UnixStream,
    peer_uid: Option<u32>,
) -> Result<Vec<String>, String> {
    unix_socket::serve_for_test(stream, peer_uid)
}

// Phase 5.0-platform-services (card p5ps-08) — FileSystem cross-platform surface.
// The `FileSystemService` trait + the rich `#[non_exhaustive]` `FsEvent` enum +
// `FsEntry` directory-entry struct + the `FsWatch` RAII watch handle (inert in
// p5ps-08; the notify cross-thread bridge + Drop-stops RAII land p5ps-09) + the
// `NoopFileSystemService` non-macOS fallback are always exported;
// `MockFileSystemService` is __test-support gated like `MockPowerService` /
// `MockLocaleSource` / `MockUrlService` / `MockSingleInstanceService`. The macOS
// real impl (`macos::filesystem::MacosFileSystemService` — trash/reveal) lands
// with card p5ps-10, which re-points the `PlatformFileSystemService` macOS arm
// from the interim `NoopFileSystemService` to it; `read_dir` is real `std::fs`
// (cross-platform, CI) on every backend now.
pub use filesystem::{FileSystemService, FsEntry, FsEvent, FsWatch, NoopFileSystemService};

#[cfg(any(test, feature = "__test-support"))]
pub use filesystem::MockFileSystemService;

// Volume-info service (card C4) — the mounted-volume enumeration + per-volume
// capacity/purgeable surface. The `VolumeInfoService` trait + the `VolumeInfo`
// value + the `volume_containing` resolver + the always-exported
// `NoopVolumeInfoService` non-macOS fallback are always exported;
// `MockVolumeInfoService` is __test-support gated like `MockFileSystemService`.
// The `PlatformVolumeInfoService` alias resolves to
// `macos::volume_info::MacosVolumeInfoService` on macOS (NSFileManager +
// NSURL resource values) and to `NoopVolumeInfoService` elsewhere.
pub use volume_info::{volume_containing, NoopVolumeInfoService, VolumeInfo, VolumeInfoService};

/// Desktop integration metadata shared by packaging and scheme registration.
pub mod desktop_entry;

/// Shared menu mnemonic parsing.
pub mod mnemonic;

#[cfg(any(test, feature = "__test-support"))]
pub use volume_info::MockVolumeInfoService;

// Phase 5.0-platform-services (card p5ps-09) — the main-thread pump drain entry
// for the FileSystem `watch` cross-thread bridge. `FsWatch::events_signal()` is
// `Signal::set` by `pump_fs_watches()`, which `try_recv`-drains every live
// `FsWatch`'s worker→main `mpsc` channel on the main thread (the !Send notify
// worker cannot touch `Signal` directly — DECISIONS.md D2). v0.1 callers drive it
// explicitly. Windows-port Wave 3 (svc-08): the widget frame loop is the
// production caller (`about_to_wait`), and the fn exists in BOTH feature
// worlds (a `0` stub without `fs-watch`), so the re-export is unconditional.
pub use filesystem::pump_fs_watches;

// Phase 5.0-platform-services (card p5ps-20) — Tray cross-platform surface. The
// `TrayService` trait + the rich `#[non_exhaustive]` structs/enums + the
// `TrayIcon` (reuse of `status_item::TrayIcon` on macOS; structural twin off-macOS) +
// the `TrayHandle` (click `Signal<Option<TrayClick>>` accessor + post-install
// setters) + the `ServiceBackendKind` discriminant + the `NoopTrayService`
// non-macOS fallback are always exported; `MockTrayService` + `MockTrayHandle`
// are __test-support gated like `MockPowerService` / `MockSingleInstanceService`.
// The `PlatformTrayService` alias resolves to `macos::tray::MacosTrayService` on
// macOS (a §3.6-Option-A forward-ref skeleton on this card; install/update/remove
// land p5ps-21 + the live click producer p5ps-22) and to `NoopTrayService`
// elsewhere. This card is pure-Rust — no macOS objc2; NO `status_item/mod.rs`
// edit (the §11.3 guards STAY RED, D7).
pub use tray::{
    NoopTrayService, ServiceBackendKind, TrayButton, TrayClick, TrayClickKind, TrayConfig,
    TrayHandle, TrayIcon, TrayOp, TrayService,
};

#[cfg(any(test, feature = "__test-support"))]
pub use tray::{MockTrayHandle, MockTrayService};

// P4.8 main — menu-bar data types + dispatch surface (BINDING per
// `docs/build/phase4/p4-8-native-menu-and-context-menu.md` post-
// inventory-fold SPLIT 2026-05-16). The `MenuDef` data type + the
// `MenuBackend` trait + the `set_menu_bar` dispatcher all live in
// the `menu` module (declared `pub mod menu` above at line 41); this
// `pub use` block brings the user-facing names to the crate root.
pub use crate::commands::{
    action, action_in, register_action, registered_actions, registered_actions_in, run_action,
    run_action_in, scoped_action, scoped_action_or_inert, set_action_owner_window,
    unregister_action, unregister_action_in, ActionDef, ActionHandle, ActionId, ActionScopeExt,
    ScopedActionRefused,
};

// CM-1 — the context-menu policy seam (`ContextMenuPolicy` itself lives
// in `openapp_platform::error` next to `MenuPolicy`).
pub use crate::context_menu::{
    context_menu_policy, native_context_menu, set_context_menu_policy, NativeContextItem,
};

pub use crate::menu::{
    dispatch_menu_role, set_menu_bar, set_menu_policy, take_pending_menu_roles, MenuBackend,
    MenuDef, MenuItem, MenuPolicyConflict, MenuRole,
};
pub use crate::menu_words::{install_menu_word_source, menu_word, MenuWord, MenuWordSource};
pub use crate::standard_menus::{standard_menu_bar, MenuSection, StandardMenuBar};

#[cfg(any(test, feature = "__test-support"))]
pub use crate::menu::{set_menu_bar_via_backend, MockMenuBackend};

mod host_services;
/// The dock / launcher badge publisher, one type on every host.
pub mod launcher_entry;
pub use host_services::{
    PlatformFileSystemService, PlatformLocaleSource, PlatformMimeService,
    PlatformNotificationService, PlatformPowerService, PlatformPrintService,
    PlatformSingleInstanceService, PlatformTrayService, PlatformUrlService,
    PlatformVolumeInfoService,
};
pub use launcher_entry::LauncherEntry;

// ---------------------------------------------------------------------------
// P4.8 main — menu-policy setter + menu-bar dispatcher.
//
// Per `docs/build/phase4/p4-8-native-menu-and-context-menu.md` § Sub-
// deliverable B + § Sub-deliverable F + INDEX § D5 BINDING: the default
// `MenuPolicy::Drawn` paints menus in-canvas via `Popup<MenuBar>`;
// the opt-in `MenuPolicy::Native` activates real `objc2_app_kit::NSMenu`.
// The diagnostic at `tests/seam_p4_8_no_nsmenu_in_default_policy.rs` pins
// that `NSMenu` symbols MUST NOT link into a test binary that never calls
// `set_menu_policy(MenuPolicy::Native)`.
//
// The P4.8-diag commit (`b7bcca3`) shipped a `todo!()`-bodied `set_menu_policy`
// as the AP#15 RED witness; THIS commit replaces it with the real body in
// `menu.rs` per Sub-deliverable B + adds `set_menu_bar` per Sub-deliverable B
// + the cfg-isolated `crate::macos::menu` NSMenu backend per Sub-deliverable D.
// The public `set_menu_policy` / `set_menu_bar` re-exports above route to
// `menu::*` bodies.
// ---------------------------------------------------------------------------

/// Declare this crate's owned test-state resets as std-only data (workspace-only,
/// outside semver); `openapp_test_worker::reset_registry::declare` composes them.
#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
pub fn __test_resets() -> openapp_trace::__test_reset::Declarations {
    openapp_trace::__test_reset::declarations(|registry| {
        commands::register_resets(registry)?;
        context_menu::register_resets(registry)?;
        menu::register_resets(registry)?;
        #[cfg(target_os = "macos")]
        macos::notification::register_resets(registry)?;
        Ok(())
    })
}

/// The host PRIMARY-selection transport and its handler-scope publication.
pub mod primary_selection;

/// Native spelling providers and optional dictionary actions.
pub mod spellcheck;

/// Host text rendering policy expressed as pure configuration.
pub mod font_rendering;

#[cfg(test)]
#[path = "../tests/misc_3/lower_ab_regressions.rs"]
mod lower_ab_regressions;

/// Shared ambient application identity.
pub mod app_identity;

mod icon_image;

mod launch_pump;
/// Deliver queued secondary launches on the owning reactive thread.
pub use launch_pump::pump_secondary_launches;

mod document_storage;
pub use document_storage::{
    DocumentIoError, DocumentIoErrorKind, DocumentStorage, DocumentWriteLease,
    DocumentWriteOutcome, NativeDocumentStorage,
};
mod document_records;
pub use document_records::{
    DocumentRecovery, DocumentRecoveryEntry, DocumentRecoveryId, DocumentRecoveryStore,
    RecentDocuments,
};

mod shortcut_resolution;
pub use shortcut_resolution::{
    command_entries_in, resolve_shortcut, CommandEntry, CommandIdentity, ShortcutCandidate,
    ShortcutDisposition, ShortcutResolution, ShortcutSource, ShortcutStatus,
};
