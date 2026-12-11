//! Currency amounts: CLDR currency formatting in one of three
//! [`CurrencyStyle`]s (symbol, narrow symbol, plural-aware name).
//!
//! An amount is shown through [`crate::format::value`] with a currency
//! `Value`. [`CurrencyCode`] is a **validated** ISO-4217 code — the only way to
//! name a currency.
//!
//! # Totality
//!
//! 1. **Ill-formed code** (`"US"`, `"dollars"`, `"€"`): a programming error.
//!    [`CurrencyCode::new`] rejects it with [`I18nError::InvalidCurrencyCode`],
//!    so it never reaches a formatter.
//! 2. **Well-formed but unknown code** (`"XYZ"`): not an error. The symbol and
//!    narrow styles render the code as its own symbol (`XYZ 12.00`); the name
//!    style, which needs per-currency data, **degrades to the symbol style**.
//!
//! No input panics, and no input silently produces a wrong-but-plausible
//! string.
//!
//! # Fraction digits — CLDR-correct by default, not hard-coded 2
//!
//! JPY and KRW take 0 fraction digits, BHD/KWD/TND take 3.
//! [`CurrencyOptions::fraction_digits`] is an `Option<u8>` whose `None` (the
//! default) means **"the currency's CLDR default"** (`¥1,235` for JPY,
//! `$1,234.57` for USD, three digits for BHD); `Some(n)` pins the digits
//! explicitly.

use super::memo::{memoize, normalized_locale, FormatterMemo};
use std::cell::RefCell;
use std::rc::Rc;
use std::str::FromStr;

use icu_experimental::dimension::currency::formatter::{
    CurrencyFormatter, CurrencyFormatterPreferences,
};
use icu_experimental::dimension::currency::long_formatter::LongCurrencyFormatter;
use icu_experimental::dimension::currency::options::{CurrencyFormatterOptions, Width};
use icu_experimental::dimension::currency::CurrencyCode as IcuCurrencyCode;
use icu_experimental::dimension::provider::currency::fractions::{
    CurrencyFractionsV1, FractionInfo,
};
use icu_provider::buf::AsDeserializingBufferProvider;
use icu_provider::prelude::*;
use tinystr::TinyAsciiStr;

use openapp_geo::Locale;

use crate::error::I18nError;
use crate::format::number::to_decimal_bounded;

/// A validated ISO-4217 currency code — exactly three ASCII letters (`USD`, `EUR`,
/// `JPY`).
///
/// Constructed ONLY through [`CurrencyCode::new`] / [`FromStr`], both of which
/// reject an ill-formed string. That is deliberate: it is what lets [`format`] take
/// a `CurrencyCode` (not a `&str`) and be total, with no panicking or
/// silently-wrong path for garbage input.
///
/// The code is normalized to UPPERCASE at construction (`"usd"` and `"USD"` are the
/// same currency; CLDR keys on the uppercase form), so two `CurrencyCode`s that name
/// the same currency compare equal.
///
/// An **unknown-but-well-formed** code (e.g. `XYZ`) is accepted — it is not this
/// type's job to police the ISO registry, and CLDR renders an unknown code as its
/// own symbol.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CurrencyCode(TinyAsciiStr<3>);

impl CurrencyCode {
    /// Validate `code` as an ISO-4217 currency code (exactly three ASCII letters),
    /// normalizing it to uppercase.
    ///
    /// # Errors
    ///
    /// [`I18nError::InvalidCurrencyCode`] if `code` is not exactly three ASCII
    /// letters.
    pub fn new(code: &str) -> Result<Self, I18nError> {
        let invalid = || I18nError::InvalidCurrencyCode {
            code: code.to_string(),
        };
        // Reject before `TinyAsciiStr` sees it: `try_from_str` would also accept
        // digits/punctuation (any 3 ASCII bytes), which are not currency codes.
        if code.len() != 3 || !code.bytes().all(|b| b.is_ascii_alphabetic()) {
            return Err(invalid());
        }
        let tiny = TinyAsciiStr::<3>::try_from_str(code).map_err(|_| invalid())?;
        Ok(CurrencyCode(tiny.to_ascii_uppercase()))
    }

