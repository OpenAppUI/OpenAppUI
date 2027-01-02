//! Numbers: CLDR decimal formatting and cardinal plural selection.
//!
//! A number is shown through [`crate::format::value`] with
//! `Value::number(value, `[`NumberOptions`]`)` (fraction bounds and grouping)
//! or `Value::Integer` (exact, no `f64` round trip). This module holds the
//! options and two structure readers:
//!
//! - [`symbols`] — the locale's ten digits, decimal mark and grouping
//!   separator, for a widget that lays out digits itself.
//! - [`plural_category`] — the CLDR **cardinal** category of a value in a
//!   locale, from the same CLDR data the formatters use.
//!
//! # `f64` rounding
//!
//! A value is rounded from its **shortest round-tripping** decimal form, not
//! by scaled-`f64` arithmetic, so `2.675` with at most two fraction digits is
//! `2.68` (CLDR half-away-from-zero), not the binary-artifact `2.67`. A
//! non-finite value prints its Rust form (`"NaN"`, `"inf"`, `"-inf"`), and
//! [`plural_category`] answers [`PluralCategory::Other`] for it.
//!
//! # Threading
//!
//! The CLDR formatters are main-thread only; each built formatter is cached
//! per locale (and grouping), so repeated formatting is cheap.

use super::memo::{memoize, normalized_locale, FormatterMemo};
use std::cell::RefCell;
use std::rc::Rc;

use icu_decimal::input::{Decimal, FloatPrecision};
use icu_decimal::options::{DecimalFormatterOptions, GroupingStrategy};
use icu_decimal::{DecimalFormatter, DecimalFormatterPreferences};
use icu_plurals::{PluralRules, PluralRulesPreferences};
// `icu_decimal` re-exports the `Decimal` input type but NOT the rounding-mode
// enums (D-C4-2); they live in `fixed_decimal` (the SAME crate `Decimal` comes
// from, pinned to the version `icu_decimal 2.2` resolves so the types unify).
use fixed_decimal::{SignedRoundingMode, UnsignedRoundingMode};

use openapp_geo::Locale;

/// CLDR-style options controlling how [`format`] renders a number.
///
/// It carries the two fraction-digit bounds + a grouping toggle. The
/// [`Default`] is "group on, no fraction padding, full round-trip precision" —
/// the plain `format(value, locale, NumberOptions::default())` call shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct NumberOptions {
    /// Pad the fraction with trailing zeros up to this many digits (CLDR
    /// `minimumFractionDigits`). `0` = no padding.
    pub min_fraction_digits: u8,
    /// Round the fraction (half-away-from-zero) at the CLDR
    /// `maximumFractionDigits` position. The sentinel [`u8::MAX`] means "no cap" —
    /// full `f64` round-trip precision (no rounding applied).
    ///
    /// CLDR clamps the effective maximum UP to [`Self::min_fraction_digits`] when
    /// `min > max` (a result can never round to fewer digits than it is required
    /// to pad to). So the value rounds at `max(min, max)` fraction digits, then
    /// pads with trailing zeros up to `min`. For the usual `min <= max` request
    /// the effective cap is just `max`; the clamp only affects an inverted
    /// `min > max` request, which rounds at `min` (not the smaller `max`).
    pub max_fraction_digits: u8,
    /// Whether to insert grouping separators (CLDR `grouping = Auto`). `false`
    /// suppresses separators even past three integer digits.
    pub grouping: bool,
}

impl NumberOptions {
    /// Group on, full round-trip precision, no fraction padding — the plain
    /// `format(value, locale, NumberOptions::defaults())` call shape (identical to
    /// [`NumberOptions::default`], as a `const fn` for use in `const` contexts).
    pub const fn defaults() -> Self {
        NumberOptions {
            min_fraction_digits: 0,
            max_fraction_digits: u8::MAX,
            grouping: true,
        }
    }

    /// Fraction bounds (`min`/`max`) with grouping left on. `max == u8::MAX`
    /// means "no cap" (full round-trip precision).
    pub const fn frac(min: u8, max: u8) -> Self {
        NumberOptions {
            min_fraction_digits: min,
            max_fraction_digits: max,
            grouping: true,
        }
    }

    /// Grouping disabled (no separators even past three integer digits), full
    /// precision, no fraction padding.
    pub const fn no_group() -> Self {
        NumberOptions {
            min_fraction_digits: 0,
            max_fraction_digits: u8::MAX,
            grouping: false,
        }
    }

