//! **Phase 6.3 — `Color::{from_hsv, hue, saturation, value}` property suite**
//! (the load-bearing pure-math primitive beneath the `ColorPicker`).
//!
//! Two properties the picker relies on every paint/drag:
//!
//!   (1) **HSV round-trip (non-grey).** For every packed RGB color that is NOT
//!       achromatic (`max != min` — a defined hue), recomposing via
//!       `from_hsv(c.hue(), c.saturation(), c.value(), 1.0)` reproduces `c`
//!       within an absolute per-channel tolerance of `<= 2` (u8 quantization +
//!       f32 sextant rounding). The achromatic case (`r == g == b`) is excluded
//!       because hue is undefined there (the accessor returns 0.0 by contract).
//!
//!   (2) **Totality / finiteness.** For ANY `f32` `h, s, v, a` — including
//!       `NaN`, `±Inf`, subnormals, and huge magnitudes — `from_hsv` returns a
//!       well-formed `Color` (four valid `u8` channels, no panic, no UB). The
//!       saturating `channel_u8` cast and the `h % 360` wrap must total-ize
//!       every input. This is the band-aid-immune guard that a degenerate
//!       picker color (e.g. a NaN hue threaded through a malformed drag) can
//!       never crash the recompose: a `Color` is a packed `u32`, so "well-formed"
//!       is asserted by reading all four channels back (each is a `u8` by
//!       construction) and confirming a re-decompose of the result yields finite
//!       HSV — no `clamp`-on-NaN panic anywhere on the path.
//!
//! Complements (does not duplicate) `tests/color_hsv_round_trip.rs` (the pinned
//! spot values + the small representative round-trip set) by pushing the full
//! `u8^3` RGB space and the arbitrary-`f32` input space.
//!
//! Run (single named target only):
//! ```text
//! cargo test -p openapp-paint --test prop_color_hsv_totality_round_trip
//! ```

#![forbid(unsafe_code)]

use openapp_paint::Color;
use proptest::prelude::*;

/// Channels match within a small absolute tolerance (u8 quantization +
/// f32 sextant rounding).
fn close(a: u8, b: u8) -> bool {
    (a as i16 - b as i16).abs() <= 2
}

proptest! {
    // (1) HSV round-trip for every NON-grey packed RGB color.
    #[test]
    fn from_hsv_round_trips_non_grey(r in 0u8..=255, g in 0u8..=255, b in 0u8..=255) {
        // Skip the achromatic case — hue is undefined when max == min.
        prop_assume!(!(r == g && g == b));

        let src = Color::rgb(r, g, b);
        let back = Color::from_hsv(src.hue(), src.saturation(), src.value(), 1.0);
        prop_assert!(
            close(back.r(), r) && close(back.g(), g) && close(back.b(), b),
            "round-trip #{r:02X}{g:02X}{b:02X} -> hsv(h={}, s={}, v={}) -> #{:02X}{:02X}{:02X} \
             (must be within 2 per channel)",
            src.hue(),
            src.saturation(),
            src.value(),
            back.r(),
            back.g(),
            back.b()
        );
    }

    // (2) Totality / finiteness — ANY f32 (incl. NaN/Inf) must produce a
    // well-formed Color with NO panic. proptest::num::f32::ANY draws across all
    // categories (normal, subnormal, zero, infinite, NaN).
    #[test]
    fn from_hsv_is_total_over_any_f32(
        h in proptest::num::f32::ANY,
        s in proptest::num::f32::ANY,
        v in proptest::num::f32::ANY,
        a in proptest::num::f32::ANY,
    ) {
        // The call itself must not panic (a NaN reaching f32::clamp panics; the
        // production path uses branchy comparisons + `% 360`, so it must
        // total-ize). Reading the four channels confirms a packed Color came
        // back; each is a u8 by construction.
        let c = Color::from_hsv(h, s, v, a);
        let (_r, _g, _b, _alpha) = (c.r(), c.g(), c.b(), c.a());

        // A re-decompose of the RESULT must yield finite HSV — proof the
        // produced color is a real sRGB triple, not a NaN-poisoned one (the
        // accessors divide by f32 values derived from u8 channels, which are
        // always finite, but assert it so a future regression that lets a NaN
        // leak into the packed bits is caught).
        prop_assert!(
            c.hue().is_finite() && c.saturation().is_finite() && c.value().is_finite(),
            "from_hsv({h}, {s}, {v}, {a}) produced a color whose re-decomposed HSV is non-finite: \
             hue={}, sat={}, val={}",
            c.hue(),
            c.saturation(),
            c.value()
        );
    }

    // (3) The hue accessor is ALWAYS in the half-open [0, 360) for any packed
    // color (the picker positions the hue thumb at hue/360; a value >= 360 would
    // overflow the strip). This pins the inverse half of CP-1's domain.
    #[test]
    fn hue_accessor_is_in_half_open_range(packed in any::<u32>()) {
        let c = Color::from_rgba_u32(packed);
        let h = c.hue();
        prop_assert!(
            h.is_finite() && (0.0..360.0).contains(&h),
            "Color::hue() must be in [0, 360); got {h} for packed {packed:#010X}"
        );
        let s = c.saturation();
        let v = c.value();
        prop_assert!(
            (0.0..=1.0).contains(&s) && (0.0..=1.0).contains(&v),
            "saturation/value must be in [0,1]; got s={s}, v={v} for packed {packed:#010X}"
        );
    }
}

/// Explicit non-proptest pins for the exact pathological inputs the property
/// generalizes — a `NaN` hue and `±Inf` channels must each produce a valid
/// Color with no panic (the CP totality guard the picker depends on).
#[test]
fn from_hsv_pathological_inputs_do_not_panic() {
    for &(h, s, v, a) in &[
        (f32::NAN, 0.5, 0.5, 1.0),
        (f32::INFINITY, 0.5, 0.5, 1.0),
        (f32::NEG_INFINITY, 0.5, 0.5, 1.0),
        (200.0, f32::NAN, 0.5, 1.0),
        (200.0, 0.5, f32::NAN, 1.0),
        (200.0, 0.5, 0.5, f32::NAN),
        (f32::NAN, f32::NAN, f32::NAN, f32::NAN),
        (1.0e30, 1.0e30, 1.0e30, 1.0e30),
        (-1.0e30, -1.0e30, -1.0e30, -1.0e30),
    ] {
        let c = Color::from_hsv(h, s, v, a);
        // No panic reached here ⇒ the call total-ized. The result re-decomposes
        // to finite HSV.
        assert!(
            c.hue().is_finite() && c.saturation().is_finite() && c.value().is_finite(),
            "from_hsv({h}, {s}, {v}, {a}) must yield a finite-HSV color; got hue={}, sat={}, val={}",
            c.hue(),
            c.saturation(),
            c.value()
        );
    }
}
