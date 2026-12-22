//! The ONE civil date/time family: [`CalendarDate`], [`Time`],
//! [`DateTime`] and [`Weekday`], with the one proleptic-Gregorian arithmetic
//! (Howard Hinnant's `days_from_civil` / `civil_from_days`) behind
//! [`CalendarDate::add_days`], [`CalendarDate::weekday`] and
//! [`CalendarDate::days_in_month`].
//!
//! Every value has public fields and ONE normalizing constructor
//! ([`CalendarDate::from_ymd`], [`Time::from_hms`], [`DateTime::new`]): an
//! out-of-range component is folded into a valid value, never refused, so the
//! pickers, the calendar grid, the formatters and the zone path all read one
//! civil value. `openapp-i18n` (`format::date`) and `openapp-widgets` re-export
//! the family at these names.
//!
//! Home: this crate, the leaf below both readers. (Not openapp-i18n
//! `format::date`: that would make a cycle — `openapp-widget` must
//! name [`CalendarDate`] for its `PersistEncode` impl, and openapp-i18n's
//! `bidi` feature depends on openapp-text, which depends on openapp-widget.
//! Not openapp-clock: that leaf stays web-time only.)

#![forbid(unsafe_code)]

mod memo_eq_impls;
mod zone;
use zone::zone_named;
pub use zone::{CivilTimeZone, LocalResolution, ZoneDay, ZoneError, ZoneInstant};

use openapp_clock::SystemTime;

/// A day of the week, Sunday first — the order the calendar widgets index
/// weekday names by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Weekday {
    /// Sunday.
    Sunday,
    /// Monday.
    Monday,
    /// Tuesday.
    Tuesday,
    /// Wednesday.
    Wednesday,
    /// Thursday.
    Thursday,
    /// Friday.
    Friday,
    /// Saturday.
    Saturday,
}

impl Weekday {
    /// The weekday's index counted from Sunday (`Sunday` = 0 … `Saturday` = 6).
    pub fn index_from_sunday(self) -> u8 {
        self as u8
    }

    /// The weekday at `index` days after a Sunday (any `i64`, wrapped).
    fn from_sunday_offset(index: i64) -> Self {
        match index.rem_euclid(7) {
            0 => Weekday::Sunday,
            1 => Weekday::Monday,
            2 => Weekday::Tuesday,
            3 => Weekday::Wednesday,
            4 => Weekday::Thursday,
            5 => Weekday::Friday,
            _ => Weekday::Saturday,
        }
    }
}

/// A civil (proleptic-Gregorian) date.
///
/// `month` is `1..=12` and `day` is `1..=days_in_month` for every value built
/// by [`CalendarDate::from_ymd`] (or derived by the arithmetic). The fields are
/// public, so a struct literal can hold anything; [`CalendarDate::from_ymd`]
/// is the one door that normalizes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CalendarDate {
    /// Proleptic-Gregorian year (negative before 1 AD; year 0 is 1 BC).
    pub year: i32,
    /// Month of year, `1..=12`.
    pub month: u8,
    /// Day of month, `1..=days_in_month`.
    pub day: u8,
}

impl CalendarDate {
    /// The civil date `(year, month, day)`, normalized: an out-of-range month
    /// or day carries into its neighbours (`month == 0` is the previous
    /// December, `month == 13` the next January, `(2026, 2, 30)` is 2 March).
    /// An in-range date is itself. Total — never panics; a result beyond the
    /// `i32` year range saturates to its first or last day.
    pub fn from_ymd(year: i32, month: u8, day: u8) -> Self {
        Self::from_serial_day(days_from_civil(
            i64::from(year),
            i64::from(month),
            i64::from(day),
        ))
    }

    /// Today: the date of [`openapp_clock::system_now`] (the shared clock, so a pinned
    /// test clock pins it too) in the user's time zone — the system zone (heat
    /// 2 / U6-1 c). A zone the database cannot resolve reads as UTC.
    pub fn today() -> Self {
        let now = unix_seconds(openapp_clock::system_now());
        DateTime::from_unix_seconds(now.saturating_add(i64::from(user_zone_offset(now)))).date
    }

    /// `self` moved by `delta` days, across month and year boundaries. Total.
    pub fn add_days(self, delta: i64) -> Self {
        Self::from_serial_day(self.serial_day().saturating_add(delta))
    }

