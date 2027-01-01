//! Native facts used by the framework's window-owned pointer presentation.
use openapp_geo::Point;

/// A native observation, independent of keyboard focus and widget hit testing.
/// Window-local position and presentation authority are separate facts: an unknown
/// position is not the origin, and a held gesture can retain authority outside
/// the window while ordinary cursor presentation belongs to another surface.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct PointerFacts {
    /// Trustworthy window-local logical coordinates; unknown is not the origin.
    pub position: Option<Point>,
    /// The native pointer is over this window's client surface.
    pub present: bool,
    /// This surface currently has native cursor presentation authority.
    pub authority: bool,
    /// This window owns the native pressed-button stream, including outside its surface.
    pub gesture_authority: bool,
    /// Changes when presentation authority is lost or reacquired.
    pub generation: u64,
}

impl PointerFacts {
    /// This observation with a known (`Some`) or unknown (`None`) position.
    #[must_use]
    pub fn with_position(mut self, position: Option<Point>) -> Self {
        self.position = position;
        self
    }
    /// This observation with the pointer over (or off) the client surface.
    #[must_use]
    pub fn with_present(mut self, present: bool) -> Self {
        self.present = present;
        self
    }
    /// This observation with (or without) cursor presentation authority.
    #[must_use]
    pub fn with_authority(mut self, authority: bool) -> Self {
        self.authority = authority;
        self
    }
    /// This observation with (or without) the pressed-button stream.
    #[must_use]
    pub fn with_gesture_authority(mut self, gesture_authority: bool) -> Self {
        self.gesture_authority = gesture_authority;
        self
    }
    /// This observation at authority generation `generation`.
    #[must_use]
    pub fn with_generation(mut self, generation: u64) -> Self {
        self.generation = generation;
        self
    }
}

