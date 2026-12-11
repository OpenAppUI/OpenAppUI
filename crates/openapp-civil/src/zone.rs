//! The one zone lookup and checked instant/local/day conversion owner.
use crate::{CalendarDate, DateTime, Time};
/// A checked civil/zone operation refused without normalization or UTC fallback.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ZoneError {
    /// Neither the system nor bundled database knows this zone.
    UnknownZone,
    /// Raw civil components are invalid or outside the supported database range.
    InvalidCivil,
    /// Instant/arithmetic lies outside the checked representable range.
    OutOfRange,
}
impl std::fmt::Display for ZoneError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::UnknownZone => "Unknown time zone",
            Self::InvalidCivil => "Invalid civil date or time",
            Self::OutOfRange => "Time is outside the supported range",
        })
    }
}
impl std::error::Error for ZoneError {}
/// An instant and its offset, suitable for displaying both fold choices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ZoneInstant {
    unix: i64,
    offset: i32,
}
impl ZoneInstant {
    /// Unix seconds, not a normalized local wall clock.
    pub fn unix_seconds(self) -> i64 {
        self.unix
    }
    /// UTC offset at that exact instant.
    pub fn offset_seconds(self) -> i32 {
        self.offset
    }
    /// The corresponding local civil clock.
    pub fn date_time(self) -> DateTime {
        DateTime::from_unix_seconds(self.unix.saturating_add(i64::from(self.offset)))
    }
}
/// Local editing distinguishes normal, repeated and nonexistent clocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalResolution {
    /// Exactly one instant.
    Unique(ZoneInstant),
    /// Repeated clock, earlier then later. The caller must choose explicitly.
    Fold(ZoneInstant, ZoneInstant),
    /// The wall clock was skipped. Interactive editing must retain the draft.
    Gap,
}
/// A resolved civil day; end is the next civil day's boundary, not start+86400.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ZoneDay {
    date: CalendarDate,
    start: i64,
    end: i64,
}
impl ZoneDay {
    /// The requested civil date (which may have been skipped).
    pub fn date(self) -> CalendarDate {
        self.date
    }
    /// First instant of this day, or the following day if skipped.
    pub fn start(self) -> i64 {
        self.start
    }
    /// End-exclusive instant.
    pub fn end(self) -> i64 {
        self.end
    }
    /// Actual elapsed seconds: 0 for skipped dates, otherwise transition-aware.
    pub fn duration_seconds(self) -> i64 {
        self.end - self.start
    }
    /// A date removed entirely by a zone transition.
    pub fn is_skipped(self) -> bool {
        self.start == self.end
    }
}
/// An OpenApp-owned named time zone. Database types remain private.
#[derive(Clone, Debug)]
pub struct CivilTimeZone {
    name: String,
    zone: jiff::tz::TimeZone,
}
/// Two zones are equal when they were looked up under the same identifier.
impl PartialEq for CivilTimeZone {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}
impl Eq for CivilTimeZone {}
impl std::hash::Hash for CivilTimeZone {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.name.hash(state);
    }
}
impl CivilTimeZone {
    /// Look up a zone through the system database then bundled IANA data.
    /// UTC works without either database. No unknown-zone fallback is applied.
    /// # Errors
    /// `UnknownZone` when the identifier cannot be resolved.
    pub fn named(name: &str) -> Result<Self, ZoneError> {
        Ok(Self {
            name: name.to_owned(),
            zone: zone_named(name).ok_or(ZoneError::UnknownZone)?,
        })
    }
    /// The application-supplied zone identifier, preserved independently of offset.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Display-only, total offset lookup. Extreme instants take the nearest
    /// database boundary, preserving i18n/today's existing formatting behavior.
    pub fn offset_at(&self, unix: i64) -> i32 {
        offset_in_zone(&self.zone, unix)
    }
    /// Checked forward conversion for temporal editing/projection.
    /// # Errors
    /// Refuses out-of-range instants or civil results instead of clamping.
    pub fn at_instant(&self, unix: i64) -> Result<ZoneInstant, ZoneError> {
        jiff::Timestamp::from_second(unix).map_err(|_| ZoneError::OutOfRange)?;
        let offset = self.offset_at(unix);
        let local = unix
            .checked_add(i64::from(offset))
            .ok_or(ZoneError::OutOfRange)?;
        checked_civil(DateTime::from_unix_seconds(local))?;
        Ok(ZoneInstant { unix, offset })
    }
    /// Resolve a raw local civil clock with Jiff's ambiguity machinery.
    /// # Errors
    /// Refuses invalid raw components and out-of-range dates.
    pub fn resolve_local(&self, civil: DateTime) -> Result<LocalResolution, ZoneError> {
        let dt = checked_civil(civil)?;
        let ambiguous = self.zone.to_ambiguous_timestamp(dt);
        use jiff::tz::AmbiguousOffset;
        match ambiguous.offset() {
            AmbiguousOffset::Unambiguous { .. } => Ok(LocalResolution::Unique(
                self.at_instant(
                    ambiguous
                        .unambiguous()
                        .map_err(|_| ZoneError::OutOfRange)?
                        .as_second(),
                )?,
            )),
            AmbiguousOffset::Fold { .. } => {
                let early = ambiguous
                    .earlier()
                    .map_err(|_| ZoneError::OutOfRange)?
                    .as_second();
                let late = ambiguous
                    .later()
                    .map_err(|_| ZoneError::OutOfRange)?
                    .as_second();
                Ok(LocalResolution::Fold(
                    self.at_instant(early)?,
                    self.at_instant(late)?,
                ))
            }
            AmbiguousOffset::Gap { .. } => Ok(LocalResolution::Gap),
        }
    }
    /// Resolve the first actual instant of a date, including shifted midnights
    /// and skipped dates. This boundary policy is separate from edit admission.
    /// # Errors
    /// Invalid raw date or a boundary outside the supported range.
    pub fn day(&self, date: CalendarDate) -> Result<ZoneDay, ZoneError> {
        let start = self.boundary(date)?;
        let end = self.boundary(date.add_days(1))?;
        if end < start {
            return Err(ZoneError::OutOfRange);
        }
        Ok(ZoneDay { date, start, end })
    }
    fn boundary(&self, date: CalendarDate) -> Result<i64, ZoneError> {
        let dt = checked_civil(DateTime {
            date,
            time: Time::from_hms(0, 0, 0),
        })?;
        // Compatible selects the following actual date for a wholly skipped
        // date. start_of_day then finds its FIRST actual instant even when the
        // midnight gap began on the preceding date.
        self.zone
            .to_ambiguous_zoned(dt)
            .compatible()
            .and_then(|z| z.start_of_day())
            .map(|z| z.timestamp().as_second())
            .map_err(|_| ZoneError::OutOfRange)
    }
}
fn checked_civil(civil: DateTime) -> Result<jiff::civil::DateTime, ZoneError> {
    if DateTime::new(civil.date, civil.time) != civil {
        return Err(ZoneError::InvalidCivil);
    }
    let year = i16::try_from(civil.date.year).map_err(|_| ZoneError::InvalidCivil)?;
    jiff::civil::DateTime::new(
        year,
        civil.date.month as i8,
        civil.date.day as i8,
        civil.time.hour as i8,
        civil.time.minute as i8,
        civil.time.second as i8,
        0,
    )
    .map_err(|_| ZoneError::InvalidCivil)
}
/// The system/bundled lookup shared with CalendarDate::today.
pub(crate) fn zone_named(name: &str) -> Option<jiff::tz::TimeZone> {
    static BUNDLED: std::sync::OnceLock<jiff::tz::TimeZoneDatabase> = std::sync::OnceLock::new();
    zone_named_in(
        name,
        std::iter::once(jiff::tz::db()).chain(std::iter::once_with(|| {
            BUNDLED.get_or_init(jiff::tz::TimeZoneDatabase::bundled)
        })),
    )
}

