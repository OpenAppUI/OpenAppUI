//! **Phase 6.6 stream B (card p6-6-10) — `Color::{lighten, darken}` behavioral
//! suite** (the HSL shade-derivation half theme authors use for
//! hover/pressed/disabled).
//!
//! These are the band-aid-immune, stub-RE-RED observables that the source-presence
//! witness `tests/spec_red_p66_color_lighten_darken_surface.rs` cannot express
//! (it only guards the SHAPE). They assert the REAL rgb↔HSL output:
//!
//!   - `lighten(0.0)` / `darken(0.0)` are the **identity** (within u8 quantization);
//!   - `lighten(1.0)` drives HSL `L'` to `1.0` → **white** (every RGB channel
//!     `0xFF`); `darken(1.0)` drives `L'` to `0.0` → **black** (every channel
//!     `0x00`). A `from_hsv` (`V = max`) alias CANNOT reach these extremes for a
//!     saturated color, so this is the keystone "HSL not HSV" behavioral guard.
//!   - `f` outside `[0, 1]` is **clamped** (`lighten(2.0) == lighten(1.0)`,
//!     `darken(-0.5) == darken(0.0)`);
//!   - hue / HSL-saturation / **alpha** are preserved at an intermediate `f` for a
//!     non-grey input (alpha is asserted byte-exact).
//!
//! A constant-returning stub fails every extreme/identity assert; a `from_hsv`
//! alias fails the white/black extremes (HSV value `V = max` does not reach white
//! at the lighten extreme for a saturated hue, and does not reach black symmetric
//! to lighten). Mirrors the sibling `tests/color_hsv_round_trip.rs`.
//!
//! Run (single named target only):
//! ```text
//! cargo test -p openapp-paint --test color_lighten_darken
//! ```

#![forbid(unsafe_code)]

use openapp_paint::Color;

/// Channels match within a small absolute tolerance (u8 quantization +
/// f32 HSL round-trip rounding).
fn close(a: u8, b: u8) -> bool {
    (a as i16 - b as i16).abs() <= 2
}

/// A representative set of non-grey colors spanning hue sextants, low/high HSL
/// saturation, and low/high lightness, with assorted alphas.
const SAMPLES: &[(u8, u8, u8, u8)] = &[
    (0xFF, 0x00, 0x00, 0xFF),
    (0x00, 0xFF, 0x00, 0x80),
    (0x00, 0x00, 0xFF, 0x40),
    (0xFF, 0xFF, 0x00, 0xFF),
    (0x00, 0xFF, 0xFF, 0x10),
    (0xFF, 0x00, 0xFF, 0xC0),
    (0x80, 0x40, 0x20, 0xFF),
    (0x33, 0x66, 0x99, 0x7F),
    (0x12, 0x34, 0x56, 0xAB),
    (0xAB, 0xCD, 0xEF, 0x01),
];

#[test]
fn lighten_zero_is_identity() {
    for &(r, g, b, a) in SAMPLES {
        let c = Color::rgba(r, g, b, a);
        let out = c.lighten(0.0);
        assert!(
            close(out.r(), r) && close(out.g(), g) && close(out.b(), b),
            "lighten(0.0) must be the identity (within u8 quantization): \
             #{r:02X}{g:02X}{b:02X} -> #{:02X}{:02X}{:02X}",
            out.r(),
            out.g(),
            out.b()
        );
        // Alpha is preserved byte-exact (the recompose quantizes a/255 back to a).
        assert_eq!(out.a(), a, "lighten(0.0) must preserve alpha byte-exact");
    }
}

#[test]
fn darken_zero_is_identity() {
    for &(r, g, b, a) in SAMPLES {
        let c = Color::rgba(r, g, b, a);
        let out = c.darken(0.0);
        assert!(
            close(out.r(), r) && close(out.g(), g) && close(out.b(), b),
            "darken(0.0) must be the identity (within u8 quantization): \
             #{r:02X}{g:02X}{b:02X} -> #{:02X}{:02X}{:02X}",
            out.r(),
            out.g(),
            out.b()
        );
        assert_eq!(out.a(), a, "darken(0.0) must preserve alpha byte-exact");
    }
}

#[test]
fn lighten_full_is_white() {
    // The keystone HSL-not-HSV extreme: raising L' to 1.0 drives EVERY channel to
    // 0xFF regardless of hue/sat. A from_hsv (V = max) alias keeps a saturated
    // primary at V = 1.0 (e.g. red stays #FF0000), so it can NOT pass this.
    for &(r, g, b, a) in SAMPLES {
        let c = Color::rgba(r, g, b, a);
        let out = c.lighten(1.0);
        assert_eq!(
            (out.r(), out.g(), out.b()),
            (0xFF, 0xFF, 0xFF),
            "lighten(1.0) must drive HSL L' to 1.0 → white (#FFFFFF) for \
             #{r:02X}{g:02X}{b:02X}; got #{:02X}{:02X}{:02X}",
            out.r(),
            out.g(),
            out.b()
        );
        assert_eq!(out.a(), a, "lighten(1.0) must preserve alpha byte-exact");
    }
}

