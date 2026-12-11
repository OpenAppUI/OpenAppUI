//! Windows focus requests without synthetic keyboard input.
//!
//! winit 0.30.13's Windows `focus_window` sends an Alt press/release before
//! requesting foreground permission. OpenApp uses the native request directly
//! so focusing a window does not add events to the desktop input stream.

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, IsIconic, IsWindowVisible, SetForegroundWindow,
};

/// Request activation of a live, visible, non-minimized owned window.
///
/// Called on OpenApp's window/event-loop thread while the winit window is
/// retained. Windows may deny foreground permission; that denial is respected.
/// Hidden and minimized windows remain in their current state.
pub(crate) fn focus_window(window: &winit::window::Window) {
    let Some(raw) = super::window_handle::hwnd_from_winit(window) else {
        return;
    };
    let hwnd = HWND(raw as *mut std::ffi::c_void);

    // SAFETY: `hwnd` aliases the live window retained by the caller on its
    // event-loop thread. These state queries and the foreground request do not
    // retain the handle. SetForegroundWindow enforces Windows' permission rules.
    unsafe {
        if IsWindowVisible(hwnd).as_bool()
            && !IsIconic(hwnd).as_bool()
            && GetForegroundWindow() != hwnd
        {
            let _ = SetForegroundWindow(hwnd);
        }
    }
}
