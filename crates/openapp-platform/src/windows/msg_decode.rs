//! Pure decoding of the Win32 messages the OpenApp message window routes.
//!
//! This file is compiled on every host: it takes the message triple as plain
//! integers (`u32` / `usize` / `isize`, the payload of `WPARAM` / `LPARAM`)
//! and never names a `windows-rs` type, so the decision table is witnessed on
//! the macOS test loop (`tests/misc_4/seam_win_msg_decode.rs`). The Windows
//! arm (`message_window.rs`) pins each constant against the `windows-rs`
//! definition with a compile-time assertion, so the two cannot drift.
//!
//! The one impure input — the wide string `WM_SETTINGCHANGE` passes by
//! pointer in `lparam` — is read through a caller-supplied reader, so the
//! decoder itself performs no dereference.

/// Win32 asks whether the session may end. Approval is not a commit.
pub const WM_QUERYENDSESSION: u32 = 0x0011;
/// Win32 commits (`wparam != 0`) or cancels an earlier session query.
pub const WM_ENDSESSION: u32 = 0x0016;
/// `WM_SETTINGCHANGE`: a system parameter changed; `lparam` points at a
/// NUL-terminated wide string naming the section (`"intl"`, `"Policy"`,
/// `"ImmersiveColorSet"`, …) or is null.
pub const WM_SETTINGCHANGE: u32 = 0x001A;
/// `WM_SYSCOLORCHANGE`: chosen system colors changed; there is no string payload.
pub const WM_SYSCOLORCHANGE: u32 = 0x0015;
/// `WM_POWERBROADCAST`: `wparam` carries a `PBT_*` event code.
pub const WM_POWERBROADCAST: u32 = 0x0218;
/// `WM_HOTKEY`: `wparam` is the id passed to `RegisterHotKey`.
pub const WM_HOTKEY: u32 = 0x0312;
/// First private message id (`WM_APP`).
pub const WM_APP: u32 = 0x8000;
/// The callback message the tray icon (`Shell_NotifyIconW`) posts to
/// the message window. Legacy (`NOTIFYICON_VERSION` 0) layout: `wparam` =
/// icon `uID`, low word of `lparam` = the mouse message (`WM_LBUTTONUP`, …).
pub const WM_OPENAPP_TRAY: u32 = WM_APP + 1;
/// `PBT_APMSUSPEND`: the system is about to sleep.
pub const PBT_APMSUSPEND: usize = 0x0004;
/// `PBT_APMRESUMESUSPEND`: resumed after sleep by user activity.
pub const PBT_APMRESUMESUSPEND: usize = 0x0007;
/// `PBT_APMRESUMEAUTOMATIC`: resumed after sleep (always sent, with or
/// without user activity).
pub const PBT_APMRESUMEAUTOMATIC: usize = 0x0012;
/// Upper bound on the section string read for `WM_SETTINGCHANGE` — every
/// documented section name is a short token; a longer buffer is hostile or
/// corrupt and is cut here rather than walked.
pub const MAX_SETTING_SECTION_UNITS: usize = 256;

/// The power phase the message window's `power` signal carries — the same
/// three-state shape `openapp_platform_services::PowerState` exposes, so the
/// Windows power service maps it 1:1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum PowerPhase {
    /// Initial / steady state.
    #[default]
    Active,
    /// `PBT_APMSUSPEND` received.
    WillSleep,
    /// `PBT_APMRESUMESUSPEND` or `PBT_APMRESUMEAUTOMATIC` received.
    DidWake,
}

/// A message the window received, verbatim (the `raw` event's payload).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RawMessage {
    /// The `WM_*` id.
    pub msg: u32,
    /// `WPARAM` payload.
    pub wparam: usize,
    /// `LPARAM` payload.
    pub lparam: isize,
}

/// A system-settings change: the section name, empty for a parameter change
/// without a string, or `"SystemColors"` for `WM_SYSCOLORCHANGE`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingChange {
    /// The section (`"intl"` = locale, `"ImmersiveColorSet"` = theme, …).
    pub section: String,
}

/// Tray-icon callback payload, normalized from legacy or version-4 Shell layouts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrayMessage {
    /// The icon's `uID`.
    pub uid: u32,
    /// The mouse message that fired (`WM_LBUTTONUP` = `0x0202`, …).
    pub mouse_msg: u32,
}