    /// The uppercase three-letter code (`"USD"`).
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }

    /// The icu-side newtype this wraps.
    fn to_icu(self) -> IcuCurrencyCode {
        IcuCurrencyCode(self.0)
    }
}

impl FromStr for CurrencyCode {
    type Err = I18nError;

    fn from_str(s: &str) -> Result<Self, I18nError> {
        CurrencyCode::new(s)
    }
}

impl std::fmt::Display for CurrencyCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// How the currency is named in the rendered string: the locale's standard
/// symbol (the default), the narrow symbol or the full plural-aware display
/// name. An input of [`CurrencyOptions`], so an app passes it to a
/// currency formatter or to a chart axis built with `AxisFormat::currency(..)`
/// and never matches on it; a later release may add a style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
#[non_exhaustive]
pub enum CurrencyStyle {
    /// The locale's standard currency symbol — `$1,234.57` (en), `1 234,57 $US`
    /// (fr). The default.
    #[default]
    Symbol,
    /// The narrow symbol, which drops the disambiguating prefix — `$1,234.57` even
    /// in a locale where the standard symbol is `US$`. May be ambiguous between
    /// currencies, so use it only where context makes the currency obvious.
    Narrow,
    /// The full, plural-aware display name — `1,234.57 US dollars` / `1.00 US
    /// dollar` (en). Selects the CLDR plural form from the value.
    ///
    /// This is the one style that needs per-code extended data. For a code CLDR has
    /// no long name for, it degrades to [`CurrencyStyle::Symbol`] (see the module
    /// doc) rather than failing.
    Name,
}

/// Options controlling how [`format`] renders a currency amount.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct CurrencyOptions {
    /// How the currency is named. Default [`CurrencyStyle::Symbol`].
    pub style: CurrencyStyle,
    /// Fraction digits to round/pad to.
    ///
    /// `None` (the default) means **the currency's CLDR default** — 2 for most, but
    /// 0 for JPY/KRW and 3 for BHD/KWD/TND. `Some(n)` pins it explicitly (e.g.
    /// `Some(0)` for a whole-currency-units display).
    pub fraction_digits: Option<u8>,
}

impl CurrencyOptions {
    /// Symbol style, CLDR-default fraction digits for the currency — the plain
    /// `format(value, code, locale, CurrencyOptions::defaults())` call shape
    /// (identical to [`CurrencyOptions::default`], as a `const fn`).
    pub const fn defaults() -> Self {
        CurrencyOptions {
            style: CurrencyStyle::Symbol,
            fraction_digits: None,
        }
    }

    /// The given style, with CLDR-default fraction digits.
    pub const fn style(style: CurrencyStyle) -> Self {
        CurrencyOptions {
            style,
            fraction_digits: None,
        }
    }

    /// Pin the fraction digits, overriding the currency's CLDR default.
    pub const fn with_fraction_digits(mut self, digits: u8) -> Self {
        self.fraction_digits = Some(digits);
        self
    }

    /// How the currency is named.
    pub const fn with_style(mut self, style: CurrencyStyle) -> Self {
        self.style = style;
        self
    }
}

thread_local! {
    /// Per-`(normalized tag, width)` cache of `Symbol`/`Narrow` formatters.
    static CURRENCY_FORMATTERS: RefCell<FormatterMemo<(String, Width), Rc<CurrencyFormatter>>> =
        const { RefCell::new(FormatterMemo::new()) };

    /// Per-`(normalized tag, code)` cache of `Name` formatters. Keyed by the code
    /// too: ICU bakes the currency code into `LongCurrencyFormatter` at
    /// construction, so one instance serves exactly one currency.
    ///
    /// The value is `Option`: `None` memoizes "CLDR has no long name for this code
    /// in this locale", so a repeated miss does not re-walk the fallback chain and
    /// re-hit the provider on every call.
    #[allow(clippy::type_complexity)]
    static LONG_CURRENCY_FORMATTERS: RefCell<FormatterMemo<(String, CurrencyCode), Option<Rc<LongCurrencyFormatter>>>> =
        const { RefCell::new(FormatterMemo::new()) };

    /// Per-code cache of the CLDR default fraction digits. `CurrencyFractionsV1` is
    /// a SINGLETON marker (fraction digits are a property of the currency, not the
    /// locale), so this is keyed by code alone and shared across every locale.
    static CURRENCY_FRACTIONS: RefCell<FormatterMemo<CurrencyCode, u8>> = const { RefCell::new(FormatterMemo::new()) };
}