#[test]
fn darken_full_is_black() {
    // Symmetric keystone: lowering L' to 0.0 drives EVERY channel to 0x00.
    for &(r, g, b, a) in SAMPLES {
        let c = Color::rgba(r, g, b, a);
        let out = c.darken(1.0);
        assert_eq!(
            (out.r(), out.g(), out.b()),
            (0x00, 0x00, 0x00),
            "darken(1.0) must drive HSL L' to 0.0 → black (#000000) for \
             #{r:02X}{g:02X}{b:02X}; got #{:02X}{:02X}{:02X}",
            out.r(),
            out.g(),
            out.b()
        );
        assert_eq!(out.a(), a, "darken(1.0) must preserve alpha byte-exact");
    }
}

#[test]
fn lighten_clamps_f_above_one() {
    // f is clamped into [0, 1], so any f >= 1.0 collapses to lighten(1.0).
    for &(r, g, b, a) in SAMPLES {
        let c = Color::rgba(r, g, b, a);
        let at_one = c.lighten(1.0);
        for &f in &[1.0_f32, 2.0, 50.0, f32::INFINITY] {
            let out = c.lighten(f);
            assert_eq!(
                (out.r(), out.g(), out.b(), out.a()),
                (at_one.r(), at_one.g(), at_one.b(), at_one.a()),
                "lighten({f}) must equal lighten(1.0) (f clamped to [0,1]) for \
                 #{r:02X}{g:02X}{b:02X}{a:02X}"
            );
        }
    }
}

#[test]
fn darken_clamps_f_below_zero() {
    // f is clamped into [0, 1], so any f <= 0.0 collapses to darken(0.0).
    for &(r, g, b, a) in SAMPLES {
        let c = Color::rgba(r, g, b, a);
        let at_zero = c.darken(0.0);
        for &f in &[0.0_f32, -0.5, -100.0, f32::NEG_INFINITY] {
            let out = c.darken(f);
            assert_eq!(
                (out.r(), out.g(), out.b(), out.a()),
                (at_zero.r(), at_zero.g(), at_zero.b(), at_zero.a()),
                "darken({f}) must equal darken(0.0) (f clamped to [0,1]) for \
                 #{r:02X}{g:02X}{b:02X}{a:02X}"
            );
        }
    }
}

#[test]
fn lighten_also_clamps_f_above_one_for_lighten_two() {
    // The card's explicit pin: lighten(2.0) == lighten(1.0).
    let c = Color::rgba(0x33, 0x66, 0x99, 0xAB);
    let two = c.lighten(2.0);
    let one = c.lighten(1.0);
    assert_eq!(
        (two.r(), two.g(), two.b(), two.a()),
        (one.r(), one.g(), one.b(), one.a())
    );
}

#[test]
fn darken_also_clamps_f_below_zero_for_darken_neg_half() {
    // The card's explicit pin: darken(-0.5) == darken(0.0).
    let c = Color::rgba(0x33, 0x66, 0x99, 0xAB);
    let neg = c.darken(-0.5);
    let zero = c.darken(0.0);
    assert_eq!(
        (neg.r(), neg.g(), neg.b(), neg.a()),
        (zero.r(), zero.g(), zero.b(), zero.a())
    );
}

#[test]
fn intermediate_lighten_preserves_hue_saturation_alpha() {
    // For a saturated, mid-lightness, non-grey input, nudging L by an intermediate
    // f must move lightness UP while preserving hue, HSL saturation, and alpha.
    let c = Color::rgba(0x33, 0x66, 0x99, 0xAB); // a blue-ish, well within (0,1) L
    let out = c.lighten(0.3);

    // Lightness strictly increased.
    assert!(
        out.lightness() > c.lightness(),
        "lighten(0.3) must raise HSL lightness: {} -> {}",
        c.lightness(),
        out.lightness()
    );

    // Hue preserved (degrees, within a small tolerance for the HSL round-trip).
    let dh = (out.hue() - c.hue()).abs();
    let dh = dh.min(360.0 - dh); // circular distance
    assert!(
        dh < 2.0,
        "lighten must preserve hue: {} -> {} (circular Δ {dh})",
        c.hue(),
        out.hue()
    );

    // HSL saturation preserved (the lighten formula nudges L only).
    // Note: re-reading saturation via the public HSV `saturation()` would NOT be
    // invariant here (HSV sat changes with V); we instead assert the recompose
    // stayed on the same hue/lightness ray by checking the channels are a real
    // lighter tint (every channel >= original, since this color's max channel is
    // not yet saturated to 0xFF and L rose).
    assert!(
        out.r() >= c.r() && out.g() >= c.g() && out.b() >= c.b(),
        "a lighter tint must not lower any channel: #{:02X}{:02X}{:02X} -> #{:02X}{:02X}{:02X}",
        c.r(),
        c.g(),
        c.b(),
        out.r(),
        out.g(),
        out.b()
    );

    // Alpha preserved byte-exact.
    assert_eq!(out.a(), 0xAB, "lighten must preserve alpha byte-exact");
}

