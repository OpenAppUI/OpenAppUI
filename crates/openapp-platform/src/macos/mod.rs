//! macOS-specific platform backends.
//!
//! # SAFETY
//!
//! Every submodule under `crate::macos` bridges Rust to AppKit / Foundation
//! via the `objc2` family. All such bridges live behind `unsafe { ... }`
//! blocks with per-block `// SAFETY:` comments naming the contract that
//! makes them sound (Apple-documented behavior, lifetime rules, thread
//! safety). The crate requires both module-level and per-block SAFETY
//! commentary.
//!
//! This module is gated `#[cfg(target_os = "macos")]` from `lib.rs:36`, so it
//! is only compiled on macOS targets. Non-macOS builds use fallback
//! backends in the parent modules (e.g.
//! `crate::clipboard::UnsupportedClipboardBackend`).
//!
//! The inner `#![cfg(target_os = "macos")]` was removed during the 1.82
//! MSRV-bump hardening sweep — clippy 1.82 flags it as redundant with the
//! outer gate in `lib.rs`.

pub mod accessibility;
/// winit→AccessKit NSView pointer extraction shim: hands the raw
/// `NSView *` of a winit window to `openapp-widget`, which constructs the
/// `accesskit_macos::Adapter` (the publish wiring lives in
/// `openapp_widget::adapter_handle`).
pub mod accesskit_adapter;
/// NSAppearance KVO observer for `Theme::system_signal()`'s
/// dark-mode auto-follow path. Lives at module-public visibility (not
/// `pub(crate)`) because the test-double `SystemThemeBackend` is the
/// integration-test consumer reached through the `__test-support`
/// feature; the production `install_observer` entry point is gated
/// behind `register_appearance_observer_hook` which is re-exported at
/// crate root.
pub mod appearance;
/// Custom window chrome on macOS: AppKit stops dragging the title band, and
/// the traffic lights sit in the app's title bar.
pub(crate) mod chrome;
pub(crate) mod clipboard;
// `run_app` calls it in every build but this crate's own unit tests.
#[cfg_attr(test, allow(dead_code))]
pub(crate) mod compact_memory;
/// K4 coverage seam: crate-private in production builds; promoted to
/// `pub` under test builds so the harness-`false` integration test
/// `tests/macos_dialog_panel_config.rs` can reach
/// `dialog::test_support` (the NSOpen/NSSavePanel configuration band,
/// exercised without `runModal`). Mirrors the `appearance` module's
/// test-double exposure rationale above — only the
/// `#[cfg(any(test, feature = "__test-support"))] test_support` module
/// inside gains reachability; every production item stays
/// `pub(crate)`/private.
#[cfg(any(test, feature = "__test-support"))]
pub mod dialog;
#[cfg(not(any(test, feature = "__test-support")))]
pub(crate) mod dialog;
/// Production `NSEvent` global + local keydown monitor backend
/// for `crate::hotkey_service::SystemHotkeyService`. Crate-private — the only
/// consumer is `SystemHotkeyService::new` (via `NsEventMonitorBackend`); the
/// public surface is the platform-neutral `HotkeyService` trait.
pub(crate) mod hotkey_monitor;
/// K6 (Chip A): OpenApp-owned `NSAppleEventManager` `kAEOpenDocuments` Apple Event
/// handler — the inbound "open document(s)" route (Finder double-click,
/// `open doc.cow`, Dock "Open With"). Sibling of [`url_apple_event`], registered on
/// the shared `NSAppleEventManager` (NOT via `NSApp.setDelegate`: winit owns the
/// single NSApp delegate slot). Installed in [`crate::run_app`] beside
/// [`url_apple_event::install_url_apple_event_handler`]. Parses the
/// `keyDirectObject` document descriptor (an `AEDescList` of file descriptors, or a
/// bare single descriptor) into an ordered `Vec<PathBuf>` and feeds each event's
/// list to the open-documents sink the consumer bridge registers via
/// [`crate::launch_routes::bind_opened_documents`]. Module-public
/// because the install + sink-registration entry points are re-exported at crate
/// root for `run_app` and the consumer bridge.
pub mod open_documents_apple_event;
/// Secure event input, on while a password field has keyboard focus.
pub(crate) mod secure_input;
/// OpenApp-owned `NSAppleEventManager` `kAEGetURL` Apple Event handler
/// — the inbound-URL deep-link route. Registered on the shared
/// `NSAppleEventManager` (NOT via `NSApp.setDelegate`: winit owns the single
/// NSApp delegate slot, and the Apple-Event manager is independent of it).
/// Installed in [`crate::run_app`] after the `EventLoop` is built. Reads the
/// `keyDirectObject` URL string off the event and feeds the parsed `url::Url` to
/// the deep-link sink the consumer bridge (in a crate that depends on
/// `openapp-platform`) registers via [`crate::launch_routes::bind_deep_links`]
/// — the cross-crate handoff that keeps the `UrlService`-owned
/// `Signal<Option<Url>>` reachable without `openapp-platform` depending on
/// `openapp-platform-services`. Module-public because the install +
/// sink-registration entry points are re-exported at crate root for `run_app`
/// and the consumer bridge.
pub mod url_apple_event;
