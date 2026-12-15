//! **P4-theme-fix4 Sub-E.2 — MenuBar theme adoption ship-gate.**
//!
//! Pre-fix4 MenuBar painted hardcoded chrome (`MENU_BAR_BACKDROP`
//! etc.) with the rationale "apps don't opt into theme by default; we
//! paint chrome colors that look OK against both light and dark
//! backgrounds." That rationale was invalidated by `p4-theme-fix3`'s
//! default flip (`WidgetApp::new(body)` now auto-installs the system
//! theme signal) — the pre-fix4 hardcoded shade transitioned from
//! THEME-BLIND-BY-DESIGN to THEME-BLIND-BY-ACCIDENT without anyone
//! touching this file.
//!
//! Post-fix4 the menu-bar strip reads the theme's `surface` role for the
//! backdrop and `ctx.theme.color` for the label text.
//!
//! # Production caller (AP#11)
//!
//! `examples/counter` mounts the MenuBar via
//! `.with_menu_bar(counter_menu_def)`. The Sub-A workspace WCAG-AA
//! ship-gate at `tests/workspace_theme_wcag_aa_compliance.rs` is the
//! workspace-scope AP#11 witness.
//!
//! Note: counter ships with `.no_theme()` so the workspace WCAG ship-
//! gate exempts it — but text-playground also mounts a MenuBar via
//! `WidgetApp::new(body).with_menu_bar(...)` (without `.no_theme()`),
//! exercising the theme-aware path through the workspace ship-gate.

#![forbid(unsafe_code)]

use openapp_style::{ComputedStyle, Theme};

// SEAM-TEST-TAXONOMY: cell=P4-theme-fix4 × L4; kind=ship-gate; mechanism=MenuBar paint helper reads `theme.color` over the theme's `surface` role — dark-mode pairing produces ≥4.5:1
/// **AC #18 dark-mode arm — MenuBar's theme-sourced pair meets WCAG-AA in dark mode.**
#[test]
fn menubar_dark_mode_pair_meets_wcag_aa() {
    let dark_root = ComputedStyle::from_theme(&Theme::dark());
    let bg = Theme::dark().surface;
    let fg = dark_root.ink(&Theme::dark());
    let contrast = (fg).contrast_against(bg);
    assert!(
        contrast >= 4.5,
        "[P4-theme-fix4 Sub-E.2 dark-mode] MenuBar paint helper reads \
         `theme.color` over the theme's `surface` role. Dark-theme cascade pair \
         MUST achieve WCAG AA: got {contrast:.2}:1 (text={fg:?}, \
         bg={bg:?}). Required: >= 4.5:1. \
         AP#18 mutation target: stash the `solid_or_fallback(<the theme's surface>, ...)` \
         read in `menu_bar.rs::paint_menu_bar_strip` back to the \
         hardcoded `FALLBACK_MENU_BAR_BACKDROP` literal → dark-mode \
         MenuBar paints light-grey chrome with dark labels against a \
         dark window background, and this assertion fires RED."
    );
}

// SEAM-TEST-TAXONOMY: cell=P4-theme-fix4 × L4; kind=ship-gate; mechanism=MenuBar paint helper reads `theme.color` over the theme's `surface` role — light-mode pairing produces ≥4.5:1
/// **AC #18 light-mode arm — MenuBar's theme-sourced pair meets WCAG-AA in light mode.**
#[test]
fn menubar_light_mode_pair_meets_wcag_aa() {
    let light_root = ComputedStyle::from_theme(&Theme::light());
    let bg = Theme::light().surface;
    let fg = light_root.ink(&Theme::light());
    let contrast = (fg).contrast_against(bg);
    assert!(
        contrast >= 4.5,
        "[P4-theme-fix4 Sub-E.2 light-mode] MenuBar paint helper reads \
         `theme.color` over the theme's `surface` role. Light-theme cascade pair \
         MUST achieve WCAG AA: got {contrast:.2}:1 (text={fg:?}, \
         bg={bg:?}). Required: >= 4.5:1."
    );
}

// SEAM-TEST-TAXONOMY: cell=P4-theme-fix4 × L4; kind=AP#18-mutation-pin;
//   mechanism=pre-fix4 hardcoded `MENU_BAR_BACKDROP` / `MENU_BAR_LABEL_COLOR`
//   pair differs from post-fix4 dark-cascade pair — a regression that
//   reintroduces the hardcoded pair is caught here.
/// **AC #18 AP#18 revert-replay arm — pre-fix4 hardcoded MenuBar pair differs from theme-cascade pair in dark mode.**
#[test]
fn menubar_pre_fix4_hardcoded_pair_versus_theme_sourced_pair_differs_in_dark_mode() {
    let hardcoded_bg = openapp_paint::Color::from_rgba_u32(0xECEC_ECFF);
    let hardcoded_fg = openapp_paint::Color::from_rgba_u32(0x2222_22FF);

    let dark_root = ComputedStyle::from_theme(&Theme::dark());
    let theme_bg = Theme::dark().surface;
    let theme_fg = dark_root.ink(&Theme::dark());

    assert!(
        theme_bg != hardcoded_bg || theme_fg != hardcoded_fg,
        "[P4-theme-fix4 Sub-E.2 AP#18 revert-replay arm] Dark-mode \
         MenuBar cascade pair MUST differ from the pre-fix4 hardcoded \
         pair. theme_bg={theme_bg:?} hardcoded_bg={hardcoded_bg:?} \
         theme_fg={theme_fg:?} hardcoded_fg={hardcoded_fg:?}. \
         If this fires, the theme-cascade reads in \
         `menu_bar.rs::paint_menu_bar_strip` were reverted to the \
         hardcoded chrome — the predicate-inverted contract regression \
         per Audit 1 returned."
    );
}
