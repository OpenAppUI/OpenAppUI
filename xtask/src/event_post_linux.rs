//! XTest injection for the Linux X11 native probes; unavailable on Wayland.
use crate::TestError;
use x11rb::connection::Connection;
use x11rb::protocol::{xproto::ConnectionExt as _, xtest::ConnectionExt as _};
/// Send the same WM_DELETE_WINDOW request as a window-manager close button.
pub fn close(window: u32) -> Result<(), TestError> {
    let (connection, _) = x11rb::connect(None).map_err(|e| TestError::Other(e.to_string()))?;
    let atom = |name: &[u8]| {
        connection
            .intern_atom(false, name)
            .map_err(|e| TestError::Other(e.to_string()))?
            .reply()
            .map(|reply| reply.atom)
            .map_err(|e| TestError::Other(e.to_string()))
    };
    let protocol = atom(b"WM_PROTOCOLS")?;
    let delete = atom(b"WM_DELETE_WINDOW")?;
    let event = x11rb::protocol::xproto::ClientMessageEvent::new(
        32,
        window,
        protocol,
        [delete, x11rb::CURRENT_TIME, 0, 0, 0],
    );
    connection
        .send_event(
            false,
            window,
            x11rb::protocol::xproto::EventMask::NO_EVENT,
            event,
        )
        .map_err(|e| TestError::Other(e.to_string()))?
        .check()
        .map_err(|e| TestError::Other(e.to_string()))?;
    connection
        .flush()
        .map_err(|e| TestError::Other(e.to_string()))
}
/// Focus a native X11 window and inject one keysym press/release pair.
pub fn key(window: u32, keysym: u32) -> Result<(), TestError> {
    let (connection, _) = x11rb::connect(None).map_err(|e| TestError::Other(e.to_string()))?;
    let setup = connection.setup();
    let mapping = connection
        .get_keyboard_mapping(setup.min_keycode, setup.max_keycode - setup.min_keycode + 1)
        .map_err(|e| TestError::Other(e.to_string()))?
        .reply()
        .map_err(|e| TestError::Other(e.to_string()))?;
    let code = mapping
        .keysyms
        .chunks(usize::from(mapping.keysyms_per_keycode))
        .position(|row| row.contains(&keysym))
        .and_then(|index| u8::try_from(index).ok())
        .and_then(|index| setup.min_keycode.checked_add(index))
        .ok_or_else(|| TestError::Other(format!("keysym {keysym:x} has no keycode")))?;
    connection
        .set_input_focus(
            x11rb::protocol::xproto::InputFocus::PARENT,
            window,
            x11rb::CURRENT_TIME,
        )
        .map_err(|e| TestError::Other(e.to_string()))?
        .check()
        .map_err(|e| TestError::Other(e.to_string()))?;
    for kind in [
        x11rb::protocol::xproto::KEY_PRESS_EVENT,
        x11rb::protocol::xproto::KEY_RELEASE_EVENT,
    ] {
        connection
            .xtest_fake_input(kind, code, x11rb::CURRENT_TIME, 0, 0, 0, 0)
            .map_err(|e| TestError::Other(e.to_string()))?
            .check()
            .map_err(|e| TestError::Other(e.to_string()))?;
    }
    connection
        .flush()
        .map_err(|e| TestError::Other(e.to_string()))
}

/// Inject a chord while the X11 root, rather than OpenApp, has keyboard focus.
pub fn global_chord(keysyms: &[u32]) -> Result<(), TestError> {
    chord(None, keysyms, std::time::Duration::ZERO)
}

/// Focus `window`, or the X11 root when `None`, and inject a chord, waiting `hold`
/// after each key goes down as a person does.
pub fn chord(
    window: Option<u32>,
    keysyms: &[u32],
    hold: std::time::Duration,
) -> Result<(), TestError> {
    let (connection, screen) = x11rb::connect(None).map_err(|e| TestError::Other(e.to_string()))?;
    let setup = connection.setup();
    let mapping = connection
        .get_keyboard_mapping(setup.min_keycode, setup.max_keycode - setup.min_keycode + 1)
        .map_err(|e| TestError::Other(e.to_string()))?
        .reply()
        .map_err(|e| TestError::Other(e.to_string()))?;
    let codes: Result<Vec<_>, _> = keysyms
        .iter()
        .map(|keysym| {
            mapping
                .keysyms
                .chunks(usize::from(mapping.keysyms_per_keycode))
                .position(|row| row.contains(keysym))
                .and_then(|index| u8::try_from(index).ok())
                .and_then(|index| setup.min_keycode.checked_add(index))
                .ok_or_else(|| TestError::Other(format!("missing keysym {keysym:x}")))
        })
        .collect();
    let codes = codes?;
    connection
        .set_input_focus(
            x11rb::protocol::xproto::InputFocus::PARENT,
            window.unwrap_or(setup.roots[screen].root),
            x11rb::CURRENT_TIME,
        )
        .map_err(|e| TestError::Other(e.to_string()))?
        .check()
        .map_err(|e| TestError::Other(e.to_string()))?;
    for (kind, codes) in [
        (x11rb::protocol::xproto::KEY_PRESS_EVENT, codes.clone()),
        (
            x11rb::protocol::xproto::KEY_RELEASE_EVENT,
            codes.into_iter().rev().collect(),
        ),
    ] {
        for code in codes {
            connection
                .xtest_fake_input(kind, code, x11rb::CURRENT_TIME, 0, 0, 0, 0)
                .map_err(|e| TestError::Other(e.to_string()))?
                .check()
                .map_err(|e| TestError::Other(e.to_string()))?;
            if kind == x11rb::protocol::xproto::KEY_PRESS_EVENT {
                std::thread::sleep(hold);
            }
        }
    }
    connection
        .flush()
        .map_err(|e| TestError::Other(e.to_string()))
}
