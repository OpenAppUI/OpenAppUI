//! **A focused password field turns on the OS keystroke protection.**
//!
//! `password(true)` masks the text and turns input methods off. On macOS a
//! secure field also turns on secure event input (`EnableSecureEventInput`),
//! which keeps other processes from reading the keystrokes typed into it; the
//! runtime only sent a password hint winit ignores on macOS. Secure input is
//! on exactly while a password field has focus in the focused window: it goes
//! off when focus moves to an ordinary field, when the window loses focus and
//! when the window closes. Windows has no application-level equivalent; on
//! Linux, Wayland receives the password hint and X11 has nothing.
//!
//! The platform window handle is the runtime's real window sink here; the
//! platform's own state and (on macOS) the OS's answer are read back.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::rc::Rc;
use std::sync::Once;

use openapp::{column, text_field, EditHistory, WidgetApp, WindowId};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::window::{
    empty_window_handle_for_test_support, notify_window_close_observers_for_test_support,
    os_secure_keyboard_input_for_test_support, secure_keyboard_input_active_for_test_support,
    set_focused_window_for_test_support,
};
use openapp_test_worker::on_main;

fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(openapp::install_default_factories);
}

fn ticks(harness: &mut HeadlessHarness<WidgetApp>, n: usize) {
    for _ in 0..n {
        let _ = harness.tick();
    }
}

fn empty() -> EditHistory<openapp::GapBuffer> {
    EditHistory::new(openapp::GapBuffer::from(String::new()))
}

/// The platform's state and, where the OS can answer, the OS's.
fn secure(expected: bool, when: &str) {
    assert_eq!(
        secure_keyboard_input_active_for_test_support(),
        expected,
        "secure keyboard input must be {} {when}",
        if expected { "ON" } else { "OFF" }
    );
    // The OS answers for the whole login session: another process (a
    // terminal's secure keyboard entry, a password manager) may hold it on,
    // so only the "on" answer is this process's.
    if expected && let Some(os) = os_secure_keyboard_input_for_test_support() {
        assert!(os, "the OS must report secure event input on {when}");
    }
}

#[test]
fn secure_input_follows_password_focus() {
    on_main(|| {
        install_defaults();
        let password = text_field(empty()).password(true);
        let password_handle = password.handle();
        let plain = text_field(empty());
        let plain_handle = plain.handle();
        let app = WidgetApp::new_once(|| {
            WidgetApp::root(column().child(password.build()).child(plain.build()))
        });
        let mut harness = openapp_widgets_testkit::MountSpec::new(DEFAULT_SIZE)
            .unpainted()
            .install(app);
        ticks(&mut harness, 3);
        // The runtime publishes to the platform window handle, as in a live window.
        harness
            .app_mut()
            .inner_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("runtime for MAIN")
            .bind_window_sink(Rc::new(empty_window_handle_for_test_support(
                WindowId::MAIN,
            )));
        set_focused_window_for_test_support(Some(WindowId::MAIN));
        ticks(&mut harness, 1);
        secure(false, "before any field has focus");

        let password_id = password_handle.widget_id().expect("password field mounted");
        let plain_id = plain_handle.widget_id().expect("plain field mounted");

        // Focus the password field.
        let _ = harness.click(password_id);
        ticks(&mut harness, 2);
        secure(
            true,
            "while a password field has focus in the focused window",
        );

        // The window loses focus (the user switches apps), then regains it.
        set_focused_window_for_test_support(None);
        secure(
            false,
            "while the window holding the password field is not focused",
        );
        set_focused_window_for_test_support(Some(WindowId::MAIN));
        secure(
            true,
            "when the window with the focused password field is focused again",
        );

        // Focus moves to the ordinary field below.
        let _ = harness.click(plain_id);
        ticks(&mut harness, 2);
        secure(false, "once focus is on an ordinary field");

        // Back to the password field, then the window closes.
        let _ = harness.click(password_id);
        ticks(&mut harness, 2);
        secure(true, "with the password field focused again");
        notify_window_close_observers_for_test_support(WindowId::MAIN);
        secure(false, "after the window closed");
        set_focused_window_for_test_support(None);
    });
}
