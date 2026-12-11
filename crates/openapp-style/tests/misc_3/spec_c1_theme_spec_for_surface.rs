//! **w-unit (`with_theme` C1)** — `ThemeSpec::for_surface` chrome-band builder
//! (`with_theme` SPEC §Q1 / §Public API `theme_spec.rs`).
//!
//! Pins:
//!
//! - **dark backdrop → dark family** — a low-luminance band color resolves to
//!   the DARK role family (`is_dark()` true, dark-derived Primary button fill,
//!   white default text) with `background`/`surface` seeded to the band color;
//! - **light backdrop → light family** — a high-luminance band color resolves
//!   to the LIGHT family (`is_dark()` false, black default text);
//! - **luminance decided in the constructor** — the light/dark family is chosen
//!   at BUILD time by relative luminance, so two backdrops on opposite sides of
//!   the threshold pick opposite families (never a paint-time guess).
//!
//! # RED-first evidence (AP#18 revert-replay)
//!
//! `for_surface` is NEW. RED confirmed by revert-replay:
//!
//! - Revert `let is_dark = relative_luminance(bg) < 0.5;` to `let is_dark =
//!   false;` ⇒ `dark_backdrop_selects_dark_family` RED (the band would resolve
//!   the light family).
//! - Revert `.with_background(bg)` to a no-op ⇒ `for_surface_seeds_background`
//!   RED.

use openapp_paint::{Color, Paint};
use openapp_style::{defaults, ButtonVariantKind, Theme, ThemeSpec};

/// The CoWriter header band `#3f76b6` — a mid blue whose relative luminance is
/// well below 0.5 (≈0.17), so it MUST pick the dark family + white text.
const HEADER_BG: Color = Color::rgb(0x3f, 0x76, 0xb6);
/// A near-white light band.
const LIGHT_BG: Color = Color::rgb(0xF0, 0xF0, 0xF2);

/// The resolved Primary button fill for a theme — CARD B1: resolved on read from
/// the theme's tokens by `defaults::button_slots` (the `base` slot's solid
/// background), no stored `buttons` field.
fn primary_fill(theme: &Theme) -> Color {
    let base = defaults::button_slots(theme, ButtonVariantKind::Primary)
        .base
        .expect("button_slots base is Some");
    match base.background.as_ref().map(|b| b.resolve(theme)) {
        Some(Paint::Solid(c)) => c,
        other => panic!("expected a Solid base fill, got {other:?}"),
    }
}

#[test]
fn dark_backdrop_selects_dark_family() {
    let theme = ThemeSpec::for_surface(HEADER_BG).resolve();

    // Dark family: the authoritative mode bit is dark.
    assert!(
        theme.is_dark(),
        "a low-luminance band color must select the DARK role family"
    );
    // The band color seeds background + surface (Theme roles are `Color`).
    assert_eq!(
        theme.background, HEADER_BG,
        "for_surface seeds the background role to the band color"
    );
    // Default text on the band is white (readable on a dark backdrop).
    assert_eq!(
        theme.on_background,
        Color::rgb(0xFF, 0xFF, 0xFF),
        "dark band → white default text"
    );
    // The resolved Primary fill is the DARK family's derived fill, not the
    // light family's — proven by matching the dark default and differing from
    // the light default.
    assert_eq!(
        primary_fill(&theme),
        primary_fill(&ThemeSpec::dark().resolve()),
        "for_surface(dark band) derives the dark Primary fill"
    );
    assert_ne!(
        primary_fill(&theme),
        primary_fill(&ThemeSpec::light().resolve()),
        "no-vacuous-pass: the dark Primary fill differs from the light one"
    );
}

#[test]
fn light_backdrop_selects_light_family() {
    let theme = ThemeSpec::for_surface(LIGHT_BG).resolve();
    assert!(
        !theme.is_dark(),
        "a high-luminance band color must select the LIGHT role family"
    );
    assert_eq!(
        theme.on_background,
        Color::rgb(0x00, 0x00, 0x00),
        "light band → black default text"
    );
}

#[test]
fn for_surface_seeds_background() {
    let theme = ThemeSpec::for_surface(HEADER_BG).resolve();
    assert_eq!(
        theme.background, HEADER_BG,
        "for_surface must seed the resolved background role to the band color"
    );
    // surface is seeded to the same band color (conservative seeding).
    assert_eq!(
        theme.surface, HEADER_BG,
        "for_surface seeds the surface role to the band color too"
    );
}

#[test]
fn luminance_decided_in_constructor_picks_opposite_families() {
    // Two backdrops on opposite sides of the luminance threshold pick opposite
    // families — the choice is made at build time, deterministically.
    let dark = ThemeSpec::for_surface(HEADER_BG).resolve();
    let light = ThemeSpec::for_surface(LIGHT_BG).resolve();
    assert!(
        dark.is_dark() && !light.is_dark(),
        "for_surface picks the family by luminance in the constructor \
         (dark band → dark, light band → light)"
    );
}