    /// The day of the week of `self`.
    pub fn weekday(self) -> Weekday {
        // 1970-01-01 (serial day 0) was a Thursday, four days after a Sunday.
        Weekday::from_sunday_offset(self.serial_day() + 4)
    }

    /// The number of days in `self`'s month (28..=31; leap years honoured).
    /// Total at the `i32` year extremes — the next month's year is stepped in
    /// `i64`.
    pub fn days_in_month(self) -> u8 {
        let (year, month) = (i64::from(self.year), i64::from(self.month));
        let (next_year, next_month) = if month >= 12 {
            (year + 1, 1)
        } else {
            (year, month + 1)
        };
        (days_from_civil(next_year, next_month, 1) - days_from_civil(year, month, 1)) as u8
    }

    /// Days from 1970-01-01 to `self` (negative before it).
    fn serial_day(self) -> i64 {
        days_from_civil(
            i64::from(self.year),
            i64::from(self.month),
            i64::from(self.day),
        )
    }

    /// The date `days` after 1970-01-01, saturated into the `i32` year range.
    fn from_serial_day(days: i64) -> Self {
        let first = days_from_civil(i64::from(i32::MIN), 1, 1);
        let last = days_from_civil(i64::from(i32::MAX), 12, 31);
        let (y, m, d) = civil_from_days(days.clamp(first, last));
        Self {
            year: y as i32,
            month: m as u8,
            day: d as u8,
        }
    }
}

/// A wall-clock time of day.
///
/// `hour` is `0..=23` and `minute` / `second` are `0..=59` for every value
/// built by [`Time::from_hms`]. The fields are public to read and write;
/// [`Time::from_hms`] is the one constructor, and it normalizes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Time {
    /// Hour of day, `0..=23`.
    pub hour: u8,
    /// Minute of hour, `0..=59`.
    pub minute: u8,
    /// Second of minute, `0..=59`.
    pub second: u8,
}

impl Time {
    /// The time `hour:minute:second`, each field wrapped into its cycle
    /// (`hour % 24`, `minute % 60`, `second % 60`) — the rule a time picker
    /// shows an out-of-range seed by. Total.
    pub fn from_hms(hour: u8, minute: u8, second: u8) -> Self {
        Self {
            hour: hour % 24,
            minute: minute % 60,
            second: second % 60,
        }
    }
}

/// A civil date with a time of day, in no zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DateTime {
    /// The civil date.
    pub date: CalendarDate,
    /// The time of day.
    pub time: Time,
}

impl DateTime {
    /// The pair `(date, time)`, each half normalized by its own constructor.
    pub fn new(date: CalendarDate, time: Time) -> Self {
        Self {
            date: CalendarDate::from_ymd(date.year, date.month, date.day),
            time: Time::from_hms(time.hour, time.minute, time.second),
        }
    }

    /// The wall clock `secs` seconds after 1970-01-01T00:00 (no leap seconds —
    /// the POSIX / TZDB convention). Total; the date saturates like
    /// [`CalendarDate::from_ymd`].
    pub fn from_unix_seconds(secs: i64) -> Self {
        let rem = secs.rem_euclid(SECS_PER_DAY);
        Self {
            date: CalendarDate::from_serial_day(secs.div_euclid(SECS_PER_DAY)),
            time: Time {
                hour: (rem / 3_600) as u8,
                minute: ((rem % 3_600) / 60) as u8,
                second: (rem % 60) as u8,
            },
        }
    }

    /// The inverse of [`DateTime::from_unix_seconds`]: this wall clock read as
    /// seconds after 1970-01-01T00:00.
    pub fn to_unix_seconds(self) -> i64 {
        self.date.serial_day() * SECS_PER_DAY
            + i64::from(self.time.hour) * 3_600
            + i64::from(self.time.minute) * 60
            + i64::from(self.time.second)
    }
}

const SECS_PER_DAY: i64 = 86_400;