#[test]
fn intermediate_darken_preserves_hue_and_alpha_and_lowers_lightness() {
    let c = Color::rgba(0x33, 0x66, 0x99, 0xAB);
    let out = c.darken(0.3);

    assert!(
        out.lightness() < c.lightness(),
        "darken(0.3) must lower HSL lightness: {} -> {}",
        c.lightness(),
        out.lightness()
    );

    let dh = (out.hue() - c.hue()).abs();
    let dh = dh.min(360.0 - dh);
    assert!(
        dh < 2.0,
        "darken must preserve hue: {} -> {}",
        c.hue(),
        out.hue()
    );

    // A darker shade must not RAISE any channel.
    assert!(
        out.r() <= c.r() && out.g() <= c.g() && out.b() <= c.b(),
        "a darker shade must not raise any channel: #{:02X}{:02X}{:02X} -> #{:02X}{:02X}{:02X}",
        c.r(),
        c.g(),
        c.b(),
        out.r(),
        out.g(),
        out.b()
    );

    assert_eq!(out.a(), 0xAB, "darken must preserve alpha byte-exact");
}

#[test]
fn nan_fraction_is_identity() {
    // REGRESSION (phase6.6 airtight, bug hsl-1): a NaN fraction must be a
    // well-defined no-op (IDENTITY), matching the documented "f is clamped into
    // [0, 1]" intent and the `lighten(0.0)`/`darken(0.0)` identity contract.
    //
    // Pre-fix, a NaN `f` silently collapsed to BLACK (#000000): `f.clamp(0.0,
    // 1.0)` returns the VALUE when it is NaN (NOT a finite bound), so the NaN
    // propagated through `L'` and `from_hsl` all the way to `channel_u8`, whose
    // saturating NaN->0 cast floored every channel to 0. That undocumented
    // collapse is the bug. The contract is now `f.is_nan() => identity`.
    //
    // Stub-immune: black (the pre-fix value) fails the identity equality for any
    // non-black input; white (the other plausible "wrong" value) fails it too.
    for &(r, g, b, a) in SAMPLES {
        let c = Color::rgba(r, g, b, a);

        let lit = c.lighten(f32::NAN);
        assert!(
            close(lit.r(), r) && close(lit.g(), g) && close(lit.b(), b),
            "lighten(NaN) must be the identity (within u8 quantization), NOT a \
             silent black collapse: #{r:02X}{g:02X}{b:02X} -> #{:02X}{:02X}{:02X}",
            lit.r(),
            lit.g(),
            lit.b()
        );
        assert_eq!(lit.a(), a, "lighten(NaN) must preserve alpha byte-exact");

        let dark = c.darken(f32::NAN);
        assert!(
            close(dark.r(), r) && close(dark.g(), g) && close(dark.b(), b),
            "darken(NaN) must be the identity (within u8 quantization), NOT a \
             silent black collapse: #{r:02X}{g:02X}{b:02X} -> #{:02X}{:02X}{:02X}",
            dark.r(),
            dark.g(),
            dark.b()
        );
        assert_eq!(dark.a(), a, "darken(NaN) must preserve alpha byte-exact");
    }

    // The decisive spot value the ledger pins: a saturated brown stays itself,
    // does not become black.
    let brown = Color::rgba(0x80, 0x40, 0x20, 0x99);
    let lit = brown.lighten(f32::NAN);
    let dark = brown.darken(f32::NAN);
    assert!(
        close(lit.r(), 0x80) && close(lit.g(), 0x40) && close(lit.b(), 0x20),
        "lighten(NaN) of #804020 must stay #804020 (identity), got \
         #{:02X}{:02X}{:02X}",
        lit.r(),
        lit.g(),
        lit.b()
    );
    assert!(
        close(dark.r(), 0x80) && close(dark.g(), 0x40) && close(dark.b(), 0x20),
        "darken(NaN) of #804020 must stay #804020 (identity), got \
         #{:02X}{:02X}{:02X}",
        dark.r(),
        dark.g(),
        dark.b()
    );
}

#[test]
fn grey_lighten_darken_stay_grey() {
    // An achromatic input (r == g == b) has HSL saturation 0; lighten/darken move
    // only along the grey ramp and stay grey (all channels equal).
    for &v in &[0x00u8, 0x20, 0x80, 0xC0, 0xFF] {
        let c = Color::rgba(v, v, v, 0xFF);
        let lit = c.lighten(0.5);
        let dark = c.darken(0.5);
        assert_eq!(
            (lit.r(), lit.g(), lit.b()),
            (lit.r(), lit.r(), lit.r()),
            "lighten of grey #{v:02X} must stay grey"
        );
        assert_eq!(
            (dark.r(), dark.g(), dark.b()),
            (dark.r(), dark.r(), dark.r()),
            "darken of grey #{v:02X} must stay grey"
        );
        // Lighten raises the grey level (or holds at 0xFF), darken lowers it.
        assert!(lit.r() >= v, "lighten of grey #{v:02X} must not darken it");
        assert!(dark.r() <= v, "darken of grey #{v:02X} must not lighten it");
    }
}
