//! CONTRACT — an UNSHIPPED locale falls back to `en` instead of panicking.
//!
//! A `Locale` is a caller-supplied tag (an OS preference, an `Accept-Language`
//! header, a config value), so a request for a locale outside the five shipped
//! (`en`/`fr`/`de`/`ja`/`ar`) is ORDINARY INPUT, not a corrupt blob. It must not
//! abort the process. The shared truncation fallback chain
//! (`src/format/fallback.rs`) therefore terminates at the guaranteed-present `en`
//! ultimate fallback, so every formatter renders such a request in English rather
//! than panicking on `Missing data`.
//!
//! This is the standard i18n "fall back to a base locale, don't crash" contract.
//! Loudness is preserved for the case that IS a fault: if even `en` were absent
//! (a corrupt / mis-filtered blob), the panicking construction path still fires —
//! that is a build-artifact fault, not a caller error, and is guarded by the C5
//! freshness witness.
//!
//! ── WHY THIS IS BAND-AID-IMMUNE ─────────────────────────────────────────────────
//!
//! The fix could be faked two wrong ways; each is foreclosed here:
//!   * "swallow the panic and return an empty string" — REFUTED: every unshipped
//!     row asserts the EXACT `en` rendering, byte-for-byte, not merely "non-empty".
//!   * "fall everything back to en, clobbering shipped locales too" — REFUTED: the
//!     `ja` rows assert the JAPANESE rendering (`2 時間` / `3 日前`), distinct from
//!     the `en` one, proving the fallback fires ONLY when the requested language
//!     has no data — a shipped locale still uses its own.
//!
//! ── AP#18 REVERT-REPLAY ────────────────────────────────────────────────────────
//!
//! Revert the `en` append in `fallback_chain` -> every `th` / `zh` / `hi` row here
//! PANICS (the pre-fix behaviour), so the whole file goes RED. The `ja` rows stay
//! green either way (shipped data, never on the fallback path).

use door::{currency, number, relative_time, unit};
use openapp_geo::Locale;

fn loc(tag: &str) -> Locale {
    tag.parse().expect("tag parses to a canonical Locale")
}

fn usd() -> currency::CurrencyCode {
    currency::CurrencyCode::new("USD").unwrap()
}

/// The three unshipped locales below (`th` Thai, `zh` Chinese, `hi` Hindi) share no
/// language with the shipped five, so NONE of their truncation steps has data — they
/// exercise the `en` ultimate fallback for real (a region variant like `en-GB` would
/// truncate into `en` on its own and never reach the ultimate fallback).
const UNSHIPPED: &[&str] = &["th", "zh", "hi"];

/// `number::format` on an unshipped locale renders in English (and does not panic).
#[test]
fn number_unshipped_locale_falls_back_to_en() {
    let en_out = number::format(1234.5, &loc("en"), number::NumberOptions::defaults());
    assert_eq!(en_out, "1,234.5");
    for tag in UNSHIPPED {
        assert_eq!(
            number::format(1234.5, &loc(tag), number::NumberOptions::defaults()),
            en_out,
            "{tag}: number falls back to the en rendering (must not panic)"
        );
    }
}

/// `currency::format` on an unshipped locale renders in English (and does not panic).
#[test]
fn currency_unshipped_locale_falls_back_to_en() {
    let opts = currency::CurrencyOptions::defaults();
    let en_out = currency::format(1234.5, usd(), &loc("en"), opts);
    assert_eq!(en_out, "$1,234.50");
    for tag in UNSHIPPED {
        assert_eq!(
            currency::format(1234.5, usd(), &loc(tag), opts),
            en_out,
            "{tag}: currency falls back to the en rendering (must not panic)"
        );
    }
}

/// `unit::format` / `try_format` on an unshipped locale resolve via `en`.
///
/// Note the sharpened `try_format` contract: `None` now means "not even `en` knows
/// this unit" — a VALID unit resolves through the fallback (`Some`), while a genuine
/// unknown identifier is still `None` in every locale (the fallback tried `en` too).
#[test]
fn unit_unshipped_locale_falls_back_to_en() {
    let long = unit::UnitOptions::width(unit::UnitWidth::Long);
    for tag in UNSHIPPED {
        assert_eq!(
            unit::format(2.0, "hour", &loc(tag), long),
            "2 hours",
            "{tag}: unit falls back to the en rendering (must not panic)"
        );
        assert_eq!(
            unit::try_format(2.0, "hour", &loc(tag), long),
            Some("2 hours".to_string()),
            "{tag}: a VALID unit resolves via the en fallback — Some, not None"
        );
        assert_eq!(
            unit::try_format(2.0, "notaunit", &loc(tag), long),
            None,
            "{tag}: a genuinely unknown unit is still None (the fallback tried en too)"
        );
    }
}

/// `relative_time::format` on an unshipped locale renders in English (and does not
/// panic).
#[test]
fn relative_time_unshipped_locale_falls_back_to_en() {
    let d = relative_time::RelativeTimeOptions::defaults();
    let day = relative_time::RelativeTimeUnit::Day;
    let en_out = relative_time::format(-3.0, day, &loc("en"), d);
    assert_eq!(en_out, "3 days ago");
    for tag in UNSHIPPED {
        assert_eq!(
            relative_time::format(-3.0, day, &loc(tag), d),
            en_out,
            "{tag}: relative-time falls back to the en rendering (must not panic)"
        );
    }
}

/// The counter-proof: a SHIPPED locale (`ja`) uses ITS OWN data, distinct from `en`.
/// This is what forecloses a "fall everything back to en" band-aid — the fallback
/// must fire ONLY when the requested language has no data.
#[test]
fn shipped_locale_is_not_clobbered_by_the_en_fallback() {
    let ja = loc("ja");
    let long = unit::UnitOptions::width(unit::UnitWidth::Long);
    let d = relative_time::RelativeTimeOptions::defaults();
    let day = relative_time::RelativeTimeUnit::Day;

    // Japanese unit + relative-time strings — genuinely different from en, so a
    // clobbering fallback would visibly break these.
    assert_eq!(
        unit::format(2.0, "hour", &ja, long),
        "2 時間",
        "ja renders the Japanese unit name, NOT the en fallback"
    );
    assert_eq!(
        relative_time::format(-3.0, day, &ja, d),
        "3 日前",
        "ja renders the Japanese relative-time phrase, NOT the en fallback"
    );
    // And they differ from en (belt-and-suspenders against a future en/ja data merge).
    assert_ne!(
        unit::format(2.0, "hour", &ja, long),
        unit::format(2.0, "hour", &loc("en"), long),
        "the ja and en unit renderings must differ (ja data is really used)"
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
