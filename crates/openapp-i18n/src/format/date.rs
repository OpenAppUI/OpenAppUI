//! Dates and times: CLDR date, time and date-time formatting, and the civil
//! date/time types.
//!
//! A date, month, time or date-time is shown through
//! [`crate::format::value`]. [`DateStyle`] selects the CLDR length: `Short`,
//! `Medium` and `Long` are year-month-day field sets (the length decides
//! whether the month renders numeric, abbreviated or spelled out), and `Full`
//! adds the weekday (`Monday, April 27, 2026`).
//!
//! - [`CalendarDate`] / [`Time`] / [`DateTime`] / [`Weekday`] — the civil
//!   types (public fields, one normalizing constructor each, day arithmetic).
//! - [`ZonedDateTime`] pairs a [`DateTime`] with the UTC offset in effect at
//!   its instant; [`zoned_date_time`] builds one from a Unix timestamp and an
//!   IANA zone id.
//! - [`weekday_names`], [`first_weekday`], [`time_parts`] and [`hour_cycle`]
//!   are the structure readers a calendar or time picker lays out with.
//!
//! # Time zones and DST
//!
//! A zone's UTC offset at an instant has one source: the zone database — the
//! system's zoneinfo, then a bundled IANA copy when the system's lacks the
//! zone. An unknown zone id is an ordinary input error: [`zoned_date_time`]
//! returns a [`DateError`], never a panic. [`ZonedDateTime`] stores the offset
//! for its instant, so [`ZonedDateTime::to_unix_seconds`] round-trips exactly
//! through the repeated fall-back hour and the skipped spring-forward hour.
//!
//! # Threading
//!
//! The CLDR formatters are main-thread only; each built formatter is cached
//! per locale and style, so repeated formatting is cheap.

use super::memo::{memoize, normalized_locale, FormatterMemo};
use std::cell::RefCell;
use std::rc::Rc;

use icu_calendar::{Date, Iso};
use icu_datetime::fieldsets::{E, T, YM, YMD, YMDE, YMDT};
use icu_datetime::options::TimePrecision;
use icu_datetime::DateTimeFormatter;
use icu_time::zone::UtcOffset;
use icu_time::Time as IcuTime;

use openapp_geo::Locale;

/// The error [`zoned_date_time`] returns for a zone the zone database does not
/// have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DateError {
    /// Human-readable description of the out-of-range field.
    msg: String,
}

impl std::fmt::Display for DateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "openapp-i18n date error: {}", self.msg)
    }
}

impl std::error::Error for DateError {}

/// The four CLDR date-length presets, mapped to icu_datetime 2.2 semantic
/// fieldsets (UTS-35 Semantic Skeletons).
///
/// - [`DateStyle::Short`] — `YMD::short()`: the all-numeric year-month-day form
///   (no month name; locale field ordering + separators, e.g. en `4/27/26`, de
///   `27.04.26`, ja `2026/04/27`).
/// - [`DateStyle::Medium`] — `YMD::medium()`: the medium-length `YMD`. Whether the
///   month renders numeric or abbreviated is a per-locale CLDR fact (en `Apr 27,
///   2026`; de/ja resolve to the numeric `27.04.2026` / `2026/04/27` in CLDR-46).
/// - [`DateStyle::Long`] — `YMD::long()`: the long-length `YMD` with the spelled
///   month name (en `April 27, 2026`, de `27. April 2026`, ja `2026年4月27日`).
/// - [`DateStyle::Full`] — `YMDE::long()`: the **weekday-bearing** long date
///   (icu_datetime 2.x has no 1:1 "full" length, so Full composes the
///   `E` weekday field onto the long date: en `Monday, April 27, 2026`, ja
///   `2026年4月27日月曜日`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum DateStyle {
    /// All-numeric year-month-day (`YMD::short()`).
    Short,
    /// Medium-length year-month-day (`YMD::medium()`).
    Medium,
    /// Long-length year-month-day with spelled month (`YMD::long()`).
    Long,
    /// Weekday-bearing long date (`YMDE::long()`).
    Full,
}

// Heat 2 / U6-1: the ONE civil family, homed in the leaf crate below both
// openapp-i18n and openapp-widget(s) and re-exported here at its names.
pub use openapp_civil::{
    CalendarDate, CivilTimeZone, DateTime, LocalResolution, Time, Weekday, ZoneDay, ZoneError,
    ZoneInstant,
};