    /// Whether to insert grouping separators.
    pub const fn with_grouping(mut self, grouping: bool) -> Self {
        self.grouping = grouping;
        self
    }
}

impl Default for NumberOptions {
    /// Group on, full round-trip precision, no fraction padding (delegates to
    /// [`NumberOptions::defaults`]).
    fn default() -> Self {
        NumberOptions::defaults()
    }
}

/// The CLDR cardinal plural category a value falls into for a locale.
///
/// The six CLDR categories; values are produced by [`plural_category`].
/// `ja` yields only [`PluralCategory::Other`]; `en`/`de` split at the integer `1`
/// ([`PluralCategory::One`]); `fr` additionally folds `i ∈ {0,1}` to `One`; `ar`
/// exercises all six (`Zero`/`One`/`Two`/`Few`/`Many`/`Other`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PluralCategory {
    /// CLDR `zero` (e.g. Arabic `0`).
    Zero,
    /// CLDR `one` (the singular form in most languages).
    One,
    /// CLDR `two` (the dual; Arabic `2`).
    Two,
    /// CLDR `few` (e.g. Arabic `n % 100 ∈ 3..=10`).
    Few,
    /// CLDR `many` (e.g. Arabic `n % 100 ∈ 11..=99`).
    Many,
    /// CLDR `other` (the catch-all; the sole form in languages like Japanese).
    Other,
}

impl PluralCategory {
    /// The ICU4X category as this enum. Crate-private: the ICU4X type is not
    /// part of the public API.
    fn from_icu(c: icu_plurals::PluralCategory) -> Self {
        match c {
            icu_plurals::PluralCategory::Zero => PluralCategory::Zero,
            icu_plurals::PluralCategory::One => PluralCategory::One,
            icu_plurals::PluralCategory::Two => PluralCategory::Two,
            icu_plurals::PluralCategory::Few => PluralCategory::Few,
            icu_plurals::PluralCategory::Many => PluralCategory::Many,
            icu_plurals::PluralCategory::Other => PluralCategory::Other,
        }
    }
}

thread_local! {
    /// Per-`(normalized tag, grouping)` cache of built [`DecimalFormatter`]s. The
    /// formatter is `!Send`, so the cache is per-thread; values are handed back
    /// as cheap `Rc` clones.
    static DECIMAL_FORMATTERS: RefCell<FormatterMemo<(String, bool), Rc<DecimalFormatter>>> =
        const { RefCell::new(FormatterMemo::new()) };

    /// Per-tag cache of built cardinal [`PluralRules`]. `PluralRules` is neither
    /// `Send` nor `Clone`, so it is wrapped in an `Rc` inside the per-thread
    /// cache.
    static CARDINAL_RULES: RefCell<FormatterMemo<String, Rc<PluralRules>>> =
        const { RefCell::new(FormatterMemo::new()) };
}

/// Build (or fetch from the per-thread cache) the [`DecimalFormatter`] for a
/// locale + grouping toggle, over the committed blob.
#[cfg_attr(debug_assertions, inline(never))]
fn decimal_formatter_for(locale: &Locale, grouping: bool) -> Rc<DecimalFormatter> {
    let icu_locale = normalized_locale(locale);
    let key = (icu_locale.to_string(), grouping);
    DECIMAL_FORMATTERS.with(|cache| {
        memoize(cache, key, || {
            // `DecimalFormatterOptions` is `#[non_exhaustive]`; build it through the
            // `From<GroupingStrategy>` impl (its only field is `grouping_strategy`).
            let strategy = if grouping {
                GroupingStrategy::Auto
            } else {
                GroupingStrategy::Never
            };
            let options = DecimalFormatterOptions::from(strategy);
            // #8: walk the shared truncation fallback chain (`en-US` -> `en`,
            // preserving `-u-…`) so a region locale reaches the shipped language-level
            // blob data instead of panicking on `Missing data`.
            let formatter = crate::format::fallback::construct_over_chain(
                &icu_locale,
                |step| DecimalFormatterPreferences::from(step),
                |prefs, provider| {
                    DecimalFormatter::try_new_with_buffer_provider(provider, prefs, options)
                },
            );
            Rc::new(formatter)
        })
    })
}

