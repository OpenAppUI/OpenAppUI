//! Relative times: CLDR relative-time formatting (`"3 days ago"` /
//! `"in 3 days"` / `"yesterday"` in English, `"vor 3 Tagen"` in German,
//! `"il y a 3 jours"` in French).
//!
//! A relative time is shown through [`crate::format::value`] with a relative
//! `Value`. The SIGN of the value carries the direction: negative is the past
//! (`-3` days → "3 days ago"), positive is the future (`3` days → "in 3
//! days") — CLDR's own convention. [`RelativeTimeUnit`] and
//! [`RelativeTimeStyle`] are closed enums, so every combination formats;
//! [`Numeric`] chooses between `"1 day ago"` and `"yesterday"`.

use super::memo::{memoize, normalized_locale, FormatterMemo};
use std::cell::RefCell;
use std::rc::Rc;

use icu_experimental::relativetime::options::Numeric as IcuNumeric;
use icu_experimental::relativetime::{
    RelativeTimeFormatter, RelativeTimeFormatterOptions, RelativeTimeFormatterPreferences,
};

use openapp_geo::Locale;

use crate::format::number::{to_decimal_bounded, with_number_of};

/// The time unit a relative offset is expressed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum RelativeTimeUnit {
    /// Seconds — `"in 30 seconds"` / `"now"` (Auto, at 0).
    Second,
    /// Minutes — `"5 minutes ago"`.
    Minute,
    /// Hours — `"in 2 hours"`.
    Hour,
    /// Days — `"3 days ago"` / `"yesterday"` (Auto, at -1).
    Day,
    /// Weeks — `"in 2 weeks"` / `"next week"` (Auto, at +1).
    Week,
    /// Months — `"6 months ago"`.
    Month,
    /// Quarters — `"in 2 quarters"`.
    Quarter,
    /// Years — `"2 years ago"` / `"last year"` (Auto, at -1).
    Year,
}

/// How verbosely the unit is named.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[non_exhaustive]
pub enum RelativeTimeStyle {
    /// The full form — `"3 days ago"` (en). The default.
    #[default]
    Long,
    /// The abbreviated form — `"3 days ago"` / `"3 d. ago"` depending on locale.
    Short,
    /// The narrowest form — `"3d ago"` (en). May be ambiguous, so use it only where
    /// context makes the unit obvious.
    Narrow,
}

/// Whether the numeric value is always spelled out, or replaced by an idiomatic
/// phrase where CLDR has one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[non_exhaustive]
pub enum Numeric {
    /// Always render the number — `-1 day` is `"1 day ago"`, never `"yesterday"`.
    /// The default, and the safe choice for a value the user is expected to read as
    /// a quantity.
    #[default]
    Always,
    /// Use CLDR's idiomatic phrase where one exists — `-1 day` is `"yesterday"`,
    /// `+1 week` is `"next week"`, `0 seconds` is `"now"` — and fall back to the
    /// numeric form otherwise (`-3 days` is still `"3 days ago"`).
    Auto,
}

impl From<Numeric> for IcuNumeric {
    fn from(n: Numeric) -> Self {
        match n {
            Numeric::Always => IcuNumeric::Always,
            Numeric::Auto => IcuNumeric::Auto,
        }
    }
}

/// Options controlling how [`format`] renders a relative time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct RelativeTimeOptions {
    /// How verbosely the unit is named. Default [`RelativeTimeStyle::Long`].
    pub style: RelativeTimeStyle,
    /// Whether to prefer CLDR's idiomatic phrases (`"yesterday"`). Default
    /// [`Numeric::Always`].
    pub numeric: Numeric,
}

impl RelativeTimeOptions {
    /// Long style, always-numeric — the plain
    /// `format(value, unit, locale, RelativeTimeOptions::defaults())` call shape
    /// (identical to [`RelativeTimeOptions::default`], as a `const fn`).
    pub const fn defaults() -> Self {
        RelativeTimeOptions {
            style: RelativeTimeStyle::Long,
            numeric: Numeric::Always,
        }
    }

    /// The given style, always-numeric.
    pub const fn style(style: RelativeTimeStyle) -> Self {
        RelativeTimeOptions {
            style,
            numeric: Numeric::Always,
        }
    }

    /// Prefer CLDR's idiomatic phrases (`"yesterday"` / `"next week"` / `"now"`)
    /// where one exists.
    pub const fn with_numeric(mut self, numeric: Numeric) -> Self {
        self.numeric = numeric;
        self
    }