/// [`zone_named`] against an explicit, lazily consulted chain of zone
/// databases (production passes the system's, then the bundled copy).
///
/// UTC is answered WITHOUT any database: an app formatting
/// a UTC timestamp must not fail on a system without tzdata (a container).
/// Measured: jiff's empty database answers `Err` for `UTC` too.
fn zone_named_in<'db>(
    name: &str,
    databases: impl IntoIterator<Item = &'db jiff::tz::TimeZoneDatabase>,
) -> Option<jiff::tz::TimeZone> {
    if name.eq_ignore_ascii_case("UTC") || name.eq_ignore_ascii_case("Etc/UTC") {
        return Some(jiff::tz::TimeZone::UTC);
    }
    databases.into_iter().find_map(|db| db.get(name).ok())
}

pub(crate) fn offset_in_zone(zone: &jiff::tz::TimeZone, unix: i64) -> i32 {
    let bounded = unix.clamp(
        jiff::Timestamp::MIN.as_second(),
        jiff::Timestamp::MAX.as_second(),
    );
    jiff::Timestamp::from_second(bounded).map_or(0, |instant| zone.to_offset(instant).seconds())
}

#[cfg(test)]
mod zone_database_tests {
    use super::{offset_in_zone, zone_named_in};

    /// With NO zone database (a container without tzdata) a named zone is
    /// unknown, but UTC resolves through the production lookup: offset 0, at
    /// any instant.
    #[test]
    fn utc_resolves_without_a_zone_database() {
        let none = jiff::tz::TimeZoneDatabase::none();
        let mut failures = Vec::new();
        for tz in ["UTC", "Etc/UTC", "utc"] {
            match zone_named_in(tz, [&none]) {
                Some(zone) => {
                    for instant in [0_i64, 1_784_116_800, -1_000_000_000] {
                        let offset = offset_in_zone(&zone, instant);
                        if offset != 0 {
                            failures.push(format!(
                                "`{tz}` at {instant} without a database: offset {offset}, want 0"
                            ));
                        }
                    }
                }
                None => failures.push(format!("`{tz}` did not resolve without a database")),
            }
        }
        if zone_named_in("Europe/Berlin", [&none]).is_some() {
            failures.push("`Europe/Berlin` resolved without a database".to_owned());
        }
        assert!(
            failures.is_empty(),
            "[w5-91 no database]\n{}",
            failures.join("\n")
        );
    }
}
