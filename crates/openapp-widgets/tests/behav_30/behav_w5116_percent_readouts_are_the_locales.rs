//! **Percent readouts are the locale's** (card `w5-116`, pair 3: percent).
//!
//! A ProgressBar's and a SplitView's spoken percent is the bundled catalog's
//! `percent-readout` message for the strings language, the number through the
//! one number formatter for the format locale: CLDR places the sign — en, ja,
//! it "42%", de and es "42 %" (NO-BREAK SPACE), fr "42 %" (NARROW NO-BREAK
//! SPACE), ar "٤٢٪؜" (ARABIC PERCENT SIGN + ARABIC LETTER MARK) — and the digits
//! are the locale's. The oracle below is CLDR's percent pattern per language;
//! the value is the widget's own numeric (round(value × 100)).
//!
//! RED before the card: `format!("{}%")` for every locale.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::Locale;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::Widget;

use crate::common;
use common::{on_main, test_box};

fn locale(tag: &str) -> Locale {
    tag.parse()
        .unwrap_or_else(|_| panic!("{tag} is a valid BCP-47 tag"))
}

/// CLDR's percent pattern for the strings language, the digits the format
/// locale's.
fn want(tag: &str, n: i128) -> String {
    let loc = locale(tag);
    let digits = door::number::format_integer(n, &loc, false);
    match loc.language() {
        "de" | "es" => format!("{digits}\u{A0}%"),
        "fr" => format!("{digits}\u{202F}%"),
        "ar" => format!("{digits}\u{66A}\u{61C}"),
        _ => format!("{digits}%"),
    }
}

/// The spoken readout and the percent its numeric value names.
fn readout(w: &dyn Widget) -> (String, i128) {
    let node = w.accessibility().expect("the widget publishes a node");
    let n = node
        .state
        .numeric
        .and_then(|x| x.value)
        .map(|v| (v * 100.0).round() as i128)
        .expect("a numeric value");
    (node.value.unwrap_or_default(), n)
}

const SWEEP: &[&str] = &["en-US", "ja", "de", "fr", "es", "it", "ar-EG"];

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=a ProgressBar's and a SplitView's spoken percent is the catalog's percent-readout for the strings language with the format locale's digits (CLDR's sign placement per language), over the bundled languages and ar-EG
#[test]
fn a_percent_is_spoken_as_the_locale_writes_it() {
    on_main(|| {
        let mut failures = Vec::new();
        for tag in SWEEP {
            let scope = SignalScope::new();
            scope.run(|| {
                let _service = openapp_i18n::install_locale_service(locale(tag));
                let bar = openapp_widgets::progress_bar(Signal::new(0.42_f32).read_only());
                let (spoken, n) = readout(&bar);
                if spoken != want(tag, n) {
                    failures.push(format!(
                        "{tag}: the ProgressBar speaks {spoken:?}, want {:?}",
                        want(tag, n)
                    ));
                }
                let mut split = openapp_widget::build_arena::paint_build(|| {
                    openapp_widgets::Splitter::new_boxed(vec![
                        (test_box(50.0, 50.0)).into_boxed_widget(),
                        (test_box(50.0, 50.0)).into_boxed_widget(),
                    ])
                });
                // Read the percent of an actual fixture-owned allocation.
                let mut geometry = openapp_widgets_testkit::FixtureGeometry::default();
                geometry.prepare(
                    &mut split,
                    openapp_geo::space::Rect::new(0.0, 0.0, 300.0, 100.0),
                );
                let (spoken, n) = readout(&split);
                if spoken != want(tag, n) {
                    failures.push(format!(
                        "{tag}: the SplitView speaks {spoken:?}, want {:?}",
                        want(tag, n)
                    ));
                }
            });
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_i18n::__test_resets(),
                )
                .expect("register locale owner");
                registry
                    .reset_selected(&["openapp_i18n::locale_service::signals"])
                    .expect("reset locale after teardown")
            };
        }
        assert!(
            failures.is_empty(),
            "[w5-116 percent]\n{}",
            failures.join("\n")
        );
    });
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
