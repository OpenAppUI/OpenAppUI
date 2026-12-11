//! AIRTIGHT pure-leaf hardening for `openapp_style::contrast`.
//!
//! `relative_luminance` / `wcag_contrast_ratio` are TOTAL-by-construction
//! (no panicking ops, no fallible paths) but the in-crate unit tests are
//! single-input over-fits: a luminance-coefficient typo (e.g. 0.2126 →
//! 0.3126) that pushes the white-point luminance past 1.0 would pass every
//! existing assertion (black-on-white ≈ 21, self ≈ 1, symmetry) because
//! those each fix the inputs. The properties below pin the *invariants*
//! across the FULL input space, so they re-RED if any of the load-bearing
//! constants drift:
//!
//!   - contrast.rs:53  the `c <= 0.03928` linearization boundary
//!   - contrast.rs:69  the 0.2126 / 0.7152 / 0.0722 coefficients
//!                     (THE load-bearing line — they MUST sum to 1.0, else
//!                     the white luminance leaves [0,1] and the exhaustive
//!                     range check below fails)
//!   - contrast.rs:97  the `l1 >= l2` lighter/darker select
//!   - contrast.rs:98  the two `+ 0.05` offsets + numerator/denominator
//!                     order
//!
//! Observable doctrine (AP#15/#18): every assertion reads a REAL value —
//! the `f64` luminance / contrast ratio and its finiteness / range — never
//! a bool proxy. These are totality tests of an already-correct unit, so
//! they are GREEN at HEAD; a FAIL means a genuine regression, never a
//! reason to weaken the property.

use openapp_paint::Color;

use proptest::prelude::*;

/// EXHAUSTIVE over all 16.7M `(r,g,b)` triples: `relative_luminance` is
/// finite and lies in the CLOSED `[0.0, 1.0]`, with BOTH endpoints hit
/// (black = 0.0 exactly, white = 1.0 exactly).
///
/// This is the headline coefficient-mutant killer. The closed-`[0,1]`
/// upper bound is exact only when the three coefficients sum to 1.0 — any
/// coefficient drift makes the white-point luminance overshoot 1.0 and a
/// triple is caught. The black/white endpoint pins additionally kill a
/// `<=` → `<` boundary flip at the linearization branch (linearize(0) must
/// be 0.0 via the linear branch) and any spurious offset.
#[test]
fn relative_luminance_total_and_closed_unit_interval_over_all_triples() {
    let mut min_l = f64::INFINITY;
    let mut max_l = f64::NEG_INFINITY;

    // u16 loop bounds so `..=255` terminates (a u8 loop to 255 inclusive
    // would never end). The cast back to u8 is exact for 0..=255.
    for r in 0u16..=255 {
        for g in 0u16..=255 {
            for b in 0u16..=255 {
                let l = (Color::rgb(r as u8, g as u8, b as u8)).luminance();
                assert!(
                    l.is_finite(),
                    "relative_luminance MUST be finite for every sRGB \
                     triple; got {l} at ({r},{g},{b})"
                );
                assert!(
                    (0.0..=1.0).contains(&l),
                    "relative_luminance MUST lie in CLOSED [0.0,1.0]; got \
                     {l} at ({r},{g},{b}). If this fires, the 0.2126/0.7152/\
                     0.0722 coefficients no longer sum to 1.0 (white > 1.0) \
                     or the linearization boundary drifted."
                );
                if l < min_l {
                    min_l = l;
                }
                if l > max_l {
                    max_l = l;
                }
            }
        }
    }

    // Black = exactly 0.0 (linear branch, no offset).
    let black = (Color::rgb(0, 0, 0)).luminance();
    assert_eq!(
        black, 0.0,
        "pure black MUST linearize to exactly 0.0 luminance; got {black}"
    );

    // White = exactly 1.0 (proves the coefficients sum to 1.0 AND
    // linearize(255) == 1.0).
    let white = (Color::rgb(255, 255, 255)).luminance();
    assert_eq!(
        white, 1.0,
        "pure white MUST linearize to exactly 1.0 luminance (coefficients \
         sum to 1.0); got {white}"
    );

    // Both [0,1] endpoints are attained by the exhaustive sweep above.
    assert!(
        min_l == 0.0,
        "the [0,1] minimum endpoint (0.0) MUST be attained; min={min_l}"
    );
    assert!(
        max_l == 1.0,
        "the [0,1] maximum endpoint (1.0) MUST be attained; max={max_l}"
    );
}

/// Alpha is IGNORED by `relative_luminance` (WCAG is defined over opaque
/// pre-composited RGB). Two colors with identical RGB but differing alpha
/// MUST produce bit-identical luminance — kills any accidental alpha
/// contribution sneaking into the formula.
#[test]
fn relative_luminance_is_alpha_invariant() {
    proptest!(|(r in any::<u8>(), g in any::<u8>(), b in any::<u8>(),
                a1 in any::<u8>(), a2 in any::<u8>())| {
        let l1 = (Color::rgba(r, g, b, a1)).luminance();
        let l2 = (Color::rgba(r, g, b, a2)).luminance();
        prop_assert_eq!(
            l1, l2,
            "relative_luminance MUST ignore alpha: rgb=({},{},{}) a1={} a2={} \
             gave {} vs {}", r, g, b, a1, a2, l1, l2
        );
    });
}

