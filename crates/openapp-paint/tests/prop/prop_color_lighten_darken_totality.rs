//! **Phase 6.6 stream B (card p6-6-10) — `Color::{lighten, darken}` totality
//! property suite** (the HSL shade-derivation half).
//!
//! Two properties theme authors rely on every time they derive a shade:
//!
//!   (1) **Totality / finiteness.** For ANY packed `u32` color and ANY `f32`
//!       fraction — including `NaN`, `±Inf`, subnormals, and huge magnitudes —
//!       `lighten`/`darken` return a well-formed `Color` (four valid `u8`
//!       channels, no panic, no UB) whose re-decomposed HSL is finite.
//!       Two distinct mechanisms total-ize the input, and conflating them is a
//!       refactor trap: (a) a **NaN** `f` is finitized to `0.0` by the explicit
//!       `if f.is_nan()` guard at the head of `lighten`/`darken` — `f32::clamp`
//!       does NOT do this (`NaN.clamp(0.0, 1.0)` returns NaN unchanged; `clamp`
//!       only panics on a NaN *bound*, never finitizes a NaN *value*), so the
//!       guard, not the clamp, is what makes a NaN fraction a true identity
//!       no-op; (b) for any non-NaN `f`, `f.clamp(0.0, 1.0)` plus the `L'` clamp
//!       plus the saturating `channel_u8` NaN→0 cast keep every channel valid.
//!       This property pins (1) over the whole input space; the exact NaN→
//!       identity VALUE is pinned in `tests/color_lighten_darken.rs`.
//!
//!   (2) **Extreme exactness.** For ANY packed color, `lighten(1.0)` is exactly
//!       white (`#FFFFFF`) and `darken(1.0)` is exactly black (`#000000`), with
//!       alpha preserved byte-exact. This is the band-aid-immune HSL-not-HSV
//!       guard pushed across the full `u32` space: a `from_hsv` (`V = max`) alias
//!       cannot reach white at the lighten extreme for a saturated hue, so it
//!       fails this property.
//!
//! Complements (does not duplicate) `tests/color_lighten_darken.rs` (the pinned
//! identity/extreme/clamp/preservation spot values) by pushing the full packed
//! `u32` color space and the arbitrary-`f32` fraction space.
//!
//! Run (single named target only):
//! ```text
//! cargo test -p openapp-paint --test prop_color_lighten_darken_totality
//! ```

#![forbid(unsafe_code)]

use openapp_paint::Color;
use proptest::prelude::*;

