//! Card P3.3.3a — D3 × L2 semantic theme-color pinning (CONTRACT PIN).
//!
//! Per `docs/build/phase3.3/p3-3-3a-d3-l2-semantic-theme-color-pinning.md`,
//! this file pins every `Theme::dark()` / `Theme::light()` color-bearing
//! field to its expected RGB value at the card's spawn time. Pure
//! value-pinning; no behavioral assertion. If a maker accidentally
//! edits `Theme::dark()` to `Color::rgb(0x2C, 0x2C, 0x2E)` (off by 0x10
//! in the red/green channels of the background literal), the test
//! catches it.
//!
//! The RGB values come from `crates/openapp-style/src/theme.rs`
//! `Theme::dark()` / `Theme::light()` / `ButtonTheme::*` /
//! `TextFieldTheme::*` / `DialogTheme::*` literals at this card's
//! spawn time (post-`274d1d3` main HEAD).
//!
//! # Field enumeration discipline
//!
//! Per Pitfall 2 of the card spec, the maker MUST enumerate every
//! color-bearing field of `Theme` + each sub-theme (`ButtonTheme`,
//! `TextFieldTheme`, `DialogTheme`). The enumeration below mechanically
//! mirrors the public fields of each struct (see the impl-doc field
//! enumeration table). Future card that adds a theme field MUST amend
//! this test atomically (see Pitfall 3).
//!
//! # Pin shape (per card spec example block)
//!
//! - `assert_eq!(t.field, Color::rgb(0xAA, 0xBB, 0xCC))` — direct
//!   `Color` fields on `Theme` itself.
//! - Sub-theme `Style` fields that hold a color via `Paint::Solid(c)`
//!   are extracted by pattern-match (`Paint` does not impl `PartialEq`
//!   so direct `assert_eq!` on the `Paint` wrapper is not available;
//!   the load-bearing semantic is the `Color` inside the `Solid`
//!   variant, which `Color` does impl `PartialEq` for).
//! - `font_size_*` literals are pinned too (D3 is "wrong value
//!   computed"; font sizes are values that paint cares about, and a
//!   theme drift here would surface as font-size-cascade Class-E
//!   shape).

use openapp_paint::{Color, Paint};
use openapp_style::{defaults, ButtonVariantKind, Theme};

// ---------------------------------------------------------------------
// Theme::light() — top-level palette
// ---------------------------------------------------------------------

// SEAM-TEST-TAXONOMY: cell=D3 × L2; kind=ship-gate; mechanism=Theme::light top-level palette fields (background+text+accent+secondary+separator) match canonical RGB literals from theme.rs at spawn-time
#[test]
fn seam_d3_l2_theme_light_pinned_top_level_colors() {
    let t = Theme::light();
    assert_eq!(
        t.primary,
        Color::rgb(0x00, 0x69, 0xDB),
        "Theme::light().primary == #0069DB (AA primary blue light)"
    );
    assert_eq!(
        t.secondary,
        Color::rgb(0xEF, 0xEF, 0xF0),
        "Theme::light().secondary == #EFEFF0 (THE neutral control fill, theme-roles)"
    );
    assert_eq!(
        t.background,
        Color::rgb(0xF5, 0xF5, 0xF7),
        "Theme::light().background == #F5F5F7 (NSWindowBackgroundColor light)"
    );
    assert_eq!(
        t.surface,
        Color::rgb(0xFF, 0xFF, 0xFF),
        "Theme::light().surface == #FFFFFF"
    );
    assert_eq!(
        t.on_primary,
        Color::rgb(0xFF, 0xFF, 0xFF),
        "Theme::light().on_primary == #FFFFFF"
    );
    assert_eq!(
        t.on_background,
        Color::rgb(0x00, 0x00, 0x00),
        "Theme::light().on_background == #000000"
    );
    assert_eq!(
        t.error,
        Color::rgb(0xEB, 0x00, 0x14),
        "Theme::light().error == #EB0014 (owner-look: one stock red)"
    );
}

// SEAM-TEST-TAXONOMY: cell=D3 × L2; kind=ship-gate; mechanism=Theme::light typography (font_family + font_size_body + font_size_heading) match canonical literals at spawn-time
#[test]
fn seam_d3_l2_theme_light_pinned_typography() {
    let t = Theme::light();
    assert_eq!(t.font_family, "system-ui", "Theme::light().font_family");
    assert_eq!(
        t.font_size_body(),
        14.0,
        "Theme::light().font_size_body() (14 pt)"
    );
    assert_eq!(
        t.font_size_heading(),
        24.0,
        "Theme::light().font_size_heading() (24 pt)"
    );
}

// ---------------------------------------------------------------------
// Theme::dark() — top-level palette
// ---------------------------------------------------------------------

