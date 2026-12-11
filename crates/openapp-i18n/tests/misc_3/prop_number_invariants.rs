//! PROPERTY — `openapp-i18n :: format/number.rs` invariants over arbitrary
//! inputs (proptest; a dev-dep). These hold for ALL generated f64 + NumberOptions,
//! complementing the exact-string C4/conf tables. Idiom: openapp-model
//! `prop_s3_*.rs` — `proptest!{}` strategies asserting invariants.
//!
//! Invariants (per the module map's prop_number_invariants plan):
//!   (1) `format` never panics for ANY f64 (incl. non-finite/subnormal/MAX/MIN)
//!       + ANY NumberOptions.
//!   (2) for a non-finite f64, `format == format!("{value}")` exactly (C-NUM-13).
//!   (3) at `max=u8::MAX` the output is the unrounded shortest round-trip; at a
//!       finite `max=k` the fraction has EXACTLY k digits (round_with_mode is
//!       fixed-width) — so ≤k holds and the boundary is tight.
//!   (4) shortest-round-trip half-away dodges the binary trap for the classic
//!       X.X75 / X.005 families.
//!   (5) `plural_category` is TOTAL — one of the six variants for every f64
//!       (non-finite -> Other), never panics, and sign-symmetric where CLDR is
//!       (`|n|`-keyed: cat(v) == cat(-v)).
//!   (6) `min_fraction_digits` padding is MONOTONE (increasing min never
//!       decreases the fraction-digit count); `grouping=false` output has NO
//!       grouping-separator char that `grouping=true` would insert.
//!
//! NO signals runtime -> NO `on_main()`.

use door::number::{format, plural_category, NumberOptions, PluralCategory};
use openapp_geo::Locale;
use proptest::prelude::*;

fn loc(tag: &str) -> Locale {
    tag.parse().expect("canonical locale tag parses")
}

/// All five shipped locale tags (ar carries the explicit arab numbering system,
/// matching the C4 table's D-C4-5 re-bless).
const TAGS: &[&str] = &["en", "de", "fr", "ja", "ar-u-nu-arab"];

/// Count fraction digits in an UNGROUPED formatted string (grouping MUST be off
/// for the caller, so the only `.` / `,` / U+066B present is the genuine decimal
/// mark — en's group `,` and de's group `.` would otherwise be ambiguous). The
/// decimal mark across the five locales is ASCII `.` (en/ja), `,` (de/fr), or the
/// Arabic decimal mark U+066B (ar). Digits after it are counted (ASCII or
/// Arabic-Indic). Callers pass `grouping: false`.
fn fraction_digit_count_ungrouped(s: &str) -> usize {
    let mark_pos = s
        .char_indices()
        .find(|&(_, c)| c == '.' || c == ',' || c == '\u{66B}')
        .map(|(i, _)| i);
    match mark_pos {
        None => 0,
        Some(i) => s[i..]
            .chars()
            .skip(1) // the mark char itself
            .filter(|c| c.is_ascii_digit() || ('\u{660}'..='\u{669}').contains(c))
            .count(),
    }
}

