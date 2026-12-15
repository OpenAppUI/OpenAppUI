//! COVERAGE / EDGE — `openapp-i18n :: format::date`, closing the named 88%
//! gaps through the PUBLIC surface. Strong behavioral asserts (exact offsets /
//! exact `is_err()` outcomes / exact Display prefix / exact wall fields), never
//! "it ran".
//!
//! Drives the reachable lines/branches the existing seams do not:
//!   • The civil family's normalization (heat 2 / U6-1; was the refusing
//!     `from_ymd_hms` Err path): month 13 / day 32 carry forward, hour 24 /
//!     minute 60 / second 60 wrap, 2025-02-29 carries into March, + DateError
//!     Display (now the unknown-zone error; its `msg` is private, so the
//!     Display PREFIX only).
//!   • Phoenix daylight=None `_ => standard` fall-through both seasons (date.rs:435-436).
//!   • offset_seconds literal -28800 / -25200 (LA) + -25200 (Phoenix) (date.rs:230-232).
//!   • en-US → en fallback reaches shipped en data, not the CLDR root (date.rs:269-291).
//!   • Full-vs-non-Full routing carries / omits the weekday (date.rs:382-391).
//!   • formatter thread-local cache-hit branch (same (tag,style) twice; date.rs:298-300).
//!
//! This file does NOT touch the signals runtime → no `on_main()`.
//!
use door::date::{
    format, format_timestamp, zoned_date_time, CalendarDate, DateStyle, DateTime, Time,
};
use openapp_geo::Locale;

fn loc(tag: &str) -> Locale {
    tag.parse()
        .unwrap_or_else(|e| panic!("locale {tag:?} parses: {e:?}"))
}

const HOUR: i64 = 3_600;
const fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}
const fn unix_utc(y: i64, mo: i64, d: i64, h: i64, mi: i64, s: i64) -> i64 {
    days_from_civil(y, mo, d) * 86_400 + h * HOUR + mi * 60 + s
}

const LA: &str = "America/Los_Angeles";
const PHX: &str = "America/Phoenix";

// ── The civil family normalizes (heat 2 / U6-1) ─────────────────────────────
//
// The civil family has ONE normalizing constructor per value: an out-of-range
// field carries into its neighbour (dates) or wraps in its cycle (times).
// `DateError` is the unknown-zone error of `zoned_date_time`.

/// An out-of-range month or day carries into the next month / year.
#[test]
fn cov_month_13_and_day_32_carry_forward() {
    assert_eq!(
        CalendarDate::from_ymd(2026, 13, 1),
        CalendarDate {
            year: 2027,
            month: 1,
            day: 1
        },
        "month 13 is the next January"
    );
    assert_eq!(
        CalendarDate::from_ymd(2026, 1, 32),
        CalendarDate {
            year: 2026,
            month: 2,
            day: 1
        },
        "January 32 is February 1"
    );
}

/// `DateError` is the unknown-zone error: Display carries the documented
/// prefix, Debug names the type.
#[test]
fn cov_dateerror_is_the_unknown_zone_error() {
    let err = zoned_date_time(0, "Not/AZone").expect_err("no such zone");
    let shown = err.to_string();
    assert!(
        shown.starts_with("openapp-i18n date error: "),
        "DateError Display carries the documented prefix: {shown:?}",
    );
    assert!(
        format!("{err:?}").contains("DateError"),
        "DateError Debug names the type"
    );
}

/// An out-of-range time field wraps in its cycle; the boundary values stay.
#[test]
fn cov_hour_24_and_minute_60_wrap() {
    let hms = |t: Time| (t.hour, t.minute, t.second);
    assert_eq!(
        hms(Time::from_hms(24, 0, 0)),
        (0, 0, 0),
        "hour 24 wraps to 0"
    );
    assert_eq!(
        hms(Time::from_hms(0, 60, 0)),
        (0, 0, 0),
        "minute 60 wraps to 0"
    );
    assert_eq!(
        hms(Time::from_hms(23, 59, 59)),
        (23, 59, 59),
        "23:59:59 is itself"
    );
}

/// Second 60 wraps like every field: the civil family counts no leap seconds
/// (the POSIX / TZDB convention its arithmetic follows).
#[test]
fn cov_second_60_wraps_like_every_field() {
    assert_eq!(Time::from_hms(0, 0, 59).second, 59, "second 59 is itself");
    assert_eq!(Time::from_hms(0, 0, 60).second, 0, "second 60 wraps to 0");
    assert_eq!(Time::from_hms(0, 0, 61).second, 1, "second 61 wraps to 1");
}

/// C19: the leap-day boundary — 2024-02-29 and 2000-02-29 are real leap days;
/// 2025-02-29 and 1900-02-29 (a non-leap year, a non-leap century) carry into
/// March 1.
#[test]
fn cov_leap_day_2024_stays_2025_carries() {
    assert_eq!(
        CalendarDate::from_ymd(2024, 2, 29),
        CalendarDate {
            year: 2024,
            month: 2,
            day: 29
        },
        "2024-02-29 is a leap day"
    );
    assert_eq!(
        CalendarDate::from_ymd(2025, 2, 29),
        CalendarDate {
            year: 2025,
            month: 3,
            day: 1
        },
        "2025 is not a leap year"
    );
    assert_eq!(
        CalendarDate::from_ymd(1900, 2, 29),
        CalendarDate {
            year: 1900,
            month: 3,
            day: 1
        },
        "1900 is a non-leap century"
    );
    assert_eq!(
        CalendarDate::from_ymd(2000, 2, 29),
        CalendarDate {
            year: 2000,
            month: 2,
            day: 29
        },
        "2000 is a leap century"
    );
}

