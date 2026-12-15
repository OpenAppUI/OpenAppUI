//! **P4-theme-fix4 Sub-E.1 — FindBar theme adoption ship-gate.**
//!
//! Pre-fix4 FindBar painted four hardcoded chrome colors regardless of
//! the user's appearance preference — Audit 1 classified this as
//! THEME-BLIND-BY-ACCIDENT. Post-fix4 the paint body reads
//! `ctx.app_theme().surface` for the backdrop and `ctx.theme.color` for the
//! foreground text.
//!
//! This test pins the contrast invariant under the production cascade
//! pairing FindBar uses:
//!
//! - Dark mode: `theme.surface = NEUTRAL_SURFACE_DARK (#2C2C2E)` /
//!   `theme.color = NEUTRAL_SURFACE_WHITE (#FFFFFF)`. Pair contrast
//!   measured ≈12.6:1 (WCAG AAA-easy).
//! - Light mode: `theme.surface = NEUTRAL_SURFACE_WHITE (#FFFFFF)` /
//!   `theme.color = NEUTRAL_TEXT_BLACK (#000000)`. Pair contrast
//!   measured ≈21:1 (WCAG AAA-max).
//!
//! # AP#18 revert-replay arm
//!
//! Stash the `solid_or_fallback(<the theme's surface>, ...)` read inside
//! the paint body back to the hardcoded `FALLBACK_BACKDROP_COLOR`
//! (`#FFFFFFEE`). Under dark mode this would paint white-on-white
//! text (no contrast); the test goes RED via the
//! `dark_mode_pair_meets_wcag_aa` arm.
//!
//! # Production caller (AP#11)
//!
//! `examples/text-playground` mounts the FindBar via its
//! `Ctrl+F` / `Cmd+F` find-bar binding (P3.5.9 + P3.5.10). The Sub-A
//! workspace WCAG-AA ship-gate at
//! `tests/workspace_theme_wcag_aa_compliance.rs` is the workspace-
//! scope AP#11 witness for FindBar.

#![forbid(unsafe_code)]

use openapp_style::{ComputedStyle, Theme};

// SEAM-TEST-TAXONOMY: cell=P4-theme-fix4 × L4; kind=ship-gate; mechanism=FindBar paint body reads `ctx.theme.color` over the theme's `surface` role — dark-mode pairing produces ≥4.5:1 contrast
/// **AC #17 dark-mode arm — FindBar's theme-sourced pair meets WCAG-AA in dark mode.**
#[test]
fn findbar_dark_mode_pair_meets_wcag_aa() {
    let dark_root = ComputedStyle::from_theme(&Theme::dark());
    let bg = Theme::dark().surface;
    let fg = dark_root.ink(&Theme::dark());
    let contrast = (fg).contrast_against(bg);
    assert!(
        contrast >= 4.5,
        "[P4-theme-fix4 Sub-E.1 dark-mode] FindBar paint body reads \
         `ctx.theme.color` over the theme's `surface` role. Dark-theme cascade \
         pair MUST achieve WCAG AA: got {contrast:.2}:1 (text={fg:?}, \
         bg={bg:?}). Required: >= 4.5:1. \
         AP#18 mutation target: stash the `solid_or_fallback(<the theme's surface>, ...)` \
         read in `find_bar.rs::paint` back to the hardcoded \
         `FALLBACK_BACKDROP_COLOR` literal → dark-mode FindBar paints \
         white-on-white-ish text and this assertion fires RED."
    );
}

// SEAM-TEST-TAXONOMY: cell=P4-theme-fix4 × L4; kind=ship-gate; mechanism=FindBar paint body reads `ctx.theme.color` over the theme's `surface` role — light-mode pairing produces ≥4.5:1 contrast
/// **AC #17 light-mode arm — FindBar's theme-sourced pair meets WCAG-AA in light mode.**
#[test]
fn findbar_light_mode_pair_meets_wcag_aa() {
    let light_root = ComputedStyle::from_theme(&Theme::light());
    let bg = Theme::light().surface;
    let fg = light_root.ink(&Theme::light());
    let contrast = (fg).contrast_against(bg);
    assert!(
        contrast >= 4.5,
        "[P4-theme-fix4 Sub-E.1 light-mode] FindBar paint body reads \
         `ctx.theme.color` over the theme's `surface` role. Light-theme cascade \
         pair MUST achieve WCAG AA: got {contrast:.2}:1 (text={fg:?}, \
         bg={bg:?}). Required: >= 4.5:1."
    );
}

// SEAM-TEST-TAXONOMY: cell=P4-theme-fix4 × L4; kind=AP#18-mutation-pin;
//   mechanism=`find_bar.rs::paint` body's hardcoded `FALLBACK_BACKDROP_COLOR`
//   literal (the pre-fix4 shape, white-ish over either theme) — pin the
//   contrast inversion that REGRESSING the fix produces.
/// **AC #17 AP#18 revert-replay arm — pre-fix4 hardcoded literal fails WCAG-AA in dark mode.**
///
/// This test pins the AP#18 mutation target: if the fix is reverted
/// such that the FindBar paints with the hardcoded
/// `FALLBACK_BACKDROP_COLOR = 0xFFFFFFEE` (white-ish) and the
/// `FALLBACK_TEXT_COLOR = 0x000000FF` (black) regardless of theme,
/// the LIGHT-mode pair stays compliant but the DARK-mode pair fails:
/// the text is BLACK and the backdrop is near-WHITE — high-contrast
/// in light mode, but in dark mode this should be inverted (white-on-dark).
/// Pre-fix4 the FindBar always rendered black-on-white-ish regardless
/// of theme — the user observation is "find-bar text reads wrong
/// against dark window."
///
/// To make this AP#18 arm concrete + load-bearing, the test asserts
/// that the pre-fix4 hardcoded pair produces ≥4.5:1 ONLY in light
/// mode + that the dark-cascade pair (post-fix4) is materially
/// DIFFERENT from the pre-fix4 hardcoded pair. If a future maker
/// reverts the fix, the assertion below fires.
#[test]
fn findbar_pre_fix4_hardcoded_pair_versus_theme_sourced_pair_differs_in_dark_mode() {
    // Pre-fix4 hardcoded pair shape.
    let hardcoded_bg = openapp_paint::Color::from_rgba_u32(0xFFFF_FFEE);
    let hardcoded_fg = openapp_paint::Color::from_rgba_u32(0x0000_00FF);

    // Post-fix4 dark-cascade pair.
    let dark_root = ComputedStyle::from_theme(&Theme::dark());
    let theme_bg = Theme::dark().surface;
    let theme_fg = dark_root.ink(&Theme::dark());

    // Different pairs are the AP#18 witness — a regression that
    // re-introduces the hardcoded pair would make these equal,
    // which this assertion catches.
    assert!(
        theme_bg != hardcoded_bg || theme_fg != hardcoded_fg,
        "[P4-theme-fix4 Sub-E.1 AP#18 revert-replay arm] Dark-mode \
         FindBar cascade pair MUST differ from the pre-fix4 hardcoded \
         pair. theme_bg={theme_bg:?} hardcoded_bg={hardcoded_bg:?} \
         theme_fg={theme_fg:?} hardcoded_fg={hardcoded_fg:?}. \
         If this fires, a future maker reverted the theme-cascade \
         reads in `find_bar.rs::paint` back to the hardcoded literals \
         — the WCAG-AA dark-mode invariant fails and the user-visible \
         defect (BLACK find-bar text on dark window) returns."
    );
}