/// A civil [`DateTime`] together with the UTC offset in effect at its instant.
/// Built by [`zoned_date_time`] from `(unix_secs, tz)`; it carries the resolved
/// offset so [`ZonedDateTime::to_unix_seconds`] is the exact epoch round-trip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZonedDateTime {
    date_time: DateTime,
    /// The UTC offset in effect at this instant, whole seconds (instant-keyed,
    /// DST-aware).
    offset: i32,
}

impl ZonedDateTime {
    /// The wall clock local to the zone — the civil family's [`DateTime`],
    /// date AND time of day.
    pub fn date_time(&self) -> DateTime {
        self.date_time
    }

    /// The UTC offset (whole seconds, e.g. `-28800` for PST, `-25200` for PDT) in
    /// effect at this instant.
    pub fn offset_seconds(&self) -> i32 {
        self.offset
    }

    /// Re-derive the UNIX instant (epoch seconds, UTC) from the stored wall clock
    /// and the **instant-keyed** offset.
    ///
    /// This is the identity round-trip
    /// `unix_secs → ZonedDateTime → to_unix_seconds()`: because the offset stored
    /// is the one that was in effect at the instant (not re-derived from the wall
    /// clock), the repeated `01:xx` fall-back hour and the skipped `02:xx`
    /// spring-forward hour round-trip exactly, with no off-by-one-hour.
    pub fn to_unix_seconds(&self) -> i64 {
        self.date_time.to_unix_seconds() - i64::from(self.offset)
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// `format` — the byte-exact CLDR path (greens witness 1).
// ─────────────────────────────────────────────────────────────────────────────

/// Per-`(normalized icu tag, style)` cache of built `YMD` (Short/Medium/Long)
/// formatters. The formatter is `!Send`, so the cache is per-thread; values are
/// handed back as cheap `Rc` clones.
type YmdCache = RefCell<FormatterMemo<(String, DateStyle), Rc<DateTimeFormatter<YMD>>>>;

/// Per-tag cache of the Full (`YMDE`) weekday-bearing formatter.
type YmdeCache = RefCell<FormatterMemo<String, Rc<DateTimeFormatter<YMDE>>>>;

thread_local! {
    static YMD_FORMATTERS: YmdCache = const { RefCell::new(FormatterMemo::new()) };
    static YMDE_FORMATTERS: YmdeCache = const { RefCell::new(FormatterMemo::new()) };
}

/// Build (or fetch from the per-thread cache) the `YMD` formatter for a
/// locale + style, walking the truncation fallback chain over the committed blob.
#[cfg_attr(debug_assertions, inline(never))]
fn ymd_formatter_for(locale: &Locale, style: DateStyle) -> Rc<DateTimeFormatter<YMD>> {
    let icu_locale = normalized_locale(locale);
    let key = (icu_locale.to_string(), style);
    YMD_FORMATTERS.with(|cache| {
        memoize(cache, key, || {
            let fieldset = match style {
                DateStyle::Short => YMD::short(),
                DateStyle::Medium => YMD::medium(),
                DateStyle::Long => YMD::long(),
                DateStyle::Full => {
                    unreachable!("Full is routed to the YMDE formatter, never YMD")
                }
            };
            let formatter = crate::format::fallback::construct_over_chain(
                &icu_locale,
                |step| icu_datetime::DateTimeFormatterPreferences::from(step),
                |prefs, provider| {
                    DateTimeFormatter::try_new_with_buffer_provider(provider, prefs, fieldset)
                },
            );
            Rc::new(formatter)
        })
    })
}

/// Build (or fetch from the per-thread cache) the Full (`YMDE`) weekday-bearing
/// formatter for a locale, over the committed blob.
#[cfg_attr(debug_assertions, inline(never))]
fn ymde_formatter_for(locale: &Locale) -> Rc<DateTimeFormatter<YMDE>> {
    let icu_locale = normalized_locale(locale);
    let key = icu_locale.to_string();
    YMDE_FORMATTERS.with(|cache| {
        memoize(cache, key, || {
            let formatter = crate::format::fallback::construct_over_chain(
                &icu_locale,
                |step| icu_datetime::DateTimeFormatterPreferences::from(step),
                |prefs, provider| {
                    DateTimeFormatter::try_new_with_buffer_provider(provider, prefs, YMDE::long())
                },
            );
            Rc::new(formatter)
        })
    })
}

/// Format a civil date (an icu ISO date) as a locale-aware CLDR date string.
///
/// Returns the exact CLDR string for `locale` and `style` over the committed
/// blob: locale field ordering / separators, abbreviated vs. spelled month per
/// the style's CLDR length, the kanji unit markers 年/月/日 + weekday for ja, the
/// Arabic-Indic digits for a `-u-nu-arab` locale, and the weekday for
/// [`DateStyle::Full`]. The returned `String` is the spec observable the
/// byte-exact fieldset-table witness pins.
fn format(date: &Date<Iso>, locale: &Locale, style: DateStyle) -> String {
    match style {
        DateStyle::Full => {
            let formatter = ymde_formatter_for(locale);
            formatter.format(date).to_string()
        }
        _ => {
            let formatter = ymd_formatter_for(locale, style);
            formatter.format(date).to_string()
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// `format_timestamp` — the zone / DST path (greens witness 2).
// ─────────────────────────────────────────────────────────────────────────────

/// Build a [`ZonedDateTime`] for a UNIX instant in an IANA zone: the zone's UTC
/// offset at the instant (the zone database), and the local wall
/// clock derived from it.
///
/// # Errors
///
/// A [`DateError`] when the zone database has no zone `tz`.
pub fn zoned_date_time(unix_secs: i64, tz: &str) -> Result<ZonedDateTime, DateError> {
    let offset = offset_at_instant(unix_secs, tz)?.to_seconds();
    let date_time = unix_to_civil(unix_secs.saturating_add(i64::from(offset)));
    Ok(ZonedDateTime { date_time, offset })
}

/// A UTC offset as its ISO 8601 numeric designator: sign, two-digit hours,
/// a colon, two-digit minutes (`+05:30`, `−07:00`). The sign of a negative
/// offset is U+2212 MINUS SIGN. Locale-neutral by the standard, so it takes
/// no locale; whole minutes only (sub-minute seconds are dropped).
pub fn utc_offset(offset_seconds: i32) -> String {
    let magnitude = offset_seconds.unsigned_abs();
    format!(
        "{}{:02}:{:02}",
        if offset_seconds < 0 { '\u{2212}' } else { '+' },
        magnitude / 3600,
        (magnitude % 3600) / 60
    )
}

/// The UTC offset in effect at `unix_secs` in the IANA zone `tz` — ONE fact from
/// the zone database, resolved by [`openapp_civil::CivilTimeZone::named`]: UTC
/// without any database, else the system's zoneinfo, then the bundled IANA copy
/// when the system's lacks the zone (the same chain as `openapp_civil`'s user
/// zone). An instant outside the database's range takes the offset at the
/// nearest bound (the display path is total, #9).
fn offset_at_instant(unix_secs: i64, tz: &str) -> Result<UtcOffset, DateError> {
    let zone = openapp_civil::CivilTimeZone::named(tz).map_err(|error| DateError {
        msg: format!("no time zone `{tz}` in the zone database: {error}"),
    })?;
    Ok(UtcOffset::from_seconds_unchecked(zone.offset_at(unix_secs)))
}

// ─────────────────────────────────────────────────────────────────────────────
// Wall clock of an instant. The day arithmetic is the civil family's
// (`openapp_civil`, heat 2 / U6-1).
// ─────────────────────────────────────────────────────────────────────────────

/// Seconds-since-epoch → the local wall clock.
///
/// **TOTAL** (#9): a far-future / far-past instant **saturates to the nearest
/// era BOUNDARY** (`9999-12-31 23:59:59` / `-9999-01-01 00:00:00`), the window
/// the icu calendar formats, rather than carrying a year no formatter reads.
/// Saturating the WHOLE date (not the year alone) keeps a leap-day instant past
/// 9999 from becoming `9999-02-29`. In-era instants are untouched.
fn unix_to_civil(secs: i64) -> DateTime {
    let dt = DateTime::from_unix_seconds(secs);
    if dt.date.year > 9_999 {
        return DateTime::new(
            CalendarDate::from_ymd(9_999, 12, 31),
            Time::from_hms(23, 59, 59),
        );
    }
    if dt.date.year < -9_999 {
        return DateTime::new(
            CalendarDate::from_ymd(-9_999, 1, 1),
            Time::from_hms(0, 0, 0),
        );
    }
    dt
}

// ─────────────────────────────────────────────────────────────────────────────
// The date widgets' doors (card `w5-116`): year-month, weekday names, the first
// weekday, and the one total civil-date path. Callers pass the FORMAT locale
// (w5-87).
// ─────────────────────────────────────────────────────────────────────────────

/// The civil family's [`Weekday`] for an icu weekday.
fn weekday_from_icu(w: icu_calendar::types::Weekday) -> Weekday {
    use icu_calendar::types::Weekday as W;
    match w {
        W::Sunday => Weekday::Sunday,
        W::Monday => Weekday::Monday,
        W::Tuesday => Weekday::Tuesday,
        W::Wednesday => Weekday::Wednesday,
        W::Thursday => Weekday::Thursday,
        W::Friday => Weekday::Friday,
        W::Saturday => Weekday::Saturday,
    }
}

/// Per-tag cache of the year-month (`YM` long) formatter.
type YmCache = RefCell<FormatterMemo<String, Rc<DateTimeFormatter<YM>>>>;
/// Per-tag cache of the abbreviated weekday names, Sunday first.
type WeekdayNamesCache = RefCell<FormatterMemo<String, Rc<[String; 7]>>>;

thread_local! {
    static YM_FORMATTERS: YmCache = const { RefCell::new(FormatterMemo::new()) };
    static WEEKDAY_NAMES: WeekdayNamesCache = const { RefCell::new(FormatterMemo::new()) };
}

/// **Year and month** — a month page's title: en "March 2026",
/// de "März 2026", ja "2026年3月", ar-EG "مارس ٢٠٢٦". Total: a year outside the
/// calendar's range prints through [`format_civil_date`]'s fallback.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn format_year_month(year: i32, month: u8, locale: &Locale) -> String {
    let Ok(date) = Date::try_new_iso(year, month, 1) else {
        return civil_fallback(year, month, None, locale);
    };
    let icu_locale = normalized_locale(locale);
    let key = icu_locale.to_string();
    let formatter = YM_FORMATTERS.with(|cache| {
        memoize(cache, key, || {
            let formatter = crate::format::fallback::construct_over_chain(
                &icu_locale,
                |step| icu_datetime::DateTimeFormatterPreferences::from(step),
                |prefs, provider| {
                    DateTimeFormatter::try_new_with_buffer_provider(provider, prefs, YM::long())
                },
            );
            Rc::new(formatter)
        })
    });
    formatter.format(&date).to_string()
}

/// **The weekday names for a calendar's column headers**, indexed Sunday first:
/// CLDR's stand-alone SHORT width (`cccccc`), the width UTS #35
/// designates for calendar column headers — en "Su" … "Sa", de "So." … "Sa.",
/// ja "日" … "土". (The abbreviated width, "Sun", is as long as the wide one in
/// Arabic and overflows a grid column.)
#[cfg_attr(debug_assertions, inline(never))]
pub fn weekday_names(locale: &Locale) -> Rc<[String; 7]> {
    use icu_provider::buf::AsDeserializingBufferProvider;
    let icu_locale = normalized_locale(locale);
    let key = icu_locale.to_string();
    WEEKDAY_NAMES.with(|cache| {
        memoize(cache, key, || {
            let names = crate::format::fallback::construct_over_chain(
                &icu_locale,
                |step| icu_datetime::DateTimeFormatterPreferences::from(step),
                |prefs, provider| {
                    let provider = provider.as_deserializing();
                    let mut names = icu_datetime::pattern::FixedCalendarDateTimeNames::<
                        icu_calendar::Gregorian,
                        E,
                    >::try_new_unstable(&provider, prefs)
                    .map_err(|e| format!("{e:?}"))?;
                    names
                        .load_weekday_names(
                            &provider,
                            icu_datetime::pattern::WeekdayNameLength::StandaloneShort,
                        )
                        .map_err(|e| format!("{e:?}"))?;
                    Ok::<_, String>(names)
                },
            );
            let pattern = icu_datetime::pattern::DateTimePattern::try_from_pattern_str("cccccc")
                .expect("`cccccc` is a valid pattern");
            // 1 March 2026 is a Sunday: the seven days from it are Sunday … Saturday.
            let names: [String; 7] = std::array::from_fn(|i| {
                let day = Date::try_new_gregorian(2026, 3, i as u8 + 1)
                    .expect("1–7 March 2026 are valid dates");
                // Loaded above, so a failure is not expected; its lossy text stands.
                writeable::TryWriteable::try_write_to_string(
                    &names.with_pattern_unchecked(&pattern).format(&day),
                )
                .unwrap_or_else(|(_, lossy)| lossy)
                .into_owned()
            });
            Rc::new(names)
        })
    })
}

/// **The first day of the week** for `locale`. CLDR's week
/// data is keyed by TERRITORY (the blob carries `und-CH`, not `en-CH`), and a
/// territory without an entry of its own takes the world's (`001`, stored as
/// `und`). So with a region the lookup asks `und-<region>`, then `und`; without
/// one, the language's own entry (`en` → Sunday, `ar` → Saturday, `de` →
/// Monday — the language's likely territory), then `und`. A `-u-fw` extension
/// on the locale wins over the data.
pub fn first_weekday(locale: &Locale) -> Weekday {
    use icu_provider::buf::AsDeserializingBufferProvider;
    let icu_locale = normalized_locale(locale);
    let mut chain = Vec::new();
    let mut first = icu_locale.clone();
    first.id.script = None;
    if first.id.region.is_some() {
        first.id.language = icu_locale::subtags::Language::UNKNOWN;
    }
    chain.push(first);
    let mut und = icu_locale.clone();
    und.id.language = icu_locale::subtags::Language::UNKNOWN;
    und.id.script = None;
    und.id.region = None;
    chain.push(und);
    let last = chain.len() - 1;
    for (i, step) in chain.iter().enumerate() {
        let provider = crate::format::fallback::StepProvider::over_blob(i < last);
        let prefs = icu_calendar::week::WeekPreferences::from(step);
        if let Ok(info) = icu_calendar::week::WeekInformation::try_new_unstable(
            &provider.as_deserializing(),
            prefs,
        ) {
            return weekday_from_icu(info.first_weekday);
        }
    }
    // The blob always carries `und`; its absence is a corrupt blob, and the
    // ISO convention (Monday) is the neutral answer.
    Weekday::Monday
}

/// **A civil date, total**: [`format`] for a date the calendar
/// can hold; for one it cannot (a year beyond the calendar's range), the
/// year-month-day in ISO order with the locale's digits. The one fallback — no
/// widget formats a date by hand.
pub(crate) fn format_civil_date(
    year: i32,
    month: u8,
    day: u8,
    locale: &Locale,
    style: DateStyle,
) -> String {
    match Date::try_new_iso(year, month, day) {
        Ok(date) => format(&date, locale, style),
        Err(_) => civil_fallback(year, month, Some(day), locale),
    }
}

/// Year-month(-day) in ISO order with the locale's digits, zero-padded month
/// and day — the out-of-range path of the total doors.
fn civil_fallback(year: i32, month: u8, day: Option<u8>, locale: &Locale) -> String {
    let digits = |n: i128| crate::format::number::format_integer(n, locale, false);
    let two = |n: u8| {
        let s = digits(n as i128);
        if n < 10 {
            format!("{}{s}", digits(0))
        } else {
            s
        }
    };
    let mut out = format!("{}-{}", digits(year as i128), two(month));
    if let Some(day) = day {
        out.push('-');
        out.push_str(&two(day));
    }
    out
}

// ─────────────────────────────────────────────────────────────────────────────
// The time doors (card `w5-116`, pair 2): a time, its fields in the locale's
// order, the hour cycle, and a date with a time. Total: out-of-range fields are
// wrapped into their cycle (the widgets' `normalized()` rule).
// ─────────────────────────────────────────────────────────────────────────────

/// The hour cycle a locale writes times in: read it with
/// [`hour_cycle`] to decide whether a time picker shows a 1–12 hour field plus a
/// day period or a 0–23 hour field; [`time_parts`] already applies it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HourCycle {
    /// 1–12 with a day period (en, ar, en-001).
    H12,
    /// 0–23 (de, fr, ja, en-GB, en-CH).
    H23,
}

/// A field of a formatted time: the kind tag on each
/// [`TimePart`] that [`time_parts`] yields, in the locale's field order, so a
/// caller can style or edit the hour, minute, second and day period separately.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TimeField {
    /// The hour, in the locale's cycle.
    Hour,
    /// The minute.
    Minute,
    /// The second.
    Second,
    /// The day period ("AM" / "PM", "ص" / "م").
    DayPeriod,
}

/// One field of a formatted time, with the text the locale gives it — its
/// digits, its day-period name.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct TimePart {
    /// Which field.
    pub field: TimeField,
    /// The field's text as the locale writes it.
    pub text: String,
}

impl TimePart {
    /// The field `field`, written as `text`.
    pub fn new(field: TimeField, text: impl Into<String>) -> Self {
        TimePart {
            field,
            text: text.into(),
        }
    }
}

/// Per-`(tag, with seconds)` cache of the time formatter.
type TimeCache = RefCell<FormatterMemo<(String, bool), Rc<icu_datetime::NoCalendarFormatter<T>>>>;
/// Per-tag cache of the date-with-time formatter (medium date, minutes).
type DateTimeCache = RefCell<FormatterMemo<(String, DateStyle), Rc<DateTimeFormatter<YMDT>>>>;

thread_local! {
    static TIME_FORMATTERS: TimeCache = const { RefCell::new(FormatterMemo::new()) };
    static DATE_TIME_FORMATTERS: DateTimeCache = const { RefCell::new(FormatterMemo::new()) };
}

#[cfg_attr(debug_assertions, inline(never))]
fn time_formatter_for(locale: &Locale, seconds: bool) -> Rc<icu_datetime::NoCalendarFormatter<T>> {
    let icu_locale = normalized_locale(locale);
    let key = (icu_locale.to_string(), seconds);
    TIME_FORMATTERS.with(|cache| {
        memoize(cache, key, || {
            let precision = if seconds {
                TimePrecision::Second
            } else {
                TimePrecision::Minute
            };
            let formatter = crate::format::fallback::construct_over_chain(
                &icu_locale,
                |step| icu_datetime::DateTimeFormatterPreferences::from(step),
                |prefs, provider| {
                    icu_datetime::NoCalendarFormatter::try_new_with_buffer_provider(
                        provider,
                        prefs,
                        T::medium().with_time_precision(precision),
                    )
                },
            );
            Rc::new(formatter)
        })
    })
}

/// The wall-clock time for `hour:minute(:second)`, each field wrapped into its
/// cycle so every input formats.
fn wrapped_time(hour: u8, minute: u8, second: u8) -> IcuTime {
    let t = Time::from_hms(hour, minute, second);
    IcuTime::try_new(t.hour, t.minute, t.second, 0).expect("the civil family's time is in range")
}

/// **A time of day** as the locale writes it: en "2:05 PM",
/// de "14:05", ar-EG "٢:٠٥ م"; with `second` the seconds too. The hour cycle is
/// the locale's (a `-u-hc` extension wins). Total.
pub(crate) fn format_time(hour: u8, minute: u8, second: Option<u8>, locale: &Locale) -> String {
    let formatter = time_formatter_for(locale, second.is_some());
    formatter
        .format(&wrapped_time(hour, minute, second.unwrap_or(0)))
        .to_string()
}

/// **The fields of a formatted time, in the locale's order**, each with its
/// text: en `[Hour "2", Minute "05", DayPeriod "PM"]`, ja
/// `[Hour "14", Minute "05"]`. The literals between them are not fields.
pub fn time_parts(hour: u8, minute: u8, second: Option<u8>, locale: &Locale) -> Vec<TimePart> {
    use writeable::Writeable as _;
    let formatter = time_formatter_for(locale, second.is_some());
    let formatted = formatter.format(&wrapped_time(hour, minute, second.unwrap_or(0)));
    let mut sink = PartsSink::default();
    // Writing into a String cannot fail.
    let _ = formatted.write_to_parts(&mut sink);
    let mut parts: Vec<(usize, usize, TimeField)> = sink
        .parts
        .iter()
        .filter_map(|&(start, end, part)| {
            let field = if part == icu_datetime::parts::HOUR {
                TimeField::Hour
            } else if part == icu_datetime::parts::MINUTE {
                TimeField::Minute
            } else if part == icu_datetime::parts::SECOND {
                TimeField::Second
            } else if part == icu_datetime::parts::DAY_PERIOD {
                TimeField::DayPeriod
            } else {
                return None;
            };
            Some((start, end, field))
        })
        .collect();
    parts.sort_by_key(|&(start, _, _)| start);
    parts
        .into_iter()
        .map(|(start, end, field)| TimePart {
            field,
            text: sink.text[start..end].to_owned(),
        })
        .collect()
}

/// A `PartsWrite` that records the text and the span of every part.
#[derive(Default)]
struct PartsSink {
    text: String,
    parts: Vec<(usize, usize, writeable::Part)>,
}

impl std::fmt::Write for PartsSink {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        self.text.push_str(s);
        Ok(())
    }
}