/// The routed meaning of one message.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Decoded {
    /// Synchronous session-end query; no cleanup occurs at query time.
    SessionQuery,
    /// Synchronous committed/cancelled session end.
    SessionEnd(bool),
    /// `WM_POWERBROADCAST` with a sleep/wake code.
    Power(PowerPhase),
    /// `WM_SETTINGCHANGE` or `WM_SYSCOLORCHANGE`.
    SettingChange(SettingChange),
    /// [`WM_OPENAPP_TRAY`].
    Tray(TrayMessage),
    /// `WM_HOTKEY` with its registration id.
    Hotkey(u32),
    /// The dynamically registered `"TaskbarCreated"` broadcast (Explorer
    /// restarted; tray icons must be re-added).
    TaskbarCreated,
    /// Anything else — forwarded to `DefWindowProcW` untouched.
    Ignored,
}

/// Decode one message. `taskbar_created` is the id `RegisterWindowMessageW(
/// "TaskbarCreated")` returned (`None` before registration); `wide_at` reads
/// the NUL-terminated wide string at a non-null `lparam` (at most
/// [`MAX_SETTING_SECTION_UNITS`] units) and is only consulted for
/// `WM_SETTINGCHANGE`.
pub fn decode(
    msg: u32,
    wparam: usize,
    lparam: isize,
    taskbar_created: Option<u32>,
    wide_at: &dyn Fn(isize) -> Option<Vec<u16>>,
) -> Decoded {
    if let Some(id) = taskbar_created {
        if msg == id {
            return Decoded::TaskbarCreated;
        }
    }
    match msg {
        WM_QUERYENDSESSION => Decoded::SessionQuery,
        WM_ENDSESSION => Decoded::SessionEnd(wparam != 0),
        WM_POWERBROADCAST => match wparam {
            PBT_APMSUSPEND => Decoded::Power(PowerPhase::WillSleep),
            PBT_APMRESUMESUSPEND | PBT_APMRESUMEAUTOMATIC => Decoded::Power(PowerPhase::DidWake),
            _ => Decoded::Ignored,
        },
        WM_SYSCOLORCHANGE => Decoded::SettingChange(SettingChange {
            section: "SystemColors".into(),
        }),
        WM_SETTINGCHANGE => {
            let section = if lparam == 0 {
                String::new()
            } else {
                wide_at(lparam)
                    .map(|units| wide_nul_terminated_to_string(&units))
                    .unwrap_or_default()
            };
            Decoded::SettingChange(SettingChange { section })
        }
        WM_OPENAPP_TRAY => Decoded::Tray(TrayMessage {
            // Version 4 packs a nonzero 16-bit icon ID in HIWORD(lParam),
            // and uses wParam for coordinates. Our native IDs never use zero;
            // legacy messages leave that high word zero and carry ID in wParam.
            uid: match (lparam as usize >> 16) & 0xFFFF {
                0 => wparam as u32,
                id => id as u32,
            },
            mouse_msg: (lparam as usize & 0xFFFF) as u32,
        }),
        WM_HOTKEY => Decoded::Hotkey(wparam as u32),
        _ => Decoded::Ignored,
    }
}

/// Convert a wide buffer to a `String`, stopping at the first NUL (or the
/// end of the buffer), replacing unpaired surrogates.
pub fn wide_nul_terminated_to_string(units: &[u16]) -> String {
    let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end])
}

#[cfg(test)]
mod session_tests {
    use super::*;
    #[test]
    fn session_messages_decode_without_reading_lparam_or_colliding_with_dynamic_channels() {
        let never_read = |_| panic!("session flags are not a string pointer");
        assert_eq!(
            decode(WM_QUERYENDSESSION, 0, 0xC0000001, None, &never_read),
            Decoded::SessionQuery
        );
        assert_eq!(
            decode(WM_ENDSESSION, 0, 0xC0000001, None, &never_read),
            Decoded::SessionEnd(false)
        );
        assert_eq!(
            decode(WM_ENDSESSION, 1, 0xC0000001, None, &never_read),
            Decoded::SessionEnd(true)
        );
    }
}