proptest! {
    // (1) Totality — ANY packed color + ANY f32 fraction (incl. NaN/Inf) must
    // produce a well-formed Color with NO panic, and its re-decomposed HSL must
    // be finite.
    #[test]
    fn lighten_is_total_over_any_color_and_f32(
        packed in any::<u32>(),
        f in proptest::num::f32::ANY,
    ) {
        let c = Color::from_rgba_u32(packed);
        let out = c.lighten(f);
        // Reading all four channels confirms a packed Color came back; each is a
        // u8 by construction.
        let (_r, _g, _b, _a) = (out.r(), out.g(), out.b(), out.a());
        prop_assert!(
            out.hue().is_finite()
                && out.lightness().is_finite()
                && out.saturation().is_finite()
                && out.value().is_finite(),
            "lighten({f}) on {packed:#010X} produced non-finite HSL/HSV: \
             hue={}, lightness={}, sat={}, val={}",
            out.hue(),
            out.lightness(),
            out.saturation(),
            out.value()
        );
    }

    #[test]
    fn darken_is_total_over_any_color_and_f32(
        packed in any::<u32>(),
        f in proptest::num::f32::ANY,
    ) {
        let c = Color::from_rgba_u32(packed);
        let out = c.darken(f);
        let (_r, _g, _b, _a) = (out.r(), out.g(), out.b(), out.a());
        prop_assert!(
            out.hue().is_finite()
                && out.lightness().is_finite()
                && out.saturation().is_finite()
                && out.value().is_finite(),
            "darken({f}) on {packed:#010X} produced non-finite HSL/HSV: \
             hue={}, lightness={}, sat={}, val={}",
            out.hue(),
            out.lightness(),
            out.saturation(),
            out.value()
        );
    }

    // (2) lighten(1.0) is exactly white and darken(1.0) is exactly black, alpha
    // preserved byte-exact, for EVERY packed color. The HSL-not-HSV keystone over
    // the whole color space.
    #[test]
    fn lighten_full_is_white_for_any_color(packed in any::<u32>()) {
        let c = Color::from_rgba_u32(packed);
        let out = c.lighten(1.0);
        prop_assert_eq!(
            (out.r(), out.g(), out.b()),
            (0xFF, 0xFF, 0xFF),
            "lighten(1.0) must be white for {:#010X}",
            packed
        );
        prop_assert_eq!(out.a(), c.a(), "lighten(1.0) must preserve alpha");
    }

    #[test]
    fn darken_full_is_black_for_any_color(packed in any::<u32>()) {
        let c = Color::from_rgba_u32(packed);
        let out = c.darken(1.0);
        prop_assert_eq!(
            (out.r(), out.g(), out.b()),
            (0x00, 0x00, 0x00),
            "darken(1.0) must be black for {:#010X}",
            packed
        );
        prop_assert_eq!(out.a(), c.a(), "darken(1.0) must preserve alpha");
    }

    // (2b) NaN fraction is the IDENTITY for EVERY packed color (bug hsl-1). A NaN
    // `f` is finitized to 0.0 by the explicit is_nan guard, so it behaves exactly
    // like `lighten(0.0)`/`darken(0.0)` — NOT a silent black collapse (the pre-fix
    // behavior, where the NaN propagated to channel_u8's NaN->0 cast). Pinned as a
    // round-trip over the full color space: the channels and alpha come back
    // within u8 quantization tolerance of the input.
    #[test]
    fn nan_fraction_is_identity_for_any_color(packed in any::<u32>()) {
        let c = Color::from_rgba_u32(packed);
        let lit = c.lighten(f32::NAN);
        let dark = c.darken(f32::NAN);
        // Within-tolerance equality to the input on every channel (the HSL
        // round-trip introduces at most a couple of u8 of rounding, exactly as
        // `lighten(0.0)`/`darken(0.0)` do — see the identity asserts in
        // color_lighten_darken.rs which use the same +/-2 tolerance).
        let near = |a: u8, b: u8| (a as i16 - b as i16).abs() <= 2;
        prop_assert!(
            near(lit.r(), c.r()) && near(lit.g(), c.g()) && near(lit.b(), c.b()),
            "lighten(NaN) must be identity (NOT black) for {packed:#010X}: \
             got #{:02X}{:02X}{:02X}",
            lit.r(), lit.g(), lit.b()
        );
        prop_assert_eq!(lit.a(), c.a(), "lighten(NaN) must preserve alpha for {:#010X}", packed);
        prop_assert!(
            near(dark.r(), c.r()) && near(dark.g(), c.g()) && near(dark.b(), c.b()),
            "darken(NaN) must be identity (NOT black) for {packed:#010X}: \
             got #{:02X}{:02X}{:02X}",
            dark.r(), dark.g(), dark.b()
        );
        prop_assert_eq!(dark.a(), c.a(), "darken(NaN) must preserve alpha for {:#010X}", packed);
    }

    // (3) Monotone-ish sanity: lighten never lowers the HSL lightness and darken
    // never raises it, for ANY color + ANY finite fraction in [0, 1].
    #[test]
    fn lighten_does_not_lower_lightness(packed in any::<u32>(), f in 0.0f32..=1.0) {
        let c = Color::from_rgba_u32(packed);
        let out = c.lighten(f);
        // Allow a tiny epsilon for u8 quantization at f == 0.
        prop_assert!(
            out.lightness() + 0.01 >= c.lightness(),
            "lighten({f}) lowered lightness: {} -> {} for {packed:#010X}",
            c.lightness(),
            out.lightness()
        );
    }

    #[test]
    fn darken_does_not_raise_lightness(packed in any::<u32>(), f in 0.0f32..=1.0) {
        let c = Color::from_rgba_u32(packed);
        let out = c.darken(f);
        prop_assert!(
            out.lightness() <= c.lightness() + 0.01,
            "darken({f}) raised lightness: {} -> {} for {packed:#010X}",
            c.lightness(),
            out.lightness()
        );
    }
}

/// Explicit non-proptest pins for the exact pathological fractions the property
/// generalizes — `NaN`/`±Inf` `f` must each produce a valid Color with no panic.
#[test]
fn lighten_darken_pathological_fractions_do_not_panic() {
    let c = Color::rgba(0x12, 0x34, 0x56, 0x78);
    for &f in &[f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 1.0e30, -1.0e30] {
        let lit = c.lighten(f);
        let dark = c.darken(f);
        // No panic reached here ⇒ the calls total-ized. Results re-decompose to
        // finite HSL.
        assert!(
            lit.lightness().is_finite() && dark.lightness().is_finite(),
            "lighten/darken({f}) must yield finite-HSL colors"
        );
        // A NaN fraction is finitized to 0.0 by the explicit `is_nan` guard (NOT
        // by `f.clamp`, which returns NaN unchanged for a NaN value); ±Inf clamp
        // to 1.0 / 0.0 — none may panic, and the NaN case is now the identity
        // (its exact value is pinned in tests/color_lighten_darken.rs).
    }
}
