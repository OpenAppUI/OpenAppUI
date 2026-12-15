//! Property sweep — `sanitize_text_scale`, the defensive boundary
//! between the raw `AppleAccessibilityFontSizeScale` NSUserDefaults
//! double and every downstream consumer (SA72).
//!
//! The sanitizer is the load-bearing "accessibility actually works"
//! guarantee for hostile/corrupt plist state: whatever the stored
//! double, the multiplier that reaches layout is finite, positive, and
//! bounded — while every LEGITIMATE value passes through verbatim (a
//! user's configured 3× must never be flattened). Pure function ⇒
//! property-test it over the full `f64` bit-space (proptest's
//! `any::<f64>()` includes NaN, ±Inf, subnormals, and both zeros).
//!
//! Deterministic-example arms live in the `sanitize_text_scale_boundary_sweep`
//! unit test (`src/macos/accessibility.rs`); the end-to-end
//! plist-reachable arms in `seam_a11y_text_scale_userdefaults_live.rs`.

use openapp_platform::accessibility::{sanitize_text_scale, TEXT_SCALE_MAX, TEXT_SCALE_MIN};
use proptest::prelude::*;

proptest! {
    /// TOTAL + BOUNDED: for EVERY f64 bit pattern the output is finite,
    /// positive, and inside [TEXT_SCALE_MIN, TEXT_SCALE_MAX] ∪ {1.0}
    /// (1.0 is inside the clamp band anyway, so the closed form is just
    /// the band). A violation anywhere in the bit-space means a corrupt
    /// plist can reach layout with a nonsense multiplier.
    #[test]
    fn output_is_always_finite_positive_and_bounded(raw in any::<f64>()) {
        let out = sanitize_text_scale(raw);
        prop_assert!(out.is_finite(), "non-finite output for raw {raw:?}");
        prop_assert!(
            (TEXT_SCALE_MIN..=TEXT_SCALE_MAX).contains(&out),
            "out-of-band output {out} for raw {raw:?}"
        );
    }

    /// NONSENSE → OS DEFAULT: every non-finite or non-positive input
    /// collapses to exactly 1.0 (the absent-key / corrupt-value arm).
    #[test]
    fn nonsense_collapses_to_the_os_default(raw in prop_oneof![
        Just(f64::NAN),
        Just(f64::INFINITY),
        Just(f64::NEG_INFINITY),
        // Non-positive reals (includes -0.0 via the range endpoints).
        -1.0e300..=0.0f64,
    ]) {
        prop_assert_eq!(sanitize_text_scale(raw), 1.0);
    }

    /// LEGITIMATE VALUES PASS THROUGH VERBATIM: any in-band positive
    /// value survives exactly (modulo the f64→f32 narrowing the
    /// snapshot field forces) — the marketing-critical arm: a real
    /// configured scale is honored, never flattened or re-rounded.
    #[test]
    fn in_band_values_pass_through_verbatim(
        raw in (TEXT_SCALE_MIN as f64)..=(TEXT_SCALE_MAX as f64)
    ) {
        let narrowed = raw as f32;
        // Guard the property against the one edge where narrowing
        // itself exits the band (raw within f64 band but rounds just
        // outside as f32) — clamp handles it; everything else is exact.
        if (TEXT_SCALE_MIN..=TEXT_SCALE_MAX).contains(&narrowed) {
            prop_assert_eq!(sanitize_text_scale(raw), narrowed);
        }
    }

    /// INTENT DIRECTION PRESERVED: finite-positive out-of-band values
    /// clamp to the NEAR edge (huge → MAX, tiny → MIN) — a corrupt
    /// big-text request still lands on the biggest supported text, not
    /// back at default size.
    #[test]
    fn out_of_band_clamps_to_the_near_edge(mag in 1.0e-30f64..=1.0e30f64) {
        prop_assume!(mag > 0.0);
        let huge = (TEXT_SCALE_MAX as f64) + mag;
        prop_assert_eq!(sanitize_text_scale(huge), TEXT_SCALE_MAX);
        let tiny = (TEXT_SCALE_MIN as f64) / (1.0 + mag);
        prop_assume!(tiny > 0.0);
        prop_assert_eq!(sanitize_text_scale(tiny), TEXT_SCALE_MIN);
    }

    /// IDEMPOTENT: sanitizing a sanitized value is a no-op — the
    /// boundary can be crossed twice (platform read + style-side
    /// re-sanitize) without drift.
    #[test]
    fn sanitize_is_idempotent(raw in any::<f64>()) {
        let once = sanitize_text_scale(raw);
        prop_assert_eq!(sanitize_text_scale(f64::from(once)), once);
    }
}
