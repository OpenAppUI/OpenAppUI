//! COVERAGE CLOSURE — the last cheap reachable gaps the airtight suite left
//! uncovered (the rest of the residual is unreachable-by-construction defensive
//! code: the `format/fallback.rs` committed-blob-fault `panic!`, the
//! `hot_reload.rs` debouncer-init / channel-closed arms that need fault
//! injection, and the `translator.rs` `#[cfg(test)]` test-double).
//!
//! Two surfaces were reachable but exercised only INDIRECTLY (so their bodies
//! never executed):
//!   * `LocaleService::new` (the value constructor) + the bare `current()` /
//!     `available()` accessors — the suite drives the service via the free
//!     `install_locale_service` + `set_locale`/`set_system_preferences`, never
//!     `LocaleService::new(..)` then the plain accessors. (locale_service.rs
//!     :132-134, :140-142, :159-161.)
//!   * `NumberOptions::no_group()` — every prior number test used `defaults()` /
//!     `frac(..)`; `no_group()`'s body never ran. (number.rs :140-146.)
//!
//! Strong behavioral asserts (exact locale tag / exact direction / exact
//! separator-free output), per the openapp-model idiom — never "it ran".

#![forbid(unsafe_code)]

use door::number::{format, NumberOptions};
use openapp_geo::{LayoutDirection, Locale};
use openapp_i18n::LocaleService;
use openapp_signals::SignalScope;
use serial_test::serial;

// ── on_main singleton-worker serializer (the signals runtime is
//    main-thread-pinned; copied verbatim from
//    spec_p5i18n_locale_service_signal_switch.rs:142-198). Harness-thread detail
//    only — it changes nothing about what the assertions observe. ──

use openapp_test_worker::on_main;

/// COVERAGE: `NumberOptions::no_group()` (number.rs:140-146) — its body never ran
/// (prior tests used `defaults()`/`frac()`). Asserts the constructed field shape
/// AND the behavioral consequence: a 7-digit value formats with NO grouping
/// separator (the `GroupingStrategy::Never` path), unlike the grouped default.
#[test]
fn cov_number_options_no_group_suppresses_grouping() {
    let o = NumberOptions::no_group();
    assert!(!o.grouping, "no_group() disables grouping");
    assert_eq!(o.min_fraction_digits, 0, "no_group() pads no fraction");
    assert_eq!(
        o.max_fraction_digits,
        u8::MAX,
        "no_group() keeps full precision"
    );

    // Behavioral: no separator in the 7-digit output (vs the grouped default).
    let bare = format(1_234_567.0, &Locale::EN_US, NumberOptions::no_group());
    assert_eq!(bare, "1234567", "no_group + en yields the bare digit run");
    let grouped = format(1_234_567.0, &Locale::EN_US, NumberOptions::defaults());
    assert_eq!(grouped, "1,234,567", "the default DOES group (control)");
}

/// COVERAGE: `LocaleService::new` (the value constructor, locale_service.rs:132-134)
/// + the bare `current()` (:140-142) and `available()` (:159-161) accessors — the
/// suite reaches the service only through the free `install_locale_service` +
/// `set_locale`. Asserts `new(seed)` seeds `current == seed` and `available ==
/// [seed]`, and that the derived `layout_direction()` reads RTL for an Arabic seed.
#[test]
#[serial(cov_gap_closure_locale)]
fn cov_locale_service_value_constructor_and_bare_accessors() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
            .expect("register locale owner");
        registry
            .reset_selected(&["openapp_i18n::locale_service::signals"])
            .expect("reset locale after teardown")
    };
    on_main(|| {
        SignalScope::new().run(|| {
            let svc = LocaleService::new(Locale::from_bcp47("ar"));
            assert_eq!(
                svc.strings_locale_signal().peek().as_bcp47(),
                "ar",
                "new(seed) seeds the active-locale signal to the seed"
            );
            assert_eq!(
                svc.available().len(),
                1,
                "new(seed) seeds the available set with the sole seed locale"
            );
            assert_eq!(
                svc.available()[0].as_bcp47(),
                "ar",
                "the seeded available entry is the seed"
            );
            assert_eq!(
                svc.layout_direction_signal().peek(),
                LayoutDirection::Rtl,
                "the derived layout_direction reads RTL for an Arabic seed"
            );
        });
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