    /// How verbosely the unit is named.
    pub const fn with_style(mut self, style: RelativeTimeStyle) -> Self {
        self.style = style;
        self
    }
}

thread_local! {
    /// Per-`(normalized tag, style, unit, numeric)` cache of built
    /// [`RelativeTimeFormatter`]s. `numeric` is in the key because ICU bakes the
    /// options bag into the formatter at construction.
    #[allow(clippy::type_complexity)]
    static RELATIVE_TIME_FORMATTERS: RefCell<
        FormatterMemo<(String, RelativeTimeStyle, RelativeTimeUnit, Numeric), Rc<RelativeTimeFormatter>>,
    > = const { RefCell::new(FormatterMemo::new()) };
}

/// Build (or fetch from the per-thread cache) the [`RelativeTimeFormatter`] for a
/// `(locale, style, unit, numeric)`, over the committed blob.
///
/// ICU has no single parameterized constructor here: relative-time data lives in 24
/// separate markers (one per style × unit) with 24 matching constructors, so the
/// dispatch below is the whole 3 × 8 table. Every arm is reachable — the two enums
/// are closed and all 24 markers are baked into the blob — so a miss is a
/// corrupt-blob fault and the panicking `construct_over_chain` is correct.
#[cfg_attr(debug_assertions, inline(never))]
fn formatter_for(
    locale: &Locale,
    style: RelativeTimeStyle,
    unit: RelativeTimeUnit,
    numeric: Numeric,
) -> Rc<RelativeTimeFormatter> {
    let icu_locale = normalized_locale(locale);
    let key = (icu_locale.to_string(), style, unit, numeric);
    RELATIVE_TIME_FORMATTERS.with(|cache| {
        memoize(cache, key, || {
            // `RelativeTimeFormatterOptions` is `#[non_exhaustive]`, so it cannot be
            // built with a struct literal; start from `Default` and set the one field.
            let mut options = RelativeTimeFormatterOptions::default();
            options.numeric = numeric.into();
            // The 3 x 8 constructor table. `construct_over_chain` walks the same
            // truncation fallback the sibling families do (`en-US` -> `en`), so a region
            // locale reaches the shipped language-level blob data.
            macro_rules! build {
                ($ctor:ident) => {
                    crate::format::fallback::construct_over_chain(
                        &icu_locale,
                        |step| RelativeTimeFormatterPreferences::from(step),
                        |prefs, provider| RelativeTimeFormatter::$ctor(provider, prefs, options),
                    )
                };
            }

            use RelativeTimeStyle as S;
            use RelativeTimeUnit as U;
            let formatter = match (style, unit) {
                (S::Long, U::Second) => build!(try_new_long_second_with_buffer_provider),
                (S::Long, U::Minute) => build!(try_new_long_minute_with_buffer_provider),
                (S::Long, U::Hour) => build!(try_new_long_hour_with_buffer_provider),
                (S::Long, U::Day) => build!(try_new_long_day_with_buffer_provider),
                (S::Long, U::Week) => build!(try_new_long_week_with_buffer_provider),
                (S::Long, U::Month) => build!(try_new_long_month_with_buffer_provider),
                (S::Long, U::Quarter) => build!(try_new_long_quarter_with_buffer_provider),
                (S::Long, U::Year) => build!(try_new_long_year_with_buffer_provider),

                (S::Short, U::Second) => build!(try_new_short_second_with_buffer_provider),
                (S::Short, U::Minute) => build!(try_new_short_minute_with_buffer_provider),
                (S::Short, U::Hour) => build!(try_new_short_hour_with_buffer_provider),
                (S::Short, U::Day) => build!(try_new_short_day_with_buffer_provider),
                (S::Short, U::Week) => build!(try_new_short_week_with_buffer_provider),
                (S::Short, U::Month) => build!(try_new_short_month_with_buffer_provider),
                (S::Short, U::Quarter) => build!(try_new_short_quarter_with_buffer_provider),
                (S::Short, U::Year) => build!(try_new_short_year_with_buffer_provider),

                (S::Narrow, U::Second) => build!(try_new_narrow_second_with_buffer_provider),
                (S::Narrow, U::Minute) => build!(try_new_narrow_minute_with_buffer_provider),
                (S::Narrow, U::Hour) => build!(try_new_narrow_hour_with_buffer_provider),
                (S::Narrow, U::Day) => build!(try_new_narrow_day_with_buffer_provider),
                (S::Narrow, U::Week) => build!(try_new_narrow_week_with_buffer_provider),
                (S::Narrow, U::Month) => build!(try_new_narrow_month_with_buffer_provider),
                (S::Narrow, U::Quarter) => build!(try_new_narrow_quarter_with_buffer_provider),
                (S::Narrow, U::Year) => build!(try_new_narrow_year_with_buffer_provider),
            };

            Rc::new(formatter)
        })
    })
}

