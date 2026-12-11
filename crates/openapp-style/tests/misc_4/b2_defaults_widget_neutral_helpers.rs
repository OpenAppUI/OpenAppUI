//! **CARD B2 — value parity for the token-derived widget-neutral `defaults`
//! helpers (crate-local).**
//!
//! B2 collapsed the widget-side `is_dark` branches for the genuinely
//! widget-specific neutral chrome (colors with no semantic `Theme` role) into
//! these token-derived `defaults::` helpers, so the mode discrimination lives in
//! ONE place — this style layer — and the widgets reach color with zero mode
//! logic. This crate-local witness pins each helper to the EXACT `palette`
//! constant the retired inline branch selected, in BOTH modes, and asserts each
//! is genuinely mode-selected (a real light/dark difference). Referencing the
//! `palette` const rather than a bare hex keeps the pin band-aid-immune and
//! tracks a future palette re-pick.

#![forbid(unsafe_code)]

use openapp_paint::Color;
use openapp_style::defaults::WashState;
use openapp_style::{defaults, palette, ButtonVariantKind, GroundRole, Theme};

#[test]
fn widget_neutral_helpers_reproduce_the_retired_pairs() {
    let l = Theme::light();
    let d = Theme::dark();

    // Design pass B9 — ONE neutral fill family; theme-roles: it IS the
    // `secondary` role (stock = the NEUTRAL_FILL pair).
    assert_eq!(defaults::neutral_fill(&l), l.secondary);
    assert_eq!(defaults::neutral_fill(&l), palette::NEUTRAL_FILL_LIGHT);
    assert_eq!(defaults::neutral_fill(&d), palette::NEUTRAL_FILL_DARK);

    // Its HOVER — card `w3-13` re-point. This pinned `neutral_fill_hover`, a
    // derived SOLID step 13/255 toward `on_secondary`. What replaced it is the
    // stock state layer over that same fill: the `secondary`-grounded wash,
    // `on_secondary` at the `Theme::wash` alpha. The invariant the old pin
    // carried survives, and is pinned here without a baked RGB: the hover
    // moves the neutral fill TOWARD ITS OWN INK (darker on light, lighter on
    // dark, and toward a brand's ink when a brand recolours the role), and it
    // is a layer OVER the fill, never an opacity dim that lets the backdrop
    // bleed through (the Support-Desk ⌘K finding).
    let mut brand = l.clone();
    brand.secondary = Color::rgb(0x20, 0x80, 0xF0);
    brand.on_secondary = Color::rgb(0xFF, 0xFF, 0xFF);
    for (name, t) in [("light", &l), ("dark", &d), ("brand", &brand)] {
        let slots = defaults::button_slots(t, ButtonVariantKind::Secondary);
        let base = slots.base.as_ref().expect("the Secondary pack has a base");
        assert!(
            matches!(
                base.background.as_ref().map(|b| b.resolve(t)),
                Some(openapp_paint::Paint::Solid(c)) if c == defaults::neutral_fill(t)
            ),
            "{name}: the Secondary button rests on THE neutral fill"
        );
        let hover = slots
            .hover
            .as_ref()
            .expect("the Secondary pack has a hover rung");
        assert_eq!(
            hover.wash,
            Some(defaults::wash(t, GroundRole::Secondary, WashState::Hover)),
            "{name}: the neutral hover is the secondary-grounded wash"
        );
        assert!(
            hover.background.is_none() && hover.opacity.is_none(),
            "{name}: the hover is a LAYER over the fill — it neither replaces the \
             fill nor dims the control"
        );
        let layer = defaults::wash(t, GroundRole::Secondary, WashState::Hover).resolve(t);
        assert_eq!(
            (layer.r(), layer.g(), layer.b()),
            (t.on_secondary.r(), t.on_secondary.g(), t.on_secondary.b()),
            "{name}: the layer is inked with the fill's OWN ink, so it moves the \
             fill toward that ink — a brand's too"
        );
        assert_eq!(
            layer.a(),
            t.wash.hover,
            "{name}: at the token's hover alpha"
        );
    }
    // Direction at stock, as the retired pin had it: darker on light, lighter
    // on dark.
    let lum = |c: Color| u32::from(c.r()) + u32::from(c.g()) + u32::from(c.b());
    assert!(lum(l.on_secondary) < lum(defaults::neutral_fill(&l)));
    assert!(lum(d.on_secondary) > lum(defaults::neutral_fill(&d)));
    // rule-stragglers: the control border (the retired mode-selected
    // `hairline` constants) is DERIVED from the `on_background` role.
    assert_eq!(defaults::border(&l), Color::rgba(0x00, 0x00, 0x00, 0x73));
    assert_eq!(defaults::border(&d), Color::rgba(0xFF, 0xFF, 0xFF, 0x73));

    // w3-03: the segment pill is THE raised surface — the retired
    // `SEGMENTED_CONTROL_INDICATOR` pair, derived from `surface`.
    assert_eq!(defaults::raised_surface(&l), Color::rgb(0xFF, 0xFF, 0xFF));
    assert_eq!(defaults::raised_surface(&d), Color::rgb(0x63, 0x63, 0x65));

    // The toolbar overflow pill rests on the toolbar's own HOVER layer (card
    // `w3-13` retired the `TOOLBAR_HOVER_WASH` pair it used to read).
    for t in [&l, &d] {
        assert_eq!(
            defaults::toolbar_overflow_wash(t),
            defaults::wash(t, GroundRole::Background, WashState::Hover).resolve(t)
        );
    }

    // (w3-04: the Avatar ring helper is gone — the ring is the `background`
    // role, read at the paint site.)

    // The mode SURFACE pole (white on light / black on dark) — the INVERSE of
    // the `on_background` ink pole; the overlay legibility floor.
    assert_eq!(defaults::surface_pole(&l), Color::rgb(0xFF, 0xFF, 0xFF));
    assert_eq!(defaults::surface_pole(&d), Color::rgb(0x00, 0x00, 0x00));
    assert_eq!(defaults::surface_pole(&l), palette::NEUTRAL_SURFACE_WHITE);
    assert_ne!(defaults::surface_pole(&l), l.on_background);
    assert_ne!(defaults::surface_pole(&d), d.on_background);

    for (a, b) in [
        (defaults::neutral_fill(&l), defaults::neutral_fill(&d)),
        (defaults::raised_surface(&l), defaults::raised_surface(&d)),
        (
            defaults::toolbar_overflow_wash(&l),
            defaults::toolbar_overflow_wash(&d),
        ),
        (defaults::surface_pole(&l), defaults::surface_pole(&d)),
    ] {
        assert_ne!(
            a, b,
            "a collapsed helper must still differ between light and dark"
        );
    }
}

/// Card `w3-03`: THE rule ink on a coloured ground is that ground's own ink at
/// the theme's rule token; on the page grounds it IS `defaults::rule`.
#[test]
fn rule_on_a_ground_is_that_grounds_ink_at_the_rule_alpha() {
    for t in [Theme::light(), Theme::dark()] {
        for ground in [GroundRole::Background, GroundRole::Surface] {
            assert_eq!(
                defaults::rule_on(&t, ground).resolve(&t),
                defaults::rule(&t)
            );
        }
        assert_eq!(
            defaults::rule_on(&t, GroundRole::Primary).resolve(&t),
            t.on_primary.with_alpha(t.lines.rule)
        );
        assert_eq!(
            defaults::rule_on(&t, GroundRole::Error).resolve(&t),
            t.on_error.with_alpha(t.lines.rule)
        );
    }
}