/// Build (or fetch from the per-thread cache) the cardinal [`PluralRules`] for a
/// locale, over the committed blob.
#[cfg_attr(debug_assertions, inline(never))]
fn cardinal_rules_for(locale: &Locale) -> Rc<PluralRules> {
    let icu_locale = normalized_locale(locale);
    let key = icu_locale.to_string();
    CARDINAL_RULES.with(|cache| {
        memoize(cache, key, || {
            // #8: same shared truncation fallback as the decimal formatter — a region
            // locale (`en-US`, `ar-EG`) reaches the shipped `en` / `ar` cardinal rules
            // instead of panicking on `Missing data`.
            let rules = crate::format::fallback::construct_over_chain(
                &icu_locale,
                |step| PluralRulesPreferences::from(step),
                |prefs, provider| {
                    PluralRules::try_new_cardinal_with_buffer_provider(provider, prefs)
                },
            );
            Rc::new(rules)
        })
    })
}

/// Convert an `f64` into a CLDR fixed-decimal, applying the [`NumberOptions`]
/// fraction rounding (at `max(min, max)` fraction digits, half-away-from-zero —
/// the CLDR clamp-max-up rule for `min > max`) and padding (`min_fraction_digits`,
/// trailing zeros) on the `Decimal`, then stripping the sign of a zero-magnitude
/// result (ECMA-402 `signDisplay:auto` — a zero never renders a minus). Returns
/// `None` for a non-finite input (handled by the callers' documented fallback).
fn to_decimal(value: f64, opts: NumberOptions) -> Option<Decimal> {
    to_decimal_bounded(value, opts.min_fraction_digits, opts.max_fraction_digits)
}

/// The fraction-bounds half of [`to_decimal`], shared with the sibling C4 families
/// that carry the same `min`/`max` fraction contract but no grouping toggle
/// ([`crate::format::currency`], [`crate::format::unit`],
/// [`crate::format::relative_time`] — their ICU formatters own their own internal
/// `DecimalFormatter`, so grouping is not ours to set, but the rounding/padding is
/// applied on the `Decimal` we hand them, exactly as here).
///
/// Keeping ONE implementation means the CLDR half-away-from-zero tie rule, the
/// `min > max` clamp, and the ECMA-402 zero-sign strip cannot drift apart between
/// the four families.
pub(crate) fn to_decimal_bounded(
    value: f64,
    min_fraction_digits: u8,
    max_fraction_digits: u8,
) -> Option<Decimal> {
    let opts = NumberOptions {
        min_fraction_digits,
        max_fraction_digits,
        grouping: true, // irrelevant here — grouping lives on the formatter, not the Decimal.
    };
    if !value.is_finite() {
        return None;
    }
    // Shortest round-tripping decimal — NOT scaled-f64 arithmetic (dodges the
    // binary `2.67499…` trap; `2.675` stays `2.675`). `try_from_f64` is infallible
    // for a finite `f64` under `FloatPrecision::RoundTrip`.
    let mut dec = Decimal::try_from_f64(value, FloatPrecision::RoundTrip).unwrap_or_else(|e| {
        panic!("openapp-i18n: finite f64 {value} failed RoundTrip Decimal conversion: {e}")
    });

    // #13 (CLDR fidelity): if `min > max`, CLDR clamps the *maximum* UP to the
    // minimum (the effective cap is `max(min, max)`) — a request can never round
    // to FEWER digits than it is then required to pad to. So round at
    // `effective_max = max(min_fraction_digits, max_fraction_digits)` (the
    // `u8::MAX` sentinel still means "no cap"), THEN pad to `min`. For the common
    // `min <= max` case this is exactly the old `max`; only the previously-invalid
    // `min > max` request changes (it now rounds at `min`, not at the smaller
    // `max`, before padding up to `min`).
    let effective_max = opts.max_fraction_digits.max(opts.min_fraction_digits);

    // Round to at most `effective_max` fraction digits (the `u8::MAX` sentinel =
    // no cap), half-away-from-zero (CLDR's default tie rule — NOT `Decimal::round`'s
    // half-to-even).
    if effective_max != u8::MAX {
        // `position` is the magnitude of the least kept fraction digit: `-max`.
        let position = -(effective_max as i16);
        dec.round_with_mode(
            position,
            SignedRoundingMode::Unsigned(UnsignedRoundingMode::HalfExpand),
        );
    }

    // Card `w7-05` (F1, a w5-88 defect): the rounding above pads the decimal to
    // the rounding position (0.5 → "0.50" at max 2), so the trailing zeros are
    // dropped first and the minimum alone decides how many come back —
    // ECMA-402 / CLDR: `frac(0, 2)` prints 0.5 as "0.5", 9.99 at max 1 as "10".
    dec.absolute.trim_end();
    // Pad trailing zeros up to `min_fraction_digits`.
    if opts.min_fraction_digits > 0 {
        dec.pad_end(-(opts.min_fraction_digits as i16));
    }

    // #12 (ECMA-402 signDisplay:auto — USER RULING): a zero-MAGNITUDE result must
    // never render a minus. `-0.0`, a negative value that rounds to zero
    // (`-0.001 @ frac(0,2)`), and the Arabic ALM+minus case all produce a Decimal
    // whose magnitude is zero but whose sign may still be negative; force it
    // non-negative so the rendered string carries no sign. A genuinely non-zero
    // negative (`-5`, `-2.675`) keeps its sign — only the zero magnitude is
    // stripped.
    if dec.absolute.is_zero() {
        dec.set_sign(fixed_decimal::Sign::None);
    }

    Some(dec)
}