impl writeable::PartsWrite for PartsSink {
    type SubPartsWrite = Self;
    fn with_part(
        &mut self,
        part: writeable::Part,
        mut f: impl FnMut(&mut Self::SubPartsWrite) -> std::fmt::Result,
    ) -> std::fmt::Result {
        let start = self.text.len();
        f(self)?;
        self.parts.push((start, self.text.len(), part));
        Ok(())
    }
}

/// **The hour cycle** of `locale`, read from the pattern the
/// locale resolves for a time (`h`/`K` → 12-hour, `H`/`k` → 24-hour; quoted
/// literals skipped). A `-u-hc` extension wins, as it wins in the pattern.
pub fn hour_cycle(locale: &Locale) -> HourCycle {
    let formatter = time_formatter_for(locale, false);
    let pattern = formatter
        .format(&wrapped_time(13, 0, 0))
        .pattern()
        .to_string();
    let mut quoted = false;
    for c in pattern.chars() {
        match c {
            '\'' => quoted = !quoted,
            'h' | 'K' if !quoted => return HourCycle::H12,
            'H' | 'k' if !quoted => return HourCycle::H23,
            _ => {}
        }
    }
    HourCycle::H23
}

/// **A date with a time of day**: the date in `style` (Short,
/// Medium or Long; Full reads as Long) and the time to the minute, as the
/// locale joins them — en "Apr 15, 2026, 9:30 AM". Total: a year beyond the
/// calendar's range prints the civil fallback and the time.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn format_date_time(
    year: i32,
    month: u8,
    day: u8,
    hour: u8,
    minute: u8,
    locale: &Locale,
    style: DateStyle,
) -> String {
    let Ok(date) = Date::try_new_iso(year, month, day) else {
        return format!(
            "{} {}",
            civil_fallback(year, month, Some(day), locale),
            format_time(hour, minute, None, locale)
        );
    };
    let icu_locale = normalized_locale(locale);
    let key = (icu_locale.to_string(), style);
    let formatter = DATE_TIME_FORMATTERS.with(|cache| {
        memoize(cache, key, || {
            let fieldset = match style {
                DateStyle::Short => YMDT::short(),
                DateStyle::Medium => YMDT::medium(),
                DateStyle::Long | DateStyle::Full => YMDT::long(),
            }
            .with_time_precision(TimePrecision::Minute);
            let formatter = crate::format::fallback::construct_over_chain(
                &icu_locale,
                |step| icu_datetime::DateTimeFormatterPreferences::from(step),
                |prefs, provider| {
                    DateTimeFormatter::try_new_with_buffer_provider(provider, prefs, fieldset)
                },
            );
            Rc::new(formatter)
        })
    });
    let time = wrapped_time(hour, minute, 0);
    formatter
        .format(&icu_datetime::input::DateTime { date, time })
        .to_string()
}

#[cfg(test)]
mod zone_database_tests {
    use super::offset_at_instant;

    /// UTC resolves through the PRODUCTION offset path (`offset_at_instant`
    /// -> `openapp_civil::CivilTimeZone::named`), offset 0 at any instant; the
    /// lookup answers UTC before it consults a zone database, which
    /// `openapp_civil`'s own `utc_resolves_without_a_zone_database` pins with
    /// an empty database.
    #[test]
    fn utc_resolves_through_the_production_offset_path() {
        let mut failures = Vec::new();
        for tz in ["UTC", "Etc/UTC", "utc"] {
            for instant in [0_i64, 1_784_116_800, -1_000_000_000] {
                match offset_at_instant(instant, tz) {
                    Ok(offset) if offset.to_seconds() == 0 => {}
                    other => {
                        failures.push(format!("`{tz}` at {instant}: {other:?}, want offset 0"))
                    }
                }
            }
        }
        if offset_at_instant(1_784_116_800, "No/Such_Zone").is_ok() {
            failures.push("an unknown zone resolved".to_owned());
        }
        assert!(failures.is_empty(), "[w5-91 UTC]\n{}", failures.join("\n"));
    }
}