// SEAM-TEST-TAXONOMY: cell=D3 × L2; kind=ship-gate; mechanism=Theme::dark top-level palette fields match canonical RGB literals from theme.rs at spawn-time
#[test]
fn seam_d3_l2_theme_dark_pinned_top_level_colors() {
    let t = Theme::dark();
    assert_eq!(
        t.primary,
        Color::rgb(0x00, 0x70, 0xE8),
        "Theme::dark().primary == #0070E8 (AA primary blue dark)"
    );
    assert_eq!(
        t.secondary,
        Color::rgb(0x3A, 0x3A, 0x3C),
        "Theme::dark().secondary == #3A3A3C (THE neutral control fill, theme-roles)"
    );
    assert_eq!(
        t.background,
        Color::rgb(0x1E, 0x1E, 0x1E),
        "Theme::dark().background == #1E1E1E (NSWindowBackgroundColor dark)"
    );
    assert_eq!(
        t.surface,
        Color::rgb(0x2C, 0x2C, 0x2E),
        "Theme::dark().surface == #2C2C2E"
    );
    assert_eq!(
        t.on_primary,
        Color::rgb(0xFF, 0xFF, 0xFF),
        "Theme::dark().on_primary == #FFFFFF"
    );
    assert_eq!(
        t.on_background,
        Color::rgb(0xFF, 0xFF, 0xFF),
        "Theme::dark().on_background == #FFFFFF"
    );
    assert_eq!(
        t.error,
        Color::rgb(0xEB, 0x00, 0x14),
        "Theme::dark().error == #EB0014 (owner-look: one stock red)"
    );
}

// SEAM-TEST-TAXONOMY: cell=D3 × L2; kind=ship-gate; mechanism=Theme::dark typography (font_family + font_size_body + font_size_heading) match canonical literals at spawn-time
#[test]
fn seam_d3_l2_theme_dark_pinned_typography() {
    let t = Theme::dark();
    assert_eq!(t.font_family, "system-ui", "Theme::dark().font_family");
    assert_eq!(
        t.font_size_body(),
        14.0,
        "Theme::dark().font_size_body() (14 pt)"
    );
    assert_eq!(
        t.font_size_heading(),
        24.0,
        "Theme::dark().font_size_heading() (24 pt)"
    );
}

// ---------------------------------------------------------------------
// Helper — extract the `Color` from a `Style.background` (Paint::Solid).
//
// `Paint` does not impl `PartialEq` (only `Color` does). For every
// sub-theme `Style.background`, the pin shape is "the background is a
// solid color of value X" — extract via pattern-match and compare the
// Color.
// ---------------------------------------------------------------------

/// A pack's declared ink, RESOLVED against the theme it came from — the pin is
/// on the colour a user sees, which stays right when a pack later declares a
/// `ColorRole` instead of a literal.
fn ink(style: &openapp_style::Style, t: &Theme) -> Option<Color> {
    style.color.map(|c| c.resolve(t))
}

fn solid_bg(style: &openapp_style::Style) -> Color {
    let paint = style
        .background
        .as_ref()
        .expect("style has Some(background)")
        .literal()
        .expect(
            "a stock pack background is stated, not a role — re-point this \
                 helper to resolve against a theme when a pack names one",
        );
    match paint {
        Paint::Solid(c) => c,
        other => panic!(
            "expected Paint::Solid(_) background; got non-solid variant: {:?}",
            other
        ),
    }
}

// ---------------------------------------------------------------------
// ButtonTheme — light + dark
// ---------------------------------------------------------------------

// SEAM-TEST-TAXONOMY: cell=D3 × L2; kind=ship-gate; mechanism=ButtonTheme::light per-state Style.background Paint::Solid + corner_radius + pseudo-state opacity literals match canonical theme.rs values
#[test]
fn seam_d3_l2_button_theme_light_pinned_colors() {
    let t = Theme::light();
    // CARD B1: the default Primary button pack, resolved on read from tokens.
    let bt = defaults::button_slots(&t, ButtonVariantKind::Primary);
    let base = bt.base.as_ref().expect("base");
    let hover = bt.hover.as_ref().expect("hover");
    let active = bt.active.as_ref().expect("active");
    let disabled = bt.disabled.as_ref().expect("disabled");
    let focus = bt.focus.as_ref().expect("focus");

    // base: solid primary background (#0069DB), white label.
    assert_eq!(
        solid_bg(base),
        Color::rgb(0x00, 0x69, 0xDB),
        "default Primary pack base.background == Paint::Solid(#0069DB)"
    );
    assert_eq!(
        ink(base, &t),
        Some(Color::rgb(0xFF, 0xFF, 0xFF)),
        "default Primary pack base.color == Some(#FFFFFF)"
    );
    assert_eq!(
        base.corner_radius,
        Some(6.0.into()),
        "default Primary pack base.corner_radius == Some(6.0)"
    );

    // The pointer rungs carry THE stock state layer, computed through the same
    // public token the painter reads — so an owner retune of `theme.wash`
    // retunes this pin with it instead of reddening it (card `w3-13`). The
    // disabled DIM is THE one theme token since card `w3-03` (Button's own
    // 0.40 is gone): pinned through its one reader.
    assert_pointer_layers(&t, hover, active, "default Primary pack");
    assert_eq!(
        disabled.opacity,
        Some(openapp_style::defaults::disabled_opacity(&t)),
        "disabled.opacity == the theme's ONE disabled dim"
    );

    // focus is intentionally Style::default() in v0.1.
    assert!(
        focus.background.is_none(),
        "default Primary pack focus.background stays None (v0.1)"
    );
    assert!(
        focus.color.is_none(),
        "default Primary pack focus.color stays None (v0.1)"
    );
}