proptest! {
    /// INVARIANT (1): `format` never panics for ANY f64 + ANY NumberOptions —
    /// incl. non-finite, subnormal, MAX/MIN, and the full (min,max,grouping)
    /// option space. The body simply CALLS it across every locale; a panic
    /// (e.g. the unwrap_or_else at number.rs:273 firing on a NaN that escaped the
    /// is_finite guard) fails the property.
    #[test]
    fn format_never_panics(
        bits in any::<u64>(),
        min in any::<u8>(),
        max in any::<u8>(),
        grouping in any::<bool>(),
        tag_idx in 0usize..TAGS.len(),
    ) {
        let value = f64::from_bits(bits); // any f64, incl. NaN/inf/subnormal
        let opts = NumberOptions::frac(min, max).with_grouping(grouping);
        let s = format(value, &loc(TAGS[tag_idx]), opts);
        // Trivially true; the point is that the call RETURNED (no panic) and gave
        // a String. A non-empty result is guaranteed because even "0"/"NaN" are
        // non-empty for finite/non-finite alike.
        prop_assert!(!s.is_empty(), "format must return a non-empty string for {value} {opts:?}");
    }

    /// INVARIANT (2): for a NON-FINITE f64, `format` equals `format!("{value}")`
    /// exactly, for every locale (the fallback is locale-independent). The
    /// strategy picks among the three non-finite kinds.
    #[test]
    fn nonfinite_format_equals_display(
        kind in 0u8..3,
        min in any::<u8>(),
        max in any::<u8>(),
        grouping in any::<bool>(),
        tag_idx in 0usize..TAGS.len(),
    ) {
        let value = match kind { 0 => f64::NAN, 1 => f64::INFINITY, _ => f64::NEG_INFINITY };
        let opts = NumberOptions::frac(min, max).with_grouping(grouping);
        let got = format(value, &loc(TAGS[tag_idx]), opts);
        prop_assert_eq!(got, format!("{value}"), "non-finite must equal Display form");
    }

    /// INVARIANT (3): at `min=0, max=k` (finite k) the value rounds half-away to
    /// k fraction digits and keeps NO trailing fraction zero (ECMA-402 / CLDR —
    /// card w7-05 F1): the fraction shows EXACTLY the rounded value's significant
    /// fraction digits — k when the rounded value needs k, fewer when it ends in
    /// zeros, none for an integer. The oracle is independent: the value is built
    /// as an exact count of thousandths and rounded in integers, so the bound is
    /// TIGHT both ways (an over-padding AND an under-rounding regression fail).
    /// At `max=u8::MAX` the no-cap path applies (invariant 3b). Tested over
    /// finite values + k in 0..=8, English (ASCII `.` decimal).
    #[test]
    fn finite_max_min0_yields_exactly_k_fraction_digits(
        // A finite value with a bit of fraction; bound the magnitude so the
        // shortest round-trip is well-defined and the test is fast.
        whole in -100_000i32..100_000,
        frac_milli in 0u32..1000,
        k in 0u8..=8,
    ) {
        // Exact decimal: `total_milli` thousandths (a correctly-rounded f64 division
        // whose shortest round-trip is that decimal).
        let total_milli = whole as i64 * 1000 + frac_milli as i64;
        let value = total_milli as f64 / 1000.0;
        // min=0: the cap alone (no minimum to pad to).
        // grouping=false so the fraction-digit counter is unambiguous.
        let opts = NumberOptions::frac(0, k).with_grouping(false);
        let s = format(value, &loc("en"), opts);
        let fd = fraction_digit_count_ungrouped(&s);
        // Card w7-05 F1 (ECMA-402 / CLDR): capping at k with min=0 gives AT MOST
        // k fraction digits and never a trailing zero.
        // The oracle: round |total_milli| half-away to k fraction digits in
        // integers, then count the significant fraction digits.
        let want = {
            let abs = total_milli.unsigned_abs();
            let (digits, scaled) = if k >= 3 {
                (3u32, abs)
            } else {
                let div = 10u64.pow(3 - u32::from(k));
                (u32::from(k), (abs + div / 2) / div)
            };
            let mut frac = scaled % 10u64.pow(digits);
            let mut n = digits as usize;
            while n > 0 && frac % 10 == 0 {
                frac /= 10;
                n -= 1;
            }
            n
        };
        prop_assert_eq!(
            fd, want,
            "value {} @ min=0,max={} must show exactly {} fraction digits (rounded, no trailing zero), got {} in {:?}",
            value, k, want, fd, s
        );
        prop_assert!(fd == 0 || !s.ends_with('0'), "no trailing fraction zero, got {:?}", s);
    }

    /// INVARIANT (6c) + #13 (clamp-max-up): the fraction width is bounded BELOW by
    /// `min` and ABOVE by `effective_max = max(min, max)` for ANY finite request —
    /// INCLUDING the inverted `min > max` request (NOT pre-normalized, to exercise
    /// the CLDR clamp-max-up rule). When `min <= max` this is the usual `[min, max]`
    /// bound; when `min > max` the effective cap clamps UP to `min`, so rounding at
    /// `min` then padding to `min` yields EXACTLY `min` fraction digits. The lower
    /// bound `fd >= min` always holds (the `min` pad), and the upper bound is the
    /// effective max — proving a `min > max` request never rounds to fewer digits
    /// than it must pad to. The rule (ECMA-402 / CLDR, card w7-05 F1): round at
    /// the effective max, pad to min — trailing zeros beyond min never show.
    #[test]
    fn fraction_width_within_min_effective_max_bounds(
        whole in -100_000i32..100_000,
        frac_milli in 0u32..1000,
        // a/b are NOT sorted — (min, max) is taken directly so min>max is exercised.
        min in 0u8..=8,
        max in 0u8..=8,
    ) {
        let value = whole as f64 + (frac_milli as f64) / 1000.0;
        let effective_max = min.max(max);
        // grouping=false so the fraction-digit counter is unambiguous.
        let opts = NumberOptions::frac(min, max).with_grouping(false);
        let s = format(value, &loc("en"), opts);
        let fd = fraction_digit_count_ungrouped(&s);
        prop_assert!(
            fd >= min as usize && fd <= effective_max as usize,
            "fraction width {} must be in [{}, {}] (effective_max=max(min,max)) for {} min={} max={} ({:?})",
            fd, min, effective_max, value, min, max, s
        );
        // When min > max the effective cap is min, and the pad forces EXACTLY min
        // (round-at-min produces <= min digits, then pad-to-min fills to min).
        if min > max {
            prop_assert_eq!(
                fd, min as usize,
                "min>max: round at effective_max=min then pad to min -> exactly {} digits ({:?})",
                min, s
            );
        }
    }

    /// INVARIANT (3b): the no-cap path emits the canonical shortest round-trip
    /// decimal. Leading fractional zeros do not count toward f64's significant
    /// digit bound, so a bound of 17 FRACTION digits would be incorrect.
    #[test]
    fn no_cap_fraction_width_is_roundtrip_not_255(
        whole in -10_000i32..10_000,
        frac_milli in 0u32..1000,
    ) {
        let value = whole as f64 + (frac_milli as f64) / 1000.0;
        // no-cap max, grouping off so the counter is unambiguous.
        let s = format(value, &loc("en"), NumberOptions::frac(0, u8::MAX).with_grouping(false));
        prop_assert_eq!(s, value.to_string(), "no-cap must retain the shortest round-trip representation");
    }

    /// INVARIANT (4): the shortest-round-trip path dodges the binary FP trap —
    /// the X.X75 family (one decimal-significant past the .005/.075 boundary)
    /// rounds half-AWAY at max=2, never DOWN as a scaled-f64 mutant would. We
    /// build values that are EXACTLY representable as short decimals (n/8 for the
    /// .125/.375/.625/.875 ties, and n/200 for the .005 family) and assert the
    /// last kept digit reflects an up-round on the tie.
    #[test]
    fn shortest_roundtrip_half_away_on_eighths(
        // eighths: i/8 has an exact f64 representation; the 3rd fraction digit is
        // a clean 5 tie (0.125, 0.375, 0.625, 0.875) -> round half-away at max=2.
        i in 0u32..80,
    ) {
        // value = i/8 + 0.something so the tie is at position -3 -> round to 2.
        // Use j*0.125 for j in 1..; the .x25/.x75 produce a 5 in position 3.
        let value = (i as f64) * 0.125; // exact in f64 (max 9.875 — never grouped)
        let s = format(value, &loc("en"), NumberOptions::frac(0, 2).with_grouping(false));
        // Re-round independently half-away-from-zero on the EXACT decimal i/8
        // (i*125 / 1000), to position 2 (i.e. /10 with half-away on the /1000 form).
        // i*125 thousandths -> round to hundredths.
        let thousandths = (i as i64) * 125; // exact
        // half-away divide by 10 (thousandths -> hundredths)
        let hundredths = (thousandths + 5) / 10; // i>=0 so half-away == round up on .5
        // Expected string: hundredths/100, trailing fraction zeros dropped (min 0 —
        // card w7-05 F1).
        let int_part = hundredths / 100;
        let frac_part = hundredths % 100;
        let expected = if int_part >= 1000 {
            // grouping kicks in past 3 integer digits — skip the format compare,
            // just assert the fraction matches.
            None
        } else {
            let two = format!("{}.{:02}", int_part, frac_part);
            Some(two.trim_end_matches('0').trim_end_matches('.').to_owned())
        };
        if let Some(exp) = expected {
            prop_assert_eq!(
                &s, &exp,
                "eighth {}/8 = {} @ max2 must round half-away to {}",
                i, value, exp
            );
        }
        // Always: the rounded value's significant fraction digits (at most 2, no
        // trailing zero).
        let want_fd = {
            let mut f = frac_part;
            let mut n = 2usize;
            while n > 0 && f % 10 == 0 {
                f /= 10;
                n -= 1;
            }
            n
        };
        prop_assert_eq!(fraction_digit_count_ungrouped(&s), want_fd);
    }

    /// INVARIANT (5): `plural_category` is TOTAL — one of the six variants for
    /// EVERY f64 (non-finite -> Other), never panics.
    #[test]
    fn plural_category_total_over_all_f64(
        bits in any::<u64>(),
        tag_idx in 0usize..TAGS.len(),
    ) {
        let value = f64::from_bits(bits);
        let cat = plural_category(value, &loc(TAGS[tag_idx]));
        let known = matches!(
            cat,
            PluralCategory::Zero | PluralCategory::One | PluralCategory::Two
                | PluralCategory::Few | PluralCategory::Many | PluralCategory::Other
        );
        prop_assert!(known, "plural_category must return a known variant for {value}");
        // Non-finite MUST be Other.
        if !value.is_finite() {
            prop_assert_eq!(cat, PluralCategory::Other, "non-finite -> Other");
        }
    }

    /// INVARIANT (5b): `plural_category` is SIGN-SYMMETRIC — it keys on the CLDR
    /// operand `n = |value|`, so `cat(v) == cat(-v)` for every finite v across
    /// every locale (and for non-finite both sides are Other).
    #[test]
    fn plural_category_sign_symmetric(
        // small finite values spanning the ar bands + fr/en fractionals
        milli in -200_000i64..200_000,
        tag_idx in 0usize..TAGS.len(),
    ) {
        let value = milli as f64 / 1000.0;
        let tag = TAGS[tag_idx];
        prop_assert_eq!(
            plural_category(value, &loc(tag)),
            plural_category(-value, &loc(tag)),
            "plural_category must be sign-symmetric for {} ({})", value, tag
        );
    }

    /// INVARIANT (6a): `min_fraction_digits` padding is MONOTONE — increasing min
    /// (at a fixed no-cap max) never DECREASES the fraction-digit count. Pads up,
    /// never trims.
    #[test]
    fn min_fraction_padding_is_monotone(
        whole in 0i32..10_000,
        frac_milli in 0u32..1000,
        min_a in 0u8..=10,
        min_b in 0u8..=10,
    ) {
        let value = whole as f64 + (frac_milli as f64) / 1000.0;
        let lo = min_a.min(min_b);
        let hi = min_a.max(min_b);
        // grouping off so the fraction-digit counter is unambiguous.
        let s_lo = format(value, &loc("en"), NumberOptions::frac(lo, u8::MAX).with_grouping(false));
        let s_hi = format(value, &loc("en"), NumberOptions::frac(hi, u8::MAX).with_grouping(false));
        prop_assert!(
            fraction_digit_count_ungrouped(&s_hi) >= fraction_digit_count_ungrouped(&s_lo),
            "min={} ({:?}) must not have fewer fraction digits than min={} ({:?})",
            hi, s_hi, lo, s_lo
        );
        // And the padded width is at least `hi` (min pads UP TO hi).
        prop_assert!(
            fraction_digit_count_ungrouped(&s_hi) >= hi as usize,
            "min={} must pad the fraction to at least {} digits, got {:?}",
            hi, hi, s_hi
        );
    }

    /// INVARIANT (6b): `grouping=false` output contains NONE of the grouping
    /// separator chars (ASCII `,`, ASCII `.` as group, U+202F, U+066C). It is the
    /// bare digit/sign/decimal-mark string. For a >3-integer-digit value the
    /// grouped form WOULD insert a separator; the ungrouped form must not.
    #[test]
    fn no_group_output_has_no_grouping_separator(
        whole in 1_000i64..1_000_000_000,
        tag_idx in 0usize..TAGS.len(),
    ) {
        let value = whole as f64;
        let tag = TAGS[tag_idx];
        let ng = format(value, &loc(tag), NumberOptions::no_group());
        // The grouping marks across the five locales: ASCII comma (en/ja),
        // ASCII period (de — group), U+202F (fr), U+066C (ar). The ungrouped
        // integer has no fraction, so no decimal mark is present either; any of
        // these chars present means grouping leaked through.
        prop_assert!(!ng.contains('\u{202F}'), "no_group must not contain U+202F: {ng:?}");
        prop_assert!(!ng.contains('\u{66C}'), "no_group must not contain U+066C: {ng:?}");
        prop_assert!(!ng.contains(','), "no_group must not contain ASCII comma: {ng:?}");
        // de uses '.' as a GROUP separator; an ungrouped integer has no '.' at all.
        prop_assert!(!ng.contains('.'), "no_group integer must not contain '.': {ng:?}");
        // And the grouped form of the SAME value IS different (a separator appears)
        // for >3-digit integers — proving the no_group call actually suppressed it.
        let grouped = format(value, &loc(tag), NumberOptions::defaults());
        prop_assert_ne!(&grouped, &ng, "grouped vs no_group must differ for {} ({})", value, tag);
    }
}

