//! Measurements: CLDR measurement-unit formatting in one of three
//! [`UnitWidth`]s (long, short, narrow).
//!
//! A measurement is shown through [`crate::format::value`] with a unit
//! `Value` carrying a CLDR unit identifier (`"meter"`, `"kilometer"`,
//! `"hour"`, `"liter"`, `"byte"`, …). Plural forms (`1 hour` / `2 hours`, the
//! Arabic six-form split) agree with [`crate::format::number::plural_category`].
//!
//! # Unit identifiers are an open set
//!
//! CLDR defines hundreds of units and a typo (`"metre"`, `"hours"`) is an
//! ordinary mistake, so an unknown unit never panics:
//! [`crate::format::try_value`] answers `None` for it, and
//! [`crate::format::value`] degrades it to the formatted number followed by
//! the raw identifier (`"12 story-point"`).

use super::memo::{memoize, normalized_locale, FormatterMemo};
use std::cell::RefCell;
use std::rc::Rc;

use icu_experimental::dimension::units::formatter::{UnitsFormatter, UnitsFormatterPreferences};
use icu_experimental::dimension::units::options::{UnitsFormatterOptions, Width};

use openapp_geo::Locale;

use crate::format::number::{self, to_decimal_bounded, NumberOptions};

/// How verbosely a measurement unit is named: the full name, the abbreviation
/// (the default, matching ICU) or the narrowest form. An input of
/// [`UnitOptions`], so an app passes it to a unit formatter or to a chart axis
/// built with `AxisFormat::unit(..)` and never matches on it; a later release
/// may add a width.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
#[non_exhaustive]
pub enum UnitWidth {
    /// The full name — `1 hour` / `2 hours` (en), `2 Stunden` (de).
    Long,
    /// The abbreviation — `2 hr` (en). The default, matching ICU.
    #[default]
    Short,
    /// The narrowest form — `2h` (en). May be ambiguous, so use it only where
    /// context makes the unit obvious.
    Narrow,
}

impl From<UnitWidth> for Width {
    fn from(w: UnitWidth) -> Self {
        match w {
            UnitWidth::Long => Width::Long,
            UnitWidth::Short => Width::Short,
            UnitWidth::Narrow => Width::Narrow,
        }
    }
}

/// Options controlling how [`format`] renders a measured value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct UnitOptions {
    /// How verbosely the unit is named. Default [`UnitWidth::Short`].
    pub width: UnitWidth,
    /// Pad the fraction with trailing zeros up to this many digits (CLDR
    /// `minimumFractionDigits`). `0` = no padding.
    pub min_fraction_digits: u8,
    /// Round the fraction (half-away-from-zero) at this many digits. The sentinel
    /// [`u8::MAX`] means "no cap" — full `f64` round-trip precision.
    ///
    /// The same CLDR clamp rule [`crate::format::number::NumberOptions`] documents
    /// applies: an inverted `min > max` request rounds at `min`.
    pub max_fraction_digits: u8,
}

impl UnitOptions {
    /// Short width, full round-trip precision, no fraction padding — the plain
    /// `format(value, unit, locale, UnitOptions::defaults())` call shape (identical
    /// to [`UnitOptions::default`], as a `const fn`).
    pub const fn defaults() -> Self {
        UnitOptions {
            width: UnitWidth::Short,
            min_fraction_digits: 0,
            max_fraction_digits: u8::MAX,
        }
    }

    /// The given width, full round-trip precision, no fraction padding.
    pub const fn width(width: UnitWidth) -> Self {
        UnitOptions {
            width,
            min_fraction_digits: 0,
            max_fraction_digits: u8::MAX,
        }
    }

    /// Pin the fraction bounds (`min`/`max`). `max == u8::MAX` means "no cap".
    pub const fn with_fraction_digits(mut self, min: u8, max: u8) -> Self {
        self.min_fraction_digits = min;
        self.max_fraction_digits = max;
        self
    }

    /// How verbosely the unit is named.
    pub const fn with_width(mut self, width: UnitWidth) -> Self {
        self.width = width;
        self
    }
}

impl Default for UnitOptions {
    fn default() -> Self {
        UnitOptions::defaults()
    }
}

