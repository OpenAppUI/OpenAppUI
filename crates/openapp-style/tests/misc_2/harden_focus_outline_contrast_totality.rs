//! **focus-outline** — `defaults::focus_outline` is TOTAL and always visible.
//!
//! The ring colour is the brand `primary`, opaque, moved toward the
//! `on_background` pole only as far as it takes to clear 3:1 against the
//! background, the surface AND the `secondary` ground (card `w5-151`, D1; was:
//! both the background and the surface). Over arbitrary primaries and grounds
//! the derivation must terminate and either clear the bar on every ground or
//! return the `on_background` pole itself (the best available answer when no
//! blend reaches it). It never returns a translucent ring, and it never moves
//! a `primary` that already clears.

use openapp_paint::Color;

use openapp_style::defaults::focus_outline;
use openapp_style::stock_literals::FOCUS_RING_MIN_CONTRAST;
use openapp_style::Theme;
use proptest::prelude::*;

fn any_color() -> impl Strategy<Value = Color> {
    any::<u32>().prop_map(Color::from_rgba_u32)
}

// The fallback preserves the ink's polarity using the complement of the
// most readable ink on that color (Color's one policy).
fn pole_of(c: Color) -> Color {
    Color::from_rgba_u32(c.pole().to_rgba_u32() ^ 0xFFFF_FF00)
}

#[test]
fn middle_band_fallback_preserves_the_canonical_ink_polarity() {
    assert_eq!(
        pole_of(Color::rgb(0x77, 0x77, 0x77)),
        Color::rgb(255, 255, 255)
    );
    assert_eq!(pole_of(Color::rgb(0, 0, 0)), Color::rgb(0, 0, 0));
    assert_eq!(
        pole_of(Color::rgb(255, 255, 255)),
        Color::rgb(255, 255, 255)
    );
}

fn clears(t: &Theme, ring: Color) -> bool {
    [t.background, t.surface, t.secondary]
        .iter()
        .all(|g| g.contrast_against(ring) >= FOCUS_RING_MIN_CONTRAST)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn the_ring_clears_both_grounds_or_is_the_on_background_pole(
        dark in any::<bool>(),
        primary in any_color(),
        background in any_color(),
        surface in any_color(),
        secondary in any_color(),
        on_background in any_color(),
    ) {
        let mut t = if dark { Theme::dark() } else { Theme::light() };
        t.primary = primary;
        t.background = background;
        t.surface = surface;
        t.secondary = secondary;
        t.on_background = on_background;
        let ring = focus_outline(&t).resolve(&t).color;
        prop_assert_eq!(ring.a(), 0xFF, "the ring is opaque");
        prop_assert!(
            clears(&t, ring) || ring == pole_of(on_background),
            "ring {:?} neither clears 3:1 on bg {:?} / surface {:?} / secondary {:?} nor is the \
             on_background pole",
            ring, background, surface, secondary
        );
        let opaque_primary = Color::rgb(primary.r(), primary.g(), primary.b());
        if clears(&t, opaque_primary) {
            prop_assert_eq!(ring, opaque_primary, "a primary that clears is left alone");
        }
    }
}

/// The stock dark theme is the case that motivated the derivation: raw
/// `primary` is 2.98:1 on the dark surface (and 2.61:1 on the dark `secondary`,
/// w5-151 D1); the ring is a lighten of it that clears every ground and stays
/// the brand blue — nearer `primary` than the `on_background` pole on every
/// channel.
#[test]
fn stock_dark_ring_is_a_minimal_lighten_of_primary() {
    let t = Theme::dark();
    assert!((t.surface).contrast_against(t.primary) < FOCUS_RING_MIN_CONTRAST);
    let ring = focus_outline(&t).resolve(&t).color;
    assert!(clears(&t, ring), "ring {ring:?}");
    assert!(
        ring.b() > ring.r() && ring.b() > ring.g(),
        "still the brand blue: {ring:?}"
    );
    let pole = pole_of(t.on_background);
    for (a, p, q) in [
        (ring.r(), t.primary.r(), pole.r()),
        (ring.g(), t.primary.g(), pole.g()),
        (ring.b(), t.primary.b(), pole.b()),
    ] {
        assert!(
            a.abs_diff(p) < a.abs_diff(q),
            "a SMALL step, still the brand: {ring:?} vs primary {:?} / pole {pole:?}",
            t.primary
        );
    }
}
