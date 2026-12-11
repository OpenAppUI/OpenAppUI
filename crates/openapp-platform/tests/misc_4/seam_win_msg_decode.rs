//! Windows-port Wave 2 (svc-03 / WIN-MSGWIN): the pure decision table behind
//! the message window's reactive channels, driven on every host with plain
//! integers. The Windows side pins these constants against `windows-rs` at
//! compile time and the live arm (`seam_win_message_window_live.rs`,
//! `cfg(windows)`) drives the real `WndProc`; this file owns the routing.
//!
//! Plan: `docs/build/windows-port/INDEX.md` (Wave 2, svc-03).

use openapp_platform::windows::msg_decode::{
    decode, wide_nul_terminated_to_string, Decoded, PowerPhase, SettingChange, TrayMessage,
    PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND, PBT_APMSUSPEND, WM_HOTKEY, WM_OPENAPP_TRAY,
    WM_POWERBROADCAST, WM_SETTINGCHANGE,
};

/// A reader that must never be consulted (every non-`WM_SETTINGCHANGE` arm).
fn no_read(ptr: isize) -> Option<Vec<u16>> {
    panic!("wide_at consulted for lparam {ptr:#x} on a message that carries no string")
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[test]
fn power_broadcast_codes_map_to_sleep_and_wake() {
    assert_eq!(
        decode(WM_POWERBROADCAST, PBT_APMSUSPEND, 0, None, &no_read),
        Decoded::Power(PowerPhase::WillSleep)
    );
    assert_eq!(
        decode(WM_POWERBROADCAST, PBT_APMRESUMESUSPEND, 0, None, &no_read),
        Decoded::Power(PowerPhase::DidWake)
    );
    assert_eq!(
        decode(WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC, 0, None, &no_read),
        Decoded::Power(PowerPhase::DidWake)
    );
    // PBT_APMPOWERSTATUSCHANGE (battery/AC flip) is not a sleep transition.
    assert_eq!(
        decode(WM_POWERBROADCAST, 0x000A, 0, None, &no_read),
        Decoded::Ignored
    );
}

#[test]
fn setting_change_reads_the_section_through_the_supplied_reader() {
    let buf = wide("intl");
    // Any non-zero token stands in for the pointer; the reader maps it.
    let token = 0x7f00_0000_isize;
    let reader = |ptr: isize| (ptr == token).then(|| buf.clone());
    assert_eq!(
        decode(WM_SETTINGCHANGE, 0, token, None, &reader),
        Decoded::SettingChange(SettingChange {
            section: "intl".into()
        })
    );
    // Null lparam: a section-less change, the reader is not consulted.
    assert_eq!(
        decode(WM_SETTINGCHANGE, 0, 0, None, &no_read),
        Decoded::SettingChange(SettingChange {
            section: String::new()
        })
    );
    // A reader that yields nothing degrades to an empty section, not a panic.
    assert_eq!(
        decode(WM_SETTINGCHANGE, 0, token, None, &|_| None),
        Decoded::SettingChange(SettingChange {
            section: String::new()
        })
    );
}

#[test]
fn tray_callback_splits_uid_and_low_word_mouse_message() {
    // Legacy Shell_NotifyIconW layout: wparam = uID, LOWORD(lparam) = message.
    assert_eq!(
        decode(WM_OPENAPP_TRAY, 7, 0x0205, None, &no_read),
        Decoded::Tray(TrayMessage {
            uid: 7,
            mouse_msg: 0x0205
        })
    );
    // Version4 assigns that high word to the identifier, while the event
    // remains the low word and wParam no longer names the icon.
    assert_eq!(
        decode(WM_OPENAPP_TRAY, 1, 0x1234_0202, None, &no_read),
        Decoded::Tray(TrayMessage {
            uid: 0x1234,
            mouse_msg: 0x0202
        })
    );
}

#[test]
fn hotkey_carries_its_registration_id() {
    assert_eq!(
        decode(WM_HOTKEY, 42, 0, None, &no_read),
        Decoded::Hotkey(42)
    );
}

#[test]
fn taskbar_created_is_the_dynamic_id_only_when_registered() {
    let id = 0xC0A1;
    assert_eq!(
        decode(id, 0, 0, Some(id), &no_read),
        Decoded::TaskbarCreated
    );
    assert_eq!(decode(id, 0, 0, None, &no_read), Decoded::Ignored);
    assert_eq!(decode(id, 0, 0, Some(id + 1), &no_read), Decoded::Ignored);
}

#[test]
fn unrelated_messages_are_ignored() {
    for msg in [
        0x000F_u32, /* WM_PAINT */
        0x0001,     /* WM_CREATE */
        0x0201,     /* WM_LBUTTONDOWN */
    ] {
        assert_eq!(decode(msg, 5, 5, Some(0xC0A1), &no_read), Decoded::Ignored);
    }
}

#[test]
fn wide_conversion_stops_at_nul_and_survives_missing_terminator() {
    assert_eq!(wide_nul_terminated_to_string(&wide("Policy")), "Policy");
    let mut with_garbage = wide("intl");
    with_garbage.extend("garbage".encode_utf16());
    assert_eq!(wide_nul_terminated_to_string(&with_garbage), "intl");
    let unterminated: Vec<u16> = "ImmersiveColorSet".encode_utf16().collect();
    assert_eq!(
        wide_nul_terminated_to_string(&unterminated),
        "ImmersiveColorSet"
    );
    assert_eq!(wide_nul_terminated_to_string(&[]), "");
    // A lone surrogate is replaced, never a panic.
    assert_eq!(wide_nul_terminated_to_string(&[0xD800, 0]), "\u{FFFD}");
}

#[test]
fn power_phase_defaults_to_active() {
    assert_eq!(PowerPhase::default(), PowerPhase::Active);
}

#[test]
fn version4_tray_uid_is_in_lparam_high_word_not_coordinate_wparam() {
    use openapp_platform::windows::msg_decode::{decode, Decoded, WM_OPENAPP_TRAY};
    let coordinates = (456usize << 16) | 123;
    let notification = (7isize << 16) | 0x007b;
    let Decoded::Tray(message) =
        decode(WM_OPENAPP_TRAY, coordinates, notification, None, &|_| None)
    else {
        panic!("native tray callback must decode");
    };
    assert_eq!(
        message.uid, 7,
        "version4 WPARAM is coordinates, not the icon identifier"
    );
    assert_eq!(message.mouse_msg, 0x007b);
}

// SEAM-TEST-TAXONOMY: kind=mechanism-witness; mechanism=WM_SYSCOLORCHANGE routes through the existing settings event without dereferencing a nonexistent section payload
#[test]
fn chosen_system_color_change_uses_the_existing_settings_refresh_channel() {
    assert_eq!(
        decode(0x0015, 0, 0x7f00, None, &no_read),
        Decoded::SettingChange(SettingChange {
            section: "SystemColors".into()
        }),
    );
}
