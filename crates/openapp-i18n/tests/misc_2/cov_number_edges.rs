//! COVERAGE — `openapp-i18n :: format/number.rs` uncovered branches/lines
//! (closing the 85% line state). Each test drives a SPECIFIC reachable
//! branch/line the C4 tables miss and asserts the STRONG behavioral oracle for
//! it (never "it ran"). Lines/branches targeted, per the module map's
//! coverage_gaps:
//!
//!   - number.rs:267-269  — `to_decimal` `!is_finite -> None` early-return arm.
//!   - number.rs:313-316  — `format` `let Some(..) else { return format!(..) }`
//!                          non-finite debug-string fallback.
//!   - number.rs:334-336  — `plural_category` non-finite `-> Other` short-circuit.
//!   - number.rs:280      — the `max_fraction_digits != u8::MAX` guard, BOTH arms
//!                          (true = round, false = no-cap skip).
//!   - number.rs:290-292  — the `min_fraction_digits > 0` guard, BOTH arms.
//!   - number.rs:113-148  — `defaults`/`frac`/`no_group`/`Default`.
//!   - number.rs:205-208 / 241-243 — the thread_local cache HIT path (repeat call,
//!                          behavioral equivalence).
//!
//! Idiom: openapp-model `*_gap_witnesses.rs` — coverage fillers with exact
//! behavioral asserts. NO signals runtime here, so NO `on_main()`.

use std::path::PathBuf;

use door::number::{format, plural_category, NumberOptions, PluralCategory};
use openapp_geo::Locale;

fn loc(tag: &str) -> Locale {
    tag.parse().expect("canonical locale tag parses")
}

// ─────────────────────────────────────────────────────────────────────────────
// number.rs:267-269 + 313-316 — `to_decimal` None arm reached via `format`.
// ─────────────────────────────────────────────────────────────────────────────

/// Drives the `to_decimal` `!value.is_finite() -> None` arm (number.rs:267-269)
/// AND the `format` else-branch debug fallback (number.rs:313-316) for every
/// non-finite f64 kind. Oracle: the result equals `format!("{value}")` EXACTLY
/// (the Rust Display form) — which is what the code returns — and the formatter
/// is provably bypassed (the en formatter would otherwise emit ASCII digits).
#[test]
fn nonfinite_format_takes_none_arm_and_returns_display_form() {
    let en = loc("en");
    for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let got = format(value, &en, NumberOptions::defaults());
        // The exact code path: `format!("{value}")`.
        assert_eq!(
            got,
            format!("{value}"),
            "non-finite format must equal the Rust Display form for {value}",
        );
    }
    // Spell out the exact sentinels (independent of the format! oracle above, so a
    // change to the Display form is also caught).
    assert_eq!(format(f64::NAN, &en, NumberOptions::no_group()), "NaN");
    assert_eq!(format(f64::INFINITY, &en, NumberOptions::frac(2, 4)), "inf");
    assert_eq!(
        format(f64::NEG_INFINITY, &en, NumberOptions::frac(0, 0)),
        "-inf"
    );
}

