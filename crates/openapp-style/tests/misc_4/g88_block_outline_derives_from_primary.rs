//! **GAPS G88 — the RichDocArea selected-block outline is DERIVED from the
//! theme's `primary` role, not a hardcoded blue.**
//!
//! Before G88 `defaults::rich_doc_area(..).block_outline` was a fixed hex
//! (`0x3B82D6` light / `0x58A6FF` dark) with no path back to the palette, so a
//! `with_theme` scope / `ThemeSpec::with_primary` override could not retint the
//! frame a selected image / equation / table draws. G88 derives it from
//! `theme.primary` (opaque), the way the selection band already tracks
//! `primary`.
//!
//! These pin the INVARIANT — the outline equals the theme's OWN `primary` role
//! (a round-trip through the role), never a literal RGB — so a future palette
//! re-pick keeps the pin green while a regression to a hardcoded blue turns it
//! red.

#![forbid(unsafe_code)]

use openapp_paint::Color;
use openapp_style::{defaults, Theme, ThemeSpec};

fn opaque(c: Color) -> Color {
    Color::rgba(c.r(), c.g(), c.b(), 0xFF)
}

#[test]
fn block_outline_is_the_themes_primary_role_in_both_modes() {
    let l = Theme::light();
    assert_eq!(
        defaults::rich_doc_area(&l).block_outline,
        opaque(l.primary),
        "the light selected-block outline must be the theme's own `primary` role \
         (opaque), not a hardcoded blue"
    );

    let d = Theme::dark();
    assert_eq!(
        defaults::rich_doc_area(&d).block_outline,
        opaque(d.primary),
        "the dark selected-block outline must be the theme's own `primary` role \
         (opaque), not a hardcoded blue"
    );
}

#[test]
fn a_theme_spec_primary_override_retints_the_block_outline() {
    // A brand accent nothing in the built-in palettes uses (pure green), so a
    // stale hardcoded blue cannot accidentally satisfy the assertion.
    let brand = Color::rgb(0x11, 0xAA, 0x33);
    let themed = ThemeSpec::light().with_primary(brand).resolve();

    assert_eq!(
        themed.primary, brand,
        "sanity: the ThemeSpec override reaches the resolved `primary` role"
    );
    assert_eq!(
        defaults::rich_doc_area(&themed).block_outline,
        opaque(brand),
        "a `ThemeSpec::with_primary` override must retint the selected-block \
         outline — the derivation follows `primary`, so a `with_theme` scope reaches it"
    );

    // And the dark family tracks its own overridden primary too.
    let themed_dark = ThemeSpec::dark().with_primary(brand).resolve();
    assert_eq!(
        defaults::rich_doc_area(&themed_dark).block_outline,
        opaque(brand),
    );
}

#[test]
fn the_outline_is_opaque_even_if_primary_carries_alpha() {
    // A translucent primary must still yield a SOLID outline stroke.
    let translucent = Color::rgba(0x20, 0x40, 0x80, 0x40);
    let themed = ThemeSpec::light().with_primary(translucent).resolve();
    let outline = defaults::rich_doc_area(&themed).block_outline;
    assert_eq!(outline.a(), 0xFF, "the block outline stroke must be opaque");
    assert_eq!(
        (outline.r(), outline.g(), outline.b()),
        (0x20, 0x40, 0x80),
        "the RGB tracks `primary`; only the alpha is forced opaque"
    );
}
