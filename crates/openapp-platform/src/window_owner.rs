//! Native owner relation; the declared owner stays in OwnedWindow, not a registry.
use crate::PlatformError;
use winit::window::Window;
fn failure(message: impl Into<String>) -> PlatformError {
    PlatformError::WindowCreation {
        backend: "window-owner",
        message: message.into(),
    }
}
/// Backend contract shared by production and the borrowed native-call spy.
/// It owns no registry; resolving an owner uses the receiving handler's map.
pub(crate) trait OwnerBackend {
    type Native;
    fn resolve(&self, id: crate::WindowId) -> Option<Self::Native>;
    fn relation(
        &mut self,
        child: &Self::Native,
        owner: &Self::Native,
        attach: bool,
    ) -> Result<(), PlatformError>;
}
pub(crate) fn with_owner<B: OwnerBackend>(
    backend: &mut B,
    child: &B::Native,
    owner: crate::WindowId,
    attach: bool,
) -> Result<(), PlatformError> {
    let native = backend
        .resolve(owner)
        .ok_or(PlatformError::MissingWindowOwner { owner })?;
    backend.relation(child, &native, attach)
}

pub(crate) fn install_owner_relation(child: &Window, owner: &Window) -> Result<(), PlatformError> {
    native_relation(child, owner, true)
}
pub(crate) fn detach_owner_relation(child: &Window, owner: &Window) -> Result<(), PlatformError> {
    native_relation(child, owner, false)
}