/// Format `value` as a locale-aware CLDR decimal string.
///
/// Returns the exact CLDR string for `locale` — locale-correct grouping
/// separators (en `,`, de `.`, fr `U+202F` narrow NBSP, ja `,`, ar `U+066C`),
/// decimal mark, numbering-system digits — the locale's CLDR default system:
/// `latn` for en / fr / de / ja AND for plain `ar` (measured — plain `ar`
/// is not `arab`), `arab` `U+0660`–`U+0669` for the
/// arab-default regions (`ar-EG`, …) or an explicit `-u-nu-arab` (the Q4
/// `to_icu_locale` bridge carries `-u-nu`; a tag without one resolves to the
/// locale's default system) — and ASCII minus for negatives. Honours `opts`'s
/// fraction bounds: rounds half-away-from-zero to at most `max` fraction
/// digits, drops trailing zeros down to `min` and pads up to `min`
/// (ECMA-402 / CLDR; `frac(0, 2)` prints 0.5 as "0.5") — and the grouping
/// toggle.
///
/// For a non-finite `value` (`NaN` / `±inf`) the locale formatter is bypassed and
/// the Rust [`f64`] debug form is returned verbatim (`"NaN"` / `"inf"` / `"-inf"`)
/// — a deterministic, locale-independent sentinel (the signature returns `String`,
/// not `Result`).
pub(crate) fn format(value: f64, locale: &Locale, opts: NumberOptions) -> String {
    let Some(decimal) = to_decimal(value, opts) else {
        // Non-finite fallback (documented above): the Rust debug form.
        return format!("{value}");
    };
    let formatter = decimal_formatter_for(locale, opts.grouping);
    formatter.format(&decimal).to_string()
}

/// `text`, a phrase around `number`, with the number as
/// `locale` writes it.
///
/// The words of a unit or a relative time are there for a language, not for
/// each of its regions, and their formatter writes the number with the marks and
/// digits of the data it found: `es` for `es-MX`, which has other marks, or `ar`
/// for `ar-EG`, which has other digits.
pub(crate) fn with_number_of(text: String, number: &Decimal, locale: &Locale) -> String {
    let icu_locale = normalized_locale(locale);
    if icu_locale.id.region.is_none() && icu_locale.id.script.is_none() {
        return text;
    }
    let number = number.clone().with_sign(fixed_decimal::Sign::None);
    let written = |locale: &Locale| {
        decimal_formatter_for(locale, true)
            .format(&number)
            .to_string()
    };
    let own = written(locale);
    if text.contains(&own) {
        return text;
    }
    for step in crate::format::fallback::fallback_chain(&icu_locale) {
        let other = written(&Locale::from_bcp47(&step.to_string()));
        if text.contains(&other) {
            return text.replacen(&other, &own, 1);
        }
    }
    text
}

/// **Format an integer exactly** — the same formatter as
/// [`format`], without the `f64` round trip, so an `i64` / `u64` beyond 2^53
/// keeps every digit. Grouping per `grouping`; no fraction.
pub(crate) fn format_integer(value: i128, locale: &Locale, grouping: bool) -> String {
    let formatter = decimal_formatter_for(locale, grouping);
    formatter.format(&Decimal::from(value)).to_string()
}

/// A locale's number symbols as [`format`] writes them: the
/// decimal mark, the grouping mark (`None` for a locale that never groups), and
/// the ten digits of its numbering system (`digits[i]` is the glyph for `i`).
/// The ONE home of these facts: a parser reads them here, never from a table
/// of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct NumberSymbols {
    /// The decimal mark (`.` en, `,` de, `٫` U+066B ar-EG).
    pub decimal: char,
    /// The grouping mark (`,` en, `.` de, `'` de-CH, U+202F fr, U+066C ar-EG).
    pub group: Option<char>,
    /// The numbering system's digits, `digits[i]` for the value `i`.
    pub digits: [char; 10],
}