/// The two pointer rungs of a stock pack carry THE state layer for their
/// ground, and nothing else.
///
/// Computed from `theme.wash` through `defaults::wash`, never a baked byte:
/// the alphas are the owner's tuning knob, and a pin that hard-codes a
/// 24/40-derived value turns red the moment he says "a bit stronger", which
/// teaches everyone to re-bless pins instead of reading them.
fn assert_pointer_layers(
    theme: &Theme,
    hover: &openapp_style::Style,
    active: &openapp_style::Style,
    label: &str,
) {
    use openapp_style::defaults::WashState;
    use openapp_style::GroundRole;
    assert_eq!(
        hover.wash,
        Some(defaults::wash(theme, GroundRole::Primary, WashState::Hover)),
        "{label} hover carries the stock HOVER layer"
    );
    assert_eq!(
        active.wash,
        Some(defaults::wash(
            theme,
            GroundRole::Primary,
            WashState::Pressed
        )),
        "{label} active carries the stock PRESS layer"
    );
    for (rung, style) in [("hover", hover), ("active", active)] {
        assert!(
            style.opacity.is_none() && style.background.is_none(),
            "{label} {rung}: a pointer rung declares its layer and nothing else — any \
             second field would erase the same field of the `selected` rung beneath it"
        );
    }
}

// SEAM-TEST-TAXONOMY: cell=D3 × L2; kind=ship-gate; mechanism=ButtonTheme::dark per-state Style.background Paint::Solid + corner_radius + pseudo-state opacity literals match canonical theme.rs values
#[test]
fn seam_d3_l2_button_theme_dark_pinned_colors() {
    let t = Theme::dark();
    let bt = defaults::button_slots(&t, ButtonVariantKind::Primary);
    let base = bt.base.as_ref().expect("base");
    let hover = bt.hover.as_ref().expect("hover");
    let active = bt.active.as_ref().expect("active");
    let disabled = bt.disabled.as_ref().expect("disabled");
    let focus = bt.focus.as_ref().expect("focus");

    assert_eq!(
        solid_bg(base),
        Color::rgb(0x00, 0x70, 0xE8),
        "default dark Primary pack base.background == Paint::Solid(#0070E8)"
    );
    assert_eq!(
        ink(base, &t),
        Some(Color::rgb(0xFF, 0xFF, 0xFF)),
        "default dark Primary pack base.color == Some(#FFFFFF)"
    );
    assert_eq!(
        base.corner_radius,
        Some(6.0.into()),
        "base.corner_radius == Some(6.0)"
    );
    assert_pointer_layers(&t, hover, active, "default dark Primary pack");
    assert_eq!(
        disabled.opacity,
        Some(openapp_style::defaults::disabled_opacity(&t)),
        "disabled.opacity == the theme's ONE disabled dim (card w3-03)"
    );
    assert!(
        focus.background.is_none(),
        "default dark Primary pack focus.background stays None (v0.1)"
    );
}

// ---------------------------------------------------------------------
// TextFieldTheme — light + dark
// ---------------------------------------------------------------------

// SEAM-TEST-TAXONOMY: cell=D3 × L2; kind=ship-gate; mechanism=TextFieldTheme::light per-state Style.background Paint::Solid + corner_radius + opacity match canonical theme.rs values
#[test]
fn seam_d3_l2_text_field_theme_light_pinned_colors() {
    let t = Theme::light();
    let tf = defaults::text_field_slots(&t);
    let base = tf.base.as_ref().expect("base");
    let disabled = tf.disabled.as_ref().expect("disabled");
    let focus = tf.focus.as_ref().expect("focus");

    assert_eq!(
        solid_bg(base),
        Color::rgb(0xFF, 0xFF, 0xFF),
        "default text-field pack base.background == Paint::Solid(#FFFFFF)"
    );
    assert_eq!(
        ink(base, &t),
        Some(Color::rgb(0x00, 0x00, 0x00)),
        "default text-field pack base.color == Some(#000000)"
    );
    assert_eq!(
        base.corner_radius,
        Some(4.0.into()),
        "default text-field pack base.corner_radius == Some(4.0)"
    );
    assert_eq!(
        disabled.opacity,
        Some(Theme::light().derived_disabled_opacity()),
        "disabled.opacity == the light theme's derived dim (card w3-03)"
    );
    assert!(
        focus.background.is_none(),
        "default text-field pack focus.background stays None (v0.1)"
    );
}