// ── Phoenix no-DST (daylight = None, _ => standard fall-through) ───────────────

/// C15: `candidate_offsets` for America/Phoenix returns `daylight = None`, so
/// `offset_at_instant` takes the `_ => standard` arm at EVERY instant
/// (date.rs:431-436, :462). offset_seconds is -25200 (MST -07:00) in both summer
/// and winter, AND `us_dst_in_effect` is never consulted (the same constant even
/// across what WOULD be the LA spring/fall transition instants).
#[test]
fn cov_phoenix_daylight_none_standard_always() {
    let instants = [
        unix_utc(2026, 1, 15, 12, 0, 0), // deep winter
        unix_utc(2026, 7, 15, 12, 0, 0), // deep summer
        unix_utc(2026, 3, 8, 10, 0, 0),  // the LA spring-forward instant
        unix_utc(2026, 11, 1, 9, 0, 0),  // the LA fall-back instant
    ];
    for &i in &instants {
        assert_eq!(
            zoned_date_time(i, PHX)
                .expect("a known zone")
                .offset_seconds(),
            -25_200,
            "Phoenix offset is MST -07:00 = -25200 at every instant (daylight=None): {i}",
        );
    }
}

// ── offset_seconds accessor literals (independent of the LA DST rule) ─────────

/// C11: `offset_seconds()` returns the exact whole-second offset — -28800 (PST)
/// for an LA winter instant, -25200 (PDT) for an LA summer instant, -25200 (MST)
/// for Phoenix (date.rs:230-232). Pins the literal values + the sign (negative
/// west of UTC).
#[test]
fn cov_offset_seconds_literal_values() {
    assert_eq!(
        zoned_date_time(unix_utc(2026, 1, 15, 0, 0, 0), LA)
            .expect("a known zone")
            .offset_seconds(),
        -28_800,
        "LA winter = PST -28800s",
    );
    assert_eq!(
        zoned_date_time(unix_utc(2026, 7, 15, 0, 0, 0), LA)
            .expect("a known zone")
            .offset_seconds(),
        -25_200,
        "LA summer = PDT -25200s",
    );
    assert_eq!(
        zoned_date_time(unix_utc(2026, 7, 15, 0, 0, 0), PHX)
            .expect("a known zone")
            .offset_seconds(),
        -25_200,
        "Phoenix = MST -25200s (no-DST accessor path)",
    );
    // All west-of-UTC → negative.
    assert!(
        zoned_date_time(0, LA)
            .expect("a known zone")
            .offset_seconds()
            < 0,
        "LA is west of UTC"
    );
}

// ── en-US → en fallback reaches shipped en data (not root) ────────────────────

/// C6: `format(en-US)` walks the truncation chain to the shipped `en` data and
/// is byte-identical to `format(en)` (date.rs:269-291, :350-371). Distinct from
/// conf_s17 (which checks all four styles): here we additionally confirm it is
/// NOT the CLDR root/`und` form by checking the en-specific Long string.
#[test]
fn cov_en_us_fallback_reaches_en_not_root() {
    let dt = DateTime::new(CalendarDate::from_ymd(2026, 4, 27), Time::from_hms(0, 0, 0));
    let en = format(&dt, &loc("en"), DateStyle::Medium);
    let en_us = format(&dt, &loc("en-US"), DateStyle::Medium);
    assert_eq!(en_us, en, "en-US Medium falls back to en byte-for-byte");
    assert_eq!(
        en_us, "Apr 27, 2026",
        "the reached data is the shipped en CLDR (not root)"
    );
}

// ── Full-vs-non-Full routing (weekday present iff Full) ───────────────────────

/// C4: `format()` routes `Full` to the YMDE (weekday-bearing) formatter and all
/// other styles to YMD (date.rs:382-391). The non-Full path can never reach the
/// `unreachable!()` YMD arm for Full (date.rs:306-308). Consequence: only Full
/// carries the weekday; sending Short/Medium/Long never panics and omits it.
#[test]
fn cov_full_routing_weekday_present_iff_full() {
    let dt = DateTime::new(CalendarDate::from_ymd(2026, 4, 27), Time::from_hms(0, 0, 0));
    // Full carries the weekday.
    assert!(format(&dt, &loc("en"), DateStyle::Full).starts_with("Monday"));
    // Non-Full styles do not panic and do not carry a weekday.
    for style in [DateStyle::Short, DateStyle::Medium, DateStyle::Long] {
        let s = format(&dt, &loc("en"), style);
        assert!(!s.contains("Monday"), "{style:?} omits the weekday: {s:?}");
    }
}

