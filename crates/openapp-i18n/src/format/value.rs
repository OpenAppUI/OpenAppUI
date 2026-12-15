//! **The ONE value → string door.**
//!
//! Every value the framework (or an app) displays — a number, a count, a date,
//! a time, a currency amount, a measurement, a relative time — is formatted
//! here, for a [`Locale`]: [`value`]`(&`[`Value`]`, &locale)`. The per-kind
//! formatters that used to be public doors (`number::format`,
//! `date::format_civil_date`, …) are this door's private arms.
//!
//! The STRUCTURE readers stay public, because they answer what a widget lays
//! out, not a string to show: [`date::weekday_names`], [`date::first_weekday`],
//! [`date::time_parts`], [`date::hour_cycle`], [`date::zoned_date_time`],
//! [`number::symbols`], [`number::plural_category`].
//!
//! A percentage has no arm yet: the committed blob carries no CLDR percent
//! data, so a percent readout stays a catalog message
//! whose number goes through this door (`Value::Number`).

use openapp_geo::Locale;

use super::currency::{self, CurrencyCode, CurrencyOptions};
use super::date::{self, CalendarDate, DateStyle, DateTime, Time};
use super::number::{self, NumberOptions};
use super::relative_time::{self, RelativeTimeOptions, RelativeTimeUnit};
use super::unit::{self, UnitOptions};

/// One displayable value. `#[non_exhaustive]`: a new kind (a percent, once
/// the data ships) is a non-breaking addition. Each kind is also
/// `#[non_exhaustive]`, so a new field is non-breaking too: build a value with
/// its constructor ([`Value::number`], [`Value::date`], …); the fields stay
/// public for reading.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// A decimal number, rounded to at most `options.max_fraction_digits`,
    /// padded to `options.min_fraction_digits`, grouped per `options.grouping`.
    /// A non-finite value prints its Rust form (`NaN`, `inf`, `-inf`).
    #[non_exhaustive]
    Number {
        /// The value.
        value: f64,
        /// Fraction bounds and grouping.
        options: NumberOptions,
    },
    /// An integer, exactly (no `f64` round trip), with or without grouping.
    #[non_exhaustive]
    Integer {
        /// The value.
        value: i128,
        /// Group the integer digits (a count, a quantity) or not (a label: a
        /// row header, a day of the month).
        grouping: bool,
    },
    // The date arms carry the civil family (`openapp_civil`,
    // re-exported by `format::date`) — the value a producer already holds.
    /// A calendar date. Total: a date outside the calendar's range (or a
    /// struct literal out of range) prints its fields in the locale's digits.
    #[non_exhaustive]
    Date {
        /// The date.
        date: CalendarDate,
        /// The CLDR length.
        style: DateStyle,
    },
    /// The month that holds `date` (a calendar's title: "March 2026", "März
    /// 2026"). The day is not shown.
    #[non_exhaustive]
    YearMonth {
        /// A date in the month.
        date: CalendarDate,
    },
    /// A time of day in the locale's hour cycle. Out-of-range fields wrap (the
    /// [`Time::from_hms`] rule).
    #[non_exhaustive]
    Time {
        /// The time.
        time: Time,
        /// Show the second (else the time reads to the minute).
        seconds: bool,
    },
    /// A date with a time of day, to the minute (the second is not shown).
    #[non_exhaustive]
    DateTime {
        /// The date and time.
        date_time: DateTime,
        /// The CLDR length of the date part.
        style: DateStyle,
    },
    /// A currency amount.
    #[non_exhaustive]
    Currency {
        /// The amount.
        value: f64,
        /// The ISO 4217 code.
        code: CurrencyCode,
        /// Style and fraction digits.
        options: CurrencyOptions,
    },
    /// A measurement with its CLDR unit identifier (`"kilometer"`, …). An
    /// unknown unit prints the number and the identifier.
    #[non_exhaustive]
    Unit {
        /// The amount.
        value: f64,
        /// The CLDR unit identifier.
        unit: String,
        /// Width and fraction digits.
        options: UnitOptions,
    },
    /// A relative time ("in 3 days", "2 hours ago").
    #[non_exhaustive]
    Relative {
        /// The signed offset in `unit`s.
        value: f64,
        /// The unit.
        unit: RelativeTimeUnit,
        /// Style and numeric form.
        options: RelativeTimeOptions,
    },
}

