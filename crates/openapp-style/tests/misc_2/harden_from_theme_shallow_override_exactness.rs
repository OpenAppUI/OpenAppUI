//! WF-3 airtight (mutation-coverage closure) — `ComputedStyle::from_theme`
//! MUST copy EACH of its theme-derived fields from the CORRECT source
//! theme field, with no hardcoded constant and no sibling-field swap.
//!
//! ROOT GAP (worklist `mutation_plan` — computed.rs:181-196): the inline
//! `from_theme_light_carries_*` tests run against the BUILT-IN themes only.
//! For a built-in, several source fields collapse to the SAME value as the
//! framework default — most notably `Theme::light().font_family` IS
//! `"system-ui"`, which is also `root_default().font_family`. So mutating
//!
//!     style.font_family = theme.font_family.clone();
//!  → style.font_family = String::from("system-ui");
//!
//! left the built-in tests GREEN (CONFIRMED surviving by-hand). A CUSTOM
//! theme whose every source field is DISTINCT from both the framework
//! default AND from its sibling fields surfaces:
//!   (1) a HARDCODED constant (output != the custom source);
//!   (2) a SIBLING-FIELD swap (e.g. `color = theme.on_primary` instead of
//!       `theme.on_background`).
//!
//! # Observable (AP#15 — real resolved field values)
//!
//! Build a `Theme` (via `Theme::light()` + pub-field mutation, since
//! `Theme` is `#[non_exhaustive]`) where `background` / `surface` /
//! `on_background` / `error` / `on_primary` / `primary` are all distinct
//! colors, `font_family` is a recognizable non-default string, and
//! `font_size_body` is distinct from both the default 14.0 and
//! `font_size_heading`. Then assert each `from_theme` output equals its
//! documented source — and, for the color fields, that it is NOT any of
//! the sibling theme colors.

use openapp_paint::{Color, Paint};
use openapp_style::{ComputedStyle, Theme};

fn solid(p: &Paint) -> Color {
    match p {
        Paint::Solid(c) => *c,
        other => panic!("expected Paint::Solid, got {other:?}"),
    }
}

#[test]
fn from_theme_copies_each_field_from_the_correct_distinct_source() {
    // All distinct colors, none equal to root_default()'s
    // (black text / transparent bg / DESTRUCTIVE_FILL_LIGHT error) and
    // none equal to a sibling.
    let bg = Color::rgb(0x11, 0x22, 0x33);
    let surface = Color::rgb(0x44, 0x55, 0x66);
    let on_bg = Color::rgb(0x77, 0x88, 0x99);
    let err = Color::rgb(0xAA, 0xBB, 0xCC);
    let on_primary = Color::rgb(0xDD, 0xEE, 0x01);
    let primary = Color::rgb(0x02, 0x03, 0x04);

    let mut theme = Theme::light();
    theme.background = bg;
    theme.surface = surface;
    theme.on_background = on_bg;
    theme.error = err;
    theme.on_primary = on_primary;
    theme.primary = primary;
    // A non-default font family (built-in is "system-ui" == root_default,
    // which is why the hardcode survived against built-ins).
    theme.font_family = "Custom Sans".to_string();
    // Body size distinct from the default 14.0 AND from the heading size.
    theme.type_scale.body = 17.0;
    theme.type_scale.heading = 29.0;

    let cs = ComputedStyle::from_theme(&theme);

    // ---- background ← Paint::Solid(theme.background). Not surface, not a
    //      hardcode.
    assert_eq!(
        solid(&cs.fill(&theme)),
        bg,
        "from_theme background must come from theme.background (#112233), \
         not a sibling color or a hardcode"
    );
    assert_ne!(
        solid(&cs.fill(&theme)),
        surface,
        "background must not be sourced from theme.surface"
    );

    // ---- color ← theme.on_background. Not on_primary, not primary.
    assert_eq!(
        cs.ink(&theme),
        on_bg,
        "from_theme color must come from theme.on_background (#778899)"
    );
    assert_ne!(
        cs.ink(&theme),
        on_primary,
        "color must not be sourced from theme.on_primary"
    );
    assert_ne!(
        cs.ink(&theme),
        primary,
        "color must not be sourced from theme.primary"
    );

    assert_ne!(
        cs.ink(&theme),
        err,
        "color must not be sourced from theme.error"
    );

    // ---- font_family ← theme.font_family. THE by-hand-confirmed
    //      hardcode survivor: a built-in's "system-ui" matched the
    //      hardcode, so only a custom family kills it.
    assert_eq!(
        cs.font_family, "Custom Sans",
        "from_theme font_family must come from theme.font_family, not a \
         hardcoded \"system-ui\" (the built-in-only gap)"
    );

    // ---- font_size ← theme.font_size_body (NOT font_size_heading, NOT
    //      the default 14.0).
    assert_eq!(
        cs.font_size, 17.0,
        "from_theme font_size must come from theme.font_size_body() (17.0), \
         not font_size_heading (29.0) and not the default 14.0"
    );
}
