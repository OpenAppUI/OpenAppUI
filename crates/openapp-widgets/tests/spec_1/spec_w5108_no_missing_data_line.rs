//! **A bundled language writes no "Missing data" line** (card `w5-108`).
//!
//! Every language the widget catalog table ships, the default locale (en-US),
//! and a region the language's own data serves (de-FR) format a date, a number
//! and a plural category without icu_provider printing a "Missing data" line:
//! the data is in the blob, and a step of the fallback chain that the SAME
//! language's data will serve (en-US → en, de-FR → de) is a silent request. A
//! miss of the language itself stays loud — the positive control, an unshipped
//! language (`ko`), proves the detector sees the lines.
//!
//! The formatting runs in a child process (this test binary re-executed for the
//! `child_…` test), so the parent reads the child's whole stderr.
//!
//! RED before the card: the blob had no es/it data (their requests missed), and
//! every fallback step printed its miss (en-US, de-FR).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::process::Command;

use door::date::{format as format_date, CalendarDate, DateStyle, DateTime, Time};
use door::number::{format as format_number, plural_category, NumberOptions};
use openapp_geo::Locale;
use openapp_widgets::BUNDLED_WIDGET_CATALOGS;

/// The env var that turns the child test on.
const CHILD: &str = "OPENAPP_W5108_CHILD";
/// Printed by the child once every bundled language has formatted.
const BUNDLED_DONE: &str = "W5108-BUNDLED-DONE";
/// Printed by the child once the unshipped control has formatted.
const CONTROL_DONE: &str = "W5108-CONTROL-DONE";
/// The line icu_provider prints for a failed, non-silent request.
const MISSING: &str = "Missing data";

fn format_all(tag: &str) {
    let locale: Locale = tag
        .parse()
        .unwrap_or_else(|_| panic!("{tag} is a valid BCP-47 tag"));
    let date = DateTime::new(CalendarDate::from_ymd(2026, 3, 4), Time::from_hms(14, 5, 0));
    let _ = format_date(&date, &locale, DateStyle::Short);
    let _ = format_number(1_234_567.891, &locale, NumberOptions::default());
    let _ = plural_category(2.0, &locale);
}

/// The child half: runs only when the parent re-executes this binary for it.
#[test]
fn child_formats_every_bundled_language_then_an_unshipped_one() {
    if !openapp_env::env_flag(CHILD, openapp_env::Default::Off) {
        return;
    }
    // The default locale, every bundled language, and a region its language's
    // data serves.
    format_all("en-US");
    for (tag, _) in BUNDLED_WIDGET_CATALOGS {
        format_all(tag);
    }
    format_all("de-FR");
    eprintln!("{BUNDLED_DONE}");
    // The positive control: a language the blob does not carry.
    format_all("ko");
    eprintln!("{CONTROL_DONE}");
}

// icu_provider prints its "Missing data" line only under `debug_assertions` (its
// `log` shim is `eprintln!` there and a no-op in release). In a release-profile
// run the control would print nothing and the leg would fail on it — or, without
// the control, pass on silence — so the leg exists only where the line can exist.
// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=invariant-arm; mechanism=formatting in every bundled language, the default locale and a same-language region writes no icu "Missing data" line; an unshipped language does (the detector's positive control)
#[cfg(debug_assertions)]
#[test]
fn a_bundled_language_or_the_default_locale_writes_no_missing_data_line() {
    let exe = std::env::current_exe().expect("the test binary");
    let output = Command::new(exe)
        .args([
            "spec_w5108_no_missing_data_line::child_formats_every_bundled_language_then_an_unshipped_one",
            "--exact",
            "--nocapture",
            "--test-threads",
            "1",
        ])
        .env(CHILD, "1")
        .output()
        .expect("re-execute the test binary for the child");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "[w5-108] the child failed: {}\n{stderr}",
        output.status
    );
    let bundled_end = stderr
        .find(BUNDLED_DONE)
        .unwrap_or_else(|| panic!("[w5-108] the child never printed {BUNDLED_DONE}:\n{stderr}"));
    let control_end = stderr
        .find(CONTROL_DONE)
        .unwrap_or_else(|| panic!("[w5-108] the child never printed {CONTROL_DONE}:\n{stderr}"));
    let (bundled, control) = (&stderr[..bundled_end], &stderr[bundled_end..control_end]);
    let mut failures: Vec<String> = bundled
        .lines()
        .filter(|l| l.contains(MISSING))
        .map(str::to_owned)
        .collect();
    failures.sort();
    failures.dedup();
    if !control
        .lines()
        .any(|l| l.contains(MISSING) && l.contains("ko"))
    {
        failures.push(format!(
            "the control `ko` printed no {MISSING:?} line — the detector sees nothing:\n{control}"
        ));
    }
    assert!(
        failures.is_empty(),
        "[w5-108 missing data]\n{}",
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