/// Format a signed relative offset as a locale-aware CLDR string.
///
/// The SIGN of `value` is the direction, per CLDR: negative is the past, positive is
/// the future. So `format(-3.0, Day, en, default)` is `"3 days ago"` and
/// `format(3.0, Day, en, default)` is `"in 3 days"`; in `de` the same pair is
/// `"vor 3 Tagen"` / `"in 3 Tagen"`.
///
/// Plural selection is CLDR's, driven by the same blob as
/// [`crate::format::number::plural_category`] (Q5), so `1 day` / `2 days` and the
/// Arabic six-form split are consistent with the number family.
///
/// With [`Numeric::Auto`], CLDR's idiomatic phrase replaces the number where one
/// exists (`-1` day → `"yesterday"`, `+1` week → `"next week"`, `0` seconds →
/// `"now"`), falling back to the numeric form otherwise. The default
/// ([`Numeric::Always`]) always spells the number out.
///
/// This function is **total** — both enums are closed, so every (style, unit) pair
/// has blob data.
///
/// For a non-finite `value` (`NaN` / `±inf`) the relative-time formatter is bypassed
/// and the Rust [`f64`] debug form is returned verbatim (`"NaN"` / `"inf"` /
/// `"-inf"`) — the same deterministic, locale-independent sentinel
/// [`crate::format::number::format`] uses.
pub(crate) fn format(
    value: f64,
    unit: RelativeTimeUnit,
    locale: &Locale,
    opts: RelativeTimeOptions,
) -> String {
    // Full round-trip precision: a relative offset carries whatever precision the
    // caller supplied (`1.5` hours stays `1.5`), and CLDR's plural rules read the
    // fraction operands (`v`) to pick the form.
    let Some(decimal) = to_decimal_bounded(value, 0, u8::MAX) else {
        // Non-finite fallback (documented above): the Rust debug form.
        return format!("{value}");
    };
    let formatter = formatter_for(locale, opts.style, unit, opts.numeric);
    let text = formatter.format(decimal.clone()).to_string();
    with_number_of(text, &decimal, locale)
}

/// The `RelativeTimeUnit` totality witness, moved here from the conformance
/// test `misc_4::spec_d2_relative_time_format_cldr_table` (api-h2 lane E2):
/// `RelativeTimeUnit` is `#[non_exhaustive]` (P1, a growable formatter
/// argument), so only this crate can still match it without a `_` arm.
#[cfg(test)]
mod unit_totality {
    use super::*;

    /// Every one of the 24 (style x unit) constructor arms of
    /// [`formatter_for`] is REACHABLE and names its OWN unit: a typo in one
    /// arm (wiring `Quarter` to the `Month` constructor, say) shows up as a
    /// string that does not mention the unit. The stem match has no `_` arm,
    /// so a new unit fails to compile HERE until it is added to the sweep.
    #[test]
    fn every_style_by_unit_arm_names_its_own_unit() {
        use RelativeTimeStyle as S;
        use RelativeTimeUnit as U;
        let en: Locale = "en".parse().expect("tag parses to a canonical Locale");
        let units = [
            U::Second,
            U::Minute,
            U::Hour,
            U::Day,
            U::Week,
            U::Month,
            U::Quarter,
            U::Year,
        ];
        for style in [S::Long, S::Short, S::Narrow] {
            for unit in units {
                let s = format(-2.0, unit, &en, RelativeTimeOptions::style(style));
                let stem = match unit {
                    U::Second => "s",
                    U::Minute => "m",
                    U::Hour => "h",
                    U::Day => "d",
                    U::Week => "w",
                    U::Month => "mo",
                    U::Quarter => "q",
                    U::Year => "y",
                };
                assert!(
                    s.contains(stem),
                    "({style:?}, {unit:?}) rendered {s:?}, which does not mention the unit \
                     (expected it to contain {stem:?}) — a mis-wired constructor arm?"
                );
            }
        }
    }
}
