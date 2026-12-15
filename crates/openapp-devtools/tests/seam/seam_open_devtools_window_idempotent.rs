//! P4.27a fix2 — `open_devtools_window` is idempotent under repeated
//! invocation with the same canonical handle.
//!
//! # Why this test exists
//!
//! Discovered via manual macOS spot-check 2026-05-19 (user testing
//! `cargo run -p counter --features devtools`): pressing Cmd+Shift+I
//! once correctly opened the DevTools window; pressing Cmd+Shift+I
//! again opened a SECOND, white/empty DevTools window. Root cause
//! traced to two cooperating defects:
//!
//! 1. `open_devtools_window` minted a new `WindowHandle::open(...)`
//!    on every successful call, with no "is one already open?" guard.
//! 2. The counter binary's per-window-body factory at
//!    `examples/counter/src/lib.rs:262-275` branches on
//!    `devtools_opened_window_id() == Some(window_id)` — but
//!    `DEVTOOLS_OPENED_WINDOW_ID` is a `OnceLock` (first-write-wins),
//!    so the SECOND DevTools window's WindowId is never recorded; the
//!    factory match falls through to the empty `Box::new(column())`
//!    placeholder. That's why the 2nd window rendered white.
//!
//! Fix at `crates/openapp-devtools/src/inner/window.rs::open_devtools_window`:
//! a Some-check on `DEVTOOLS_OPENED_WINDOW_ID` returns `Ok(())`
//! immediately if a DevTools window has already been minted, without
//! enqueueing another `WindowHandle::open` request.
//!
//! v0.1 scope: subsequent Cmd+Shift+I presses are no-ops once the
//! DevTools window is open. Toggle (close on second press) and
//! reopen-after-close are v0.2 territory; tracked as a follow-on in
//! the P4.27a impl doc § "Hand-back to staff".
//!
//! # What this test pins
//!
//! After install + first `open_devtools_window(handle, openapp_platform::WindowId::MAIN)`:
//! - Return: `Ok(())` ✓
//! - `openapp_platform::window::open_window_request_count_for_test_support()` → 1
//!
//! After SECOND `open_devtools_window(handle, openapp_platform::WindowId::MAIN)` (idempotency contract):
//! - Return: `Ok(())` ✓ (no error; idempotent)
//! - `open_window_request_count_for_test_support()` → STILL 1 (no
//!   second `WindowHandle::open` was enqueued; the platform-side
//!   pending-creation queue did NOT grow)
//!
//! Pre-fix2 behavior (RED-equivalent): the second `open_devtools_window`
//! call would increment the counter to 2. The fix is the load-bearing
//! mechanism this test witnesses.

use openapp_devtools::{install_devtools_with, open_devtools_window, DevToolsConfig};

// SEAM-WITNESS-REVERT-ENV: OPENAPP_DEVTOOLS_OPEN_IDEMPOTENT_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L3; kind=mechanism-witness; mechanism=open_devtools_window second call returns Ok(()) without enqueueing a second WindowHandle::open (idempotency under repeated Cmd+Shift+I per P4.27a fix2)
//
// The test body does NOT early-return under REVERT=1 (per the AP#17
// no-masking-revert discipline). Production code at
// `crates/openapp-devtools/src/inner/window.rs::open_devtools_window`
// reads the env var and skips the idempotency early-return when it
// equals "1"; under that condition the second call falls through to
// the real `WindowHandle::open` body, incrementing the counter to 2,
// and the assertion `count_after_second == 1` fails NATURALLY. The
// `audit-mechanism-witness --strict` pass observes a baseline GREEN +
// revert RED for this test, proving the idempotency early-return is
// load-bearing rather than vacuous.
#[test]
fn open_devtools_window_idempotent_under_repeated_cmd_shift_i() {
    let _dispatcher_guard =
        openapp_platform::window::install_production_dispatcher_for_test_support();
    openapp_platform::window::take_open_window_request_count_for_test_support();

    let body = || openapp_widget::WidgetApp::root(openapp_widgets::text("hello"));
    let app = openapp_widget::WidgetApp::new(body);
    let _harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = openapp_platform::headless::DEFAULT_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };

    let handle = install_devtools_with(DevToolsConfig::default());

    // First call: should mint a window and return Ok(()).
    let first = open_devtools_window(handle, openapp_platform::WindowId::MAIN);
    assert_eq!(
        first,
        Ok(()),
        "[P4.27a fix2] first open_devtools_window call must return Ok(()); got {first:?}"
    );
    let count_after_first = openapp_platform::window::open_window_request_count_for_test_support();
    assert_eq!(
        count_after_first, 1,
        "[P4.27a fix2] first open_devtools_window call must enqueue exactly one \
         WindowHandle::open request; counter was {count_after_first}"
    );

    // Second call (the bug surface): must return Ok(()) idempotently
    // without enqueueing a second WindowHandle::open request.
    let second = open_devtools_window(handle, openapp_platform::WindowId::MAIN);
    assert_eq!(
        second,
        Ok(()),
        "[P4.27a fix2] second open_devtools_window call must return Ok(()) idempotently; got {second:?}"
    );
    let count_after_second = openapp_platform::window::open_window_request_count_for_test_support();
    assert_eq!(
        count_after_second, 1,
        "[P4.27a fix2] idempotency contract: second open_devtools_window call must NOT \
         enqueue another WindowHandle::open request. Counter must stay at 1, got {count_after_second}. \
         Pre-fix2 (RED) bug: the counter would be 2; counter binary's per-window-body \
         factory at examples/counter/src/lib.rs:262-275 would have rendered the 2nd \
         window as Box::new(column()) — empty/white — because DEVTOOLS_OPENED_WINDOW_ID \
         is a OnceLock that only records the FIRST WindowId."
    );

    // Third call for good measure — idempotency holds for N>2 too.
    let third = open_devtools_window(handle, openapp_platform::WindowId::MAIN);
    assert_eq!(
        third,
        Ok(()),
        "third call still Ok(()) idempotent; got {third:?}"
    );
    let count_after_third = openapp_platform::window::open_window_request_count_for_test_support();
    assert_eq!(
        count_after_third, 1,
        "[P4.27a fix2] idempotency holds for N calls; counter stayed at 1 (got {count_after_third})"
    );
}
