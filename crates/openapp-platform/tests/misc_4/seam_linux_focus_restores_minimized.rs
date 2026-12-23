//! `WindowHandle::focus` on a minimized X11 window asks the window manager to
//! activate it. The test plays the window manager: it marks the window
//! minimized and listens at the root window for the request.
#![cfg(feature = "__test-support")]

use openapp_geo::Size;
use openapp_paint::Painter;
use openapp_platform::{App, EventResult, NextWake, UiEvent, WindowConfig, WindowHandle, WindowId};
use std::time::{Duration, Instant};
use x11rb::connection::Connection as _;
use x11rb::protocol::xproto::{
    AtomEnum, ChangeWindowAttributesAux, ConnectionExt as _, EventMask, PropMode,
};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

fn atom(connection: &RustConnection, name: &str) -> u32 {
    connection
        .intern_atom(false, name.as_bytes())
        .unwrap()
        .reply()
        .unwrap()
        .atom
}

/// Mark `window` as minimized, as a window manager does.
fn minimize(connection: &RustConnection, window: u32) {
    const ICONIC: u32 = 3;
    let state = atom(connection, "WM_STATE");
    connection
        .change_property32(PropMode::REPLACE, window, state, state, &[ICONIC, 0])
        .unwrap();
    let hidden = atom(connection, "_NET_WM_STATE_HIDDEN");
    connection
        .change_property32(
            PropMode::REPLACE,
            window,
            atom(connection, "_NET_WM_STATE"),
            AtomEnum::ATOM,
            &[hidden],
        )
        .unwrap();
    connection.sync().unwrap();
}

fn activation_requested(connection: &RustConnection, window: u32) -> bool {
    let activate = atom(connection, "_NET_ACTIVE_WINDOW");
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        while let Some(event) = connection.poll_for_event().unwrap() {
            if let Event::ClientMessage(message) = event {
                if message.type_ == activate && message.window == window {
                    return true;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}

struct Probe {
    window: Option<WindowHandle>,
}

impl App for Probe {
    fn window_created(&mut self, _: WindowId, _: &WindowConfig, handle: &WindowHandle) {
        self.window = Some(handle.clone());
    }

    fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
        EventResult::Ignored
    }

    fn draw(&mut self, _: WindowId, _: &mut dyn Painter, _: Size) {
        let handle = self.window.as_ref().unwrap();
        let window = u32::try_from(handle.x11_window().expect("an X11 window")).unwrap();
        let (connection, screen) = x11rb::connect(None).unwrap();
        let root = connection.setup().roots[screen].root;
        minimize(&connection, window);
        connection
            .change_window_attributes(
                root,
                &ChangeWindowAttributesAux::new().event_mask(EventMask::SUBSTRUCTURE_NOTIFY),
            )
            .unwrap();
        connection.sync().unwrap();

        handle.focus();
        let requested = activation_requested(&connection, window);
        if !requested {
            eprintln!("focus() asked for nothing on a minimized window");
        }
        // Same isolated nextest-process convention as window_smoke.rs.
        std::process::exit(i32::from(!requested));
    }

    fn about_to_wait(&mut self) -> NextWake {
        NextWake::Soon
    }
}

// IGNORE: needs an X server (xvfb-run or scripts/with_headless_x11.sh).
#[test]
#[ignore = "requires an X11 display: xvfb-run or scripts/with_headless_x11.sh"]
fn focusing_a_minimized_window_restores_it() {
    if openapp_env::configured("WAYLAND_DISPLAY") || openapp_env::configured("WAYLAND_SOCKET") {
        return;
    }
    openapp_platform::allow_event_loop_off_main_thread_for_test();
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(20));
        eprintln!("the window was never drawn");
        std::process::exit(2);
    });
    let config = WindowConfig::default().title("Focus").size(Size {
        width: 320.0,
        height: 240.0,
    });
    openapp_platform::run_app(config, Probe { window: None }).expect("run the focus probe");
    panic!("the probe ends in its first draw");
}
