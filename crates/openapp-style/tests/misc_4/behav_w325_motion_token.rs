//! **The motion token** (card `w3-25`): the theme's `MotionScale`, the ONE
//! place reduce motion collapses it, and the TOML `[motion]` table.
//!
//! - `defaults::motion(scale, role)` maps each role to its step: `Feedback` →
//!   `quick`, `ExpandCollapse` → `standard`, `SlideIn` → `emphasized`,
//!   `CrossFade` / `ErrorShake` → `slow` (Linear), the rest on the scale's
//!   easing.
//! - `Theme::adapted_for_accessibility` with `reduce_motion` gives the
//!   `instant` scale — every role reads zero; without it the scale is the
//!   theme's own.
//! - A theme file's `[motion]` table sets the steps (milliseconds) and the
//!   easing; an unknown easing, a negative length or an `instant` key (a
//!   scale, not a step) is an error, not a guess.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::time::Duration;

use openapp_style::defaults::{motion, MotionRole};
use openapp_style::{
    theme_from_path, AccessibilityPreferences, DwellScale, MotionEasing, MotionScale, Theme,
};
use tempfile::TempDir;

const ROLES: [MotionRole; 5] = [
    MotionRole::Feedback,
    MotionRole::ExpandCollapse,
    MotionRole::SlideIn,
    MotionRole::CrossFade,
    MotionRole::ErrorShake,
];

fn write_theme(contents: &str) -> (TempDir, std::path::PathBuf) {
    let temp = TempDir::new().expect("tempdir");
    let path = temp.path().join("theme.toml");
    std::fs::write(&path, contents).expect("write theme toml");
    (temp, path)
}

// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=mechanism-witness; mechanism=defaults::motion maps every MotionRole onto its MotionScale step and easing (Feedback quick, ExpandCollapse standard, SlideIn emphasized, CrossFade/ErrorShake slow Linear), so a scale with distinct steps reads back per role
#[test]
fn each_role_reads_its_step_of_the_scale() {
    let ms = Duration::from_millis;
    let scale = MotionScale::baseline()
        .with_quick(ms(11))
        .with_standard(ms(22))
        .with_emphasized(ms(33))
        .with_slow(ms(44))
        .with_easing(MotionEasing::EaseInOut);
    assert_eq!(
        motion(&scale, MotionRole::Feedback),
        (ms(11), MotionEasing::EaseInOut)
    );
    assert_eq!(
        motion(&scale, MotionRole::ExpandCollapse),
        (ms(22), MotionEasing::EaseInOut)
    );
    assert_eq!(
        motion(&scale, MotionRole::SlideIn),
        (ms(33), MotionEasing::EaseInOut)
    );
    assert_eq!(
        motion(&scale, MotionRole::CrossFade),
        (ms(44), MotionEasing::Linear)
    );
    assert_eq!(
        motion(&scale, MotionRole::ErrorShake),
        (ms(44), MotionEasing::Linear)
    );
    assert_eq!(
        Theme::light().motion,
        MotionScale::baseline(),
        "a stock theme carries the baseline scale"
    );
    assert_eq!(
        Theme::dark().motion,
        MotionScale::baseline(),
        "a stock theme carries the baseline scale"
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=mechanism-witness; mechanism=Theme::adapted_for_accessibility with reduce_motion replaces the theme's MotionScale with MotionScale::instant (every role reads zero) and leaves a custom scale untouched when the preference is off — reduce motion collapses in ONE place
#[test]
fn reduce_motion_collapses_the_scale_in_the_adaptation() {
    let mut theme = Theme::light();
    theme.motion.standard = Duration::from_millis(900);
    let off = theme.adapted_for_accessibility(&AccessibilityPreferences::default());
    assert_eq!(
        off.motion, theme.motion,
        "without reduce motion the theme keeps its own scale"
    );

    let mut prefs = AccessibilityPreferences::default();
    prefs.reduce_motion = true;
    let on = theme.adapted_for_accessibility(&prefs);
    assert_eq!(
        on.motion,
        MotionScale::instant(),
        "reduce motion is the instant scale"
    );
    for role in ROLES {
        assert_eq!(
            motion(&on.motion, role).0,
            Duration::ZERO,
            "{role:?} under reduce motion"
        );
    }
}

// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=mechanism-witness; mechanism=the submenu close grace is the theme's DwellScale (stock 300 ms, the retired MENU_SUBMENU_CLOSE_GRACE) and reduce motion leaves them untouched while it collapses the motion scale — a wait is not motion (card api-tuning-consts, owner ruling: the grace survives reduce motion)
#[test]
fn reduce_motion_leaves_the_dwell_scale() {
    let ms = Duration::from_millis;
    assert_eq!(
        DwellScale::baseline(),
        DwellScale::baseline().with_submenu_grace(ms(300))
    );
    assert_eq!(
        Theme::light().dwell,
        DwellScale::baseline(),
        "a stock theme carries the baseline dwells"
    );
    assert_eq!(
        Theme::dark().dwell,
        DwellScale::baseline(),
        "a stock theme carries the baseline dwells"
    );
    let mut prefs = AccessibilityPreferences::default();
    prefs.reduce_motion = true;
    let on = Theme::light().adapted_for_accessibility(&prefs);
    assert_eq!(
        on.motion,
        MotionScale::instant(),
        "discriminator: reduce motion does collapse the motion scale"
    );
    assert_eq!(
        on.dwell,
        DwellScale::baseline(),
        "reduce motion leaves every dwell as it was"
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=mechanism-witness; mechanism=a theme file's [dwell] table sets each DwellScale wait in milliseconds
#[test]
fn a_theme_files_dwell_table_sets_the_waits() {
    let (_t, path) = write_theme("[dwell]\nsubmenu_grace = 450\n");
    let theme = theme_from_path(&path)
        .expect("a valid [dwell] table parses")
        .peek();
    let ms = Duration::from_millis;
    assert_eq!(
        theme.dwell,
        DwellScale::baseline().with_submenu_grace(ms(450))
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=mechanism-witness; mechanism=a theme file's [motion] table sets each MotionScale step in milliseconds and the easing by name; an unknown easing and a negative length are parse errors
#[test]
fn a_theme_files_motion_table_sets_the_scale() {
    let (_t, path) = write_theme(
        "[motion]\nquick = 120\nstandard = 240\nemphasized = 360\nslow = 480\neasing = \"ease-in-out\"\n",
    );
    let theme = theme_from_path(&path)
        .expect("a valid [motion] table parses")
        .peek();
    let ms = Duration::from_millis;
    assert_eq!(
        theme.motion,
        MotionScale::baseline()
            .with_quick(ms(120))
            .with_standard(ms(240))
            .with_emphasized(ms(360))
            .with_slow(ms(480))
            .with_easing(MotionEasing::EaseInOut)
    );

    let (_t2, bad_easing) = write_theme("[motion]\neasing = \"bouncy\"\n");
    assert!(
        theme_from_path(&bad_easing).is_err(),
        "an unknown easing is an error"
    );
    let (_t3, negative) = write_theme("[motion]\nquick = -5\n");
    assert!(
        theme_from_path(&negative).is_err(),
        "a negative length is an error"
    );
    // `instant` is a scale (`MotionScale::instant()`), not a step: no key.
    let (_t4, instant_key) = write_theme("[motion]\ninstant = 0\n");
    assert!(
        theme_from_path(&instant_key).is_err(),
        "`instant` is not a [motion] key"
    );
}