thread_local! {
    /// Per-`(normalized tag, unit, width)` cache of built [`UnitsFormatter`]s.
    ///
    /// Keyed by OUR [`UnitWidth`], not icu's `Width` — the icu enum implements
    /// neither `Hash` nor `Eq`, so it cannot be a map key. The two are 1:1, so the
    /// key is exact either way.
    ///
    /// The value is `Option`: `None` memoizes "CLDR has no display names for this
    /// unit", so a repeated unknown unit does not re-walk the fallback chain and
    /// re-hit the provider on every call.
    #[allow(clippy::type_complexity)]
    static UNIT_FORMATTERS: RefCell<
        FormatterMemo<(String, String, UnitWidth), Option<Rc<UnitsFormatter>>>,
    > = const { RefCell::new(FormatterMemo::new()) };
}

/// Build (or fetch from the per-thread cache) the [`UnitsFormatter`] for a
/// `(locale, unit, width)`, over the committed blob.
///
/// Returns `None` when CLDR has no display names for `unit` — an ordinary,
/// caller-caused miss (the unit set is open), NOT a blob fault. So this routes
/// through the FALLIBLE `try_construct_over_chain` rather than the panicking
/// `construct_over_chain` the closed-world `number`/`date` families use.
#[cfg_attr(debug_assertions, inline(never))]
fn unit_formatter_for(locale: &Locale, unit: &str, width: UnitWidth) -> Option<Rc<UnitsFormatter>> {
    let icu_locale = normalized_locale(locale);
    let key = (icu_locale.to_string(), unit.to_string(), width);
    UNIT_FORMATTERS.with(|cache| {
        memoize(cache, key, || {
            let options = UnitsFormatterOptions::from(Width::from(width));

            crate::format::fallback::try_construct_over_chain(
                &icu_locale,
                |step| UnitsFormatterPreferences::from(step),
                |prefs, provider| {
                    UnitsFormatter::try_new_with_buffer_provider(provider, prefs, unit, options)
                },
            )
            .ok()
            .map(Rc::new)
        })
    })
}

/// Format `value` with a CLDR measurement unit — the **checked** path.
///
/// Returns `Some(s)` with the locale-exact CLDR string (locale-correct number
/// rendering, plural-selected unit name, and unit placement) for a unit CLDR knows,
/// and `None` for one it does not (a typo like `"metre"`, or a unit outside CLDR).
///
/// Use this wherever an unknown unit must be distinguishable from a valid one.
/// [`format`] is the convenience wrapper that degrades instead.
///
/// For a non-finite `value` (`NaN` / `±inf`) this returns `None` — there is no
/// meaningful CLDR rendering of a non-finite measurement. (Note this differs from
/// [`crate::format::number::format`], which has a `String` return and so falls back
/// to the debug form; here the `Option` lets the caller see it.)
pub(crate) fn try_format(
    value: f64,
    unit: &str,
    locale: &Locale,
    opts: UnitOptions,
) -> Option<String> {
    let decimal = to_decimal_bounded(value, opts.min_fraction_digits, opts.max_fraction_digits)?;
    let formatter = unit_formatter_for(locale, unit, opts.width)?;
    let text = formatter.format_fixed_decimal(&decimal).to_string();
    Some(number::with_number_of(text, &decimal, locale))
}

/// Format `value` with a CLDR measurement unit — the **convenience** path.
///
/// Identical to [`try_format`] for any unit CLDR knows. For an unknown unit it
/// DEGRADES rather than failing: it renders the locale-formatted number, a space,
/// and the raw unit identifier verbatim (`"12 story-point"`). For a non-finite `value`
/// it returns the Rust [`f64`] debug form (`"NaN"` / `"inf"` / `"-inf"`), matching
/// [`crate::format::number::format`].
///
/// The degraded string is deterministic and legible, but it is NOT a CLDR string —
/// the unit is not pluralized, not translated, and not placed per the locale. If
/// that distinction matters to the caller, use [`try_format`].
pub(crate) fn format(value: f64, unit: &str, locale: &Locale, opts: UnitOptions) -> String {
    if let Some(s) = try_format(value, unit, locale, opts) {
        return s;
    }
    // Degraded path: an unknown unit, or a non-finite value. Render the number
    // through the locale number formatter (which owns the non-finite sentinel) and
    // append the raw identifier.
    let number = number::format(
        value,
        locale,
        NumberOptions::frac(opts.min_fraction_digits, opts.max_fraction_digits),
    );
    if value.is_finite() {
        format!("{number} {unit}")
    } else {
        // A non-finite value has no unit-bearing rendering; the sentinel alone is
        // the honest answer (and matches `number::format`).
        number
    }
}
