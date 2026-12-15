//! CARD A2 — the TYPE token (`Theme::type_scale.body`) is the de-jure source of
//! the cascade-root font size.
//!
//! A1 named the token and made `Theme::font_size_body()` a pure read of
//! `type_scale.body`. A2 routes the CASCADE-ROOT seed through the token from BOTH
//! ends of the cascade origin:
//!
//! - [`ComputedStyle::from_theme`] seeds `font_size` from `theme.type_scale.body`
//!   (the theme-driven root, per `subscribe_theme`); and
//! - [`ComputedStyle::root_default`] seeds `font_size` from
//!   `TypeScale::baseline().body` (the framework-default root, the no-theme
//!   fallback) — NOT a second independent read of the loose
//!   `DEFAULT_FONT_SIZE_BODY` scalar.
//!
//! so the two cascade origins are welded to ONE source (the token) BY
//! CONSTRUCTION rather than by two 14.0 literals happening to agree.
//!
//! # What each witness pins (the INVARIANT, never a derived absolute)
//!
//! - `cascade_root_font_size_is_the_type_token` — `from_theme(t).font_size ==
//!   t.type_scale.body` for light, dark, AND a NON-default body. The
//!   non-default arm is the band-aid teeth: a fix that hard-codes the seed
//!   (`style.font_size = 14.0`) or reads a frozen constant instead of the
//!   theme's token passes the two built-in modes (both carry the baseline body)
//!   but FAILS the overridden-body arm. It is a RELATIONSHIP (root == token),
//!   never `== 14.0`.
//! - `root_default_and_from_theme_light_share_the_type_token` — the
//!   by-construction identity the card names: the framework-default root and the
//!   light-theme root agree on `font_size` AND both equal
//!   `Theme::light().type_scale.body`. A fix that leaves `root_default` reading a
//!   scalar that could drift from the token is caught the day the token moves off
//!   14.0 (a later design pass) — the identity is what keeps a ratio reproducing
//!   its historic absolute at the default cascade.
//! - `type_scale_body_moves_the_cascade_root` — changing `type_scale.body`
//!   through `ThemeSpec` MOVES the cascade-root `font_size` by exactly the token
//!   (the style half of the widget-advance witness in
//!   `crates/openapp-widgets/tests/behav_42/behav_a2_type_token_scales_text_advance.rs`).
//!
//! # AP#18
//!
//! A2 is a value-preserving RESTRUCTURE — both the pre-A2 read
//! (`theme.font_size_body()`, itself `type_scale.body`) and the pre-A2
//! `root_default` scalar (`DEFAULT_FONT_SIZE_BODY == TypeScale::baseline().body`)
//! carry the SAME 14.0, so reverting the diff leaves these invariant witnesses
//! GREEN (the point of the wave: no pixel moves; see the framedump sha256 in the
//! card report). Their teeth are BAND-AID immunity, proven by the non-default
//! arm above: injecting a hard-coded `style.font_size = 14.0` into `from_theme`
//! turns `cascade_root_font_size_is_the_type_token`'s overridden-body arm and the
//! widget-advance witness RED.

#![forbid(unsafe_code)]

use openapp_style::{ComputedStyle, Theme, ThemeSpec, TypeScale};

/// `from_theme` seeds the cascade-root `font_size` from the theme's TYPE token
/// `type_scale.body` — for both built-in modes and for an app-overridden body.
#[test]
fn cascade_root_font_size_is_the_type_token() {
    for (mode, theme) in [("light", Theme::light()), ("dark", Theme::dark())] {
        let root = ComputedStyle::from_theme(&theme);
        assert_eq!(
            root.font_size, theme.type_scale.body,
            "{mode}: the cascade-root font_size MUST equal the theme's TYPE token \
             type_scale.body (A2 — the token is the de-jure cascade-root type \
             source, not a loose scalar)"
        );
    }

    // Band-aid teeth: a NON-default body proves the seed tracks the TOKEN, not a
    // frozen 14.0. A `from_theme` that hard-codes the size (or reads
    // DEFAULT_FONT_SIZE_BODY instead of the theme's token) passes the two modes
    // above but fails HERE.
    let custom = TypeScale::baseline().with_body(22.0);
    let themed = ThemeSpec::light().with_type_scale(custom).resolve();
    let root = ComputedStyle::from_theme(&themed);
    assert_eq!(
        root.font_size, 22.0,
        "an overridden type_scale.body MUST flow to the cascade root — the seed \
         reads the theme's token, not a frozen constant"
    );
    assert_eq!(
        root.font_size, themed.type_scale.body,
        "cascade-root font_size stays == type_scale.body under an override"
    );
}

/// The by-construction identity (card A2): the framework-default cascade root and
/// the light-theme cascade root agree on `font_size`, and both equal the light
/// theme's TYPE token. This is what makes "a ratio reproduces its historic
/// absolute at the default cascade" a property of ONE source, not two literals.
///
/// Scope note — `from_theme` is a SHALLOW root that overrides {background,
/// surface, color, font_family, font_size} and the ramps. Of those,
/// `background`/`surface` legitimately DIFFER between `root_default` (the
/// transparent no-window default) and `from_theme(light)` (the solid themed
/// surfaces), so the identity is asserted on the fields where the light-anchored
/// framework defaults DO coincide with the light theme — the TYPE token first.
#[test]
fn root_default_and_from_theme_light_share_the_type_token() {
    let root_default = ComputedStyle::root_default();
    let from_light = ComputedStyle::from_theme(&Theme::light());
    let light = Theme::light();

    // The headline: the type seed is one source (the token) from both origins.
    assert_eq!(
        root_default.font_size, from_light.font_size,
        "root_default().font_size MUST equal from_theme(light).font_size — one \
         cascade-root type source (the token), by construction"
    );
    assert_eq!(
        root_default.font_size, light.type_scale.body,
        "root_default().font_size MUST equal Theme::light().type_scale.body — \
         the framework-default root is seeded from the TYPE token, not a second \
         independent read of DEFAULT_FONT_SIZE_BODY"
    );

    // The remaining seeded fields whose light-anchored framework defaults DO
    // coincide with the light theme (background/surface excluded — they
    // legitimately differ; see the doc note). These already held pre-A2 and
    // stay pinned so an A2 refactor cannot silently perturb the shallow root.
    assert_eq!(
        root_default.ink(&Theme::light()),
        from_light.ink(&Theme::light()),
        "color coincidence"
    );
    assert_eq!(
        root_default.font_family, from_light.font_family,
        "font_family coincidence"
    );
}

/// Changing `type_scale.body` through `ThemeSpec` MOVES the cascade-root
/// `font_size` by exactly the new token — the style half of the widget-advance
/// witness. A relationship (root tracks token), never a pinned absolute.
#[test]
fn type_scale_body_moves_the_cascade_root() {
    let base = ComputedStyle::from_theme(&Theme::light()).font_size;

    let doubled = TypeScale::baseline().with_body(base * 2.0);
    let themed = ThemeSpec::light().with_type_scale(doubled).resolve();
    let moved = ComputedStyle::from_theme(&themed).font_size;

    assert_eq!(
        moved,
        base * 2.0,
        "doubling type_scale.body must double the cascade-root font_size — the \
         root tracks the token (relationship, not an absolute)"
    );
    assert_eq!(
        moved, themed.type_scale.body,
        "cascade-root font_size stays welded to the theme's token after the move"
    );
}
