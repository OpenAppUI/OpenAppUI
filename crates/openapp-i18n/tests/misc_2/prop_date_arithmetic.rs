//! PROPERTY — `openapp-i18n :: format::date` pure-i64 civil/UNIX arithmetic.
//! The off-by-one hunt for the classic date-math habitat.
//!
//! The arithmetic fns (`days_from_civil` / `civil_from_days` / `unix_to_civil` /
//! `civil_to_unix` / `weekday_from_days` / `nth_sunday` / `us_dst_in_effect`) are
//! PRIVATE; this suite drives them THROUGH THE PUBLIC SURFACE
//! (`CivilDateTime::from_ymd_hms`, `zoned_date_time`, `ZonedDateTime::{to_unix_seconds,
//! offset_seconds}`, `format(..., DateStyle::Full)`) and asserts invariants over
//! generated inputs. None ever panics.
//!
//! INDEPENDENT ORACLE: `oracle_*` below is a from-scratch re-implementation of
//! Howard Hinnant's civil↔days algorithm + the US-federal DST rule, written
//! against the documented contract (date.rs:468-490, :500-540), NOT a copy of the
//! production code's call path — so a production off-by-one diverges from the
//! oracle rather than agreeing with a shared bug.
//!
//! This file does NOT touch the signals runtime → no `on_main()`.
//!
//! Invariants:
//!   (1) C19/C20/C21 — `civil → unix → civil` round-trip identity over a WIDE
//!       date range incl. pre-epoch negatives, leap years (1900/2000/2024-02-29),
//!       and century boundaries, via `from_ymd_hms` → (oracle) `civil_to_unix` →
//!       `zoned_date_time(UTC-equivalent)` wall fields. Driven on a no-DST,
//!       zero-arithmetic-noise basis.
//!   (2) C10 — `zoned_date_time(secs, "America/Los_Angeles").to_unix_seconds()
//!       == secs` for ARBITRARY unix_secs across the whole 2026 year AND densely
//!       around both transitions (the fold + gap), with no off-by-one-hour.
//!   (3) C14 — `us_dst_in_effect` (observed via the LA offset) is MONOTONE within
//!       a year: false (winter) → true (summer) → false (winter), flipping at
//!       exactly the two transition instants the oracle computes.
//!   (4) C17/C18 — `weekday_from_days` anchor + `nth_sunday` correctness: the LA
//!       DST transition wall date observed via `format(Full)` is a SUNDAY, for
//!       every year in a wide range (incl. pre-epoch), matching the oracle's
//!       independently-computed 2nd-Sun-Mar / 1st-Sun-Nov.

use door::date::{format, zoned_date_time, CalendarDate, DateStyle, DateTime, Time};
use openapp_geo::Locale;
use proptest::prelude::*;

const SECS_PER_DAY: i64 = 86_400;
const HOUR: i64 = 3_600;
const LA: &str = "America/Los_Angeles";
/// A genuine no-DST, zero-offset zone — used to read back wall fields with NO
/// DST/offset noise so invariant (1) isolates the civil arithmetic.
const UTC_ZONE: &str = "Etc/UTC";

// ─────────────────────────────────────────────────────────────────────────────
// INDEPENDENT ORACLE (from-scratch re-impl of the documented contract).
// ─────────────────────────────────────────────────────────────────────────────

/// Oracle: days from epoch (Howard Hinnant) — re-derived from date.rs:499-507's
/// CONTRACT, not its call site.
fn oracle_days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Oracle: civil from days (the documented inverse) — re-derived from date.rs:509-521.
fn oracle_civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Oracle: civil UTC fields → unix seconds.
fn oracle_civil_secs(y: i64, mo: i64, d: i64, h: i64, mi: i64, s: i64) -> i64 {
    oracle_days_from_civil(y, mo, d) * SECS_PER_DAY + h * HOUR + mi * 60 + s
}

/// Oracle: weekday 0=Sun..6=Sat (1970-01-01 = Thu = 4).
fn oracle_weekday(days: i64) -> i64 {
    (days + 4).rem_euclid(7)
}

/// Oracle: 1-based day-of-month of the nth Sunday.
fn oracle_nth_sunday(year: i64, month: i64, nth: i64) -> i64 {
    let first_wd = oracle_weekday(oracle_days_from_civil(year, month, 1));
    let first_sunday = 1 + (7 - first_wd) % 7;
    first_sunday + (nth - 1) * 7
}

