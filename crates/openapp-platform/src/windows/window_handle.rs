//! HWND extraction for the per-window Windows backends.
//!
//! The Windows counterpart of `crate::macos::accesskit_adapter::
//! ns_view_ptr_from_winit`: [`hwnd_from_winit`](crate::windows::window_handle::hwnd_from_winit) asks winit for the window's
//! `RawWindowHandle` and [`hwnd_from_raw_handle`](crate::windows::window_handle::hwnd_from_raw_handle) makes the load-bearing
//! `Win32 => Some(hwnd)` / `other => None` decision. The decision is hoisted
//! into its own function for the same reason as the macOS mirror: a real
//! `winit::Window` needs a live event loop on the main thread, which is
//! structurally unreachable under `cargo test`, while a `RawWindowHandle`
//! VALUE is constructible from a bare `NonZeroIsize` — so the witness drives
//! the real match on every host (see `tests/misc_4/
//! seam_win_hwnd_from_raw_handle.rs`).
//!
//! The handle travels as `isize` (the numeric HWND value, what
//! `windows::Win32::Foundation::HWND` wraps) rather than a `windows-rs` type
//! so this file, `WindowHandle::hwnd`, and the consumers in `openapp-widget`
//! stay free of `windows-rs` on non-Windows graphs.

use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// Resolve the native `HWND` of a live winit window.
///
/// Returns `None` when winit cannot produce a window handle (a closed
/// window) or when the handle is not a `Win32` handle — i.e. always `None`
/// on macOS, where the same accessor is compiled so platform-neutral callers
/// need no `cfg` arms.
///
/// The returned value aliases the `HWND` owned by the winit window; it is
/// valid until the platform drops the `winit::Window` at
/// `App::on_window_close`. Callers must not retain it past the window's
/// close.
pub fn hwnd_from_winit(window: &winit::window::Window) -> Option<isize> {
    let handle = match window.window_handle() {
        Ok(h) => h,
        Err(e) => {
            log::error!("[plat-01] hwnd_from_winit: window.window_handle() failed ({e})");
            return None;
        }
    };
    hwnd_from_raw_handle(handle.as_raw())
}

/// Decide the `HWND` extraction from a `RawWindowHandle` value.
///
/// `Win32(h)` yields `Some(h.hwnd.get())` (non-zero by construction of
/// `Win32WindowHandle`); every other variant yields `None` **silently** —
/// unlike the macOS mirror this is the expected outcome on non-Windows hosts,
/// not an error.
pub fn hwnd_from_raw_handle(raw: RawWindowHandle) -> Option<isize> {
    match raw {
        RawWindowHandle::Win32(win32) => Some(win32.hwnd.get()),
        _ => None,
    }
}