/// Map the public style onto the icu `Width` for the `Symbol`/`Narrow` formatter.
/// [`CurrencyStyle::Name`] has no `Width` (it is a different ICU formatter); it maps
/// to `Short`, which is what the `Name` style falls back to on a data miss.
fn width_of(style: CurrencyStyle) -> Width {
    match style {
        CurrencyStyle::Narrow => Width::Narrow,
        CurrencyStyle::Symbol | CurrencyStyle::Name => Width::Short,
    }
}

/// Build (or fetch from the per-thread cache) the `Symbol`/`Narrow` formatter.
#[cfg_attr(debug_assertions, inline(never))]
fn currency_formatter_for(locale: &Locale, width: Width) -> Rc<CurrencyFormatter> {
    let icu_locale = normalized_locale(locale);
    let key = (icu_locale.to_string(), width);
    CURRENCY_FORMATTERS.with(|cache| {
        memoize(cache, key, || {
            let options = CurrencyFormatterOptions::from(width);
            // Same truncation fallback the number/date families walk (`en-US` -> `en`),
            // so a region locale reaches the shipped language-level blob data. A miss
            // here IS a corrupt-blob fault (the locale set is closed), so the panicking
            // `construct_over_chain` is correct.
            let formatter = crate::format::fallback::construct_over_chain(
                &icu_locale,
                |step| CurrencyFormatterPreferences::from(step),
                |prefs, provider| {
                    CurrencyFormatter::try_new_with_buffer_provider(provider, prefs, options)
                },
            );
            Rc::new(formatter)
        })
    })
}

/// Build (or fetch from the per-thread cache) the `Name` formatter for a code.
///
/// Returns `None` when CLDR has no long display name for `code` — an ordinary,
/// expected miss for an unknown-but-well-formed code, NOT a blob fault. So this
/// routes through the FALLIBLE `try_construct_over_chain` and the caller degrades
/// to `Symbol`. The `None` is memoized so a repeated miss stays cheap.
#[cfg_attr(debug_assertions, inline(never))]
fn long_currency_formatter_for(
    locale: &Locale,
    code: CurrencyCode,
) -> Option<Rc<LongCurrencyFormatter>> {
    let icu_locale = normalized_locale(locale);
    let key = (icu_locale.to_string(), code);
    LONG_CURRENCY_FORMATTERS.with(|cache| {
        memoize(cache, key, || {
            let icu_code = code.to_icu();

            crate::format::fallback::try_construct_over_chain(
                &icu_locale,
                |step| CurrencyFormatterPreferences::from(step),
                |prefs, provider| {
                    LongCurrencyFormatter::try_new_with_buffer_provider(provider, prefs, &icu_code)
                },
            )
            .ok()
            .map(Rc::new)
        })
    })
}

/// The CLDR default fraction digits for `code` (2 for most currencies, 0 for
/// JPY/KRW, 3 for BHD/KWD/TND), read off the singleton `CurrencyFractionsV1` marker
/// in the committed blob.
///
/// Falls back to the table's own `default` entry (2) for a code the table does not
/// list — which is exactly CLDR's contract for an unlisted currency.
#[cfg_attr(debug_assertions, inline(never))]
fn default_fraction_digits(code: CurrencyCode) -> u8 {
    CURRENCY_FRACTIONS.with(|cache| memoize(cache, code, || load_fraction_info(code).digits))
}

