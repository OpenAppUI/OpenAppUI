//! Windows-specific service backends.
//!
//! Gated `#[cfg(windows)]` from `lib.rs`; the real `Windows*Service` types
//! (file system, URL, power, locale, MIME, single instance, tray,
//! notifications) register through [`crate::install_platform_defaults`].
//!
//! # SAFETY
//!
//! Every submodule that bridges Rust to Win32 wraps its FFI in `unsafe {}`
//! blocks with per-block `// SAFETY:` comments naming the contract that makes
//! them sound — the same rule `crate::macos` follows.

/// Windows file-system backend.
pub mod filesystem;
/// Windows locale source.
pub mod locale;
/// Windows MIME backend.
pub mod mime;
/// Windows power service over the message window.
pub mod power;
/// User-authenticated local named-pipe single-instance backend.
pub mod single_instance;
/// Windows URL backend.
pub mod url;

pub(crate) mod hmenu;
/// Native per-window menu bars and deferred selections.
pub mod menu;

/// Native Windows context-menu popup presenter.
pub mod context_menu;

/// Native Windows Shell tray entries and queued owner-thread events.
pub mod tray;
pub(crate) mod tray_icon;

/// Native Windows existing-tray notification floor.
pub mod notification;

/// Native Windows PDF printing through the system print dialog and GDI spooler.
pub mod print;

/// Installer-owned foreground WinRT toast route.
mod toast;