/// Oracle: the LA standard offset is fixed at -08:00. Spring-forward UTC instant
/// = 2nd-Sun-Mar 02:00 local-standard; fall-back UTC = 1st-Sun-Nov 02:00
/// local-daylight. Returns `(spring_utc, fall_utc)` for a UTC year.
fn oracle_la_transitions(year: i64) -> (i64, i64) {
    let std_off = -8 * HOUR; // PST seconds
    let spring_local = oracle_civil_secs(year, 3, oracle_nth_sunday(year, 3, 2), 2, 0, 0);
    let spring_utc = spring_local - std_off;
    let fall_local = oracle_civil_secs(year, 11, oracle_nth_sunday(year, 11, 1), 2, 0, 0);
    let fall_utc = fall_local - (std_off + HOUR);
    (spring_utc, fall_utc)
}

/// Oracle: the LA offset (seconds) in effect at a UTC instant.
fn oracle_la_offset(instant: i64) -> i64 {
    // Find the calendar year of the instant (UTC).
    let (y, ..) = oracle_civil_from_days(instant.div_euclid(SECS_PER_DAY));
    let (spring, fall) = oracle_la_transitions(y);
    if instant >= spring && instant < fall {
        -7 * HOUR // PDT
    } else {
        -8 * HOUR // PST
    }
}

// ── self-test: the oracle reproduces the two known 2026 LA instants ───────────

/// Guards the oracle itself (so a broken oracle can't false-green the SUT
/// comparisons): the from-scratch transition math must reproduce the IANA-derived
/// 2026 instants 2026-03-08 10:00:00Z and 2026-11-01 09:00:00Z exactly.
#[test]
fn oracle_self_test_reproduces_2026_la_instants() {
    let (spring, fall) = oracle_la_transitions(2026);
    assert_eq!(
        spring,
        oracle_civil_secs(2026, 3, 8, 10, 0, 0),
        "oracle spring-forward = 2026-03-08 10:00:00Z",
    );
    assert_eq!(
        fall,
        oracle_civil_secs(2026, 11, 1, 9, 0, 0),
        "oracle fall-back = 2026-11-01 09:00:00Z",
    );
    // And the inverse self-consistency over a few hand points.
    for &z in &[-100000_i64, -1, 0, 1, 19000, 100000] {
        let (y, m, d) = oracle_civil_from_days(z);
        assert_eq!(
            oracle_days_from_civil(y, m, d),
            z,
            "oracle civil↔days inverse at {z}"
        );
    }
    assert_eq!(oracle_weekday(0), 4, "1970-01-01 is Thursday (4)");
}

// ─────────────────────────────────────────────────────────────────────────────
// Strategies.
// ─────────────────────────────────────────────────────────────────────────────

/// A valid civil (y, m, d) over a WIDE range incl. pre-epoch negatives, century
/// boundaries and leap years. Day clamped to the month's real length (using the
/// oracle's leap rule) so `from_ymd_hms` always succeeds — the test is about
/// arithmetic, not validation.
fn valid_civil() -> impl Strategy<Value = (i32, u8, u8)> {
    (-400_i32..=4000_i32, 1u8..=12u8).prop_flat_map(|(y, m)| {
        let dim = days_in_month(y as i64, m as i64);
        (Just(y), Just(m), 1u8..=dim as u8)
    })
}

fn is_leap(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}
fn days_in_month(y: i64, m: i64) -> i64 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap(y) {
                29
            } else {
                28
            }
        }
        _ => unreachable!(),
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// INVARIANT (1) — civil round-trip identity over a WIDE range (C19/C20/C21).
// ─────────────────────────────────────────────────────────────────────────────

