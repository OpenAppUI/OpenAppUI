//! Native handle decisions shared by Linux pointer, portal and activation code.
//! Returned values borrow the native window's lifetime; they confer no ownership.

use std::ffi::c_void;
use std::ptr::NonNull;
use winit::raw_window_handle::RawWindowHandle;

/// Extract an X11 window ID from an Xlib or Xcb handle.
/// Non-X11 and zero Xlib handles return `None`.
#[allow(clippy::unnecessary_cast)] // c_ulong is 32-bit on Windows, 64-bit on Linux x86_64.
pub fn x11_window_from_raw_handle(raw: RawWindowHandle) -> Option<u64> {
    match raw {
        RawWindowHandle::Xlib(handle) if handle.window != 0 => Some(handle.window as u64),
        RawWindowHandle::Xcb(handle) => Some(u64::from(handle.window.get())),
        _ => None,
    }
}

/// Extract the borrowed `wl_surface` pointer from a Wayland handle.
/// Other handle kinds return `None`. Never retain it past native window close.
pub fn wayland_surface_from_raw_handle(raw: RawWindowHandle) -> Option<NonNull<c_void>> {
    match raw {
        RawWindowHandle::Wayland(handle) => Some(handle.surface),
        _ => None,
    }
}

/// The X11 portal parent ID, `x11:<lowercase hex>`.
/// Wayland returns `None`: a surface pointer is not an xdg-foreign export token.
pub fn portal_parent_identifier(raw: RawWindowHandle) -> Option<String> {
    x11_window_from_raw_handle(raw).map(|window| format!("x11:{window:x}"))
}

/// Resolve an X11 portal parent for a live framework window. Use
/// [`super::portal_parent::PortalParent`] for a lifetime-bound Wayland export.
#[cfg(target_os = "linux")]
pub fn portal_parent_for_window(id: crate::WindowId) -> Option<String> {
    use winit::raw_window_handle::HasWindowHandle as _;
    let window = super::dialog::native_window(id)?;
    portal_parent_identifier(window.window_handle().ok()?.as_raw())
}

/// Whether a registered native window is still alive on this event-loop thread.
#[cfg(target_os = "linux")]
pub fn has_native_window(id: crate::WindowId) -> bool {
    super::dialog::native_window(id).is_some()
}
