//! CONFORMANCE — `format::unit` renders the EXACT CLDR measurement-unit string,
//! across locales, widths, and plural forms.
//!
//! One of the three witnesses that green the REVERSED DECISIONS.md D2 deferral.
//!
//! ── WHY THESE ASSERTIONS ARE BAND-AID-IMMUNE (AP#15) ────────────────────────────
//!
//! Every row asserts a full, exact, locale-specific byte string. The rows are chosen
//! so that only real CLDR data out of the committed blob can produce them:
//!
//!   * The `de` / `fr` rows carry TRANSLATED unit names ("Stunden", "heures") — a
//!     stub that echoed the English identifier could never produce them.
//!   * The en `1 hour` / `2 hours` pair pins CLDR PLURAL selection, driven by the
//!     same blob as `number::plural_category` (Q5).
//!   * The `Short` / `Narrow` rows pin the CLDR width variants ("2 hr" / "2h"),
//!     which are distinct data, not string surgery on the long form.
//!   * The `fr` decimal row carries the French decimal comma, so the number half is
//!     proven to route through the locale's own decimal data too.
//!
//! ── AP#18 REVERT-REPLAY ────────────────────────────────────────────────────────
//!
//!   1. Revert `src/format/unit.rs` -> this file does not compile.
//!   2. Revert the datagen `FILTER_SPEC` units entry and re-bake the blob -> the code
//!      still compiles, but `UnitsDisplayNamesV1` is gone, so `try_format` returns
//!      `None` for EVERY unit and every exact-string row below fails. (Note it fails
//!      as a wrong VALUE, not a panic — because this module is deliberately total.)
//!
//! DO NOT delete this test. DO NOT `#[ignore]` it. DO NOT relax an exact string to a
//! `contains`.

use door::unit::{self, UnitOptions, UnitWidth};
use openapp_geo::Locale;

fn loc(tag: &str) -> Locale {
    tag.parse().expect("tag parses to a canonical Locale")
}

/// CLDR plural selection + the translated unit name, across three locales.
#[test]
fn unit_long_width_cldr_plural_and_translation_table() {
    let long = UnitOptions::width(UnitWidth::Long);

    // en — the singular/plural split is CLDR's, from the same blob as
    // `number::plural_category` (Q5).
    assert_eq!(unit::format(1.0, "hour", &loc("en"), long), "1 hour");
    assert_eq!(unit::format(2.0, "hour", &loc("en"), long), "2 hours");

    // de — a TRANSLATED name. An echo-the-identifier stub cannot produce "Stunden".
    assert_eq!(unit::format(1.0, "hour", &loc("de"), long), "1 Stunde");
    assert_eq!(unit::format(2.0, "hour", &loc("de"), long), "2 Stunden");

    // fr — likewise, plus the French plural rule (fr folds i in {0,1} to `one`), AND French
    // typography: CLDR separates the number from the unit with a NO-BREAK SPACE (U+00A0), not
    // the plain ASCII space `en`/`de` use. Pinning the exact code point (not a look-alike) is
    // what makes this row unfakeable.
    assert_eq!(
        unit::format(1.0, "hour", &loc("fr"), long),
        "1\u{00A0}heure"
    );
    assert_eq!(
        unit::format(2.0, "hour", &loc("fr"), long),
        "2\u{00A0}heures"
    );
}

/// The three CLDR width variants are DISTINCT data, not string surgery on the long
/// form.
#[test]
fn unit_widths_are_distinct_cldr_data() {
    let en = loc("en");
    assert_eq!(
        unit::format(2.0, "hour", &en, UnitOptions::width(UnitWidth::Long)),
        "2 hours"
    );
    assert_eq!(
        unit::format(2.0, "hour", &en, UnitOptions::width(UnitWidth::Short)),
        "2 hr"
    );
    assert_eq!(
        unit::format(2.0, "hour", &en, UnitOptions::width(UnitWidth::Narrow)),
        "2h"
    );
    // Short is the default width (matching ICU).
    assert_eq!(
        unit::format(2.0, "hour", &en, UnitOptions::defaults()),
        "2 hr",
        "UnitOptions::defaults() is the Short width"
    );
}

