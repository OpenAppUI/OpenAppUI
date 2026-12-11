//! api-harden Wave 3 (picker-math) — `Number::format` ∘ `Number::parse`
//! round-trip + `Number::parse` totality property suite.
//!
//! **Ledger proptest target #8.** The pre-existing
//! `widget_number_field_locale_proptest.rs` pins the round-trip for `f32`
//! only, across `en-US`/`fr-FR` only, precision `0..6` only. This file
//! closes the rest of the matrix the ledger names:
//!
//!   - **All 8 reference impls** (`i32/i64/u32/u64/isize/usize` exact,
//!     `f32/f64` within epsilon) — the integer round-trip and the `f64`
//!     round-trip were both untested.
//!   - **The `ar` (Arabic-Indic) numbering system** — `format` shapes
//!     `٠١٢٣٤` + the `٫` (U+066B) decimal mark and `parse` must fold it
//!     back to ASCII. Only a single spot value (`1234.5`) was pinned by
//!     `p5i18n_c8_numberfield_cldr_swap.rs`; here it is a property.
//!   - **Precision `None`** (the trailing-zero-strip shortest-round-trip
//!     path) in addition to `Some(0..=9)`.
//!   - **`parse` totality** over arbitrary (multibyte / RTL / bidi-control)
//!     strings — the public observable of the private CLDR
//!     `normalize_for_parse`: `parse` returns `Some`/`None`, never panics.
//!
//! Band-aid-immune: every arm asserts a real computed value (the parsed
//! number equals / approximates the original, or `parse` returns an
//! `Option` at all) — never a source string.
//!
//! **miri:** the arithmetic is pure, but `format`/`parse` route through
//! `icu_decimal` (`openapp-i18n`'s CLDR `DecimalFormatter` over the baked
//! blob). That is allocation-heavy pure Rust with no skia/objc2 FFI, so it
//! is miri-*eligible* in principle; miri-viability is not asserted here
//! (the ICU data load has not been exercised under miri).

#![forbid(unsafe_code)]

use std::str::FromStr;

use openapp_widgets::{Locale, Number};
use proptest::prelude::*;

fn en() -> Locale {
    Locale::from_str("en-US").expect("en-US is a valid BCP-47 tag")
}
fn fr() -> Locale {
    Locale::from_str("fr-FR").expect("fr-FR is a valid BCP-47 tag")
}
/// `ar` (region-less) selects the `arab` Arabic-Indic numbering system —
/// the CLDR path shapes `٠`–`٩` + the `٫` (U+066B) decimal mark.
fn ar() -> Locale {
    Locale::from_str("ar").expect("ar is a valid BCP-47 tag")
}

// ─────────────────────────────────────────────────────────────────────
// Integer round-trip: parse(format(v)) == v EXACTLY, across all three
// locales, for every signed + unsigned reference impl.
//
// Integer `format` is numbering-system-blind (emits ASCII via `to_string`),
// but `parse` still runs the locale `normalize_for_parse` fold — so the
// round-trip proves the fold never corrupts an ASCII integer body under
// the `fr` (`,`→`.`) or `ar` (Arabic-Indic) normalization.
// ─────────────────────────────────────────────────────────────────────

macro_rules! int_roundtrip {
    ($name:ident, $t:ty, $strat:expr) => {
        proptest! {
            #![proptest_config(ProptestConfig::with_cases(384))]
            #[test]
            fn $name(v in $strat) {
                for loc in [en(), fr(), ar()] {
                    // precision is ignored by integer impls; vary it anyway
                    // to prove that.
                    for p in [None, Some(0u8), Some(4u8)] {
                        let s = <$t as Number>::format(&v, &loc, p);
                        let parsed = <$t as Number>::parse(&s, &loc);
                        prop_assert_eq!(
                            parsed, Some(v),
                            "integer round-trip {} -> {:?} -> {:?} (locale {:?}, precision {:?})",
                            v, s, parsed, loc, p
                        );
                    }
                }
            }
        }
    };
}

int_roundtrip!(roundtrip_i32, i32, i32::MIN..=i32::MAX);
int_roundtrip!(roundtrip_i64, i64, i64::MIN..=i64::MAX);
int_roundtrip!(roundtrip_isize, isize, isize::MIN..=isize::MAX);
int_roundtrip!(roundtrip_u32, u32, 0u32..=u32::MAX);
int_roundtrip!(roundtrip_u64, u64, 0u64..=u64::MAX);
int_roundtrip!(roundtrip_usize, usize, 0usize..=usize::MAX);

