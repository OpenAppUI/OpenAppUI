//! macOS secure event input — the keystroke protection a password field turns
//! on while it has focus (`NSSecureTextField` does the same).
//!
//! While secure event input is on, other processes cannot read the keyboard
//! (event taps and global monitors see no key events), and the menu bar shows
//! the secure-input indicator. The OS keeps a per-process count: every enable
//! is paired with exactly one disable, and the process's count is released
//! when it exits. `crate::window`'s state machine is the only caller and
//! calls `set` only on a real off/on transition, so the count is 0 or 1.
//!
//! # SAFETY
//!
//! The three HIToolbox functions take no arguments, touch only the calling
//! process's input state and are declared below with their exact C
//! signatures; each call site carries its own `// SAFETY:` note.

// `EnableSecureEventInput` / `DisableSecureEventInput` /
// `IsSecureEventInputEnabled` live in HIToolbox (Carbon). objc2 does not
// surface them, so they are named through a minimal, ABI-exact `extern "C"`
// block with an explicit framework link — the `AXIsProcessTrusted` pattern of
// `crate::macos::hotkey_monitor`.
#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    /// `extern OSStatus EnableSecureEventInput(void);` (HIToolbox
    /// `CarbonEvents.h`). `OSStatus` is a signed 32-bit integer; `noErr` is 0.
    fn EnableSecureEventInput() -> i32;
    /// `extern OSStatus DisableSecureEventInput(void);`
    fn DisableSecureEventInput() -> i32;
    /// `extern Boolean IsSecureEventInputEnabled(void);` — `Boolean` is
    /// `unsigned char` (0 = false). Read only by the test-support query.
    #[cfg(any(test, feature = "__test-support"))]
    fn IsSecureEventInputEnabled() -> u8;
}

/// Turn this process's secure event input on (`true`) or off (`false`).
///
/// The caller pairs the two: one `set(false)` per `set(true)`. A failing
/// status is logged; there is nothing else to fall back to.
pub(crate) fn set(on: bool) {
    let status = if on {
        // SAFETY: a no-argument HIToolbox call declared with its exact C
        // signature; it increments this process's secure-input count and
        // has no memory or thread preconditions.
        // TESTED-BY: openapp::misc::behav_password_field_turns_on_secure_keyboard_input::secure_input_follows_password_focus
        unsafe { EnableSecureEventInput() }
    } else {
        // SAFETY: as above; it decrements the count the matching enable
        // raised (the caller pairs them, so it never goes below zero).
        // TESTED-BY: openapp::misc::behav_password_field_turns_on_secure_keyboard_input::secure_input_follows_password_focus
        unsafe { DisableSecureEventInput() }
    };
    if status != 0 {
        log::error!(
            "secure event input: {} returned OSStatus {status}",
            if on {
                "EnableSecureEventInput"
            } else {
                "DisableSecureEventInput"
            }
        );
    }
}

/// Whether secure event input is on for this login session (any process).
#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn is_enabled() -> bool {
    // SAFETY: a no-argument, read-only HIToolbox query declared with its
    // exact C signature; no preconditions.
    // TESTED-BY: openapp::misc::behav_password_field_turns_on_secure_keyboard_input::secure_input_follows_password_focus
    unsafe { IsSecureEventInputEnabled() != 0 }
}
