//! **CARD B2 — value parity: every collapsed `is_dark` branch renders the SAME
//! color light AND dark as it did pre-B2.**
//!
//! Each widget-side `is_dark` branch became a TOKEN read — a `Theme` role, an
//! `on_background`-pole overlay, `primary` for the focus ring, or a `defaults::`
//! color helper. This witness pins the INVARIANT that each token read reproduces
//! the exact color the retired branch selected, in BOTH modes, by comparing
//! against the SAME `palette` constant / role the old branch used (never a bare
//! hex literal — so the pin stays band-aid-immune and tracks a palette re-pick).
//! If any role/pack value drifted from the pre-B2 selection the default state
//! would no longer be byte-identical, and this fires.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_paint::Color;
use openapp_style::defaults::WashState;
use openapp_style::{defaults, palette, ButtonVariantKind, GroundRole, Theme};
// ── The role anchors the role-read collapses depend on (number bg, toolbar
//    indicator ink, toast Error, slider fill, focus ring, chrome-overlay pole).
//    If any of these drift, a role-read collapse stops being byte-identical. ──
#[test]
fn role_anchors_match_the_retired_branch_constants() {
    let l = Theme::light();
    let d = Theme::dark();
    // slider fill/thumb + focus ring accent (`primary`).
    assert_eq!(l.primary, Color::rgb(0x00, 0x69, 0xDB));
    assert_eq!(d.primary, Color::rgb(0x00, 0x70, 0xE8));
    // NumberField enabled/disabled backdrop (`surface` / `background`).
    assert_eq!(l.surface, palette::NEUTRAL_SURFACE_WHITE);
    assert_eq!(d.surface, palette::NEUTRAL_SURFACE_DARK);
    assert_eq!(l.background, palette::NEUTRAL_BACKDROP_LIGHT);
    assert_eq!(d.background, palette::NEUTRAL_BACKDROP_DARK);
    // Toolbar overflow ink + the chrome-overlay / disabled-dim / stepper poles
    // (`on_background` is the pure black/white ink pole on the two sets).
    assert_eq!(l.on_background, palette::NEUTRAL_TEXT_BLACK);
    assert_eq!(d.on_background, palette::NEUTRAL_SURFACE_WHITE);
    assert_eq!(l.on_background, Color::rgb(0x00, 0x00, 0x00));
    assert_eq!(d.on_background, Color::rgb(0xFF, 0xFF, 0xFF));
    // Toast Error pill (`error`) — theme-roles: the measured stock pair per
    // mode (white ink on the light red, black ink on the dark salmon).
    assert_eq!(l.error, palette::ERROR_FILL);
    assert_eq!(d.error, palette::ERROR_FILL);
}

/// focus-outline: the ring is the OPAQUE brand primary where primary already
/// clears 3:1 on both grounds (stock light), and still follows the mode.
#[test]
fn focus_ring_color_is_the_primary_accent_each_mode() {
    assert_eq!(
        defaults::focus_outline(&Theme::light())
            .resolve(&Theme::light())
            .color,
        palette::PRIMARY_FILL_LIGHT
    );
    assert_ne!(
        defaults::focus_outline(&Theme::light())
            .resolve(&Theme::light())
            .color,
        defaults::focus_outline(&Theme::dark())
            .resolve(&Theme::dark())
            .color
    );
}

#[test]
fn chrome_overlay_is_the_on_background_pole_at_the_state_alpha() {
    // styleable-adoption family 4 RE-POINT (not a weakening): the value this
    // cell pins — THE stock state layer on the background ground — lived in
    // `pseudo_state_paint::chrome_overlay` until its last callers moved onto
    // the one resolver (family 4 C8/C9); every pack's `wash` rung reads it
    // from `defaults::wash(theme, GroundRole::Background, state)` now. Same
    // assertions, on that one source.
    let layer =
        |t: &Theme, state: WashState| defaults::wash(t, GroundRole::Background, state).resolve(t);
    let l = Theme::light();
    let d = Theme::dark();
    // The invariant: overlay = the `on_background` ink pole at the state alpha
    // of the `Theme::wash` TOKEN (card `w3-13`: the alphas were literals).
    let pole = |t: &Theme, a: u8| {
        Color::rgba(
            t.on_background.r(),
            t.on_background.g(),
            t.on_background.b(),
            a,
        )
    };
    assert_eq!(layer(&l, WashState::Pressed), pole(&l, l.wash.pressed));
    assert_eq!(layer(&l, WashState::Hover), pole(&l, l.wash.hover));
    assert_eq!(layer(&d, WashState::Pressed), pole(&d, d.wash.pressed));
    assert_eq!(layer(&d, WashState::Hover), pole(&d, d.wash.hover));
    // Byte-identity to the retired pure-black/white branch: light washes toward
    // black, dark toward white.
    assert_eq!(
        layer(&l, WashState::Pressed),
        Color::rgba(0, 0, 0, l.wash.pressed)
    );
    assert_eq!(
        layer(&d, WashState::Pressed),
        Color::rgba(255, 255, 255, d.wash.pressed)
    );
    // It follows the token: a retune (or the increase-contrast floor) reaches
    // every layer.
    let mut retuned = l.clone();
    retuned.wash.hover = 77;
    retuned.wash.pressed = 111;
    assert_eq!(layer(&retuned, WashState::Hover).a(), 77);
    assert_eq!(layer(&retuned, WashState::Pressed).a(), 111);
}

