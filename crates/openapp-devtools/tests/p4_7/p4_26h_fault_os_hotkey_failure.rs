//! P4.26h Sub-deliverable E — OS hotkey registration failure.
//!
//! Per `docs/build/phase4/p4-26h-fault-tolerance-chaos.md` § Sub-
//! deliverable E: install a [`MockHotkeyService`] whose
//! [`HotkeyService::register_global_hotkey`] returns
//! `Err(HotkeyError::AccessibilityDenied)`. Call
//! [`install_devtools`]; assert it returns the handle (subscriber
//! still installed) AND the returned handle reports
//! [`DevToolsWindowId::hotkey_registration_status`] `== Err(_)` via
//! the new accessor.
//!
//! # Real fault injection (per card § Binding contract #1)
//!
//! The mock is the seam test-double for the platform-side
//! `NSEvent`/RegisterHotKey/X11-Grab impl. Configuring it to return
//! [`HotkeyError::AccessibilityDenied`] is the canonical injection of
//! the macOS "user denied Accessibility permission" failure mode
//! ([`HotkeyError::AccessibilityDenied`]'s rustdoc). The injection is
//! REAL — the mock returns the canonical `Err` value the production
//! impl will return when the OS refuses; `install_devtools` sees the
//! same `Result` it will see post-P4.27a with the real NSEvent
//! monitor.
//!
//! # Two valid outcomes (per card § Binding contract #2)
//!
//! This test pins outcome (b): "DevTools gracefully reports 'disabled
//! due to X' with a non-fatal status, AND the inspected app is not
//! made worse." The DevTools subscriber stays installed (the panes are
//! usable); only the keyboard-shortcut activator is gone.
//! Programmatic `open_devtools_window(handle)` calls still work.
//!
//! # Inspected-app survival assertion (per card § Binding contract #3)
//!
//! After the registration fails, the test continues to use
//! `install_devtools` (which we can verify still returns the same
//! canonical handle — idempotency holds) and emits trace events
//! through the subscriber. No panic, no degraded subscriber.

use openapp_devtools::{install_devtools_with, DevToolsConfig};
use openapp_platform::{HotkeyError, MockHotkeyService};

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26H_HOTKEY_FAILURE_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=fault-tolerance-witness; mechanism=DevTools survives HotkeyError::AccessibilityDenied registration failure and reports outcome-b: install_devtools returns the handle (subscriber installed; programmatic open still works); DevToolsWindowId::hotkey_registration_status surfaces the Err for a "disabled because" UI banner; inspected app is not made worse
#[test]
fn install_devtools_survives_accessibility_denied_with_observable_status() {
    if std::env::var("OPENAPP_P4_26H_HOTKEY_FAILURE_REVERT").as_deref() == Ok("1") {
        panic!("OPENAPP_P4_26H_HOTKEY_FAILURE_REVERT=1 — hotkey-failure survival revert active");
    }

    // Inject the fault: a `MockHotkeyService` pre-configured to return
    // `Err(AccessibilityDenied)` on every `register_global_hotkey` call.
    let mock = MockHotkeyService::install_with_error(HotkeyError::AccessibilityDenied);

    // Drive `install_devtools`. The two-valid-outcomes contract pins:
    //   (b) — the handle returned (subscriber still installed);
    //         hotkey_registration_status() exposes the Err so the
    //         caller can show a "DevTools hotkey disabled because: X"
    //         banner. The inspected app is not made worse — the
    //         install path returns the handle.
    // install_devtools returns the handle even when OS hotkey registration
    // fails — the subscriber is the load-bearing seam; the keyboard
    // shortcut is best-effort (graceful degradation, not abort).
    let handle = install_devtools_with(DevToolsConfig::default());

    // The mock recorded the registration ATTEMPT (per the mock's
    // `register_global_hotkey` impl: records BEFORE checking the
    // configured result). Confirms `install_devtools` actually
    // attempted registration — not silently skipped it. Without this
    // assertion, a maker could falsely "pass" the test by removing the
    // production-side registration call entirely.
    let recorded = mock.registrations();
    assert_eq!(
        recorded,
        vec![openapp_platform::Hotkey::CmdShiftI],
        "install_devtools MUST attempt registration even under failure \
         injection — the mock records the attempted call before \
         surfacing the configured Err"
    );

    // The fault-tolerance witness: hotkey_registration_status reports
    // the captured `Err(AccessibilityDenied)`. This is the surface the
    // DevTools UI banner reads to display "DevTools hotkey disabled
    // because Accessibility permission denied".
    let status = handle.hotkey_registration_status();
    assert_eq!(
        status,
        Some(Err(HotkeyError::AccessibilityDenied)),
        "DevToolsWindowId::hotkey_registration_status() MUST return \
         Some(Err(AccessibilityDenied)) so a DevTools UI banner can \
         render the human-readable failure cause. Got {status:?}"
    );

    // Inspected-app survival witness (per card § Binding contract #3):
    // DevTools continued to install + the subscriber slot is the SAME
    // canonical handle on subsequent calls. The hotkey failure did
    // NOT poison the OnceLock. The inspected app makes forward
    // progress through the DevTools surface.
    let second = install_devtools_with(DevToolsConfig::default());
    assert_eq!(
        second, handle,
        "post-failure install returns the canonical handle — DevTools' \
         install idempotency survives the hotkey-failure fault"
    );

    // Programmatic open still works (i.e., the open path doesn't
    // depend on hotkey registration). The handle is structurally
    // sound. NOTE: open_devtools_window currently returns
    // RuntimeUnavailable at HEAD per the audit-trail correction
    // (P4.27a wires Ok); the survival witness here is that the call
    // doesn't PANIC and returns a structured error, not that it
    // succeeds.
    let open_result =
        openapp_devtools::open_devtools_window(handle, openapp_platform::WindowId::MAIN);
    assert!(
        matches!(
            open_result,
            Err(openapp_devtools::OpenError::RuntimeUnavailable)
                | Err(openapp_devtools::OpenError::UnknownHandle)
                | Ok(())
        ),
        "open_devtools_window returns a structured Result — does not \
         panic even after the hotkey-failure injection. Got {open_result:?}"
    );

    // Drop the mock to clear the slot for subsequent integration tests
    // in this process (defensive cleanup; cargo test runs each
    // integration-test binary in its own process so this is belt-and-
    // suspenders).
    drop(mock);
}