/// Load the [`FractionInfo`] for `code` out of the singleton fractions marker.
///
/// The marker is locale-independent, so this is a `DataRequest::default()` (the
/// singleton request). `as_deserializing()` adapts the blob `BufferProvider` into a
/// typed `DataProvider` — ICU's `CurrencyFormatter` never reads this marker itself,
/// so we load it directly.
///
/// # Panics
///
/// Panics if the singleton marker is absent from the committed blob — that is a
/// build-artifact fault (the datagen `FILTER_SPEC` bakes `CurrencyFractionsV1` in),
/// identical in kind to the missing-locale-data panic the number/date families take.
/// It is NOT reachable from any caller input: an unlisted CODE is a normal miss
/// handled by the table's `default` entry, not a missing marker.
fn load_fraction_info(code: CurrencyCode) -> FractionInfo {
    let provider = crate::data_provider::provider();
    let response: DataResponse<CurrencyFractionsV1> = provider
        .as_deserializing()
        .load(DataRequest::default())
        .expect(
            "committed blob must carry the singleton CurrencyFractionsV1 marker (baked by the \
             datagen FILTER_SPEC); its absence is a corrupt-blob fault",
        );
    let fractions = response.payload.get();
    fractions
        .fractions
        .get_copied(&code.0.to_unvalidated())
        .unwrap_or(fractions.default)
}

/// Format `value` as a locale-aware CLDR currency string.
///
/// Renders the exact CLDR string for `locale` — symbol placement, grouping
/// separators, decimal mark, numbering-system digits, and sign all follow the
/// locale, and the currency is named per `opts.style`.
///
/// The amount is rounded (CLDR half-away-from-zero) and padded to
/// `opts.fraction_digits`, defaulting to **the currency's own CLDR digit count** —
/// so `format(1234.567, JPY, en, default)` is `¥1,235` (0 digits) while the same
/// call for `USD` is `$1,234.57` (2 digits).
///
/// This function is **total**: [`CurrencyCode`] is validated at construction, the
/// `Symbol`/`Narrow` styles render an unknown code as its own symbol (CLDR's own
/// contract), and the `Name` style degrades to `Symbol` when CLDR has no long name
/// for the code. No input panics; no input silently produces a wrong string.
///
/// For a non-finite `value` (`NaN` / `±inf`) the currency formatter is bypassed and
/// the Rust [`f64`] debug form is returned verbatim (`"NaN"` / `"inf"` / `"-inf"`) —
/// the same deterministic, locale-independent sentinel
/// [`crate::format::number::format`] uses.
pub(crate) fn format(
    value: f64,
    code: CurrencyCode,
    locale: &Locale,
    opts: CurrencyOptions,
) -> String {
    // Short-circuit the non-finite sentinel BEFORE touching the blob. Resolving the
    // CLDR fraction digits is a data load, and for a NaN/inf input its result is
    // thrown away — so doing it first would be pure waste, and would make this family
    // the only one whose non-finite path depends on CLDR data at all (the sibling
    // `unit` / `relative_time` families short-circuit before any load).
    if !value.is_finite() {
        return format!("{value}");
    }
    let digits = opts
        .fraction_digits
        .unwrap_or_else(|| default_fraction_digits(code));
    // Round AND pad to the same digit count: money renders a fixed number of
    // fraction digits ($1,234.50, never $1,234.5).
    let Some(decimal) = to_decimal_bounded(value, digits, digits) else {
        // Unreachable for a finite value (`to_decimal_bounded` only returns `None` for
        // a non-finite one, handled above), but kept as the total fallback rather than
        // an `expect` — the sentinel is the same either way.
        return format!("{value}");
    };

    if opts.style == CurrencyStyle::Name {
        if let Some(long) = long_currency_formatter_for(locale, code) {
            // Bound to a local, not returned as a tail/return expression: ICU's
            // `format_fixed_decimal` hands back a `Writeable` that BORROWS both the
            // formatter and the `Decimal`, and those borrows must end before the
            // owning locals drop.
            let rendered = long.format_fixed_decimal(&decimal).to_string();
            return rendered;
        }
        // CLDR has no long display name for this code — degrade to the symbol
        // style, which renders the code itself. Deterministic, and pinned by a
        // witness.
    }

    let icu_code = code.to_icu();
    let formatter = currency_formatter_for(locale, width_of(opts.style));
    formatter
        .format_fixed_decimal(&decimal, &icu_code)
        .to_string()
}