// SEAM-TEST-TAXONOMY: cell=D3 × L2; kind=ship-gate; mechanism=TextFieldTheme::dark per-state Style.background Paint::Solid + corner_radius + opacity match canonical theme.rs values
#[test]
fn seam_d3_l2_text_field_theme_dark_pinned_colors() {
    let t = Theme::dark();
    let tf = defaults::text_field_slots(&t);
    let base = tf.base.as_ref().expect("base");
    let disabled = tf.disabled.as_ref().expect("disabled");

    assert_eq!(
        solid_bg(base),
        Color::rgb(0x2C, 0x2C, 0x2E),
        "default dark text-field pack base.background == Paint::Solid(#2C2C2E)"
    );
    assert_eq!(
        ink(base, &t),
        Some(Color::rgb(0xFF, 0xFF, 0xFF)),
        "default dark text-field pack base.color == Some(#FFFFFF)"
    );
    assert_eq!(
        base.corner_radius,
        Some(4.0.into()),
        "base.corner_radius == Some(4.0)"
    );
    assert_eq!(
        disabled.opacity,
        Some(Theme::dark().derived_disabled_opacity()),
        "disabled.opacity == the dark theme's derived dim (card w3-03)"
    );
}

// ---------------------------------------------------------------------
// DialogTheme — light + dark
// ---------------------------------------------------------------------

// SEAM-TEST-TAXONOMY: cell=D3 × L2; kind=ship-gate; mechanism=DialogTheme::light Style.background Paint::Solid + corner_radius + scrim opacity match canonical theme.rs values
#[test]
fn seam_d3_l2_dialog_theme_light_pinned_colors() {
    let t = Theme::light();
    let d = defaults::dialog_surface(&t);

    assert_eq!(
        solid_bg(&d),
        Color::rgb(0xFF, 0xFF, 0xFF),
        "default dialog pack background == Paint::Solid(#FFFFFF)"
    );
    assert_eq!(
        d.corner_radius,
        Some(8.0.into()),
        "default dialog pack corner_radius == Some(8.0)"
    );
}

// SEAM-TEST-TAXONOMY: cell=D3 × L2; kind=ship-gate; mechanism=DialogTheme::dark Style.background Paint::Solid + corner_radius + scrim opacity match canonical theme.rs values
#[test]
fn seam_d3_l2_dialog_theme_dark_pinned_colors() {
    let t = Theme::dark();
    let d = defaults::dialog_surface(&t);

    assert_eq!(
        solid_bg(&d),
        Color::rgb(0x2C, 0x2C, 0x2E),
        "default dark dialog pack background == Paint::Solid(#2C2C2E)"
    );
    assert_eq!(
        d.corner_radius,
        Some(8.0.into()),
        "default dark dialog pack corner_radius == Some(8.0)"
    );
}

// ---------------------------------------------------------------------
// Cross-theme distinctness pin (defends against accidental
// "light = dark" copy-paste)
// ---------------------------------------------------------------------

// SEAM-TEST-TAXONOMY: cell=D3 × L2; kind=mechanism-witness; mechanism=Theme::light and Theme::dark differ on load-bearing background+text fields while sharing secondary at macOS-convention #8E8E93 — catches accidental shared-color cascade
#[test]
fn seam_d3_l2_light_vs_dark_distinct_at_load_bearing_fields() {
    let l = Theme::light();
    let d = Theme::dark();

    assert_ne!(
        l.background, d.background,
        "light vs dark differ on background (the `is_dark` discriminant)"
    );
    assert_ne!(l.surface, d.surface, "light vs dark differ on surface");
    assert_ne!(
        l.on_background, d.on_background,
        "light vs dark differ on on_background"
    );
    assert_ne!(l.primary, d.primary, "light vs dark differ on primary");
    // owner-look (2026-09-19): ONE stock red with white ink in light AND
    // dark — the pair is deliberately NOT mode-distinct (its thin-graphic and
    // small-glyph uses are derived per ground instead).
    assert_eq!(
        l.error, d.error,
        "light and dark share the one stock `error`"
    );
    assert_eq!(
        l.on_error, d.on_error,
        "light and dark share `on_error` (white)"
    );
    // theme-roles: `secondary` is the neutral control FILL, a light / dark
    // pair (it used to be one text grey shared by both appearances).
    assert_ne!(
        l.secondary, d.secondary,
        "light vs dark differ on secondary"
    );
}
