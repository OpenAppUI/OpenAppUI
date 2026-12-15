//! macOS implementations of the `openapp-platform-services` traits.
//!
//! - [`power::MacosPowerService`] — the `NSWorkspaceWillSleepNotification` /
//!   `NSWorkspaceDidWakeNotification` observer.
//! - [`locale::MacosLocaleSource`] — the `NSCurrentLocaleDidChangeNotification`
//!   observer on the DEFAULT notification center.
//! - [`single_instance::MacosSingleInstanceService`] — the std-flock
//!   `try_acquire` / `InstanceLock` lock; its argv forwarding is the
//!   UID-authenticated Unix socket shared with Linux (`crate::unix_socket`).
//! - [`tray::MacosTrayService`] — the type behind the [`crate::PlatformTrayService`]
//!   alias, with its `NSStatusBar` / `NSStatusItem` install/update/remove bodies
//!   (through its crate-private `icon_to_nsimage` / `build_nsmenu` plumbing) and
//!   the live click/scroll producer.
//! - [`mime::MacosMimeService`] — the `UTType::typeWithFilenameExtension` +
//!   `preferredMIMEType` synchronous query impl (no observer /
//!   `declare_class!` / `Signal`).
//! - [`url::MacosUrlService`] — the [`crate::UrlService`] impl: `open`
//!   (`url::Url` → `NSString` → `NSURL::URLWithString` →
//!   `NSWorkspace::openURL` → `Result`) and `register_scheme` (the
//!   `LSSetDefaultHandlerForURLScheme` CoreServices C-FFI — a raw `extern
//!   "C"` + `#[link]` framework binding, with the two `CFStringRef`s
//!   supplied by toll-free `NSString` bridging). Inbound URLs arrive through the
//!   `kAEGetURL` Apple Event handler in `openapp-platform`, not this module.
//! - [`filesystem::MacosFileSystemService`] — the `move_to_trash` (via
//!   `NSFileManager::trashItemAtURL`) + `reveal_in_file_manager` (via
//!   `NSWorkspace::selectFile:inFileViewerRootedAtPath:`) AppKit bodies; its
//!   `watch` / `read_dir` delegate to the cross-platform `watch_notify`
//!   / `read_dir_std` bodies (no re-implemented bridge).
//! - The notification, menu, context-menu, print and volume-info services live
//!   in the sibling modules of the same names.
//!
//! Module gating lives at the `pub mod macos;` site in
//! `crate::lib.rs` — duplicating `#![cfg(target_os = "macos")]` here
//! triggers a `clippy::duplicated_attributes` finding.

pub mod context_menu;
pub mod filesystem;
pub mod locale;
pub mod menu;

// Card `w7-20` — the ONE native menu realizer (the crate's only NSMenuItem construction).
pub(crate) mod menu_realize;

pub(crate) mod menu_action_helper;
pub mod mime;
pub mod notification;
pub mod power;
pub mod print;
pub mod single_instance;
pub mod tray;
pub mod url;
pub mod volume_info;
