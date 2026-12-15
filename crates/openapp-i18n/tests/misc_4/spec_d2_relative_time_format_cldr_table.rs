//! CONFORMANCE — `format::relative_time` renders the EXACT CLDR relative-time string,
//! across locales, directions, styles, and the numeric/idiomatic split.
//!
//! One of the three witnesses that green the REVERSED DECISIONS.md D2 deferral.
//!
//! ── WHY THESE ASSERTIONS ARE BAND-AID-IMMUNE (AP#15) ────────────────────────────
//!
//! Every row asserts a full, exact, locale-specific byte string. The rows are chosen
//! so that only real CLDR data out of the committed blob can produce them:
//!
//!   * The `de` / `fr` rows carry CLDR's own PHRASE STRUCTURE, which is not a
//!     translation of the English one: German circumfixes the past ("vor 3 Tagen")
//!     and French uses a three-word past frame ("il y a 3 jours"). No amount of
//!     string-templating the English form yields these.
//!   * The past/future pair pins the SIGN convention (negative = past) against real
//!     directional data, not a hard-coded "ago" suffix.
//!   * The `Numeric::Auto` rows pin CLDR's IDIOMATIC forms ("yesterday", "next
//!     week", "now") — a distinct data path from the numeric one, and one that falls
//!     BACK to numeric where no idiom exists (the -3 day row proves the fallback).
//!   * The `1 day` / `2 days` split pins CLDR plural selection, from the same blob as
//!     `number::plural_category` (Q5).
//!
//! ── AP#18 REVERT-REPLAY ────────────────────────────────────────────────────────
//!
//!   1. Revert `src/format/relative_time.rs` -> this file does not compile.
//!   2. Revert the datagen `FILTER_SPEC` relativetime entry and re-bake the blob ->
//!      the code still compiles, but the 24 `*RelativeV1` markers are gone and every
//!      row panics with `Missing data`. (This family is deliberately closed-world, so
//!      a data miss IS a panic — unlike `unit`, whose identifier set is open.)
//!
//! DO NOT delete this test. DO NOT `#[ignore]` it. DO NOT relax an exact string to a
//! `contains`.

use door::relative_time::{
    self, Numeric, RelativeTimeOptions, RelativeTimeStyle, RelativeTimeUnit,
};
use openapp_geo::Locale;

fn loc(tag: &str) -> Locale {
    tag.parse().expect("tag parses to a canonical Locale")
}

/// The SIGN carries the direction (negative = past, positive = future), across three
/// locales whose past/future phrase structures are genuinely different.
#[test]
fn relative_time_direction_and_locale_phrase_structure_table() {
    let d = RelativeTimeOptions::defaults(); // Long, Always-numeric
    let day = RelativeTimeUnit::Day;

    // en — suffix past, prefix future.
    assert_eq!(
        relative_time::format(-3.0, day, &loc("en"), d),
        "3 days ago"
    );
    assert_eq!(relative_time::format(3.0, day, &loc("en"), d), "in 3 days");

    // de — CIRCUMFIX past ("vor … Tagen"), and a dative plural. Not a template of en.
    assert_eq!(
        relative_time::format(-3.0, day, &loc("de"), d),
        "vor 3 Tagen"
    );
    assert_eq!(relative_time::format(3.0, day, &loc("de"), d), "in 3 Tagen");

    // fr — three-word past frame ("il y a …"). Not a template of en.
    assert_eq!(
        relative_time::format(-3.0, day, &loc("fr"), d),
        "il y a 3 jours"
    );
    assert_eq!(
        relative_time::format(3.0, day, &loc("fr"), d),
        "dans 3 jours"
    );
}

/// CLDR plural selection, from the same blob as `number::plural_category` (Q5).
#[test]
fn relative_time_selects_the_cldr_plural_form() {
    let d = RelativeTimeOptions::defaults();
    let en = loc("en");
    assert_eq!(
        relative_time::format(-1.0, RelativeTimeUnit::Day, &en, d),
        "1 day ago",
        "the SINGULAR form at 1 (Numeric::Always keeps the number — see the Auto test)"
    );
    assert_eq!(
        relative_time::format(-2.0, RelativeTimeUnit::Day, &en, d),
        "2 days ago"
    );
}

