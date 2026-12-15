//! Multi-window lifecycle fix — DevTools close/reopen/toggle witnesses.
//!
//! Pins the three user-facing defects the window-close observer fan-out
//! closes:
//!
//! 1. **Reopen-after-close.** Pre-fix `DEVTOOLS_OPENED_WINDOW_ID` was a
//!    first-write-wins `OnceLock`; closing the DevTools window (red
//!    traffic-light) left the stale id in place, so the idempotency
//!    guard in `open_devtools_window` turned every subsequent open into
//!    a no-op — DevTools could never reopen in the same process. Now
//!    the platform's window-close observer resets the cell and reopen
//!    mints a fresh window.
//! 2. **Hotkey toggle.** Pre-fix the hotkey chain was open-only. Now
//!    the per-frame poll closes the DevTools window when it is open
//!    (enqueues a close-by-id on the platform's deferred queue) and
//!    opens it when it is not.
//! 3. **Identity keying.** An UNRELATED window's teardown must not
//!    disturb the DevTools opened-window cell.
//!
//! Harness: the production __test-support dispatcher
//! (`install_production_dispatcher_for_test_support`) routes
//! `WindowHandle::open`; the platform teardown (which requires a live
//! winit loop) is simulated via
//! `notify_window_close_observers_for_test_support` — the EXACT fan-out
//! `OpenAppHandler::teardown_window` performs on both close paths.
//!
//! nextest runs each `#[test]` in its own process, so the
//! process-global DevTools statics (`INSTALLED`,
//! `DEVTOOLS_OPENED_WINDOW_ID`, the hotkey flag) are per-test fresh.

use std::num::NonZeroU64;

use openapp_devtools::{install_devtools_with, open_devtools_window, DevToolsConfig};
use openapp_platform::window::{
    install_production_dispatcher_for_test_support, notify_window_close_observers_for_test_support,
    open_window_request_count_for_test_support, pending_close_count_for_test_support,
    pending_close_ids_for_test_support,
};
use openapp_platform::WindowId;

/// Boot the minimal inspected app + dispatcher and install DevTools.
/// Returns the harness guard pair (kept alive by the caller) + handle.
fn boot() -> (impl Sized, impl Sized, openapp_devtools::DevToolsWindowId) {
    let dispatcher_guard = install_production_dispatcher_for_test_support();
    let body = || openapp_widget::WidgetApp::root(openapp_widgets::text("hello"));
    let app = openapp_widget::WidgetApp::new(body);
    let harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = openapp_platform::headless::DEFAULT_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    let handle = install_devtools_with(DevToolsConfig::default());
    (dispatcher_guard, harness, handle)
}

// SEAM-TEST-TAXONOMY: cell=D8 × L3; kind=mechanism-witness; mechanism=devtools-window-close-observer-resets-cell-so-reopen-mints-a-fresh-window
#[test]
fn devtools_window_reopens_after_close() {
    let (_dg, _h, handle) = boot();

    // First open: records the opened window id.
    assert_eq!(
        open_devtools_window(handle, openapp_platform::WindowId::MAIN),
        Ok(())
    );
    let first_id =
        openapp_devtools::devtools_opened_window_id().expect("first open records the window id");
    let opens_after_first = open_window_request_count_for_test_support();
    assert_eq!(opens_after_first, 1, "first open mints one window request");

    // Idempotency guard still holds while the window is open: a second
    // open is a no-op (no second window request).
    assert_eq!(
        open_devtools_window(handle, openapp_platform::WindowId::MAIN),
        Ok(())
    );
    assert_eq!(
        open_window_request_count_for_test_support(),
        1,
        "open while already open must stay a no-op"
    );

    // Simulate the platform tearing the DevTools window down (the exact
    // observer fan-out both the OS close and the programmatic drain run).
    notify_window_close_observers_for_test_support(first_id);
    assert_eq!(
        openapp_devtools::devtools_opened_window_id(),
        None,
        "the close observer must reset the opened-window cell — pre-fix \
         the OnceLock kept the stale id and reopen was impossible"
    );

    // Reopen: must mint a FRESH window (new request, new id).
    assert_eq!(
        open_devtools_window(handle, openapp_platform::WindowId::MAIN),
        Ok(()),
        "reopen after close must succeed"
    );
    let second_id =
        openapp_devtools::devtools_opened_window_id().expect("reopen records a fresh window id");
    assert_eq!(
        open_window_request_count_for_test_support(),
        2,
        "reopen must mint a second real window request (not the \
         idempotent no-op the stale OnceLock produced)"
    );
    assert_ne!(
        second_id, first_id,
        "window ids are never reused within a session — the reopened \
         DevTools window must be a genuinely new window"
    );
}

