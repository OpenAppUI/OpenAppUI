//! Windows-specific platform backends.
//!
//! # Module shape
//!
//! The module itself is declared unconditionally from `lib.rs` so that the
//! **target-independent** pieces — currently [`window_handle`](crate::linux::window_handle), which only
//! matches on `raw_window_handle::RawWindowHandle` — are compiled and
//! witnessed on every host (the macOS test loop drives the real `Win32 =>
//! Some(hwnd)` decision without a Windows box). Everything that touches
//! `windows-rs` types lives in submodules gated `#[cfg(windows)]` here, so
//! the non-Windows dependency graph never sees the `windows` crate.
//!
//! # SAFETY
//!
//! Submodules that bridge Rust to Win32 wrap every FFI call in `unsafe {}`
//! blocks with per-block `// SAFETY:` comments naming the Win32 contract that
//! makes them sound (documented behaviour, ownership, thread affinity), the
//! same rule `crate::macos` follows.

/// Dark-mode reader + `ThemeChanged` fan-out.
#[cfg(windows)]
pub mod appearance;
/// COM apartment ownership: STA main thread + RAII worker apartments.
#[cfg(windows)]
pub mod com;
/// Native focus requests that respect foreground permission without input.
#[cfg(windows)]
pub(crate) mod focus;
/// Owned DevTools global shortcut and portable registration/dispatch decisions.
#[cfg(any(windows, test))]
pub(crate) mod hotkey;
/// The hidden top-level message window + reactive decoders.
#[cfg(windows)]
pub mod message_window;
/// Pure Win32 message decoding for the message window (target-independent).
pub mod msg_decode;
/// HWND extraction from a winit window (target-independent decision).
pub mod window_handle;

/// Windows system clipboard through audited arboard.
#[cfg(windows)]
pub(crate) mod clipboard;

/// Native Windows open/save dialogs through audited rfd.
#[cfg(windows)]
pub(crate) mod dialog;

/// Native SPI/WinRT preference reads and owner-thread observers.
#[cfg(windows)]
pub(crate) mod accessibility;

/// Frozen installer-owned process identity before UI startup.
#[cfg(any(windows, test))]
pub(crate) mod aumid;