#[test]
fn defaults_color_helpers_reproduce_the_retired_pairs() {
    let l = Theme::light();
    let d = Theme::dark();

    // Design pass B9: slider / dial track, chip, segmented track share THE ONE
    // neutral fill; theme-roles: it is the `secondary` role (stock = the
    // NEUTRAL_FILL pair). Its hover is no longer a derived solid step
    // (`neutral_fill_hover`, gone since card `w3-13`) but the
    // `secondary`-grounded LAYER over it — pinned where it lives, in
    // `misc_4/b2_defaults_widget_neutral_helpers`.
    assert_eq!(defaults::neutral_fill(&l), palette::NEUTRAL_FILL_LIGHT);
    assert_eq!(defaults::neutral_fill(&d), palette::NEUTRAL_FILL_DARK);
    // rule-stragglers: the control border (the retired mode-selected
    // `hairline` constants) is DERIVED from the `on_background` role.
    assert_eq!(defaults::border(&l), Color::rgba(0x00, 0x00, 0x00, 0x73));
    assert_eq!(defaults::border(&d), Color::rgba(0xFF, 0xFF, 0xFF, 0x73));
    // SegmentedControl selected indicator — since card `w3-03` THE raised
    // surface (the retired indicator pair, derived from `surface`).
    assert_eq!(defaults::raised_surface(&l), Color::rgb(0xFF, 0xFF, 0xFF));
    assert_eq!(defaults::raised_surface(&d), Color::rgb(0x63, 0x63, 0x65));
    // Toolbar overflow-indicator resting fill: the toolbar's own HOVER layer
    // (card `w3-13` retired the `TOOLBAR_HOVER_WASH` pair it used to read), so
    // the pill and the hovered toolbar button it imitates stay one look.
    for t in [&l, &d] {
        let toolbar_hover = defaults::button_slots(t, ButtonVariantKind::Toolbar)
            .hover
            .and_then(|h| h.wash)
            .expect("the stock toolbar hover rung carries a wash")
            .resolve(t);
        assert_eq!(defaults::toolbar_overflow_wash(t), toolbar_hover);
    }
    // (theme-roles: the badge-local destructive pill helper is gone — the
    // default badge is the `error` role.)
    // (w3-04: the Avatar ring helper is gone — the ring is the `background`
    // role, read at the paint site.)

    // Each helper is genuinely mode-selected (a real light/dark difference —
    // so the collapse did not silently pin one mode for both).
    for (a, b) in [
        (defaults::neutral_fill(&l), defaults::neutral_fill(&d)),
        (defaults::raised_surface(&l), defaults::raised_surface(&d)),
        (
            defaults::toolbar_overflow_wash(&l),
            defaults::toolbar_overflow_wash(&d),
        ),
    ] {
        assert_ne!(
            a, b,
            "a collapsed helper must still differ between light and dark"
        );
    }
}

#[test]
fn surface_pole_is_the_occluding_floor_inverse_of_ink() {
    let l = Theme::light();
    let d = Theme::dark();
    // White on light, black on dark — the opaque floor an occluding overlay
    // falls back to. (Byte-identical to the ChipGroup disabled scrim's
    // `if is_dark { 0 } else { 255 }`; card `w3-03` retired that reader.)
    assert_eq!(defaults::surface_pole(&l), Color::rgb(0xFF, 0xFF, 0xFF));
    assert_eq!(defaults::surface_pole(&d), Color::rgb(0x00, 0x00, 0x00));
    // It is the INVERSE of the `on_background` ink pole (the chrome-overlay
    // direction) — the two must never collapse to the same token.
    assert_ne!(defaults::surface_pole(&l), l.on_background);
    assert_ne!(defaults::surface_pole(&d), d.on_background);
}