// ─────────────────────────────────────────────────────────────────────
// Float round-trip: parse(format(v, precision)) ≈ v, and the result is
// always finite. Covers `f32` AND `f64`, precision `None` (shortest
// round-trip) AND `Some(0..=9)`, across en/fr/ar.
// ─────────────────────────────────────────────────────────────────────

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    // f64 — precision None is the shortest round-trip form; Display for f64
    // is round-trip-exact, so parse recovers v to a tight epsilon.
    #[test]
    fn roundtrip_f64_precision_none(v in -1.0e9_f64..1.0e9_f64) {
        for loc in [en(), fr(), ar()] {
            let s = v.format(&loc, None);
            let parsed = f64::parse(&s, &loc);
            prop_assert!(parsed.is_some(), "format {:?} must parse back (locale {:?})", s, loc);
            let back = parsed.unwrap();
            prop_assert!(back.is_finite(), "round-tripped value must be finite");
            // Shortest-round-trip: recovered to full f64 precision (allow a
            // relative epsilon for the strip + reshape path).
            let tol = 1e-6 * (1.0 + v.abs());
            prop_assert!(
                (back - v).abs() <= tol,
                "f64 None round-trip {} -> {:?} -> {} exceeds tol {} (locale {:?})",
                v, s, back, tol, loc
            );
        }
    }

    #[test]
    fn roundtrip_f64_fixed_precision(
        v in -1.0e6_f64..1.0e6_f64,
        p in 0u8..=9u8,
    ) {
        for loc in [en(), fr(), ar()] {
            let s = v.format(&loc, Some(p));
            let parsed = f64::parse(&s, &loc);
            prop_assert!(parsed.is_some(), "format {:?} must parse back (locale {:?})", s, loc);
            let back = parsed.unwrap();
            prop_assert!(back.is_finite(), "round-tripped value must be finite");
            // Fixed precision loses digits beyond p; tolerance is one ULP of
            // the last kept decimal, scaled by magnitude, plus slack.
            let tol = 10.0_f64.powi(-(p as i32)) + 1e-6 * (1.0 + v.abs());
            prop_assert!(
                (back - v).abs() <= tol,
                "f64 Some({}) round-trip {} -> {:?} -> {} exceeds tol {} (locale {:?})",
                p, v, s, back, tol, loc
            );
        }
    }

    #[test]
    fn roundtrip_f32_precision_none(v in -1.0e6_f32..1.0e6_f32) {
        for loc in [en(), fr(), ar()] {
            let s = v.format(&loc, None);
            let parsed = f32::parse(&s, &loc);
            prop_assert!(parsed.is_some(), "format {:?} must parse back (locale {:?})", s, loc);
            let back = parsed.unwrap();
            prop_assert!(back.is_finite(), "round-tripped value must be finite");
            let tol = 1e-3 * (1.0 + v.abs());
            prop_assert!(
                (back - v).abs() <= tol,
                "f32 None round-trip {} -> {:?} -> {} exceeds tol {} (locale {:?})",
                v, s, back, tol, loc
            );
        }
    }
}

// ─────────────────────────────────────────────────────────────────────
// `parse` totality over arbitrary strings — the public observable of the
// private CLDR `normalize_for_parse`. For ANY input (multibyte, RTL,
// bidi-control, huge, empty) and EVERY reference impl, `parse` returns an
// `Option` and never panics. `format` of any successfully-parsed value is
// itself always finite/total.
// ─────────────────────────────────────────────────────────────────────

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn parse_is_total_over_arbitrary_strings(s in ".*") {
        for loc in [en(), fr(), ar()] {
            // Each of the 8 impls must total-ize the arbitrary input. The
            // bindings force the monomorphization; the value is discarded —
            // the observable is "did not panic + returned an Option".
            let _f32 = f32::parse(&s, &loc);
            let _f64 = f64::parse(&s, &loc);
            let _i32 = i32::parse(&s, &loc);
            let _i64 = i64::parse(&s, &loc);
            let _u32 = u32::parse(&s, &loc);
            let _u64 = u64::parse(&s, &loc);
            let _isize = isize::parse(&s, &loc);
            let _usize = usize::parse(&s, &loc);

            // Any value that DID parse must re-format to a finite (parseable)
            // string — a parsed float is always finite by the impl's
            // `.filter(is_finite)`, so its re-format round-trips to Some.
            if let Some(v) = _f64 {
                prop_assert!(v.is_finite(), "parse only yields finite floats");
                let reformatted = v.format(&loc, None);
                prop_assert!(
                    f64::parse(&reformatted, &loc).is_some(),
                    "a parsed value's re-format {:?} must itself parse", reformatted
                );
            }
        }
    }

    // Bidi-control / RTL-heavy inputs specifically (the ledger calls out
    // "multibyte/RTL/bidi-control"): interleave the value with LRM/RLM/ALM
    // marks and Arabic-Indic digits and confirm no panic.
    #[test]
    fn parse_is_total_over_bidi_and_multibyte(
        digits in "[0-9٠-٩]{0,12}",
        wrap in prop::sample::select(vec![
            "\u{200E}", // LRM
            "\u{200F}", // RLM
            "\u{061C}", // ALM
            "\u{202A}", // LRE
            "\u{202E}", // RLO
            "",
        ]),
    ) {
        let s = format!("{wrap}{digits}{wrap}");
        for loc in [en(), fr(), ar()] {
            let _ = f64::parse(&s, &loc);
            let _ = i64::parse(&s, &loc);
            let _ = u64::parse(&s, &loc);
        }
    }
}
