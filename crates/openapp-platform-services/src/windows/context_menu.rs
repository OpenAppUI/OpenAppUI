//! Native Windows context menus: bounded shared HMENU tree, selection after tracking returns.
use super::hmenu::{error, OwnedMenu};
pub use crate::NativeContextItem;
use crate::{MenuDef, MenuItem};
use openapp_geo::Point;
use openapp_platform::{PlatformError, WindowHandle};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::*;
/// Show against a live owner, converting window-logical coordinates to screen device pixels.
/// The caller invokes this after widget dispatch unwinds. Cancellation is a successful presentation.
pub fn show_native_context_menu(
    handle: &WindowHandle,
    at: Point,
    items: &[NativeContextItem],
) -> Result<(), PlatformError> {
    let _action_window = crate::commands::ActionWindowContext::enter(handle.id());
    let hwnd = handle
        .hwnd()
        .map(|h| HWND(h as *mut _))
        .ok_or_else(|| error("native context menu owner closed"))?;
    if !at.x.is_finite() || !at.y.is_finite() {
        return Err(error("native context menu position must be finite"));
    }
    let scale = f64::from(handle.scale_factor());
    let x = f64::from(at.x) * scale;
    let y = f64::from(at.y) * scale;
    if !(i32::MIN as f64..=i32::MAX as f64).contains(&x)
        || !(i32::MIN as f64..=i32::MAX as f64).contains(&y)
    {
        return Err(error(
            "native context menu position exceeds screen coordinates",
        ));
    }
    let mut position = POINT {
        x: x.round() as i32,
        y: y.round() as i32,
    };
    // SAFETY: same-thread live framework HWND and bounded owned coordinate output.
    if unsafe { GetWindowThreadProcessId(hwnd, None) != GetCurrentThreadId() } {
        return Err(error("native context menu requires owner thread"));
    }
    // SAFETY: `hwnd` is a live window owned by this thread (checked just above); `position` is a
    // local `POINT` the call rewrites in place.
    if !unsafe { ClientToScreen(hwnd, &mut position) }.as_bool() {
        return Err(error(windows::core::Error::from_thread()));
    }
    let menu = OwnedMenu::build_context(items, &mut 1)?;
    if let Some(item) = track_owned_popup(hwnd, position, menu) {
        crate::context_menu::queue_native_context_item(item, handle.id());
    }
    Ok(())
}
/// Internal owner-thread tray/popup path; no Rust borrows or callbacks survive into the nested loop.
pub(crate) fn track_popup(
    hwnd: HWND,
    at: POINT,
    def: &MenuDef,
) -> Result<Option<MenuItem>, PlatformError> {
    // SAFETY: caller owns the live owner HWND on this thread; reject all other owners.
    if unsafe { GetWindowThreadProcessId(hwnd, None) != GetCurrentThreadId() } {
        return Err(error("native popup requires owner thread"));
    }
    let menu = OwnedMenu::build(def, false, &mut 1)?;
    Ok(track_owned_popup(hwnd, at, menu))
}
fn track_owned_popup(hwnd: HWND, at: POINT, menu: OwnedMenu) -> Option<MenuItem> {
    // SAFETY: valid owner/tree, coordinates in device pixels. RETURNCMD+NONOTIFY suppress synchronous command callbacks.
    let selected = unsafe {
        let _ = SetForegroundWindow(hwnd);
        TrackPopupMenu(
            menu.handle.unwrap(),
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            at.x,
            at.y,
            None,
            hwnd,
            None,
        )
    }
    .0 as u16;
    let action = menu.commands.get(&selected).cloned();
    drop(menu); // retire the native tree before any application callback.
                // SAFETY: same live owner; the null message is the documented tray-menu dismissal convention.
    let _ = unsafe { PostMessageW(Some(hwnd), WM_NULL, Default::default(), Default::default()) };
    action
}