thread_local! {
    /// Per-tag cache of derived [`NumberSymbols`].
    static SYMBOLS: RefCell<FormatterMemo<String, NumberSymbols>> = const { RefCell::new(FormatterMemo::new()) };
}

/// The number symbols of `locale`, read off the one formatter:
/// the digits of `0`..`9`, the mark [`format`] places inside `1.5`, and the one
/// it places between the thousands of `1234567` when grouping. Cached per
/// locale.
#[cfg_attr(debug_assertions, inline(never))]
pub fn symbols(locale: &Locale) -> NumberSymbols {
    let key = normalized_locale(locale).to_string();
    SYMBOLS.with(|cache| {
        memoize(cache, key, || {
            let mut digits = ['0'; 10];
            for (i, slot) in digits.iter_mut().enumerate() {
                *slot = format_integer(i as i128, locale, false)
                    .chars()
                    .next()
                    .unwrap_or((b'0' + i as u8) as char);
            }
            let is_digit = |c: char| digits.contains(&c);
            let half = format(
                1.5,
                locale,
                NumberOptions {
                    min_fraction_digits: 1,
                    max_fraction_digits: 1,
                    grouping: false,
                },
            );
            let decimal = half
                .chars()
                .find(|c| !is_digit(*c) && !is_bidi_mark(*c))
                .unwrap_or('.');
            let grouped = format_integer(1_234_567, locale, true);
            let group = grouped.chars().find(|c| !is_digit(*c) && !is_bidi_mark(*c));

            NumberSymbols {
                decimal,
                group,
                digits,
            }
        })
    })
}

/// A bidi control a formatted number may carry (LRM / RLM / ALM).
fn is_bidi_mark(c: char) -> bool {
    matches!(c, '\u{200E}' | '\u{200F}' | '\u{061C}')
}

/// The CLDR **cardinal** plural category of `value` in `locale`.
///
/// Drives `icu_plurals::PluralRules` (cardinal) over the SAME committed blob as
/// [`format`] (Q5), deriving the CLDR operands (`n`/`i`/`v`/…) from the
/// shortest-round-tripping [`Decimal`] of `value` — so `fr` `1.5 → One` (`i=1`)
/// and `en` `1.5 → Other` (`v≠0`) split on the same input, `ar` exercises all six
/// forms over its `n % 100` bands, and `ja` is `Other` for every value.
///
/// For a non-finite `value` returns [`PluralCategory::Other`] (the CLDR catch-all).
pub fn plural_category(value: f64, locale: &Locale) -> PluralCategory {
    // Derive operands from the shortest round-tripping decimal (the same `v`/`i`
    // the witness's `Operands::of` reproduces). Full precision — no fraction
    // bounds — so `1.5` keeps `v=1`.
    let Some(decimal) = to_decimal(value, NumberOptions::default()) else {
        return PluralCategory::Other;
    };
    let rules = cardinal_rules_for(locale);
    PluralCategory::from_icu(rules.category_for(&decimal))
}

#[cfg(test)]
mod tests {
    use super::PluralCategory;
    use icu_plurals::PluralCategory as Icu;

    /// Every arm of the crate-private ICU mapping lands on its name-identical
    /// variant, and the six land on six distinct variants: an arm
    /// transposition (Few <-> Many) is caught here even where a locale sweep
    /// tests two bands symmetrically.
    #[test]
    fn from_icu_maps_all_six_arms_one_to_one() {
        let pairs = [
            (Icu::Zero, PluralCategory::Zero),
            (Icu::One, PluralCategory::One),
            (Icu::Two, PluralCategory::Two),
            (Icu::Few, PluralCategory::Few),
            (Icu::Many, PluralCategory::Many),
            (Icu::Other, PluralCategory::Other),
        ];
        for (icu, want) in pairs {
            assert_eq!(
                PluralCategory::from_icu(icu),
                want,
                "{icu:?} must map to {want:?}"
            );
        }
        let mut outs: Vec<PluralCategory> = pairs
            .iter()
            .map(|(icu, _)| PluralCategory::from_icu(*icu))
            .collect();
        outs.sort();
        outs.dedup();
        assert_eq!(
            outs.len(),
            6,
            "the six arms must produce six distinct outputs"
        );
    }
}