/// The non-finite arm is independent of `NumberOptions` (the early-return happens
/// before any opts-driven rounding/padding/grouping is applied). Drive it with
/// the full opts matrix and confirm the sentinel is invariant.
#[test]
fn nonfinite_format_ignores_options() {
    let en = loc("en");
    for opts in [
        NumberOptions::defaults(),
        NumberOptions::frac(0, 0),
        NumberOptions::frac(5, 5),
        NumberOptions::no_group(),
    ] {
        assert_eq!(
            format(f64::INFINITY, &en, opts),
            "inf",
            "non-finite fallback must ignore opts {opts:?}",
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// number.rs:334-336 — `plural_category` non-finite `-> Other` short-circuit.
// ─────────────────────────────────────────────────────────────────────────────

/// Drives the `plural_category` `let Some(decimal) = to_decimal(..) else {
/// return PluralCategory::Other; }` short-circuit (number.rs:334-336) — the rules
/// are NEVER constructed for a non-finite value. Oracle: Other for every
/// non-finite kind, even for Arabic (which has six forms) and Japanese (single
/// form). Must not panic.
#[test]
fn nonfinite_plural_category_short_circuits_to_other() {
    for tag in ["ar", "fr", "en", "de", "ja"] {
        for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(
                plural_category(value, &loc(tag)),
                PluralCategory::Other,
                "plural_category({value}, {tag:?}) must short-circuit to Other",
            );
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// number.rs:280 — the `max != u8::MAX` guard, BOTH arms.
// ─────────────────────────────────────────────────────────────────────────────

/// Drives BOTH arms of the `if opts.max_fraction_digits != u8::MAX` guard
/// (number.rs:280) for the SAME value, so the round-vs-skip branch is the only
/// difference: `max=2` (true arm, rounds) yields a 2-digit fraction; `max=u8::MAX`
/// (false arm, skip) yields the full shortest-round-trip form. Oracle: the true
/// arm emits exactly 2 fraction digits and rounds; the false arm emits the full
/// precision and is observably longer.
#[test]
fn max_fraction_guard_both_arms() {
    let en = loc("en");
    // false arm (no cap): full precision, no rounding.
    let no_cap = format(1.0 / 3.0, &en, NumberOptions::defaults());
    assert_eq!(
        no_cap, "0.3333333333333333",
        "max=u8::MAX skips rounding (full precision)"
    );
    // true arm (cap at 2): rounds half-away to exactly 2 fraction digits.
    let capped = format(1.0 / 3.0, &en, NumberOptions::frac(0, 2));
    assert_eq!(capped, "0.33", "max=2 rounds to exactly 2 fraction digits");
    // The two arms produce observably different output for the same input.
    assert_ne!(no_cap, capped);
    // The true arm caps, it does not pad: an integer at min 0 / max 2 gains no
    // trailing zero (ECMA-402 / CLDR — card w7-05 F1); min pads (frac(2,2)).
    assert_eq!(
        format(7.0, &en, NumberOptions::frac(0, 2)),
        "7",
        "max=2 caps, min=0 pads nothing"
    );
    assert_eq!(
        format(7.0, &en, NumberOptions::frac(2, 2)),
        "7.00",
        "min=2 pads to width 2"
    );
    // ...and max=0 emits NO fraction at all (true arm, position 0).
    assert_eq!(
        format(7.0, &en, NumberOptions::frac(0, 0)),
        "7",
        "max=0 -> no fraction"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// number.rs:290-292 — the `min > 0` guard, BOTH arms.
// ─────────────────────────────────────────────────────────────────────────────

/// Drives BOTH arms of the `if opts.min_fraction_digits > 0` pad guard
/// (number.rs:290-292): `min=0` (false arm, no pad_end call) leaves a short value
/// short; `min>0` (true arm) pads trailing zeros. Oracle: the false arm leaves
/// 2.5 as "2.5"; the true arm at min=2 pads to "2.50". (Both use max=u8::MAX so
/// rounding does not interfere — isolating the pad branch.)
#[test]
fn min_fraction_guard_both_arms() {
    let en = loc("en");
    // false arm: min=0, no padding.
    assert_eq!(
        format(2.5, &en, NumberOptions::frac(0, u8::MAX)),
        "2.5",
        "min=0 false arm: no pad_end, value stays 2.5",
    );
    // true arm: min=2 pads one trailing zero.
    assert_eq!(
        format(2.5, &en, NumberOptions::frac(2, u8::MAX)),
        "2.50",
        "min=2 true arm: pad_end adds a trailing zero -> 2.50",
    );
    // true arm on an integer: min=3 pads three zeros.
    assert_eq!(
        format(8.0, &en, NumberOptions::frac(3, u8::MAX)),
        "8.000",
        "min=3 on integer 8 -> 8.000",
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// number.rs:113-148 — NumberOptions constructors as the cov-anchor.
// ─────────────────────────────────────────────────────────────────────────────

/// Exercises every `NumberOptions` constructor (number.rs:113-148) and its
/// derived `Clone`/`Copy`/`PartialEq`/`Debug`. Oracle: exact field values + the
/// `Default == defaults` delegation + a `Debug` snapshot that pins the field
/// names (a renamed field would change the Debug output).
#[test]
fn number_options_constructors_and_derives() {
    let d = NumberOptions::defaults();
    let f = NumberOptions::frac(1, 4);
    let n = NumberOptions::no_group();
    let fields = |o: NumberOptions| (o.min_fraction_digits, o.max_fraction_digits, o.grouping);
    assert_eq!(fields(d), (0, u8::MAX, true));
    assert_eq!(fields(f), (1, 4, true));
    assert_eq!(fields(n), (0, u8::MAX, false));
    assert_eq!(
        NumberOptions::default(),
        d,
        "Default delegates to defaults()"
    );
    // Copy semantics: a copy compares equal.
    let copy = d;
    assert_eq!(copy, d);
    // Debug carries the field names (renamed field would break this).
    let dbg = format!("{f:?}");
    assert!(
        dbg.contains("min_fraction_digits"),
        "Debug shows min_fraction_digits: {dbg}"
    );
    assert!(
        dbg.contains("max_fraction_digits"),
        "Debug shows max_fraction_digits: {dbg}"
    );
    assert!(dbg.contains("grouping"), "Debug shows grouping: {dbg}");
}

// ─────────────────────────────────────────────────────────────────────────────
// number.rs:205-208 / 241-243 — the thread_local cache HIT path.
// ─────────────────────────────────────────────────────────────────────────────

/// Drives the cache-HIT path for both caches (number.rs:206-207 DecimalFormatter,
/// 242-243 PluralRules): repeated calls for the SAME (tag, grouping) / tag within
/// one thread must return the cached value, observable as IDENTICAL output across
/// repeats. Oracle: behavioral equivalence over many repeats (the second-and-later
/// calls take the `if let Some(..) = cache.get(..)` arm). A cache that returned a
/// wrong-keyed value would diverge here.
#[test]
fn cache_hit_path_returns_consistent_output_on_repeat() {
    let en = loc("en");
    let ar = loc("ar-u-nu-arab");
    // Decimal formatter cache: first call seeds, repeats hit.
    let first = format(1_234_567.0, &en, NumberOptions::defaults());
    for _ in 0..5 {
        assert_eq!(
            format(1_234_567.0, &en, NumberOptions::defaults()),
            first,
            "repeated same-key format must hit the cache and return identical output",
        );
    }
    assert_eq!(first, "1,234,567");
    // Distinct grouping key in the SAME thread keeps its own entry.
    let ungrouped = format(1_234_567.0, &en, NumberOptions::no_group());
    assert_eq!(ungrouped, "1234567");
    assert_eq!(
        format(1_234_567.0, &en, NumberOptions::defaults()),
        first,
        "the grouped entry survives a no_group call (distinct cache key)",
    );
    // PluralRules cache: repeats hit.
    let cat = plural_category(2.0, &ar);
    for _ in 0..5 {
        assert_eq!(
            plural_category(2.0, &ar),
            cat,
            "repeated plural_category must hit the rules cache"
        );
    }
    assert_eq!(cat, PluralCategory::Two, "ar 2 -> Two (dual)");
}

// ─────────────────────────────────────────────────────────────────────────────
// #8 — the shared truncation-fallback chain reached by the number seams.
// ─────────────────────────────────────────────────────────────────────────────

/// Drives `decimal_formatter_for` + `cardinal_rules_for` through the shared
/// `construct_over_chain` fallback (number.rs:200-265): a region locale that the
/// v0.1 blob does NOT ship at the region level (`en-US`, `ar-EG`) must construct
/// over the truncated `en`/`ar` chain step rather than panic on `Missing data`.
/// Oracle: byte-identical to the language-level locale (format) / same category
/// (plural). This is the cov-anchor for the fallback branch in BOTH number seams.
#[test]
fn region_locale_routes_through_truncation_fallback_no_panic() {
    let en = loc("en");
    let en_us = loc("en-US");
    // decimal formatter fallback.
    assert_eq!(
        format(1_234_567.0, &en_us, NumberOptions::defaults()),
        format(1_234_567.0, &en, NumberOptions::defaults()),
        "en-US decimal formatter falls back to en",
    );
    assert_eq!(
        format(1_234_567.0, &en_us, NumberOptions::defaults()),
        "1,234,567"
    );
    // cardinal rules fallback (en-US and ar-EG).
    assert_eq!(
        plural_category(1.0, &en_us),
        plural_category(1.0, &en),
        "en-US plural == en"
    );
    let ar = loc("ar");
    let ar_eg = loc("ar-EG");
    for n in [0.0, 1.0, 2.0, 3.0, 11.0, 100.0] {
        assert_eq!(
            plural_category(n, &ar_eg),
            plural_category(n, &ar),
            "ar-EG plural_category({n}) falls back to ar",
        );
    }
    // The `-u-…` extension survives the truncation (region ar with arab digits).
    assert_eq!(
        format(123.0, &loc("ar-EG-u-nu-arab"), NumberOptions::defaults()),
        format(123.0, &loc("ar-u-nu-arab"), NumberOptions::defaults()),
        "ar-EG-u-nu-arab keeps the arab numbering through truncation",
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// #13 — min>max clamp-max-up + #12 zero-magnitude sign strip (edge coverage).
// ─────────────────────────────────────────────────────────────────────────────

/// Edge coverage for the `effective_max = max(min, max)` clamp (number.rs
/// to_decimal): an inverted `min > max` request rounds at `min` (not the smaller
/// `max`) then pads to `min`. Oracle: `frac(4,1)` on 1.23456 keeps four fraction
/// digits (rounds at 4) → "1.2346", NOT rounded at max=1 ("1.2000").
#[test]
fn min_gt_max_clamp_max_up_edge() {
    let en = loc("en");
    assert_eq!(
        format(1.23456, &en, NumberOptions::frac(4, 1)),
        "1.2346",
        "min(4)>max(1) rounds at 4 -> 1.2346 (NOT max=1)",
    );
    // min>max where the value is shorter than min: round at min (no-op) then pad.
    assert_eq!(
        format(1.2, &en, NumberOptions::frac(3, 0)),
        "1.200",
        "min(3)>max(0): round at 3 then pad to 3 -> 1.200",
    );
}

/// Edge coverage for the zero-magnitude sign strip (number.rs to_decimal #12,
/// `if dec.absolute.is_zero() { set_sign(None) }`): a negative value rounding to
/// zero, and -0.0, render without a minus. Oracle: "0" / "0.00", and a non-zero
/// negative still keeps its minus (the gate is load-bearing).
#[test]
fn zero_magnitude_sign_strip_edge() {
    let en = loc("en");
    assert_eq!(
        format(-0.0, &en, NumberOptions::defaults()),
        "0",
        "-0.0 -> 0"
    );
    assert_eq!(
        format(-0.001, &en, NumberOptions::frac(0, 2)),
        "0",
        "-0.001 rounds to 0"
    );
    assert_eq!(
        format(-0.0, &en, NumberOptions::frac(3, u8::MAX)),
        "0.000",
        "-0.0 @ min3 -> 0.000"
    );
    // Gate is load-bearing: a non-zero negative keeps its sign.
    assert_eq!(
        format(-3.0, &en, NumberOptions::defaults()),
        "-3",
        "non-zero negative keeps minus"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// C-NUM-17 — MODULE BOUNDARY: `number.rs` exposes ONLY the number surface. The
// currency/unit/relative-time formatters live in their OWN sibling modules.
// ─────────────────────────────────────────────────────────────────────────────

/// DOC: number.rs:1-6 — `format::number` owns the NUMBER surface and nothing else.
///
/// This was a D2 ANTI-VAPOR guard: currency / unit / relative-time were deferred to
/// "v0.2" by DECISIONS.md D2, and it asserted they had NO surface ANYWHERE — no
/// stub, no placeholder API. D2 was ruled invalid and the trio now SHIPS (in
/// `format::currency` / `format::unit` / `format::relative_time`, each with its own
/// CLDR conformance witness), so that framing is dead.
///
/// The ASSERTION, however, is still true and still worth keeping — its scope was
/// always `number.rs` ALONE, and what it really pins is a MODULE BOUNDARY: the
/// number formatter exposes number items and nothing else. The trio landing in
/// sibling modules does not change that; a currency item appearing INSIDE
/// `number.rs` would still be wrong (a misplaced formatter, or one smuggled in
/// without its own module, witness, and datagen markers). So the test is re-founded
/// on that contract rather than deleted.
///
/// Comment-tolerant, and that is load-bearing in BOTH eras: the module doc used to
/// mention the trio as a deferral note, and now names the sibling modules in the
/// shared-helper doc — either way, prose must not trip a scan for public ITEM
/// declarations. The scan matches only `pub fn`/`pub struct`/… , so the shared
/// `pub(crate) fn to_decimal_bounded` the trio reuses correctly does not trip it.
#[test]
fn number_module_source_exposes_only_the_number_surface() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let src = manifest_dir.join("src").join("format").join("number.rs");
    let text =
        std::fs::read_to_string(&src).unwrap_or_else(|e| panic!("read {}: {e}", src.display()));

    // Blank comments (the one lexer) so the module's own prose deferral note
    // ("NO currency / unit / relative-time") does not false-trip.
    let code: String = openapp_test_source::walk::lex(&text)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned();

    // No PUBLIC declaration in `number.rs` may name a SIBLING formatter's concept —
    // those belong in `format::currency` / `format::unit` / `format::relative_time`,
    // each of which owns its own module, CLDR witness, and datagen markers. We scan
    // for `pub fn <name>`, `pub struct <name>`, `pub enum <name>` lines.
    for foreign in [
        "currency",
        "Currency",
        "unit",
        "Unit",
        "relative",
        "Relative",
        "RelativeTime",
    ] {
        for line in code.lines() {
            let t = line.trim_start();
            let is_pub_item = t.starts_with("pub fn ")
                || t.starts_with("pub struct ")
                || t.starts_with("pub enum ")
                || t.starts_with("pub const ")
                || t.starts_with("pub mod ")
                || t.starts_with("pub type ");
            if is_pub_item {
                assert!(
                    !line.contains(foreign),
                    "MODULE BOUNDARY VIOLATION: a public item in `format::number` names \
                     {foreign:?}, which belongs to a sibling formatter module: {line:?}",
                );
            }
        }
    }
    // Positive: the number arm and the public plural reader DO exist in the source.
    assert!(
        code.contains("pub(crate) fn format("),
        "the number `format` arm must exist"
    );
    assert!(
        code.contains("pub fn plural_category("),
        "the `plural_category` fn must exist"
    );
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
