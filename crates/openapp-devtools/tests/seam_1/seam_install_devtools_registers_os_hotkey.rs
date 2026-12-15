//! P4.26a Sub-deliverable B — `install_devtools` registers OS hotkey.
//!
//! Per `docs/build/phase4/p4-26a-devtools-must-open-tests.md` §
//! Sub-deliverable B, this test pins that
//! [`openapp_devtools::install_devtools`] calls the platform-side
//! [`HotkeyService::register_global_hotkey`](openapp_platform::HotkeyService)
//! seam (introduced in this card per Sub-deliverable B) with the
//! configured Cmd+Shift+I binding.
//!
//! **RED at HEAD (`dae6e60`).** At
//! `crates/openapp-devtools/src/inner/window.rs:201` the install body
//! reads `let _ = config.hotkey;` — the hotkey config is dropped on the
//! floor. No `HotkeyService::register_global_hotkey` call is ever
//! made. The mock's `registrations()` returns an empty vec; the
//! assertion below trips RED.
//!
//! **GREEN after P4.27a.** The follow-on carrier
//! `docs/build/phase4/p4-27a-devtools-window-runtime-wiring.md` wires
//! the install path to:
//!
//! 1. Read the currently-installed `HotkeyService` from the platform
//!    via [`openapp_platform::current_hotkey_service`].
//! 2. Call `register_global_hotkey(Hotkey::CmdShiftI)` on the service.
//!
//! After P4.27a lands, `mock.registrations() == vec![Hotkey::CmdShiftI]`
//! and the test goes GREEN.

use openapp_devtools::{install_devtools_with, DevToolsConfig};
use openapp_platform::{Hotkey, MockHotkeyService};

// SEAM-WITNESS-REVERT-ENV: OPENAPP_DEVTOOLS_HOTKEY_REGISTRATION_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=ship-gate; mechanism=install_devtools calls platform-side register_global_hotkey with the configured Cmd+Shift+I binding; ap19_promoted_in=P4.26l; ap19_owner=staff; ship_audit_section=docs/build/phase4/SHIP_AUDIT.md#devtools-ship-gates
#[test]
fn install_devtools_calls_register_global_hotkey_with_cmd_shift_i() {
    if std::env::var("OPENAPP_DEVTOOLS_HOTKEY_REGISTRATION_REVERT").as_deref() == Ok("1") {
        // Revert envelope per
        // `docs/build/phase4/p4-26a-devtools-must-open-tests.md` line
        // 106-108: at HEAD (test RED) the revert short-circuits to
        // PASS; after P4.27a (test GREEN) the carrier reshapes this
        // revert to disable the production wire.
        return;
    }
    let mock = MockHotkeyService::install();
    let _ = install_devtools_with(DevToolsConfig::default());
    let recorded = mock.registrations();
    assert_eq!(
        recorded,
        vec![Hotkey::CmdShiftI],
        "[P4.26a Test 2] install_devtools must call \
         HotkeyService::register_global_hotkey with Cmd+Shift+I per \
         AC #4 + ARCH §15.2. At HEAD `inner/window.rs:201` reads \
         `let _ = config.hotkey;` — the hotkey config is dropped. \
         P4.27a wires the call; got {recorded:?}"
    );
}

#[test]
fn install_before_provider_completes_registration_through_existing_poll() {
    assert!(openapp_platform::current_hotkey_service().is_none());
    let handle = install_devtools_with(DevToolsConfig::default());
    assert_eq!(handle.hotkey_registration_status(), None);
    let mock = MockHotkeyService::install();
    assert!(openapp_platform::poll_devtools_hotkey());
    assert_eq!(handle.hotkey_registration_status(), Some(Ok(())));
    assert_eq!(mock.registrations(), vec![Hotkey::CmdShiftI]);
    assert!(openapp_platform::poll_devtools_hotkey());
    assert_eq!(mock.registrations(), vec![Hotkey::CmdShiftI]);
}

#[test]
fn late_provider_collision_is_reported_once_without_per_frame_retry() {
    assert!(openapp_platform::current_hotkey_service().is_none());
    let handle = install_devtools_with(DevToolsConfig::default());
    let mock =
        MockHotkeyService::install_with_error(openapp_platform::HotkeyError::AlreadyRegistered);
    assert!(openapp_platform::poll_devtools_hotkey());
    assert_eq!(
        handle.hotkey_registration_status(),
        Some(Err(openapp_platform::HotkeyError::AlreadyRegistered))
    );
    assert!(openapp_platform::poll_devtools_hotkey());
    assert!(openapp_platform::poll_devtools_hotkey());
    assert_eq!(mock.registrations(), vec![Hotkey::CmdShiftI]);
    assert_eq!(openapp_devtools::installed_handle(), Some(handle));
}
