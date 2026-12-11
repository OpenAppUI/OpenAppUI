//! AIRTIGHT gap-closing hex pins for `openapp_style::palette`.
//!
//! The in-crate `palette::tests` module already pins ~40 of the 60 public
//! palette constants to their exact `Color::rgb`/`Color::rgba` tuples. This
//! file closes the remaining 20 so EVERY public palette constant has a
//! source-of-truth value pin — a silent edit to any of these (a designer
//! tweak, a copy-paste swap, a channel transposition) re-REDs here.
//!
//! Observable (AP#15): each assertion reads the packed `Color` value (its
//! `r/g/b/a` channels collapse into the `u32` newtype, compared via
//! `PartialEq`) — the real constant, not a proxy.
//!
//! No production edits: these pins live in a test crate and assert the
//! shipped constants are unchanged. If a constant legitimately changes,
//! THIS test is the loud forcing-function to update the pin deliberately.

use openapp_paint::Color;
use openapp_style::palette::*;

// theme-roles: the badge-local `BADGE_DESTRUCTIVE_FILL_*` pair is deleted (the
// default badge is the `error` role); `ERROR_FILL` is pinned in-crate.

// w3-03: `INTERACTIVE_DISABLED_WASH` is deleted — a disabled control is its
// enabled look composited at the theme's `disabled_opacity`, never a grey wash.

// w3-03: the `SEGMENTED_CONTROL_INDICATOR_*` pair is deleted — the pill is
// `defaults::raised_surface`, whose stock #FFFFFF / #636365 misc_2
// `the_raised_surface_reproduces_the_stock_pill_and_follows_the_surface` pins.

/// Chip neutral fills + dismiss-button bg + disabled label.
#[test]
fn chip_constants_pin_hex() {
    assert_eq!(CHIP_DISMISS_BG, Color::rgba(0x00, 0x00, 0x00, 0x30));
    assert_eq!(CHIP_LABEL_DISABLED, Color::rgba(0x80, 0x80, 0x80, 0xFF));
}