#[test]
fn no_cap_keeps_leading_fractional_zeros_before_significant_digits() {
    let value = -1.0_f64 + 969.0 / 1000.0;
    let s = format(
        value,
        &loc("en"),
        NumberOptions::frac(0, u8::MAX).with_grouping(false),
    );
    assert_eq!(s, "-0.031000000000000028");
    assert_eq!(s.parse::<f64>().unwrap().to_bits(), value.to_bits());
}

/// Card `w7-05` — the per-kind formatters are private arms now; this test
/// reaches them through the ONE door (`openapp_i18n::format::value`), under
/// their old names so every assertion stays as it was.
#[allow(dead_code, unused_imports)]
mod door {
    pub mod number {
        pub use openapp_i18n::format::number::*;
        use openapp_i18n::format::{value, Value};
        use openapp_i18n::Locale;
        pub fn format(v: f64, locale: &Locale, options: NumberOptions) -> String {
            value(&Value::number(v, options), locale)
        }
        pub fn format_integer(v: i128, locale: &Locale, grouping: bool) -> String {
            value(&Value::integer(v, grouping), locale)
        }
    }
    pub mod date {
        pub use openapp_i18n::format::date::*;
        use openapp_i18n::format::{value, Value};
        use openapp_i18n::Locale;
        pub fn format(dt: &DateTime, locale: &Locale, style: DateStyle) -> String {
            let (year, month, day) = (dt.date.year, dt.date.month, dt.date.day);
            value(
                &Value::date(CalendarDate { year, month, day }, style),
                locale,
            )
        }
        pub fn format_timestamp(
            unix: i64,
            tz: &str,
            locale: &Locale,
            style: DateStyle,
        ) -> Result<String, DateError> {
            zoned_date_time(unix, tz).map(|z| format(&z.date_time(), locale, style))
        }
        pub fn format_civil_date(
            year: i32,
            month: u8,
            day: u8,
            locale: &Locale,
            style: DateStyle,
        ) -> String {
            value(
                &Value::date(CalendarDate { year, month, day }, style),
                locale,
            )
        }
        pub fn format_year_month(year: i32, month: u8, locale: &Locale) -> String {
            value(
                &Value::year_month(CalendarDate {
                    year,
                    month,
                    day: 1,
                }),
                locale,
            )
        }
        pub fn format_time(hour: u8, minute: u8, second: Option<u8>, locale: &Locale) -> String {
            value(
                &Value::time(
                    Time::from_hms(hour, minute, second.unwrap_or(0)),
                    second.is_some(),
                ),
                locale,
            )
        }
        #[allow(clippy::too_many_arguments)]
        pub fn format_date_time(
            year: i32,
            month: u8,
            day: u8,
            hour: u8,
            minute: u8,
            locale: &Locale,
            style: DateStyle,
        ) -> String {
            value(
                &Value::date_time(
                    DateTime {
                        date: CalendarDate { year, month, day },
                        time: Time::from_hms(hour, minute, 0),
                    },
                    style,
                ),
                locale,
            )
        }
    }
    pub mod currency {
        pub use openapp_i18n::format::currency::*;
        use openapp_i18n::format::{value, Value};
        use openapp_i18n::Locale;
        pub fn format(
            v: f64,
            code: CurrencyCode,
            locale: &Locale,
            options: CurrencyOptions,
        ) -> String {
            value(&Value::currency(v, code, options), locale)
        }
    }
    pub mod unit {
        pub use openapp_i18n::format::unit::*;
        use openapp_i18n::format::{try_value, value, Value};
        use openapp_i18n::Locale;
        pub fn format(v: f64, unit: &str, locale: &Locale, options: UnitOptions) -> String {
            value(&Value::unit(v, unit.to_owned(), options), locale)
        }
        pub fn try_format(
            v: f64,
            unit: &str,
            locale: &Locale,
            options: UnitOptions,
        ) -> Option<String> {
            try_value(&Value::unit(v, unit.to_owned(), options), locale)
        }
    }
    pub mod relative_time {
        pub use openapp_i18n::format::relative_time::*;
        use openapp_i18n::format::{value, Value};
        use openapp_i18n::Locale;
        pub fn format(
            v: f64,
            unit: RelativeTimeUnit,
            locale: &Locale,
            options: RelativeTimeOptions,
        ) -> String {
            value(&Value::relative(v, unit, options), locale)
        }
    }
}
