//! **Heat 2 / U6-1 stage a — a zoned instant hands over its whole wall clock.**
//!
//! `ZonedDateTime::date_time()` used to return the opaque `CivilDateTime`,
//! whose only accessor was `ymd()`: the zoned path could not pass its time of
//! day to `format::value(&Value::DateTime { .. })`. The door: it returns the
//! one civil family's `DateTime { date, time }`, time included.
//!
//! The arm, at DST boundaries in America/New_York (2026): the spring-forward
//! instant just after the gap and both occurrences of the repeated fall-back
//! hour. Each instant's `date_time()` equals the civil value built directly,
//! and `format::value` over its fields equals the formatting of the same civil
//! fields written out — the zoned path and the direct path are one value.
//!
//! COMPILE-GATED: this module names the family's fields (`dt.date`, `dt.time`)
//! that do not exist before the implementation commit, which registers it.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::Locale;
use openapp_i18n::format::date::{zoned_date_time, CalendarDate, DateStyle, DateTime, Time};
use openapp_i18n::format::{value, Value};

const NEW_YORK: &str = "America/New_York";

/// A wall clock `(year, month, day, hour, minute, second)`.
type Wall = (i32, u8, u8, u8, u8, u8);

/// `(unix seconds, wall clock in New York)`.
const CASES: &[(i64, Wall)] = &[
    // 2026-03-08T07:30:00Z — 03:30 EDT, half an hour after the 02:00 → 03:00 gap.
    (1_772_955_000, (2026, 3, 8, 3, 30, 0)),
    // 2026-11-01T05:30:00Z — the first 01:30 (EDT).
    (1_793_511_000, (2026, 11, 1, 1, 30, 0)),
    // 2026-11-01T06:30:00Z — the second 01:30 (EST).
    (1_793_514_600, (2026, 11, 1, 1, 30, 0)),
];

fn written_out(y: i32, mo: u8, d: u8, h: u8, mi: u8, style: DateStyle) -> Value {
    Value::date_time(
        DateTime {
            date: CalendarDate {
                year: y,
                month: mo,
                day: d,
            },
            time: Time::from_hms(h, mi, 0),
        },
        style,
    )
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=at the 2026 New York DST boundaries ZonedDateTime::date_time() is the civil family's DateTime with the local time of day, and format::value over its fields equals format::value over the same civil fields written out
#[test]
fn a_zoned_instant_hands_over_its_whole_wall_clock() {
    let mut failures = Vec::new();
    for &(unix, (y, mo, d, h, mi, s)) in CASES {
        let zoned = zoned_date_time(unix, NEW_YORK)
            .unwrap_or_else(|e| panic!("{NEW_YORK} is a known zone: {e}"));
        let dt: DateTime = zoned.date_time();
        let want = DateTime::new(CalendarDate::from_ymd(y, mo, d), Time::from_hms(h, mi, s));
        if dt != want {
            failures.push(format!("{unix}: date_time() = {dt:?}, want {want:?}"));
            continue;
        }
        for style in [
            DateStyle::Short,
            DateStyle::Medium,
            DateStyle::Long,
            DateStyle::Full,
        ] {
            let via_zone = value(
                &written_out(
                    dt.date.year,
                    dt.date.month,
                    dt.date.day,
                    dt.time.hour,
                    dt.time.minute,
                    style,
                ),
                &Locale::EN_US,
            );
            let direct = value(&written_out(y, mo, d, h, mi, style), &Locale::EN_US);
            if via_zone != direct {
                failures.push(format!("{unix} {style:?}: the zoned path formats {via_zone:?}, the civil fields {direct:?}"));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "[U6-1 a zoned]\n{}",
        failures.join("\n")
    );
}