impl Value {
    /// A [`Value::Number`]: `value` with `options`.
    pub const fn number(value: f64, options: NumberOptions) -> Self {
        Self::Number { value, options }
    }

    /// A [`Value::Integer`]: `value`, digit-grouped or not.
    pub const fn integer(value: i128, grouping: bool) -> Self {
        Self::Integer { value, grouping }
    }

    /// A [`Value::Date`]: `date` at the CLDR length `style`.
    pub const fn date(date: CalendarDate, style: DateStyle) -> Self {
        Self::Date { date, style }
    }

    /// A [`Value::YearMonth`]: the month that holds `date`.
    pub const fn year_month(date: CalendarDate) -> Self {
        Self::YearMonth { date }
    }

    /// A [`Value::Time`]: `time`, with or without its second.
    pub const fn time(time: Time, seconds: bool) -> Self {
        Self::Time { time, seconds }
    }

    /// A [`Value::DateTime`]: `date_time`, its date part at the CLDR length `style`.
    pub const fn date_time(date_time: DateTime, style: DateStyle) -> Self {
        Self::DateTime { date_time, style }
    }

    /// A [`Value::Currency`]: `value` in the currency `code`, with `options`.
    pub const fn currency(value: f64, code: CurrencyCode, options: CurrencyOptions) -> Self {
        Self::Currency {
            value,
            code,
            options,
        }
    }

    /// A [`Value::Unit`]: `value` in the CLDR unit `unit` (`"kilometer"`, …), with `options`.
    pub fn unit(value: f64, unit: impl Into<String>, options: UnitOptions) -> Self {
        Self::Unit {
            value,
            unit: unit.into(),
            options,
        }
    }

    /// A [`Value::Relative`]: `value` `unit`s from now, with `options`.
    pub const fn relative(
        value: f64,
        unit: RelativeTimeUnit,
        options: RelativeTimeOptions,
    ) -> Self {
        Self::Relative {
            value,
            unit,
            options,
        }
    }
}

/// **The door**: `value` formatted for `locale` — the locale's digits,
/// separators, patterns and words. Total: every arm answers a string.
///
/// Read inside a reactive scope with the format locale's signal, a
/// caller re-formats on a live locale switch.
pub fn value(value: &Value, locale: &Locale) -> String {
    match value {
        Value::Number { value, options } => number::format(*value, locale, *options),
        Value::Integer { value, grouping } => number::format_integer(*value, locale, *grouping),
        Value::Date { date, style } => {
            date::format_civil_date(date.year, date.month, date.day, locale, *style)
        }
        Value::YearMonth { date } => date::format_year_month(date.year, date.month, locale),
        Value::Time { time, seconds } => date::format_time(
            time.hour,
            time.minute,
            seconds.then_some(time.second),
            locale,
        ),
        Value::DateTime { date_time, style } => {
            let (date, time) = (date_time.date, date_time.time);
            date::format_date_time(
                date.year,
                date.month,
                date.day,
                time.hour,
                time.minute,
                locale,
                *style,
            )
        }
        Value::Currency {
            value,
            code,
            options,
        } => currency::format(*value, *code, locale, *options),
        Value::Unit {
            value,
            unit,
            options,
        } => unit::format(*value, unit, locale, *options),
        Value::Relative {
            value,
            unit,
            options,
        } => relative_time::format(*value, *unit, locale, *options),
    }
}

/// **The door's fallible twin**: `Some` of exactly what [`value`] answers,
/// `None` where that answer would not be a CLDR string — a [`Value::Unit`]
/// whose unit CLDR does not know, or whose value is not finite ([`value`]
/// degrades those to the number and the raw identifier, or the debug form).
/// For a caller that must tell an unknown unit from a valid one; every other
/// kind is total and answers `Some`.
pub fn try_value(value: &Value, locale: &Locale) -> Option<String> {
    match value {
        Value::Unit {
            value,
            unit,
            options,
        } => unit::try_format(*value, unit, locale, *options),
        other => Some(self::value(other, locale)),
    }
}
