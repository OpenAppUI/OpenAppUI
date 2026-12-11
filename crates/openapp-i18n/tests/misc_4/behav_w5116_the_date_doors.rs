//! **The date widgets' doors** (card `w5-116`): year-month, weekday names, the
//! first weekday and the one total civil-date path, pinned against the values
//! measured over the committed blob (icu 2.2, CLDR 48.2).
//!
//! The week data is keyed by REGION (`und-CH`, not `en-CH`): the truncation
//! fallback the formatters use (en-CH → en) would answer Sunday for a Swiss
//! user, so the first weekday asks the region first.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use door::date::{
    first_weekday, format_civil_date, format_year_month, weekday_names, CalendarDate, DateStyle,
    DateTime, Time, Weekday,
};
use openapp_geo::Locale;

fn locale(tag: &str) -> Locale {
    tag.parse()
        .unwrap_or_else(|_| panic!("{tag} is a valid BCP-47 tag"))
}

// SEAM-TEST-TAXONOMY: cell=C4 × L6; kind=behavioural; mechanism=a month page's title is year and month, not a full date: en "March 2026", de "März 2026", ja "2026年3月", ar-EG "مارس ٢٠٢٦"
#[test]
fn the_year_month_door_names_the_month_and_year() {
    let mut failures = Vec::new();
    for (tag, want) in [
        ("en", "March 2026"),
        ("en-CH", "March 2026"),
        ("de", "März 2026"),
        ("fr", "mars 2026"),
        ("es", "marzo de 2026"),
        ("ja", "2026年3月"),
        ("ar-EG", "مارس ٢٠٢٦"),
    ] {
        let got = format_year_month(2026, 3, &locale(tag));
        if got != want {
            failures.push(format!("{tag}: {got:?}, want {want:?}"));
        }
    }
    assert!(
        failures.is_empty(),
        "[w5-116 year-month]\n{}",
        failures.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=C4 × L6; kind=behavioural; mechanism=the weekday names for column headers come from the locale's data in CLDR's stand-alone short width, indexed Sunday first
#[test]
fn the_weekday_names_come_from_the_locale() {
    let mut failures = Vec::new();
    // The names use CLDR's stand-alone SHORT width, meant for calendar column
    // headers.
    for (tag, want) in [
        ("en", ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"]),
        ("de", ["So.", "Mo.", "Di.", "Mi.", "Do.", "Fr.", "Sa."]),
        ("ja", ["日", "月", "火", "水", "木", "金", "土"]),
        ("fr", ["di", "lu", "ma", "me", "je", "ve", "sa"]),
        (
            "ar",
            ["أحد", "إثنين", "ثلاثاء", "أربعاء", "خميس", "جمعة", "سبت"],
        ),
    ] {
        let got = weekday_names(&locale(tag));
        if got.as_slice() != want.as_slice() {
            failures.push(format!("{tag}: {:?}, want {want:?}", got.as_slice()));
        }
    }
    assert!(
        failures.is_empty(),
        "[w5-116 weekday names]\n{}",
        failures.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=C4 × L6; kind=behavioural; mechanism=the first weekday is asked of the REGION-keyed week data (und-<region>), then the language's entry, then und; a -u-fw extension wins
#[test]
fn the_first_weekday_follows_the_region() {
    let mut failures = Vec::new();
    for (tag, want) in [
        ("en", Weekday::Sunday),
        ("en-US", Weekday::Sunday),
        ("en-CH", Weekday::Monday),
        ("en-GB", Weekday::Monday),
        ("en-001", Weekday::Monday),
        ("de", Weekday::Monday),
        ("de-CH", Weekday::Monday),
        ("ar", Weekday::Saturday),
        ("ar-EG", Weekday::Saturday),
        ("ja", Weekday::Sunday),
        ("de-JP", Weekday::Sunday),
        ("en-US-u-fw-wed", Weekday::Wednesday),
    ] {
        let got = first_weekday(&locale(tag));
        if got != want {
            failures.push(format!("{tag}: {got:?}, want {want:?}"));
        }
    }
    assert!(
        failures.is_empty(),
        "[w5-116 first weekday]\n{}",
        failures.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=C4 × L6; kind=invariant-arm; mechanism=the civil-date path is total: a date the calendar holds formats as format() does; a year beyond its range prints ISO-ordered with the locale's digits, never a panic
#[test]
fn the_civil_date_path_is_total() {
    let mut failures = Vec::new();
    let en = locale("en");
    let dt = DateTime::new(CalendarDate::from_ymd(2026, 3, 4), Time::from_hms(0, 0, 0));
    let want = door::date::format(&dt, &en, DateStyle::Medium);
    let got = format_civil_date(2026, 3, 4, &en, DateStyle::Medium);
    if got != want {
        failures.push(format!("in range: {got:?}, want {want:?}"));
    }
    let outcome = std::panic::catch_unwind(|| {
        format_civil_date(i32::MAX, 12, 31, &locale("en"), DateStyle::Medium)
    });
    match outcome {
        Ok(s) if s == "2147483647-12-31" => {}
        Ok(s) => failures.push(format!(
            "out of range (en): {s:?}, want \"2147483647-12-31\""
        )),
        Err(_) => failures.push("out of range: panicked".to_owned()),
    }
    let ar = format_civil_date(i32::MAX, 1, 2, &locale("ar-EG"), DateStyle::Medium);
    if ar.chars().any(|c| c.is_ascii_digit()) {
        failures.push(format!(
            "out of range (ar-EG): {ar:?} carries Latin digits; want the locale's"
        ));
    }
    assert!(
        failures.is_empty(),
        "[w5-116 total]\n{}",
        failures.join("\n")
    );
}

use door::date::{
    format_date_time, format_time, hour_cycle, time_parts, HourCycle, TimeField, TimePart,
};

// CLDR separates the day period with a NARROW NO-BREAK SPACE (U+202F) in English.
// SEAM-TEST-TAXONOMY: cell=C4 × L6; kind=behavioural; mechanism=a time is written in the locale's hour cycle with its digits and day period; the edge hours 00:xx and 12:xx read 12 AM and 12 PM in a 12-hour locale; -u-hc-h23 forces 24 hours
#[test]
fn a_time_is_written_in_the_locales_cycle() {
    let mut failures = Vec::new();
    for (tag, h, m, s, want) in [
        ("en", 14, 5, None, "2:05\u{202F}PM"),
        ("en", 0, 5, None, "12:05\u{202F}AM"),
        ("en", 12, 5, None, "12:05\u{202F}PM"),
        ("en", 14, 5, Some(9), "2:05:09\u{202F}PM"),
        ("en-US-u-hc-h23", 14, 5, None, "14:05"),
        ("en-GB", 14, 5, None, "14:05"),
        ("de", 14, 5, None, "14:05"),
        ("ja", 14, 5, None, "14:05"),
        ("ar-EG", 14, 5, None, "٢:٠٥ م"),
        ("en", 200, 99, None, "8:39\u{202F}AM"),
    ] {
        let got = format_time(h, m, s, &locale(tag));
        if got != want {
            failures.push(format!("{tag} {h}:{m}:{s:?}: {got:?}, want {want:?}"));
        }
    }
    assert!(
        failures.is_empty(),
        "[w5-116 time]\n{}",
        failures.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=C4 × L6; kind=behavioural; mechanism=the fields of a formatted time come in the locale's order with the locale's text (digits, day-period name); the hour cycle is read from the resolved pattern
#[test]
fn a_times_fields_come_in_the_locales_order() {
    let part = |field, text: &str| TimePart::new(field, text.to_owned());
    let mut failures = Vec::new();
    for (tag, want) in [
        (
            "en",
            vec![
                part(TimeField::Hour, "2"),
                part(TimeField::Minute, "05"),
                part(TimeField::DayPeriod, "PM"),
            ],
        ),
        (
            "ar-EG",
            vec![
                part(TimeField::Hour, "٢"),
                part(TimeField::Minute, "٠٥"),
                part(TimeField::DayPeriod, "م"),
            ],
        ),
        (
            "de",
            vec![part(TimeField::Hour, "14"), part(TimeField::Minute, "05")],
        ),
    ] {
        let got = time_parts(14, 5, None, &locale(tag));
        if got != want {
            failures.push(format!("{tag}: {got:?}, want {want:?}"));
        }
    }
    for (tag, want) in [
        ("en", HourCycle::H12),
        ("en-001", HourCycle::H12),
        ("ar-EG", HourCycle::H12),
        ("en-US-u-hc-h23", HourCycle::H23),
        ("en-CH", HourCycle::H23),
        ("de", HourCycle::H23),
        ("fr", HourCycle::H23),
        ("ja", HourCycle::H23),
    ] {
        let got = hour_cycle(&locale(tag));
        if got != want {
            failures.push(format!("{tag}: hour cycle {got:?}, want {want:?}"));
        }
    }
    assert!(
        failures.is_empty(),
        "[w5-116 time fields]\n{}",
        failures.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=C4 × L6; kind=behavioural; mechanism=a date with a time joins the locale's medium date and its time to the minute; total beyond the calendar's range
#[test]
fn a_date_with_a_time_joins_them_as_the_locale_does() {
    let mut failures = Vec::new();
    for (tag, want) in [
        ("en", "Apr 15, 2026, 9:30\u{202F}AM"),
        ("de", "15.04.2026, 09:30"),
    ] {
        let got = format_date_time(2026, 4, 15, 9, 30, &locale(tag), DateStyle::Medium);
        if got != want {
            failures.push(format!("{tag}: {got:?}, want {want:?}"));
        }
    }
    let far = std::panic::catch_unwind(|| {
        format_date_time(i32::MAX, 12, 31, 23, 59, &locale("en"), DateStyle::Medium)
    });
    match far {
        Ok(s) if s.starts_with("2147483647-12-31") => {}
        Ok(s) => failures.push(format!("beyond the range: {s:?}")),
        Err(_) => failures.push("beyond the range: panicked".to_owned()),
    }
    assert!(
        failures.is_empty(),
        "[w5-116 date and time]\n{}",
        failures.join("\n")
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