// SEAM-TEST-TAXONOMY: cell=D8 × L3; kind=mechanism-witness; mechanism=devtools-hotkey-toggles-close-when-open-and-reopen-after-teardown
#[test]
fn hotkey_toggles_devtools_window_closed_then_open_again() {
    let (_dg, _h, handle) = boot();
    // Establish the platform's actual focused-window input through its
    // existing test seam.
    openapp_platform::window::set_focused_window_for_test_support(Some(WindowId::MAIN));

    // Press 1 (via the production poll seam openapp_widget::WidgetApp::about_to_wait
    // drives): DevTools is not open → the poll opens it.
    openapp_devtools::signal_hotkey(openapp_platform::focused_window());
    assert!(openapp_platform::poll_devtools_hotkey());
    let open_id = openapp_devtools::devtools_opened_window_id().expect("press 1 opens the window");
    assert_eq!(open_window_request_count_for_test_support(), 1);
    assert_eq!(pending_close_count_for_test_support(), 0);

    // Press 2: DevTools IS open → the poll enqueues a close-by-id on
    // the platform's deferred-close queue (pre-fix: another no-op open;
    // the shortcut could never close the window).
    openapp_devtools::signal_hotkey(openapp_platform::focused_window());
    assert!(openapp_platform::poll_devtools_hotkey());
    assert_eq!(
        pending_close_count_for_test_support(),
        1,
        "the second hotkey press must enqueue a close request for the \
         open DevTools window (toggle semantics)"
    );
    assert_eq!(
        pending_close_ids_for_test_support(),
        vec![open_id],
        "the toggle's close request must target the OPEN DevTools \
         window's id — not some stale or unrelated window"
    );
    assert_eq!(
        open_window_request_count_for_test_support(),
        1,
        "the second press must NOT mint another open request"
    );

    // The platform drain tears the window down (simulated) → cell reset.
    notify_window_close_observers_for_test_support(open_id);
    assert_eq!(openapp_devtools::devtools_opened_window_id(), None);

    // Press 3: DevTools is closed again → the poll reopens it.
    openapp_devtools::signal_hotkey(openapp_platform::focused_window());
    assert!(openapp_platform::poll_devtools_hotkey());
    assert_eq!(
        open_window_request_count_for_test_support(),
        2,
        "press 3 after the close completed must REOPEN (fresh window \
         request)"
    );
    assert!(openapp_devtools::devtools_opened_window_id().is_some());
    assert_eq!(
        open_devtools_window(handle, openapp_platform::WindowId::MAIN),
        Ok(()),
        "handle stays valid"
    );
}

// SEAM-TEST-TAXONOMY: cell=D8 × L3; kind=mechanism-witness; mechanism=unrelated-window-close-keys-on-identity-and-leaves-devtools-cell-intact
#[test]
fn unrelated_window_close_does_not_reset_devtools_cell() {
    let (_dg, _h, handle) = boot();

    assert_eq!(
        open_devtools_window(handle, openapp_platform::WindowId::MAIN),
        Ok(())
    );
    let devtools_id = openapp_devtools::devtools_opened_window_id().expect("open records id");

    // Some OTHER window of the inspected app closes.
    let unrelated = WindowId::from_raw(NonZeroU64::new(devtools_id.raw().get() + 999).unwrap());
    notify_window_close_observers_for_test_support(unrelated);

    assert_eq!(
        openapp_devtools::devtools_opened_window_id(),
        Some(devtools_id),
        "an unrelated window's teardown must not disturb the DevTools \
         opened-window cell (compare-exchange keys on the closed id)"
    );
}