/// `Numeric::Auto` selects CLDR's IDIOMATIC phrase where one exists, and falls BACK
/// to the numeric form where none does. The fallback leg is what proves Auto is a
/// real CLDR data path and not a hard-coded special case for -1.
#[test]
fn numeric_auto_uses_cldr_idioms_and_falls_back_to_numeric() {
    let auto = RelativeTimeOptions::defaults().with_numeric(Numeric::Auto);
    let en = loc("en");

    // Idioms exist for these.
    assert_eq!(
        relative_time::format(-1.0, RelativeTimeUnit::Day, &en, auto),
        "yesterday"
    );
    assert_eq!(
        relative_time::format(1.0, RelativeTimeUnit::Day, &en, auto),
        "tomorrow"
    );
    assert_eq!(
        relative_time::format(1.0, RelativeTimeUnit::Week, &en, auto),
        "next week"
    );
    assert_eq!(
        relative_time::format(0.0, RelativeTimeUnit::Second, &en, auto),
        "now"
    );

    // No idiom for -3 days -> falls back to the numeric form. This is the leg that
    // forecloses a hard-coded "-1 => yesterday" band-aid.
    assert_eq!(
        relative_time::format(-3.0, RelativeTimeUnit::Day, &en, auto),
        "3 days ago",
        "Auto falls back to the numeric form where CLDR has no idiom"
    );

    // The DEFAULT (Numeric::Always) does NOT idiomize — it always spells the number.
    assert_eq!(
        relative_time::format(
            -1.0,
            RelativeTimeUnit::Day,
            &en,
            RelativeTimeOptions::defaults()
        ),
        "1 day ago",
        "Numeric::Always (the default) keeps the number — it never says `yesterday`"
    );

    // And the idiom is LOCALE data, not an English constant.
    assert_eq!(
        relative_time::format(-1.0, RelativeTimeUnit::Day, &loc("de"), auto),
        "gestern",
        "de's idiom for -1 day is `gestern` — proving Auto reads locale data"
    );
}

/// The three CLDR width/style variants are DISTINCT data.
#[test]
fn relative_time_styles_are_distinct_cldr_data() {
    let en = loc("en");
    let day = RelativeTimeUnit::Day;
    assert_eq!(
        relative_time::format(
            -3.0,
            day,
            &en,
            RelativeTimeOptions::style(RelativeTimeStyle::Long)
        ),
        "3 days ago"
    );
    assert_eq!(
        relative_time::format(
            -3.0,
            day,
            &en,
            RelativeTimeOptions::style(RelativeTimeStyle::Narrow)
        ),
        "3d ago",
        "the Narrow style is its own CLDR marker, not a truncation of the Long form"
    );
}

/// Every one of the 24 (style x unit) constructor arms is REACHABLE and produces a
/// non-empty CLDR string. ICU splits relative-time data across 24 separate markers
/// with 24 separate constructors, and the dispatch table in `relative_time.rs` is
/// hand-written — so a typo in one arm (wiring `Quarter` to the `Month` constructor,
/// say) would otherwise go unnoticed. This sweep also proves all 24 markers actually
/// landed in the re-baked blob.
///
/// `RelativeTimeUnit` is `#[non_exhaustive]` (P1), so the sweep pairs each unit
/// with its stem in a table; the exhaustive-match totality witness lives in the
/// crate's own unit tests (`format::relative_time::unit_totality`).
#[test]
fn all_24_style_by_unit_arms_are_wired_and_have_blob_data() {
    use RelativeTimeStyle as S;
    use RelativeTimeUnit as U;
    let en = loc("en");
    let units = [
        (U::Second, "s"),
        (U::Minute, "m"),
        (U::Hour, "h"),
        (U::Day, "d"),
        (U::Week, "w"),
        (U::Month, "mo"),
        (U::Quarter, "q"),
        (U::Year, "y"),
    ];
    for style in [S::Long, S::Short, S::Narrow] {
        for (unit, stem) in units {
            let s = relative_time::format(-2.0, unit, &en, RelativeTimeOptions::style(style));
            assert!(
                !s.is_empty(),
                "({style:?}, {unit:?}) must resolve a CLDR string from the blob"
            );
            // Each arm must carry its OWN unit's name — this is what catches a
            // mis-wired constructor (e.g. Quarter dispatching to the Month marker).
            assert!(
                s.contains(stem),
                "({style:?}, {unit:?}) rendered {s:?}, which does not mention the unit \
                 (expected it to contain {stem:?}) — a mis-wired constructor arm?"
            );
        }
    }
}

/// The non-finite sentinel matches `number::format`'s documented contract.
#[test]
fn non_finite_values_fall_back_to_the_debug_sentinel() {
    let en = loc("en");
    let d = RelativeTimeOptions::defaults();
    let day = RelativeTimeUnit::Day;
    assert_eq!(relative_time::format(f64::NAN, day, &en, d), "NaN");
    assert_eq!(relative_time::format(f64::INFINITY, day, &en, d), "inf");
    assert_eq!(
        relative_time::format(f64::NEG_INFINITY, day, &en, d),
        "-inf"
    );
}

/// The shared region-locale truncation fallback (`en-US` -> `en`).
#[test]
fn region_locale_falls_back_to_the_shipped_language_data() {
    assert_eq!(
        relative_time::format(
            -3.0,
            RelativeTimeUnit::Day,
            &Locale::EN_US,
            RelativeTimeOptions::defaults()
        ),
        "3 days ago",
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
