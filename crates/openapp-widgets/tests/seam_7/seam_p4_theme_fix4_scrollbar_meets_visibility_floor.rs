//! **P4-theme-fix4 Sub-E.3 — Scrollbar theme adoption ship-gate.**
//!
//! Pre-fix4 the scrollbar overlay (`scroll.rs::paint_scrollbar`)
//! painted a pure-black ink with two alpha multipliers regardless of
//! theme. Audit 2's L7 trace classified this as THEME-BLIND-BY-ACCIDENT
//! — the thumb visually disappears against a dark backdrop in
//! `Theme::dark()` mode.
//!
//! fix4 made the bars follow the cascaded foreground; rule-stragglers
//! made them ROLES: the track and thumb read `defaults::scroll_track` /
//! `defaults::scroll_thumb` (`on_background` at ~6% / 47%), so dark mode
//! gets a white-ish bar and light mode a near-black one, and the black
//! `SCROLLBAR_INK` fallback is gone.
//!
//! # Visibility floor (NOT WCAG-AA)
//!
//! Scrollbars are not "text"; they're affordances. The contrast
//! threshold is the visibility floor (≥3:1 for non-text UI elements
//! per WCAG 2.1 §1.4.11), NOT the WCAG-AA text threshold (≥4.5:1). The
//! thumb is measured against what it is painted over — the track strip
//! composited on the window background.
//!
//! # Production caller (AP#11)
//!
//! `examples/file-explorer` and `examples/widget-showcase` both
//! mount `ScrollArea` widgets. The Sub-A workspace WCAG-AA ship-gate
//! exercises both via dark + light mode.
//!
//! # AP#18 revert-replay arm
//!
//! Point `defaults::scroll_thumb` back at a fixed black ink: the dark
//! thumb is black over the dark backdrop and the dark-mode arms fire.

#![forbid(unsafe_code)]

use openapp_paint::Color;

use openapp_style::{defaults, Theme};

/// `src` over the opaque `ground`, per sRGB channel (the painter's blend).
fn over(src: Color, ground: Color) -> Color {
    let a = f64::from(src.a()) / 255.0;
    let ch = |s: u8, g: u8| (f64::from(s) * a + f64::from(g) * (1.0 - a)).round() as u8;
    Color::rgb(
        ch(src.r(), ground.r()),
        ch(src.g(), ground.g()),
        ch(src.b(), ground.b()),
    )
}

// SEAM-TEST-TAXONOMY: cell=P4-theme-fix4 × L4; kind=ship-gate; mechanism=scrollbar thumb ink (defaults::scroll_thumb) differs between light and dark themes
/// **AC #19 dark-mode arm — the thumb ink under dark theme differs from the
/// light-theme ink.** A theme-blind ink would report equal thumbs.
#[test]
fn scrollbar_ink_under_dark_mode_differs_from_light_mode() {
    let dark_ink = defaults::scroll_thumb(&Theme::dark());
    let light_ink = defaults::scroll_thumb(&Theme::light());

    assert_ne!(
        dark_ink, light_ink,
        "[P4-theme-fix4 Sub-E.3] The scroll thumb reads the `on_background` \
         role. Light-theme thumb={light_ink:?} MUST differ from dark-theme \
         thumb={dark_ink:?}. If equal, the bar tracks one theme regardless of \
         host appearance."
    );
}

// SEAM-TEST-TAXONOMY: cell=P4-theme-fix4 × L4; kind=ship-gate; mechanism=thumb composited over the track on the dark backdrop meets the 3:1 visibility floor
/// **AC #19 visibility floor arm — thumb-vs-track contrast meets ≥3:1 under
/// dark theme**, measured on the rendered colors: the track composited on the
/// window background, the thumb composited on that.
#[test]
fn scrollbar_dark_mode_thumb_vs_track_meets_visibility_floor() {
    let theme = Theme::dark();
    let track = over(defaults::scroll_track(&theme), theme.background);
    let thumb = over(defaults::scroll_thumb(&theme), track);
    let contrast = (thumb).contrast_against(track);
    assert!(
        contrast >= 3.0,
        "[P4-theme-fix4 Sub-E.3 visibility floor] The dark-mode scroll thumb \
         MUST clear 3:1 against its track (affordance visibility, NOT \
         WCAG-AA's 4.5:1 text threshold). Got thumb={thumb:?} track={track:?} \
         contrast={contrast:.2}:1. AP#18 mutation target: lower \
         `stock_literals::SCROLL_THUMB_ALPHA` → this arm fires RED."
    );
}

// SEAM-TEST-TAXONOMY: cell=P4-theme-fix4 × L4; kind=AP#18-mutation-pin;
//   mechanism=dark-mode thumb ink is not the pre-fix4 pure black
/// **AC #19 AP#18 revert-replay arm — the dark-mode thumb is not the pre-fix4
/// pure-black ink.**
#[test]
fn scrollbar_pre_fix4_hardcoded_ink_versus_theme_sourced_ink_differs_in_dark_mode() {
    let theme_ink = defaults::scroll_thumb(&Theme::dark());
    let black = (0u8, 0u8, 0u8);

    assert_ne!(
        (theme_ink.r(), theme_ink.g(), theme_ink.b()),
        black,
        "[P4-theme-fix4 Sub-E.3 AP#18 revert-replay arm] The dark-mode \
         scroll thumb MUST NOT be the pre-fix4 pure-black ink. \
         theme_ink={theme_ink:?}. If black, the fix was reverted — the \
         user-visible defect (invisible thumb against the dark window \
         backdrop) returns."
    );
}
