//! Locale-aware formatting — the `openapp::format` module.
//!
//! Every displayable value goes through one door: [`value`]`(&`[`Value`]`,
//! &locale)` returns the locale-exact string, and [`try_value`] is the checked
//! form that answers `None` instead of degrading. [`Value`] covers numbers,
//! exact integers, dates, months, times, date-times, currency amounts,
//! measurements and relative times; each kind has a
//! constructor ([`Value::number`], [`Value::date`], …).
//!
//! The submodules hold each family's options and the STRUCTURE readers a
//! widget lays out with:
//!
//! - [`number`] — [`number::NumberOptions`], [`number::symbols`] (the locale's
//!   digits and separators) and [`number::plural_category`] (the CLDR
//!   cardinal category).
//! - [`date`] — the civil date/time types, [`DateStyle`], [`ZonedDateTime`]
//!   and [`date::zoned_date_time`] (an instant in a named time zone, with its
//!   real DST offset), plus [`date::weekday_names`], [`date::first_weekday`],
//!   [`date::time_parts`] and [`date::hour_cycle`].
//! - [`currency`] — [`CurrencyCode`] (a validated ISO-4217 code),
//!   [`CurrencyOptions`], [`CurrencyStyle`].
//! - [`unit`](mod@unit) — [`UnitOptions`], [`UnitWidth`].
//! - [`relative_time`] — [`RelativeTimeOptions`], [`RelativeTimeUnit`],
//!   [`RelativeTimeStyle`], [`Numeric`].
//!
//! # Data
//!
//! The formatters read CLDR data from a blob committed with the crate and
//! filtered at build time to the shipped languages {ar, de, en, es, fr, it,
//! ja}. A locale with a region or script (`en-US`, `zh-Hant-TW`) falls back
//! by truncation to its language's data (`en`), keeping any `-u-` extension
//! such as a numbering system.
//!
//! # Totality
//!
//! Numbers, dates and relative times take only a locale and closed enums, so
//! they always format. Currency and measurement values carry a
//! caller-supplied identifier (an ISO-4217 code, a CLDR unit id):
//! [`CurrencyCode`] validates the code at construction and an
//! unknown-but-valid code degrades predictably; an unknown unit makes
//! [`try_value`] answer `None` and [`value`] degrade deterministically.

pub mod currency;
pub mod date;
pub mod number;
pub mod relative_time;
pub mod unit;

// The shared BCP-47 truncation-fallback helper (`en-US` -> `en`, preserving the
// `-u-…` extension), routed through by ALL five formatter families so the
// language-only blob serves region locales without panicking. Crate-internal.
pub(crate) mod fallback;
mod memo;

// The `DateStyle` fieldset presets + the `ZonedDateTime` wrapper, re-exported
// at the `format` surface.
pub use date::{utc_offset, DateStyle, ZonedDateTime};

// The ONE value → string door (`format::value(&Value, &Locale)`).
mod value;
pub use value::{try_value, value, Value};

// The trio's option/identifier types, re-exported at the `format` surface on the
// SAME dual-path contract the date types carry (`format::CurrencyStyle` and
// `format::currency::CurrencyStyle` are the same type). The `format` FUNCTIONS stay
// on their modules — `currency::format` / `unit::format` / `relative_time::format`
// would collide at the umbrella, exactly as `number::format` / `date::format`
// already would.
pub use currency::{CurrencyCode, CurrencyOptions, CurrencyStyle};
pub use relative_time::{Numeric, RelativeTimeOptions, RelativeTimeStyle, RelativeTimeUnit};
pub use unit::{UnitOptions, UnitWidth};
