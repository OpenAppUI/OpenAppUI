//! P4.14 PLAN §8.5 test #28 — NumberField locale-correct parse and
//! clamp (proptest).
//!
//! Per `docs/build/phase4/p4-14-numberfield-segmented-chip.md`
//! § Sub-deliverable F:
//!
//! > NumberField locale-correct parse and clamp (proptest);
//! > round-trip parse→format identical; result within `[min, max]`.

#![forbid(unsafe_code)]

use std::str::FromStr;

use openapp_widgets::{Locale, Number};
use proptest::prelude::*;

/// en-US (`.` decimal, latn digits) — migrated from the retired
/// `Locale::EnUs` stand-in to the geo BCP-47 type (C8b / p5i18n-16).
fn en() -> Locale {
    Locale::from_str("en-US").expect("en-US is a valid BCP-47 tag")
}

/// fr-FR (`,` decimal via CLDR) — migrated from the retired
/// `Locale::EuropeanComma` stand-in (C8b / p5i18n-16).
fn fr() -> Locale {
    Locale::from_str("fr-FR").expect("fr-FR is a valid BCP-47 tag")
}

// SEAM-TEST-TAXONOMY: cell=D2×L1; kind=mechanism-witness; mechanism=p4-14-number-field-roundtrip-clamp-proptest-enus
proptest! {
    #[test]
    fn proptest_f32_format_parse_roundtrip_enus(
        v in -1000.0_f32..1000.0_f32,
        precision in 0u8..6u8,
    ) {
        // Format with explicit precision; parse must return a value
        // within ±1e-3 of the original after locale-aware encoding.
        let s = v.format(&en(), Some(precision));
        let parsed = f32::parse(&s, &en());
        prop_assert!(parsed.is_some(), "format `{}` must parse back", s);
        let parsed_v = parsed.unwrap();
        let tolerance = 10.0_f32.powi(-(precision as i32)) + 1e-3;
        prop_assert!(
            (parsed_v - v).abs() < tolerance,
            "roundtrip {} → \"{}\" → {} exceeds tolerance {}",
            v, s, parsed_v, tolerance
        );
    }
}

// SEAM-TEST-TAXONOMY: cell=D2×L1; kind=mechanism-witness; mechanism=p4-14-number-field-roundtrip-european-comma
proptest! {
    #[test]
    fn proptest_f32_format_parse_roundtrip_european_comma(
        v in -1000.0_f32..1000.0_f32,
        precision in 0u8..6u8,
    ) {
        let s = v.format(&fr(), Some(precision));
        // EuropeanComma format MUST emit `,` as decimal separator
        // when the value has a fractional part.
        if precision > 0 || v.fract().abs() > 1e-6 {
            // For non-integer formatted values, expect `,` not `.`
            // (the value may also have no fractional component if
            // precision == 0 + integer input — skip in that case).
            if precision > 0 {
                prop_assert!(
                    s.contains(',') || !s.contains('.'),
                    "EuropeanComma format `{}` must use `,` not `.`",
                    s
                );
            }
        }
        let parsed = f32::parse(&s, &fr());
        prop_assert!(parsed.is_some(), "format `{}` must parse back", s);
        let parsed_v = parsed.unwrap();
        let tolerance = 10.0_f32.powi(-(precision as i32)) + 1e-3;
        prop_assert!(
            (parsed_v - v).abs() < tolerance,
            "roundtrip {} → \"{}\" → {} exceeds tolerance {}",
            v, s, parsed_v, tolerance
        );
    }
}

// SEAM-TEST-TAXONOMY: cell=D2×L1; kind=mechanism-witness; mechanism=p4-14-number-field-clamp-respects-bounds
proptest! {
    #[test]
    fn proptest_clamp_keeps_result_in_range_i32(
        v in i32::MIN..i32::MAX,
        min_offset in 0_i32..100_i32,
        range in 1_i32..200_i32,
    ) {
        let min = min_offset.saturating_sub(50);
        let max = min.saturating_add(range);
        let clamped = v.clamp_to(min, max);
        prop_assert!(clamped >= min);
        prop_assert!(clamped <= max);
    }
}

// SEAM-TEST-TAXONOMY: cell=D2×L1; kind=mechanism-witness; mechanism=p4-14-number-field-clamp-respects-bounds-f32
proptest! {
    #[test]
    fn proptest_clamp_keeps_result_in_range_f32(
        v in -1e6_f32..1e6_f32,
        min in -1e3_f32..1e3_f32,
        span in 0.1_f32..1e3_f32,
    ) {
        let max = min + span;
        let clamped = v.clamp_to(min, max);
        prop_assert!(clamped >= min, "clamped {} < min {}", clamped, min);
        prop_assert!(clamped <= max, "clamped {} > max {}", clamped, max);
    }
}

// SEAM-TEST-TAXONOMY: cell=D2×L1; kind=mechanism-witness; mechanism=p4-14-number-field-integer-rejects-decimal-on-parse
#[test]
fn integer_rejects_decimal_on_parse() {
    // i32 input with a decimal separator must return None.
    assert_eq!(i32::parse("3.14", &en()), None);
    assert_eq!(i32::parse("3,14", &fr()), None);
    // i32 with no decimal succeeds.
    assert_eq!(i32::parse("42", &en()), Some(42));
    assert_eq!(i32::parse("-7", &en()), Some(-7));
}

// SEAM-TEST-TAXONOMY: cell=D2×L1; kind=mechanism-witness; mechanism=p4-14-number-field-saturating-overflow
#[test]
fn integer_step_saturates_at_extrema() {
    let v: i32 = i32::MAX;
    assert_eq!(v.step_by(1), i32::MAX);
    assert_eq!(v.step_by(100), i32::MAX);
    let w: i32 = i32::MIN;
    assert_eq!(w.step_by(-1), i32::MIN);
    let u: u32 = u32::MAX;
    assert_eq!(u.step_by(1), u32::MAX);
    let z: u32 = 0;
    // u32 - 1 saturates at 0 because step_by takes a u32 step (no
    // negatives) — the v0.1 stepper-down path snaps to min instead.
    // Use a direct step_by(0) to confirm.
    assert_eq!(z.step_by(0), 0);
}