// ── formatter thread-local cache-hit branch ───────────────────────────────────

/// C23: building the same (tag, style) formatter twice on one thread takes the
/// cached `Rc` branch on the second call (date.rs:298-300 YMD, :328-330 YMDE).
/// Behavioral consequence: the cached formatter produces the IDENTICAL string —
/// covering the cache-hit `return Rc::clone(f)` arm for both the YMD and YMDE
/// caches (two calls each, same thread = same thread_local).
#[test]
fn cov_formatter_cache_hit_same_key_twice() {
    let dt = DateTime::new(CalendarDate::from_ymd(2026, 4, 27), Time::from_hms(0, 0, 0));
    // YMD cache (Short): first call populates, second hits the cache.
    let a = format(&dt, &loc("en"), DateStyle::Short);
    let b = format(&dt, &loc("en"), DateStyle::Short);
    assert_eq!(a, b, "cached YMD formatter yields the identical string");
    assert_eq!(a, "4/27/26");
    // YMDE cache (Full): same.
    let c = format(&dt, &loc("ja"), DateStyle::Full);
    let d = format(&dt, &loc("ja"), DateStyle::Full);
    assert_eq!(c, d, "cached YMDE formatter yields the identical string");
    assert_eq!(c, "2026年4月27日月曜日");
}

// ── negative (pre-1970) instant wall fields + round-trip ──────────────────────

/// C20: `unix_to_civil` uses `div_euclid` / `rem_euclid` so a pre-epoch instant
/// floors correctly and the wall fields stay non-negative (date.rs:543-545).
/// Drives a negative instant through `zoned_date_time` over a fixed-standard
/// no-DST zone (Phoenix) and asserts the exact pre-1970 round-trip.
#[test]
fn cov_negative_instant_roundtrips_exactly() {
    // 1969-12-31 23:59:59 UTC = -1. Through Phoenix (-07:00, no DST).
    for &instant in &[
        -1_i64,
        -86_400,
        -1_000_000_000,
        unix_utc(1900, 1, 1, 0, 0, 0),
    ] {
        let z = zoned_date_time(instant, PHX).expect("a known zone");
        assert_eq!(
            z.to_unix_seconds(),
            instant,
            "pre-epoch instant {instant} round-trips exactly (div_euclid floor)",
        );
    }
}

// ── #9: the timestamp path is TOTAL (out-of-era year clamps, never panics) ────

/// #9: `unix_to_civil` clamps the derived year to the ISO era window
/// `[-9999, 9999]` BEFORE `Date::try_new_iso`, so an out-of-era instant
/// SATURATES rather than panics. `zoned_date_time(253_416_643_200, LA)` derives
/// a year of 10000 (one past the cap) and `format_timestamp(i64::MAX/2, …)`
/// derives year ~108_000_000 — both must RETURN (no panic). Pins the totality
/// fix (before it, both panicked on the `RangeError` at `try_new_iso`).
#[test]
fn cov_out_of_era_timestamp_is_total_no_panic() {
    // Far future: 253_416_643_200s ≈ year 10000 (just past the +9999 cap).
    let z = zoned_date_time(253_416_643_200, LA).expect("a known zone");
    // It returns a value; the offset accessor works (the wall clock was built).
    let _ = z.offset_seconds();
    // format_timestamp over the same far-future instant returns a string.
    let s =
        format_timestamp(253_416_643_200, LA, &loc("en"), DateStyle::Short).expect("a known zone");
    assert!(
        !s.is_empty(),
        "far-future format_timestamp returns a non-empty string: {s:?}"
    );

    // The extreme bounds of the timestamp domain saturate, never panic.
    let s_max =
        format_timestamp(i64::MAX / 2, LA, &loc("en"), DateStyle::Short).expect("a known zone");
    assert!(
        !s_max.is_empty(),
        "i64::MAX/2 format_timestamp returns (no panic): {s_max:?}"
    );
    let s_min =
        format_timestamp(i64::MIN / 2, LA, &loc("en"), DateStyle::Short).expect("a known zone");
    assert!(
        !s_min.is_empty(),
        "i64::MIN/2 format_timestamp returns (no panic): {s_min:?}"
    );

    // The clamp saturates at the boundary year: the far-future short date carries
    // the clamped year 9999 (proving it saturated, not wrapped/overflowed).
    let full =
        format_timestamp(253_416_643_200, LA, &loc("en"), DateStyle::Long).expect("a known zone");
    assert!(
        full.contains("9999"),
        "the clamped far-future year saturates to 9999: {full:?}",
    );

    // REGRESSION (council #9): a leap-year Feb-29 instant PAST the +9999 cap.
    // Year 10000 is divisible by 400 → a leap year, so this instant derives
    // (10000, 02, 29). Clamping the year ALONE → 9999-02-29 (9999 is NOT leap) →
    // `try_new_iso` RangeError → panic. Whole-date saturation keeps it total.
    let s_leap =
        format_timestamp(253_407_398_400, LA, &loc("en"), DateStyle::Short).expect("a known zone");
    assert!(
        !s_leap.is_empty(),
        "leap-year Feb-29 past +9999 saturates without panic: {s_leap:?}",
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
