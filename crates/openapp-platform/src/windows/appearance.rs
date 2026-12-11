//! Windows appearance (dark mode) backend.
//!
//! * **Reader** — `Theme::system()` asks `openapp_style::platform_bridge`'s
//!   reader hook, which here reads `HKCU\\Software\\Microsoft\\Windows\\
//!   CurrentVersion\\Themes\\Personalize\\AppsUseLightTheme` (`0` = dark;
//!   a missing value = light, the OS default).
//! * **Fan-out** — every `Theme::system_signal()` is retained in a
//!   thread-local `ThemeFanout`; winit delivers `WindowEvent::ThemeChanged`
//!   on `WM_SETTINGCHANGE`, the handler's window-event arm calls
//!   `notify_theme_changed`, and the fan-out `Signal::set`s the retained
//!   signals (deduped against the last value).
//!
//! Registered from `run_app` before the event loop is built (mirrors the
//! macOS `appearance::register_appearance_observer_hook`), cleared in
//! `exiting`.
//!
//! # SAFETY
//!
//! The one Win32 call (`RegGetValueW`) sits in an `unsafe {}` block with a
//! `// SAFETY:` comment; every buffer it writes is a local.

use openapp_style::platform_bridge::{self, ThemeFanout};
use windows::core::w;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};

thread_local! {
    static FANOUT: ThemeFanout = ThemeFanout::new();
}

/// Register the Windows reader + installer hooks with `openapp-style`
/// (draining the pre-registration signal queue through the existing hook
/// path). Idempotent per thread.
#[cfg_attr(debug_assertions, inline(never))]
pub fn register_appearance_observer_hook() {
    platform_bridge::register_system_appearance_reader_hook(Box::new(read_apps_use_dark_theme));
    platform_bridge::register_appearance_observer_hook(Box::new(|signal| {
        FANOUT.with(|f| f.retain(signal));
    }));
}

/// Apply a `ThemeChanged` from winit: fan the new appearance out to every
/// retained signal. Returns `false` when it equals the last applied value.
#[cfg_attr(debug_assertions, inline(never))]
pub fn notify_theme_changed(is_dark: bool) -> bool {
    FANOUT.with(|f| f.notify(is_dark))
}

/// Drop the retained signals (the event loop is exiting).
#[cfg_attr(debug_assertions, inline(never))]
pub fn uninstall_observers() {
    FANOUT.with(ThemeFanout::clear);
}

/// Number of retained signals on this thread (witness observable).
#[cfg_attr(debug_assertions, inline(never))]
pub fn retained_signal_count() -> usize {
    FANOUT.with(ThemeFanout::retained_count)
}

/// `AppsUseLightTheme == 0` → dark. Missing / unreadable → light.
pub fn read_apps_use_dark_theme() -> bool {
    let mut value: u32 = 1;
    let mut size: u32 = std::mem::size_of::<u32>() as u32;
    // SAFETY: `value` / `size` are valid, writable locals of the declared
    // size; the key and value names are 'static wide strings.
    let rc = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut value as *mut u32).cast()),
            Some(&mut size),
        )
    };
    rc.is_ok() && value == 0
}