/// The UTC offset (whole seconds) of the user's time zone at `unix`: the
/// system zone (jiff's `tz-system`: `TZ`, then the platform's setting), or the
/// zone [`user_zone_for_test`] pinned on this thread. A named zone resolves
/// through [`zone_named`] (the system database, then the bundled IANA copy);
/// only a process that names no zone at all — or a zone neither database
/// knows — reads as UTC. jiff's types stay private to this module.
fn user_zone_offset(unix: i64) -> i32 {
    #[cfg(feature = "__test-support")]
    let pinned = USER_ZONE.with(|zone| zone.borrow().clone());
    #[cfg(not(feature = "__test-support"))]
    let pinned: Option<String> = None;
    let zone = match pinned {
        Some(name) => zone_named(&name).unwrap_or(jiff::tz::TimeZone::UTC),
        // jiff resolves `TZ` against the SYSTEM database only, so a `TZ` that
        // names a zone the system copy lacks (a partial or missing zoneinfo)
        // fails there; it then resolves through the bundled copy.
        None => jiff::tz::TimeZone::try_system()
            .ok()
            .or_else(|| {
                let tz = std::env::var("TZ").ok()?;
                zone_named(tz.strip_prefix(':').unwrap_or(&tz))
            })
            .unwrap_or(jiff::tz::TimeZone::UTC),
    };
    zone::offset_in_zone(&zone, unix)
}

#[cfg(feature = "__test-support")]
thread_local! {
    /// The zone [`user_zone_for_test`] pinned on this thread, if any.
    static USER_ZONE: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// Test-support: pin the user's time zone on THIS thread to the IANA zone
/// `zone` (e.g. `"America/Los_Angeles"`) until the returned guard drops — the
/// thread-bound twin of `openapp_clock::clock_scope::ClockOwner` for
/// [`CalendarDate::today`]. (Setting `TZ` would be process-wide and `unsafe`.)
#[cfg(feature = "__test-support")]
pub fn user_zone_for_test(zone: &str) -> UserZoneGuard {
    let previous = USER_ZONE.with(|pinned| pinned.replace(Some(zone.to_owned())));
    UserZoneGuard {
        previous,
        _thread_bound: std::marker::PhantomData,
    }
}

/// Restores the previously pinned user zone (or the system zone) on drop. See
/// [`user_zone_for_test`].
#[cfg(feature = "__test-support")]
#[must_use = "the pin lasts only while the guard lives"]
pub struct UserZoneGuard {
    previous: Option<String>,
    _thread_bound: std::marker::PhantomData<*const ()>,
}

#[cfg(feature = "__test-support")]
impl Drop for UserZoneGuard {
    fn drop(&mut self) {
        let previous = self.previous.take();
        let _ = USER_ZONE.try_with(|pinned| *pinned.borrow_mut() = previous);
    }
}

/// Whole seconds from the UNIX epoch to `t` (negative before it).
fn unix_seconds(t: SystemTime) -> i64 {
    match t.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(after) => i64::try_from(after.as_secs()).unwrap_or(i64::MAX),
        Err(before) => i64::try_from(before.duration().as_secs()).map_or(i64::MIN, |s| -s),
    }
}

/// Howard Hinnant's `days_from_civil`: days from 1970-01-01 to the civil date
/// `(y, m, d)`. An out-of-range `m` / `d` carries by whole months / days (the
/// normalizing constructors rely on it).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    // The month-length formula below holds for the twelve months of one year.
    let y = y + (m - 1).div_euclid(12);
    let m = (m - 1).rem_euclid(12) + 1;
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Howard Hinnant's `civil_from_days`: the civil `(year, month, day)` `z` days
/// after 1970-01-01 — the inverse of [`days_from_civil`].
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    // SEAM-TEST-TAXONOMY: cell=CIVIL × L8; kind=mechanism-witness; mechanism=every month number carries by whole months: month n of a year is the first of the month n - 1 months after January
    #[test]
    fn every_month_number_carries_by_whole_months() {
        for year in [-1, 0, 1900, 2000, 2026, 2027] {
            for month in 0..=u8::MAX {
                let ahead = i32::from(month) - 1;
                assert_eq!(
                    CalendarDate::from_ymd(year, month, 1),
                    CalendarDate {
                        year: year + ahead.div_euclid(12),
                        month: (ahead.rem_euclid(12) + 1) as u8,
                        day: 1,
                    },
                    "{year}-{month}"
                );
            }
        }
    }
}