/// Convert native client geometry and the topmost hit into pointer facts.
///
/// Coordinates and client extent are physical pixels; `scale` converts the
/// retained position to logical pixels. A foreign hit or an outside coordinate
/// retains a known position without granting presentation authority. Invalid
/// geometry is unknown, never a fabricated origin or authority claim.
pub fn facts_from_native(
    hit_is_this_window: bool,
    local: (f64, f64),
    client: (f64, f64),
    scale: f64,
) -> Option<PointerFacts> {
    let (x, y) = local;
    let (width, height) = client;
    if ![x, y, width, height, scale].into_iter().all(f64::is_finite)
        || width < 0.0
        || height < 0.0
        || scale <= 0.0
    {
        return None;
    }
    let logical = Point::new((x / scale) as f32, (y / scale) as f32);
    if !logical.x.is_finite() || !logical.y.is_finite() {
        return None;
    }
    let present = hit_is_this_window && x >= 0.0 && y >= 0.0 && x < width && y < height;
    Some(PointerFacts {
        position: Some(logical),
        present,
        authority: present,
        gesture_authority: false,
        generation: 0,
    })
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
pub(crate) fn sample(window: &winit::window::Window) -> Option<PointerFacts> {
    use objc2::{class, msg_send, runtime::AnyObject};
    use objc2_foundation::{NSPoint, NSRect};
    let ptr = crate::macos::accesskit_adapter::ns_view_ptr_from_winit(window)?;
    // TESTED-BY: openapp-widget::native_window_macos::native_pointer_sample_reads_the_cursor_in_view_points
    // SAFETY: Called only on the native event-loop thread while the owning
    // winit window is live. Its raw handle is an NSView; AppKit owns the view
    // and window for this call. All selectors below are public AppKit APIs.
    unsafe {
        let view = &*(ptr as *const AnyObject);
        let native: *mut AnyObject = msg_send![view, window];
        if native.is_null() {
            return None;
        }
        let screen: NSPoint = msg_send![class!(NSEvent), mouseLocation];
        let top: isize = msg_send![class!(NSWindow), windowNumberAtPoint: screen belowWindowWithWindowNumber: 0_isize];
        let number: isize = msg_send![native, windowNumber];
        let base: NSPoint = msg_send![native, convertPointFromScreen: screen];
        let local: NSPoint =
            msg_send![view, convertPoint: base fromView: std::ptr::null::<AnyObject>()];
        let bounds: NSRect = msg_send![view, bounds];
        let flipped: bool = msg_send![view, isFlipped];
        let x = local.x - bounds.origin.x;
        let y = if flipped {
            local.y - bounds.origin.y
        } else {
            bounds.size.height - (local.y - bounds.origin.y)
        };
        facts_from_native(
            top == number,
            (x, y),
            (bounds.size.width, bounds.size.height),
            1.0,
        )
    }
}

#[cfg(target_os = "linux")]
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn sample(window: &winit::window::Window) -> Option<PointerFacts> {
    use winit::raw_window_handle::HasWindowHandle;
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::ConnectionExt;
    use x11rb::rust_connection::RustConnection;
    thread_local! {
        static X11: std::cell::OnceCell<Option<(RustConnection, usize)>> = const { std::cell::OnceCell::new() };
    }
    let raw = window.window_handle().ok()?.as_raw();
    let xid = u32::try_from(crate::linux::window_handle::x11_window_from_raw_handle(
        raw,
    )?)
    .ok()?;
    X11.with(|slot| {
        let (connection, screen) = slot.get_or_init(|| x11rb::connect(None).ok()).as_ref()?;
        let local = connection.query_pointer(xid).ok()?.reply().ok()?;
        if !local.same_screen {
            return Some(PointerFacts::default());
        }
        let mut child = connection.setup().roots[*screen].root;
        let mut owns_surface = false;
        // The root's topmost child can be a WM frame. Descend its pointer-hit
        // ancestry to our client; an occluding foreign window remains foreign.
        for _ in 0..32 {
            if child == xid {
                owns_surface = true;
                break;
            }
            let reply = connection.query_pointer(child).ok()?.reply().ok()?;
            if reply.child == 0 || reply.child == child {
                break;
            }
            child = reply.child;
        }
        let size = window.inner_size();
        facts_from_native(
            owns_surface,
            (local.win_x as f64, local.win_y as f64),
            (size.width as f64, size.height as f64),
            window.scale_factor(),
        )
    })
}

#[cfg(windows)]
#[allow(unsafe_code)]
pub(crate) fn sample(window: &winit::window::Window) -> Option<PointerFacts> {
    use windows::Win32::Foundation::{HWND, POINT, RECT};
    use windows::Win32::Graphics::Gdi::ScreenToClient;
    use windows::Win32::UI::WindowsAndMessaging::{GetClientRect, GetCursorPos, WindowFromPoint};
    let hwnd =
        HWND(crate::windows::window_handle::hwnd_from_winit(window)? as *mut core::ffi::c_void);
    let mut point = POINT::default();
    let mut client = RECT::default();
    // SAFETY: sampling occurs on the owning event-loop thread while winit
    // retains this HWND. The APIs write only to these initialized local values;
    // failed queries return unknown facts instead of using an invented origin.
    let hit = unsafe {
        GetCursorPos(&mut point).ok()?;
        let hit = WindowFromPoint(point) == hwnd;
        GetClientRect(hwnd, &mut client).ok()?;
        if !ScreenToClient(hwnd, &mut point).as_bool() {
            return None;
        }
        hit
    };
    facts_from_native(
        hit,
        (point.x as f64, point.y as f64),
        (
            (client.right - client.left) as f64,
            (client.bottom - client.top) as f64,
        ),
        window.scale_factor(),
    )
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub(crate) fn sample(_: &winit::window::Window) -> Option<PointerFacts> {
    None
}

/// Whether the only word on where the pointer is in `window` is the events the
/// window gets. A Wayland compositor answers no question about it; it sends an
/// entry or a move whenever the place in the window changes, whichever of the
/// two moved.
pub(crate) fn told_by_events(window: &winit::window::Window) -> bool {
    #[cfg(target_os = "linux")]
    {
        use winit::raw_window_handle::HasWindowHandle;
        window.window_handle().is_ok_and(|handle| {
            crate::linux::window_handle::wayland_surface_from_raw_handle(handle.as_raw()).is_some()
        })
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = window;
        false
    }
}

/// Whether `event` ends what is known of the pointer's place in its window.
/// A change to the window does where the place can be read again; where it is
/// only told, it holds until the pointer leaves, and a press before the next
/// move has a place to land.
pub(crate) fn place_is_stale(event: &winit::event::WindowEvent, told_by_events: bool) -> bool {
    use winit::event::WindowEvent as W;
    match event {
        W::CursorEntered { .. } | W::CursorLeft { .. } => true,
        W::Moved(_)
        | W::Resized(_)
        | W::ScaleFactorChanged { .. }
        | W::Focused(_)
        | W::Occluded(_) => !told_by_events,
        _ => false,
    }
}

/// Native button-stream provenance, independent of framework capture routing.
#[derive(Default)]
pub(crate) struct NativePointerStream {
    owner: Option<crate::WindowId>,
    buttons: Vec<crate::event::MouseButton>,
}
impl NativePointerStream {
    pub(crate) fn update(
        &mut self,
        window: crate::WindowId,
        event: &winit::event::WindowEvent,
        valid_position: bool,
    ) {
        use winit::event::{ElementState, WindowEvent};
        match event {
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button,
                ..
            } if valid_position => {
                if self.owner.is_none() {
                    self.owner = Some(window);
                }
                if self.owner == Some(window) {
                    let button = crate::event_translate::translate_mouse_button(*button);
                    if !self.buttons.contains(&button) {
                        self.buttons.push(button);
                    }
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button,
                ..
            } if self.owner == Some(window) => {
                let button = crate::event_translate::translate_mouse_button(*button);
                self.buttons.retain(|pressed| *pressed != button);
                if self.buttons.is_empty() {
                    self.owner = None;
                }
            }
            WindowEvent::Focused(false) | WindowEvent::Destroyed if self.owner == Some(window) => {
                self.forget(window)
            }
            _ => {}
        }
    }
    pub(crate) fn forget(&mut self, window: crate::WindowId) {
        if self.owner == Some(window) {
            self.owner = None;
            self.buttons.clear();
        }
    }
    pub(crate) fn apply(&self, window: crate::WindowId, mut facts: PointerFacts) -> PointerFacts {
        facts.gesture_authority = self.owner == Some(window);
        facts.authority = match self.owner {
            Some(owner) => owner == window,
            None => facts.present,
        };
        facts
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winit::event::{DeviceId, ElementState, MouseButton, WindowEvent};
    fn input(button: MouseButton, state: ElementState) -> WindowEvent {
        WindowEvent::MouseInput {
            device_id: DeviceId::dummy(),
            state,
            button,
        }
    }
    #[test]
    fn a_place_that_is_only_told_outlives_a_change_to_the_window() {
        let resized = WindowEvent::Resized(winit::dpi::PhysicalSize::new(500, 300));
        for changed in [&resized, &WindowEvent::Focused(true)] {
            assert!(place_is_stale(changed, false));
            assert!(!place_is_stale(changed, true));
        }
        let device_id = DeviceId::dummy();
        assert!(place_is_stale(&WindowEvent::CursorLeft { device_id }, true));
    }
    fn surface() -> PointerFacts {
        PointerFacts {
            position: Some(Point::new(0.0, 0.0)),
            present: true,
            authority: true,
            ..Default::default()
        }
    }
    #[test]
    fn native_stream_owns_outside_authority_and_suppresses_sibling_until_release() {
        let a = crate::WindowId::MAIN;
        let b = crate::WindowId::from_raw(std::num::NonZeroU64::new(2).unwrap());
        let mut stream = NativePointerStream::default();
        stream.update(a, &input(MouseButton::Left, ElementState::Pressed), true);
        stream.update(
            a,
            &WindowEvent::CursorLeft {
                device_id: DeviceId::dummy(),
            },
            false,
        );
        let outside = stream.apply(
            a,
            PointerFacts {
                position: Some(Point::new(400.0, 40.0)),
                ..Default::default()
            },
        );
        assert!(outside.authority && outside.gesture_authority && !outside.present);
        let sibling = stream.apply(b, surface());
        assert!(sibling.present && !sibling.authority && !sibling.gesture_authority);
        // Unknown position does not prevent native release retirement.
        stream.update(a, &input(MouseButton::Left, ElementState::Released), false);
        assert!(!stream.apply(a, PointerFacts::default()).gesture_authority);
        assert!(stream.apply(b, surface()).authority);
    }
    #[test]
    fn native_stream_rejects_unknown_press_and_preserves_other_pressed_buttons() {
        let a = crate::WindowId::MAIN;
        let mut stream = NativePointerStream::default();
        stream.update(a, &input(MouseButton::Left, ElementState::Pressed), false);
        assert!(!stream.apply(a, surface()).gesture_authority);
        stream.update(a, &input(MouseButton::Left, ElementState::Pressed), true);
        stream.update(a, &input(MouseButton::Right, ElementState::Pressed), true);
        stream.update(a, &input(MouseButton::Left, ElementState::Released), false);
        assert!(stream.apply(a, surface()).gesture_authority);
        stream.forget(a);
        assert!(!stream.apply(a, surface()).gesture_authority);
        stream.update(a, &input(MouseButton::Left, ElementState::Pressed), true);
        stream.update(a, &WindowEvent::Focused(false), true);
        assert!(!stream.apply(a, surface()).gesture_authority);
    }
}