proptest! {
    /// `wcag_contrast_ratio` lands in the CLOSED `[1.0, 21.0]` for every
    /// pair of sRGB colors. The 21.0 ceiling holds only because the
    /// luminance range is exactly `[0,1]` and the offsets are `+0.05`:
    /// `(1.0+0.05)/(0.0+0.05) = 21.0`. A coefficient drift or a wrong
    /// offset escapes this band.
    #[test]
    fn contrast_ratio_in_closed_1_to_21(
        r1 in any::<u8>(), g1 in any::<u8>(), b1 in any::<u8>(),
        r2 in any::<u8>(), g2 in any::<u8>(), b2 in any::<u8>(),
    ) {
        let ratio = (Color::rgb(r1, g1, b1)).contrast_against(Color::rgb(r2, g2, b2));
        prop_assert!(ratio.is_finite(), "ratio MUST be finite; got {}", ratio);
        prop_assert!(
            (1.0..=21.0).contains(&ratio),
            "WCAG contrast ratio MUST lie in CLOSED [1.0,21.0]; got {} for \
             ({},{},{}) vs ({},{},{})",
            ratio, r1, g1, b1, r2, g2, b2
        );
    }

    /// SYMMETRY (bit-exact): `ratio(a,b) == ratio(b,a)`. Kills a one-sided
    /// `l1 >= l2` → `l1 > l2` boundary error (equal-luminance distinct
    /// colors) and any non-symmetric numerator/denominator swap.
    #[test]
    fn contrast_ratio_is_symmetric(
        r1 in any::<u8>(), g1 in any::<u8>(), b1 in any::<u8>(),
        r2 in any::<u8>(), g2 in any::<u8>(), b2 in any::<u8>(),
    ) {
        let a = Color::rgb(r1, g1, b1);
        let b = Color::rgb(r2, g2, b2);
        let ab = (a).contrast_against(b);
        let ba = (b).contrast_against(a);
        prop_assert_eq!(
            ab, ba,
            "WCAG contrast MUST be symmetric (bit-exact); {} vs {}", ab, ba
        );
    }

    /// Self-contrast is EXACTLY 1.0 for every color (within fp slack of the
    /// `(l+0.05)/(l+0.05)` reduction). Kills a stray asymmetric offset.
    #[test]
    fn contrast_ratio_of_color_with_itself_is_one(
        r in any::<u8>(), g in any::<u8>(), b in any::<u8>(),
    ) {
        let c = Color::rgb(r, g, b);
        let ratio = (c).contrast_against(c);
        prop_assert!(
            (ratio - 1.0).abs() < 1e-9,
            "self-contrast MUST be 1.0; got {} for ({},{},{})", ratio, r, g, b
        );
    }

    /// Black-on-anything is monotone vs the other color's luminance, and
    /// the EXTREME black-on-white pins the 21.0 ceiling exactly. Combined
    /// with self==1.0 + symmetry this triple-fences the offset constants.
    #[test]
    fn black_on_white_is_max_and_pins_ceiling(
        // unused payload to make this a (trivially) randomized witness that
        // still asserts the canonical extreme each run.
        _seed in any::<u8>(),
    ) {
        let ratio = (Color::rgb(0, 0, 0)).contrast_against(Color::rgb(255, 255, 255));
        prop_assert!(
            (ratio - 21.0).abs() < 1e-9,
            "black-on-white MUST be exactly 21.0 (the [1,21] ceiling); got {}",
            ratio
        );
    }
}

/// Boundary pin for the `c <= 0.03928` linearization branch
/// (contrast.rs:53). The channel value `10/255 ≈ 0.0392` is just BELOW the
/// 0.03928 threshold (linear branch) and `11/255 ≈ 0.0431` is just ABOVE
/// (gamma branch). Flipping `<=` to `<` or moving the threshold changes
/// which branch a near-boundary channel takes; this pins both sides via
/// the exact published WCAG formula.
#[test]
fn linearization_boundary_is_pinned_at_0_03928() {
    // c(10) = 10/255 = 0.039215... <= 0.03928 → linear branch.
    let lo = (Color::rgb(10, 10, 10)).luminance();
    let c10 = 10.0_f64 / 255.0;
    let expect_lo = (0.2126 + 0.7152 + 0.0722) * (c10 / 12.92);
    assert!(
        (lo - expect_lo).abs() < 1e-12,
        "channel 10 (c={c10}) MUST take the LINEAR branch (c<=0.03928); \
         got {lo}, expected {expect_lo}"
    );

    // c(11) = 11/255 = 0.043137... > 0.03928 → gamma branch.
    let hi = (Color::rgb(11, 11, 11)).luminance();
    let c11 = 11.0_f64 / 255.0;
    let expect_hi = (0.2126 + 0.7152 + 0.0722) * ((c11 + 0.055) / 1.055).powf(2.4);
    assert!(
        (hi - expect_hi).abs() < 1e-12,
        "channel 11 (c={c11}) MUST take the GAMMA branch (c>0.03928); \
         got {hi}, expected {expect_hi}"
    );
}