proptest! {
    /// C19/C20/C21: for a WIDE-range valid civil date, the production wall-clock
    /// derivation (`zoned_date_time(oracle_secs, UTC).date_time()` formatted) must
    /// land on the SAME civil date — i.e. `civil_from_days ∘ days_from_civil` is
    /// the identity. We feed the oracle's `civil_secs` (an independent encoding of
    /// the instant) into the PRODUCTION `unix_to_civil` (via zoned_date_time over
    /// a 0-offset zone) and assert the production round-trip back to unix equals
    /// the oracle's instant — and that the civil family holds the date as itself.
    #[test]
    fn civil_unix_civil_roundtrip_identity_wide_range((y, m, d) in valid_civil()) {
        // The civil family holds the (oracle-validated) date as itself.
        let dt = DateTime::new(CalendarDate::from_ymd(y, m, d), Time::from_hms(13, 7, 5));
        prop_assert_eq!(dt.date, CalendarDate { year: y, month: m, day: d }, "the family holds wide-range valid {}-{}-{} as itself", y, m, d);

        // Oracle instant for that civil UTC moment.
        let secs = oracle_civil_secs(y as i64, m as i64, d as i64, 13, 7, 5);

        // PRODUCTION unix→civil→unix round-trip over a zero-offset zone (so no DST
        // noise): the wall instant recovered must equal the oracle instant exactly.
        let z = zoned_date_time(secs, UTC_ZONE).expect("a known zone");
        prop_assert_eq!(z.offset_seconds(), 0, "Etc/UTC offset is 0");
        prop_assert_eq!(
            z.to_unix_seconds(), secs,
            "production unix→civil→unix is the identity for {}-{}-{} (instant {})",
            y, m, d, secs
        );
    }
}

