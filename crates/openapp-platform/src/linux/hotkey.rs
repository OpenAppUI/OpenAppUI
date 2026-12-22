//! X11 passive key grabs. Wayland keeps the in-app shortcut without stealing focus.

use crate::hotkey_service::{Hotkey, HotkeyError, HotkeyService};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use x11rb::connection::Connection;
use x11rb::protocol::xkb::{BoolCtrl, ConnectionExt as _, PerClientFlag, ID};
use x11rb::protocol::xproto::{ConnectionExt, GrabMode, ModMask, Window};

/// Owned X11 global DevTools shortcut service. Dropping it releases every grab.
#[derive(Default)]
pub struct LinuxHotkeyService {
    stop: RefCell<Option<Arc<AtomicBool>>>,
    guard: RefCell<Option<super::bus::SignalSubscription>>,
}
impl LinuxHotkeyService {
    /// Construct an unregistered service.
    pub fn new() -> Self {
        Self::default()
    }
}
impl Drop for LinuxHotkeyService {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.get_mut().take() {
            stop.store(true, Ordering::Release);
        }
    }
}
impl HotkeyService for LinuxHotkeyService {
    fn register_global_hotkey(&self, hotkey: Hotkey) -> Result<(), HotkeyError> {
        if self.stop.borrow().is_some() {
            return Ok(());
        }
        if openapp_env::configured("WAYLAND_DISPLAY") {
            return Err(HotkeyError::BackendUnavailable);
        }
        let (connection, screen) =
            x11rb::connect(None).map_err(|_| HotkeyError::BackendUnavailable)?;
        let detectable = connection
            .xkb_use_extension(1, 0)
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .is_some_and(|reply| reply.supported)
            && connection
                .xkb_per_client_flags(
                    u16::from(ID::USE_CORE_KBD),
                    PerClientFlag::DETECTABLE_AUTO_REPEAT,
                    PerClientFlag::DETECTABLE_AUTO_REPEAT,
                    BoolCtrl::default(),
                    BoolCtrl::default(),
                    BoolCtrl::default(),
                )
                .ok()
                .and_then(|cookie| cookie.reply().ok())
                .is_some_and(|reply| reply.value.contains(PerClientFlag::DETECTABLE_AUTO_REPEAT));
        let root = connection.setup().roots[screen].root;
        let setup = connection.setup();
        let count = setup.max_keycode - setup.min_keycode + 1;
        let mapping = connection
            .get_keyboard_mapping(setup.min_keycode, count)
            .map_err(|_| HotkeyError::BackendUnavailable)?
            .reply()
            .map_err(|_| HotkeyError::BackendUnavailable)?;
        let width = usize::from(mapping.keysyms_per_keycode);
        if width == 0 {
            return Err(HotkeyError::BackendUnavailable);
        }
        let keycode = mapping
            .keysyms
            .chunks(width)
            .position(|syms| syms.contains(&u32::from(b'i')))
            .and_then(|index| u8::try_from(index).ok())
            .and_then(|index| setup.min_keycode.checked_add(index))
            .ok_or(HotkeyError::BackendUnavailable)?;
        let numlock = mapping
            .keysyms
            .chunks(width)
            .position(|syms| syms.contains(&0xff7f))
            .and_then(|index| u8::try_from(index).ok())
            .and_then(|index| setup.min_keycode.checked_add(index));
        let modifiers = connection
            .get_modifier_mapping()
            .map_err(|_| HotkeyError::BackendUnavailable)?
            .reply()
            .map_err(|_| HotkeyError::BackendUnavailable)?;
        let mut ignored = u16::from(ModMask::LOCK);
        let per_modifier = usize::from(modifiers.keycodes_per_modifier());
        if per_modifier > 0 {
            for (index, keys) in modifiers.keycodes.chunks(per_modifier).enumerate() {
                if numlock.is_some_and(|key| keys.contains(&key)) {
                    ignored |= 1 << index;
                }
            }
        }
        let required = u16::from(ModMask::CONTROL | ModMask::SHIFT);
        // Enumerate all subsets (CapsLock and discovered NumLock mask).
        for mask in 0u16..256 {
            if mask & !ignored != 0 {
                continue;
            }
            connection
                .grab_key(
                    false,
                    root,
                    (required | mask).into(),
                    keycode,
                    GrabMode::ASYNC,
                    GrabMode::ASYNC,
                )
                .map_err(|_| HotkeyError::BackendUnavailable)?
                .check()
                .map_err(|_| HotkeyError::AlreadyRegistered)?;
        }
        connection
            .flush()
            .map_err(|_| HotkeyError::BackendUnavailable)?;
        let stop = Arc::new(AtomicBool::new(false));
        *self.stop.borrow_mut() = Some(stop.clone());
        let (sender, guard) = super::bus::main_thread_channel(move |focus: Option<Window>| {
            let inspected = focus.and_then(|xid| super::dialog::window_for_x11(xid.into()));
            crate::hotkey_service::dispatch_hotkey_action(hotkey, inspected)
        });
        // Keep the UI receiver with the service, never on the X11 thread.
        *self.guard.borrow_mut() = Some(guard);
        std::thread::spawn(move || {
            let mut pressed = false;
            while !stop.load(Ordering::Acquire) {
                match connection.poll_for_event() {
                    Ok(Some(x11rb::protocol::Event::KeyPress(event)))
                        if event.detail == keycode =>
                    {
                        if !detectable || !pressed {
                            // Activating the grab sent our window a FocusOut
                            // (mode NotifyGrab), so `focused_window()` is usually
                            // empty. The server's input focus does not move.
                            let focus = connection
                                .get_input_focus()
                                .ok()
                                .and_then(|cookie| cookie.reply().ok())
                                .map(|reply| reply.focus);
                            sender.send(focus);
                        }
                        pressed = true;
                    }
                    Ok(Some(x11rb::protocol::Event::KeyRelease(event)))
                        if event.detail == keycode =>
                    {
                        pressed = false;
                    }
                    Ok(Some(_)) => {}
                    Ok(None) => std::thread::sleep(std::time::Duration::from_millis(10)),
                    Err(_) => break,
                }
            }
            // Dropping the connection releases all grabs, including partial failures.
        });
        Ok(())
    }
}
