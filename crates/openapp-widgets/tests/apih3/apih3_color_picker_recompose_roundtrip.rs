//! api-harden Wave 3 (picker-math) — `ColorPicker` decompose→recompose
//! stability, INCLUDING the achromatic (grey) seed the paint-crate suite
//! excludes.
//!
//! **Ledger proptest target #10.** `ColorPicker`'s drag / keyboard-nudge
//! arms all recompose the bound color via the SAME expression
//! (`color_picker.rs` `drag_sv`/`drag_hue`/`drag_alpha`/`nudge_sv`):
//!
//! ```ignore
//! Color::from_hsv(cur.hue(), cur.saturation(), cur.value(), a)
//! ```
//!
//! i.e. it fully decomposes the current color to HSV and recomposes it,
//! changing only the one dragged channel. For an ALPHA-only drag that is a
//! pure RGB round-trip: the SV/hue channels must survive the
//! decompose→recompose untouched, **including when the seed is grey**
//! (`r == g == b`, `delta == 0`) — where `hue()` returns the sentinel `0.0`
//! and `saturation()` returns `0.0`.
//!
//! The paint crate's `prop_color_hsv_totality_round_trip.rs` proves the
//! round-trip for every NON-grey packed color (`prop_assume!(!(r==g&&g==b))`)
//! but SKIPS the achromatic case. This file closes exactly that gap at the
//! picker's recompose contract, plus the hue-near-360 boundary the CP-1 cap
//! (`HUE_MAX = 359.5`) guards.
//!
//! Band-aid-immune: asserts the recomposed `Color`'s channels against the
//! seed, never a source string.
//!
//! **miri:** pure `f32` sextant arithmetic on a packed `u32` newtype — no
//! Signal/Painter/FFI. miri-viable
//! (`cargo +nightly miri test -p openapp-widgets --test
//! apih3_color_picker_recompose_roundtrip`).

#![forbid(unsafe_code)]

use openapp_paint::Color;
use proptest::prelude::*;

/// The picker's alpha-drag recompose (`drag_alpha`): decompose the seed to
/// HSV, recompose preserving `(h, s, v)`, change only alpha.
fn recompose_preserving_hsv(seed: Color, new_alpha: f32) -> Color {
    Color::from_hsv(seed.hue(), seed.saturation(), seed.value(), new_alpha)
}

/// Channels agree within the u8-quantization + f32-sextant tolerance the
/// paint suite uses.
fn close(a: u8, b: u8) -> bool {
    (a as i16 - b as i16).abs() <= 2
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    // (1) FULL packed-RGB space INCLUDING greys: the alpha-only recompose
    // reproduces the seed RGB within tolerance for EVERY color, achromatic
    // or not. This is the arm the paint suite omits.
    #[test]
    fn alpha_recompose_round_trips_all_colors_incl_grey(
        r in 0u8..=255, g in 0u8..=255, b in 0u8..=255,
        alpha in 0.0_f32..=1.0,
    ) {
        let seed = Color::rgb(r, g, b);
        let back = recompose_preserving_hsv(seed, alpha);
        prop_assert!(
            close(back.r(), r) && close(back.g(), g) && close(back.b(), b),
            "alpha-recompose #{r:02X}{g:02X}{b:02X} (hsv h={} s={} v={}) -> \
             #{:02X}{:02X}{:02X} must preserve RGB within 2/channel",
            seed.hue(), seed.saturation(), seed.value(), back.r(), back.g(), back.b()
        );
    }

    // (2) GREY-focused arm: for every grey ramp value the recompose is EXACT
    // (grey has c = v*s = v*0 = 0, so every channel is channel_u8(value) =
    // the seed's own quantized brightness). Tightens (1) to == for greys.
    #[test]
    fn grey_ramp_alpha_recompose_is_exact(level in 0u8..=255, alpha in 0.0_f32..=1.0) {
        let seed = Color::rgb(level, level, level);
        let back = recompose_preserving_hsv(seed, alpha);
        prop_assert_eq!(
            (back.r(), back.g(), back.b()),
            (level, level, level),
            "grey level {} must recompose EXACTLY (achromatic seed, sat==0)", level
        );
    }

    // (3) The recompose is TOTAL for a grey even with a pathological alpha
    // (NaN/±Inf): channel_u8 saturates the alpha, the RGB stays the grey, and
    // the result re-decomposes to finite HSV (no NaN-poisoned channel).
    #[test]
    fn grey_recompose_total_over_pathological_alpha(
        level in 0u8..=255,
        alpha in prop::sample::select(vec![
            f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0, 2.0, 0.5,
        ]),
    ) {
        let seed = Color::rgb(level, level, level);
        let back = recompose_preserving_hsv(seed, alpha);
        prop_assert_eq!((back.r(), back.g(), back.b()), (level, level, level),
            "grey RGB survives a pathological alpha");
        prop_assert!(
            back.hue().is_finite() && back.saturation().is_finite() && back.value().is_finite(),
            "re-decomposed HSV must be finite (no NaN-poison from a bad alpha)"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────
// Deterministic pins.
// ─────────────────────────────────────────────────────────────────────

/// The hue-near-360 boundary the picker's CP-1 cap protects: a color built
/// at `HUE_MAX`-adjacent hue must recompose without the hue collapsing to
/// red (0°). `from_hsv(359.5, 1, 1, 1)` is a violet just shy of red; its
/// decomposed hue must stay well above 0 (not wrap), and re-composing it
/// reproduces the same color.
#[test]
fn hue_near_360_does_not_wrap_to_red() {
    let violet = Color::from_hsv(359.5, 1.0, 1.0, 1.0);
    let h = violet.hue();
    assert!(
        h > 300.0,
        "a hue-359.5 color must decompose to a hue in the violet/red band \
         (> 300°), not wrap to 0° red; got {h}"
    );
    // Recompose preserving all channels reproduces the color exactly.
    let back = recompose_preserving_hsv(violet, 1.0);
    assert!(
        close(back.r(), violet.r()) && close(back.g(), violet.g()) && close(back.b(), violet.b()),
        "the hue-359.5 color must round-trip through decompose→recompose"
    );
}

/// Pure black and pure white are the achromatic extremes (`value == 0` and
/// the full-brightness grey): both must recompose exactly.
#[test]
fn achromatic_extremes_recompose_exactly() {
    for seed in [
        Color::rgb(0, 0, 0),
        Color::rgb(255, 255, 255),
        Color::rgb(128, 128, 128),
    ] {
        let back = recompose_preserving_hsv(seed, 0.5);
        assert_eq!(
            (back.r(), back.g(), back.b()),
            (seed.r(), seed.g(), seed.b()),
            "achromatic extreme #{:02X}{:02X}{:02X} must recompose exactly",
            seed.r(),
            seed.g(),
            seed.b()
        );
    }
}