/// The number half routes through the LOCALE's decimal data (fr decimal comma), and
/// the fraction bounds are honoured.
#[test]
fn unit_number_half_uses_locale_decimal_data_and_fraction_bounds() {
    let long = UnitOptions::width(UnitWidth::Long);

    // fr renders the decimal mark as a comma (and separates with U+00A0 — see above).
    assert_eq!(
        unit::format(1.5, "hour", &loc("fr"), long),
        "1,5\u{00A0}heure",
        "fr uses the decimal COMMA, and `1.5` is CLDR plural category `one` in fr (i=1)"
    );
    // en uses a dot, and `1.5` is `other` in en (v != 0) -> the plural form.
    assert_eq!(
        unit::format(1.5, "hour", &loc("en"), long),
        "1.5 hours",
        "en uses the decimal DOT, and `1.5` is CLDR plural category `other` in en"
    );

    // Fraction bounds round (half-away-from-zero) and pad, as in `number`.
    assert_eq!(
        unit::format(
            2.675,
            "meter",
            &loc("en"),
            UnitOptions::width(UnitWidth::Long).with_fraction_digits(2, 2)
        ),
        "2.68 meters",
        "the shared f64->Decimal path rounds half-away-from-zero (2.675 -> 2.68), not to-even"
    );
}

/// TOTALITY — the unit identifier is an OPEN, caller-supplied set, so an unknown unit
/// must NOT panic. The checked path reports the miss; the convenience path degrades.
///
/// This is the assertion that pins the open-world contract. Without it, a future edit
/// could route `unit` through the panicking `construct_over_chain` (as `number`/`date`
/// legitimately do) and turn a caller's typo into a process abort.
#[test]
fn unknown_unit_identifier_is_reported_and_degraded_never_panicked() {
    let en = loc("en");
    let long = UnitOptions::width(UnitWidth::Long);

    // The realistic failure mode is a TYPO of a real unit, so that is what this pins: `metre`
    // (British spelling — CLDR's id is `meter`) and `hours` (pluralized — CLDR's id is the
    // singular `hour`). Both are exactly the kind of near-miss a caller actually writes.
    for typo in ["metre", "hours", "definitely-not-a-cldr-unit"] {
        assert_eq!(
            unit::try_format(12.0, typo, &en, long),
            None,
            "try_format reports the unknown unit {typo:?} as None — it does NOT panic and does \
             NOT invent a CLDR string"
        );
    }

    // A real unit still resolves through the SAME path, so the `None`s above are genuine misses
    // rather than a vacuously-broken code path.
    assert_eq!(
        unit::try_format(2.0, "hour", &en, long),
        Some("2 hours".to_string()),
        "try_format resolves a KNOWN unit — proving the None above is a real miss, not a \
         vacuously-broken path"
    );
    // CLDR's unit set is much broader than intuition suggests — `furlong` is a REAL CLDR unit and
    // resolves. This row is here deliberately: it is why the API must NOT curate the unit set down
    // to a hand-picked list (which would make `try_format` lie about what CLDR knows), and why the
    // blob ships the complete `UnitsDisplayNamesV1` marker despite its size.
    assert_eq!(
        unit::try_format(12.0, "furlong", &en, long),
        Some("12 furlongs".to_string()),
        "`furlong` IS a CLDR unit — the shipped data is the COMPLETE CLDR unit set, not a curated \
         subset"
    );

    // The CONVENIENCE path degrades deterministically: locale-formatted number, then the raw
    // identifier verbatim.
    assert_eq!(
        unit::format(1234.0, "definitely-not-a-cldr-unit", &en, long),
        "1,234 definitely-not-a-cldr-unit",
        "format() degrades an unknown unit to `<locale number> <raw identifier>` — deterministic \
         and legible, never a panic"
    );
}

/// The non-finite contract: the checked path reports `None`; the convenience path
/// returns the same debug sentinel `number::format` uses (with no unit appended,
/// since a non-finite measurement has no unit-bearing rendering).
#[test]
fn non_finite_values_are_reported_and_degraded() {
    let en = loc("en");
    let long = UnitOptions::width(UnitWidth::Long);
    assert_eq!(unit::try_format(f64::NAN, "hour", &en, long), None);
    assert_eq!(unit::format(f64::NAN, "hour", &en, long), "NaN");
    assert_eq!(unit::format(f64::INFINITY, "hour", &en, long), "inf");
    assert_eq!(unit::format(f64::NEG_INFINITY, "hour", &en, long), "-inf");
}

/// The shared region-locale truncation fallback (`en-US` -> `en`).
#[test]
fn region_locale_falls_back_to_the_shipped_language_data() {
    assert_eq!(
        unit::format(
            2.0,
            "hour",
            &Locale::EN_US,
            UnitOptions::width(UnitWidth::Long)
        ),
        "2 hours",
        "en-US truncates to the shipped `en` blob data (the shared fallback chain)"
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