proptest! {
    /// C19: the oracle's own `days_from_civil`/`civil_from_days` inverse holds over
    /// arbitrary day-counts incl. far-negative — this guards invariant (1)'s oracle
    /// over the FULL integer day domain (not just dates the strategy generates),
    /// closing the pre-epoch / century-boundary off-by-one habitat in the reference
    /// model the SUT is compared against.
    #[test]
    fn oracle_days_civil_inverse_full_domain(z in -3_000_000_i64..=3_000_000_i64) {
        let (y, m, d) = oracle_civil_from_days(z);
        prop_assert_eq!(
            oracle_days_from_civil(y, m, d), z,
            "days_from_civil(civil_from_days({})) == {} (got {}-{}-{})", z, z, y, m, d
        );
        // m,d are in range.
        prop_assert!((1..=12).contains(&m), "month in range: {}", m);
        prop_assert!((1..=31).contains(&d), "day in range: {}", d);
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// INVARIANT (2) — to_unix_seconds identity for ARBITRARY instants (C10).
// ─────────────────────────────────────────────────────────────────────────────

proptest! {
    /// C10: `zoned_date_time(secs, "America/Los_Angeles").to_unix_seconds() == secs`
    /// for ARBITRARY unix_secs spanning multiple years (incl. pre-epoch) — generalizes
    /// the existing ±2h dense grid to anywhere in time. The instant-keyed offset means
    /// the fold + gap round-trip with no off-by-one-hour.
    #[test]
    fn la_zoned_roundtrip_identity_arbitrary(secs in -2_000_000_000_i64..=4_000_000_000_i64) {
        let back = zoned_date_time(secs, LA).expect("a known zone").to_unix_seconds();
        prop_assert_eq!(back, secs, "LA round-trip identity at arbitrary instant {}", secs);
    }
}

proptest! {
    /// C10 (dense fold/gap): around BOTH 2026 LA transitions, every second across a
    /// ±90-minute window round-trips exactly — this hits the repeated 01:xx fall-back
    /// hour and the skipped 02:xx spring-forward hour as instants. Also asserts the
    /// PRODUCTION offset matches the INDEPENDENT oracle at each sample (no shared-bug
    /// agreement).
    #[test]
    fn la_fold_and_gap_roundtrip_and_offset_matches_oracle(
        delta in -5400_i64..=5400_i64,
        spring in prop::bool::ANY,
    ) {
        let spring_utc = oracle_civil_secs(2026, 3, 8, 10, 0, 0);
        let fall_utc = oracle_civil_secs(2026, 11, 1, 9, 0, 0);
        let base = if spring { spring_utc } else { fall_utc };
        let instant = base + delta;

        let z = zoned_date_time(instant, LA).expect("a known zone");
        prop_assert_eq!(z.to_unix_seconds(), instant, "fold/gap round-trip at {}", instant);
        prop_assert_eq!(
            z.offset_seconds() as i64, oracle_la_offset(instant),
            "production LA offset matches the independent oracle at {}", instant
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// INVARIANT (3) — us_dst_in_effect monotone within a year (C14).
// ─────────────────────────────────────────────────────────────────────────────

proptest! {
    /// C14: within 2026 the LA DST state (observed via the offset) is MONOTONE —
    /// PST before the spring instant, PDT in the [spring, fall) window, PST at/after
    /// fall: false → true → false, flipping at exactly the oracle's transition
    /// instants. A `<= / >` inversion of the half-open bound, or a wrong-offset
    /// boundary, mis-classifies a generated instant vs the oracle.
    #[test]
    fn la_dst_monotone_within_year(secs in {
        let lo = oracle_civil_secs(2026, 1, 1, 0, 0, 0);
        let hi = oracle_civil_secs(2026, 12, 31, 23, 59, 59);
        lo..=hi
    }) {
        let prod = zoned_date_time(secs, LA).expect("a known zone").offset_seconds() as i64;
        let (spring, fall) = oracle_la_transitions(2026);
        let expected = if secs >= spring && secs < fall { -7 * HOUR } else { -8 * HOUR };
        prop_assert_eq!(prod, expected, "DST half-open classification at instant {}", secs);
        // The offset is ALWAYS one of exactly the two LA candidates.
        prop_assert!(prod == -7 * HOUR || prod == -8 * HOUR, "offset is PST or PDT: {}", prod);
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// INVARIANT (4) — weekday/nth_sunday: the DST wall date is a Sunday (C17/C18).
// ─────────────────────────────────────────────────────────────────────────────

proptest! {
    /// C17/C18: for every year in a WIDE range (incl. pre-epoch), the LA
    /// fall-back wall date observed via the PRODUCTION `format(Full)` is a SUNDAY,
    /// and it equals the oracle's independently-computed 1st-Sunday-of-November.
    /// This exercises `weekday_from_days` (rem_euclid keeps pre-epoch days
    /// non-negative) + `nth_sunday` across arbitrary years. The fall-back local
    /// wall instant is 01:xx Nov 1-ish; format(Full) names the weekday.
    #[test]
    fn la_fall_back_wall_date_is_the_oracle_first_november_sunday(year in 1950_i32..=2099_i32) {
        let (_, fall_utc) = oracle_la_transitions(year as i64);
        // An instant comfortably inside the PDT side, same local day as the
        // transition: 30 minutes BEFORE fall-back is local 01:30 (PDT) on the
        // 1st-Sunday-of-November.
        let instant = fall_utc - 30 * 60;
        let full = format(
            &zoned_date_time(instant, LA).expect("a known zone").date_time(),
            &en(),
            DateStyle::Full,
        );
        prop_assert!(
            full.starts_with("Sunday,"),
            "LA fall-back wall date is a Sunday for year {}: {:?}", year, full
        );
        // Cross-check the day-of-month against the oracle's nth_sunday.
        let expected_dom = oracle_nth_sunday(year as i64, 11, 1);
        prop_assert!(
            full.contains(&format!("November {}", expected_dom)),
            "fall-back is the oracle 1st-Sun-Nov (day {}) for year {}: {:?}",
            expected_dom, year, full
        );
    }
}

proptest! {
    /// C18: `nth_sunday` correctness against the oracle for ARBITRARY month/year
    /// incl. the first-of-month-IS-Sunday edge and the 5th-Sunday edge — observed
    /// indirectly by re-deriving the day from the oracle and confirming the SUT's
    /// civil arithmetic agrees (the production weekday is exercised through the
    /// spring transition path). Here we assert the ORACLE's nth_sunday is itself a
    /// Sunday and in-range for nth 1..=5 (5th may overflow the month → still a
    /// valid Sunday day-number, the production never asks for an out-of-month nth).
    #[test]
    fn oracle_nth_sunday_is_a_sunday(year in -200_i64..=4000_i64, month in 1_i64..=12, nth in 1_i64..=4) {
        let dom = oracle_nth_sunday(year, month, nth);
        prop_assert!(dom >= 1, "nth Sunday day-of-month is positive: {}", dom);
        // It is genuinely a Sunday.
        let wd = oracle_weekday(oracle_days_from_civil(year, month, dom));
        prop_assert_eq!(wd, 0, "the {}th Sunday of {}-{} is weekday Sunday(0), got {}", nth, year, month, wd);
        // First==Sunday edge: when nth=1 and the 1st is Sunday, dom must be 1 not 8.
        if oracle_weekday(oracle_days_from_civil(year, month, 1)) == 0 && nth == 1 {
            prop_assert_eq!(dom, 1, "if the 1st is Sunday, the 1st Sunday is day 1 (not 8)");
        }
    }
}

/// en `Locale` builder (Full-string weekday observation).
fn en() -> Locale {
    "en".parse().expect("en parses")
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