#[cfg(target_os = "macos")]
fn native_relation(child: &Window, owner: &Window, attach: bool) -> Result<(), PlatformError> {
    use objc2_app_kit::{NSView, NSWindow, NSWindowOrderingMode};
    fn native(window: &Window) -> Result<objc2::rc::Retained<NSWindow>, PlatformError> {
        let view = crate::macos::accesskit_adapter::ns_view_ptr_from_winit(window)
            .ok_or_else(|| failure("live owner relation has no AppKit view"))?;
        // TESTED-BY: openapp-widget::native_window_macos::owned_window_is_an_appkit_child_of_its_owner
        // SAFETY: extraction returns the NSView owned by this live winit window.
        // The event-loop owner holds both Window refs for this call; no pointer
        // escapes or survives window teardown. AppKit calls stay on its UI thread.
        let view = unsafe { &*view.cast::<NSView>() };
        view.window()
            .ok_or_else(|| failure("live owner relation has no NSWindow"))
    }
    let child = native(child)?;
    let owner = native(owner)?;
    // TESTED-BY: openapp-widget::native_window_macos::owned_window_is_an_appkit_child_of_its_owner
    // SAFETY: both retained NSWindows belong to the live event loop. Removing
    // child ownership precedes dropping either native window at teardown.
    unsafe {
        if attach {
            if child
                .parentWindow()
                .as_ref()
                .is_some_and(|old| core::ptr::eq::<NSWindow>(&**old, &*owner))
            {
                child.orderWindow_relativeTo(
                    NSWindowOrderingMode::NSWindowAbove,
                    owner.windowNumber(),
                );
            } else {
                owner.addChildWindow_ordered(&child, NSWindowOrderingMode::NSWindowAbove);
            }
        } else {
            owner.removeChildWindow(&child);
        }
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn native_relation(child: &Window, owner: &Window, attach: bool) -> Result<(), PlatformError> {
    use windows::Win32::Foundation::{GetLastError, SetLastError, ERROR_SUCCESS, HWND};
    use windows::Win32::UI::WindowsAndMessaging::{SetWindowLongPtrW, GWLP_HWNDPARENT};
    let child = crate::windows::window_handle::hwnd_from_winit(child)
        .ok_or_else(|| failure("child HWND unavailable"))?;
    let owner = crate::windows::window_handle::hwnd_from_winit(owner)
        .ok_or_else(|| failure("owner HWND unavailable"))?;
    // SAFETY: actual live HWNDs are resolved through the held winit Window refs.
    // Win32 owned top-level windows are kept above their owner. Zero detaches
    // before owner destruction, avoiding Win32's destroy-owned-windows rule.
    unsafe {
        SetLastError(ERROR_SUCCESS);
        let previous = SetWindowLongPtrW(
            HWND(child as *mut _),
            GWLP_HWNDPARENT,
            if attach { owner } else { 0 },
        );
        if previous == 0 && GetLastError() != ERROR_SUCCESS {
            return Err(failure("Win32 owner relation refused"));
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn native_relation(child: &Window, owner: &Window, attach: bool) -> Result<(), PlatformError> {
    use winit::platform::wayland::WindowExtWayland;
    use winit::raw_window_handle::{
        HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle,
    };
    if let Some(child) = child.xdg_toplevel() {
        let owner = owner
            .xdg_toplevel()
            .ok_or_else(|| failure("Wayland owner belongs to another backend"))?;
        let api = wayland_sys::client::wayland_client_handle();
        let child = child.as_ptr().cast::<wayland_sys::client::wl_proxy>();
        // SAFETY: winit exposes these borrowed live xdg_toplevel proxies. Opcode
        // 1 is xdg_toplevel.set_parent; nullable parent detaches. No ownership,
        // queue, listener, version or proxy lifetime is changed. Winit flushes
        // this same connection. No activation is used as ordering authority.
        unsafe {
            if (api.wl_proxy_get_version)(child) < 1 {
                return Err(failure("xdg_toplevel version unavailable"));
            }
            let mut argument = [wayland_sys::common::wl_argument {
                o: if attach {
                    owner.as_ptr().cast()
                } else {
                    std::ptr::null_mut()
                },
            }];
            (api.wl_proxy_marshal_array)(child, 1, argument.as_mut_ptr());
        }
        return Ok(());
    }
    let child_handle = child
        .window_handle()
        .map_err(|e| failure(e.to_string()))?
        .as_raw();
    let owner_handle = owner
        .window_handle()
        .map_err(|e| failure(e.to_string()))?
        .as_raw();
    let display = child
        .display_handle()
        .map_err(|e| failure(e.to_string()))?
        .as_raw();
    let (child, owner) = match (child_handle, owner_handle) {
        (RawWindowHandle::Xlib(c), RawWindowHandle::Xlib(o)) => (c.window, o.window),
        (RawWindowHandle::Xcb(c), RawWindowHandle::Xcb(o)) => {
            (u64::from(c.window.get()), u64::from(o.window.get()))
        }
        _ => {
            return Err(failure(
                "native owner and child are not on the same X11 backend",
            ))
        }
    };
    let RawDisplayHandle::Xlib(display) = display else {
        return Err(failure("X11 owner relation requires the live Xlib display"));
    };
    let screen = display.screen;
    let display = display
        .display
        .ok_or_else(|| failure("X11 display unavailable"))?
        .as_ptr()
        .cast();
    let api = x11_dl::xlib::Xlib::open().map_err(|e| failure(e.to_string()))?;
    // SAFETY: live X11 ids/display come from the held winit windows; no pointer
    // escapes. Transient ownership and relative-above stacking are declared
    // together; clearing the property precedes destruction of the owner.
    unsafe {
        if attach {
            (api.XSetTransientForHint)(display, child, owner);
            // Client windows cease to be siblings after a reparenting window
            // manager decorates them. Ask the WM to resolve the managed frames;
            // direct CWSibling configuration otherwise raises async BadMatch.
            let mut event = x11_dl::xlib::XEvent {
                client_message: x11_dl::xlib::XClientMessageEvent {
                    type_: x11_dl::xlib::ClientMessage,
                    serial: 0,
                    send_event: x11_dl::xlib::True,
                    display,
                    window: child,
                    message_type: (api.XInternAtom)(display, c"_NET_RESTACK_WINDOW".as_ptr(), 0),
                    format: 32,
                    data: x11_dl::xlib::ClientMessageData::from([
                        1, // EWMH source: application.
                        owner as std::os::raw::c_long,
                        x11_dl::xlib::Above as std::os::raw::c_long,
                        0,
                        0,
                    ]),
                },
            };
            if (api.XSendEvent)(
                display,
                (api.XRootWindow)(display, screen),
                x11_dl::xlib::False,
                x11_dl::xlib::SubstructureRedirectMask | x11_dl::xlib::SubstructureNotifyMask,
                &mut event,
            ) == 0
            {
                return Err(failure(
                    "X11 window manager rejected owner restacking request",
                ));
            }
        } else {
            let property = (api.XInternAtom)(display, c"WM_TRANSIENT_FOR".as_ptr(), 0);
            (api.XDeleteProperty)(display, child, property);
        }
        (api.XFlush)(display);
    }
    Ok(())
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
fn native_relation(_: &Window, _: &Window, _: bool) -> Result<(), PlatformError> {
    Err(failure(
        "native window ownership is unavailable on this backend",
    ))
}

#[cfg(test)]
mod controls {
    use super::*;
    use crate::WindowId;
    struct Spy {
        live: std::collections::HashSet<WindowId>,
        calls: Vec<(WindowId, WindowId, bool)>,
    }
    impl OwnerBackend for Spy {
        type Native = WindowId;
        fn resolve(&self, id: WindowId) -> Option<WindowId> {
            self.live.contains(&id).then_some(id)
        }
        fn relation(
            &mut self,
            child: &WindowId,
            owner: &WindowId,
            attach: bool,
        ) -> Result<(), PlatformError> {
            self.calls.push((*child, *owner, attach));
            Ok(())
        }
    }
    fn id(raw: u64) -> WindowId {
        WindowId::from_raw(std::num::NonZeroU64::new(raw).unwrap())
    }
    #[test]
    fn native_owner_protocol_records_one_install_reorder_and_detach_with_actual_ids() {
        let (owner, child) = (id(701), id(709));
        let mut spy = Spy {
            live: std::collections::HashSet::from([owner, child]),
            calls: Vec::new(),
        };
        with_owner(&mut spy, &child, owner, true).unwrap();
        assert_eq!(spy.calls, [(child, owner, true)]);
        with_owner(&mut spy, &child, owner, true).unwrap();
        with_owner(&mut spy, &child, owner, false).unwrap();
        assert_eq!(
            spy.calls,
            [
                (child, owner, true),
                (child, owner, true),
                (child, owner, false)
            ]
        );
        spy.live.remove(&owner);
        let before = spy.calls.len();
        assert!(
            matches!(with_owner(&mut spy,&child,owner,true),Err(PlatformError::MissingWindowOwner{owner:refused}) if refused==owner)
        );
        assert_eq!(
            spy.calls.len(),
            before,
            "missing owner cannot install, fall back or allocate a native relation"
        );
    }
}
