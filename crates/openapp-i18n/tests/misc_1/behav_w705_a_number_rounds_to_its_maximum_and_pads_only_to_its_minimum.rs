//! **A number rounds to its maximum and pads only to its minimum** (card
//! `w7-05`, finding F1 — a defect in w5-88's number door).
//!
//! `NumberOptions { min_fraction_digits, max_fraction_digits }` is ECMA-402 /
//! CLDR's `minimumFractionDigits` / `maximumFractionDigits`: the value rounds to
//! at most `max` fraction digits, then trailing zeros are dropped down to `min`
//! (and padded up to `min`). `frac(0, 2)` prints 0.5 as "0.5", 9.99 at max 1 as
//! "10". The door printed "0.50" / "10.0": the rounding padded the decimal to
//! the rounding position and nothing trimmed it back to the minimum — a slider
//! moved onto the door would have turned today's "0.5" into "0,50".
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use door::number::{format, NumberOptions};
use openapp_geo::Locale;

fn loc(tag: &str) -> Locale {
    tag.parse().expect("canonical locale tag parses")
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=finding; mechanism=number::format honours min_fraction_digits as the floor of trailing zeros after rounding to max_fraction_digits (ECMA-402 / CLDR): frac(0,2) prints 0.5 as "0.5" (de "0,5", ar-EG "٠٫٥"), 1.0 as "1", 9.99 at max 1 as "10"; a minimum still pads (0.5 @ frac(2,2) → "0.50", 0.5 @ frac(1,3) → "0.5"); RED on cc7857f9c — the rounding padded to max ("0.50", "1.00", "10.0")
#[test]
fn a_number_rounds_to_its_maximum_and_pads_only_to_its_minimum() {
    let cases: &[(&str, f64, u8, u8, &str)] = &[
        ("en-US", 0.5, 0, 2, "0.5"),
        ("en-US", 1.0, 0, 2, "1"),
        ("en-US", 1.25, 0, 2, "1.25"),
        ("en-US", 1.2, 0, 2, "1.2"),
        ("en-US", 2.675, 0, 2, "2.68"),
        ("en-US", 9.99, 0, 1, "10"),
        ("en-US", 1234.5, 0, 2, "1,234.5"),
        ("en-US", 0.5, 2, 2, "0.50"),
        ("en-US", 0.5, 1, 3, "0.5"),
        ("en-US", 1.0, 1, 3, "1.0"),
        ("de", 0.5, 0, 2, "0,5"),
        ("de", 1234.5, 0, 2, "1.234,5"),
        ("ar-EG", 0.5, 0, 2, "\u{660}\u{66b}\u{665}"),
    ];
    let mut wrong = Vec::new();
    for &(tag, value, min, max, want) in cases {
        let got = format(value, &loc(tag), NumberOptions::frac(min, max));
        if got != want {
            wrong.push(format!(
                "{tag}: {value} @ frac({min}, {max}) printed {got:?}, want {want:?}"
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "[w7-05 F1] {} case(s):\n{}",
        wrong.len(),
        wrong.join("\n")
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
