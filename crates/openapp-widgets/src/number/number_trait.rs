//! The [`Number`] trait and its implementations for `f32`, `f64`, `i32`, `i64`,
//! `isize`, `u32`, `u64` and `usize`.
//!
//! The trait shape:
//!
//! ```text
//! pub trait Number: Copy + PartialOrd + 'static {
//!     fn parse(s: &str, locale: &Locale) -> Option<Self>;
//!     fn format(&self, locale: &Locale, precision: Option<u8>) -> String;
//!     fn step_by(&self, step: Self) -> Self;
//!     fn clamp_to(&self, min: Self, max: Self) -> Self;
//! }
//! ```
//!
//! The 8 implementations cover `f32`, `f64`, `i32`, `i64`, `u32`, `u64`, `isize`,
//! `usize`. Integer impls saturate on overflow (no wraparound). Float impls
//! strip trailing zeros when `precision == None`; honor exact precision when
//! `precision == Some(p)`.
//!
//! ## One number formatter
//!
//! Every impl formats through `openapp_i18n::format::number` — the formatter a
//! label uses — for its locale, region included (de-CH `1'234.5`, ar-EG
//! Arabic-Indic digits), integers exactly (`format_integer`, no `f64` round
//! trip). Parsing reads the locale's own symbols
//! (`openapp_i18n::format::number::symbols`): its decimal mark is the decimal
//! point, its grouping mark is stripped — so the grouped German `1.234` is 1234.

use openapp_geo::Locale;

/// Numeric type bound for [`crate::NumberField`].
///
/// The trait is `Copy + PartialOrd + 'static` so the widget can store
/// a `Signal<T>` and mutate via [`Signal::set`](openapp_signals::Signal::set)
/// (which requires `Clone`; `Copy` implies it). The four required
/// methods are:
///
/// - [`Self::parse`] — locale-aware string → number; `None` on invalid
///   input (e.g. non-numeric chars, out-of-range exponent).
/// - [`Self::format`] — number → locale-aware string. `precision` is
///   honored by floats only; integer impls ignore it (return the
///   decimal-integer textual form).
/// - [`Self::step_by`] — increment/decrement helper for the
///   NumberField stepper / scroll-wheel handler. Integer impls
///   saturate on overflow (no wraparound).
/// - [`Self::clamp_to`] — restrict the value to `[min, max]`. Pure
///   `PartialOrd` comparison.
///
/// Sealed: the framework implements it for the primitive numbers, and a new
/// item may land on it in any release.
pub trait Number: sealed::Sealed + Copy + PartialOrd + 'static {
    /// The type's natural lower sentinel — the UNBOUNDED default `min`
    /// [`crate::NumberField`] seeds when the caller sets no `.min(..)`.
    /// The smallest representable finite value (`i32::MIN`, `f32::MIN`,
    /// …); a clamp against it is a no-op lower bound. Replaces the old
    /// degenerate `min == seed` default that silently pinned the value.
    const MIN: Self;

    /// The type's natural upper sentinel — the UNBOUNDED default `max`
    /// [`crate::NumberField`] seeds when the caller sets no `.max(..)`.
    /// The largest representable finite value (`i32::MAX`, `f32::MAX`,
    /// …); a clamp against it is a no-op upper bound.
    const MAX: Self;

    /// The per-type step UNIT — the default stepper / scroll increment
    /// [`crate::NumberField`] uses when the caller sets no `.step(..)`.
    /// `1` for integers, `1.0` for floats. Replaces the old
    /// zero-magnitude `step == seed` default that froze the steppers.
    const UNIT: Self;

    /// Parse `s` per `locale`. Returns `None` for any input the
    /// underlying [`std::str::FromStr`] rejects after locale-specific
    /// normalization.
    fn parse(s: &str, locale: &Locale) -> Option<Self>;

    /// Format this value per `locale` through the one formatter
    /// (`openapp_i18n::format::number`), grouped or not. Integer impls ignore
    /// `precision`; float impls honor it (`Some(2)` → exactly 2 decimal
    /// places; `None` → the shortest form that reads back the same value).
    fn format_with(&self, locale: &Locale, precision: Option<u8>, grouping: bool) -> String;

    /// The value as it shows at rest — grouped, as a label beside it shows it
    /// [`crate::NumberField`] shows it UNGROUPED while it is
    /// being edited ([`Self::format_with`] with `grouping: false`).
    fn format(&self, locale: &Locale, precision: Option<u8>) -> String {
        self.format_with(locale, precision, true)
    }

    /// Saturating step. `self + step` with overflow-clamped semantics:
    /// integer impls saturate at type extrema; float impls return
    /// `f32::INFINITY` / `f64::INFINITY` for overflow (already the
    /// IEEE-754 default).
    fn step_by(&self, step: Self) -> Self;

    /// Saturating DOWN-step — the decrement mirror of [`Self::step_by`].
    /// `self - step` with underflow-clamped semantics: integer impls
    /// saturate at the type minimum (`saturating_sub`); float impls
    /// return `-∞` for underflow (the IEEE-754 default). The
    /// NumberField clamps post-step, so a bare (unbounded-min) field
    /// steps down by a real `step` (50 → 49) instead of snapping to the
    /// type minimum.
    fn step_down_by(&self, step: Self) -> Self;

    /// Clamp to `[min, max]` via [`PartialOrd`]. If `min > max` the
    /// behavior is unspecified (caller error — the NumberField
    /// builder validates `min <= max` at construction).
    fn clamp_to(&self, min: Self, max: Self) -> Self;

    /// Lossy widening to `f64` for the AccessKit
    /// navigable numeric carrier ([`openapp_a11y::AxNumeric`]). Integer
    /// impls cast (`i64`/`u64` past 2^53 lose precision — acceptable for
    /// an AT announcement); float impls widen exactly (`f32`) or
    /// pass-through (`f64`). Used by `NumberField::accessibility` to publish
    /// the value/min/max/step range alongside the formatted string.
    fn to_f64(&self) -> f64;

    /// INBOUND counterpart to [`Self::to_f64`]: narrow an accesskit
    /// `Action::SetValue` payload (`f64`) back to `Self`. Used by
    /// `NumberField::accessibility_adjust_value` to apply an AT-driven
    /// `AxValueAction::SetValue`. Float impls narrow (`f32`) or pass through
    /// (`f64`); integer impls ROUND to the nearest integer and saturate at the
    /// type extrema (Rust's `f64 as {int}` cast is saturating since 1.45, and a
    /// negative value narrows to `0` for unsigned types). The caller passes a
    /// finite `f64` (the runtime guards non-finite payloads) and clamps the
    /// result into the field's `[min, max]`.
    fn from_f64(v: f64) -> Self;
}

// ─────────────────────────────────────────────────────────────────────
// Float impls — f32, f64
// ─────────────────────────────────────────────────────────────────────

/// The most decimals a step result is rounded to: a float holds no more.
const STEP_DECIMALS: usize = 17;

/// `raw`, the sum or difference of `operands`, at the most decimals either
/// operand is written with: 0.1 + 0.2 steps to 0.3, not 0.30000000000000004.
fn decimal_step<F: std::str::FromStr + std::fmt::Display>(raw: F, operands: [&F; 2]) -> F {
    let decimals = operands
        .map(|v| v.to_string().split_once('.').map_or(0, |(_, d)| d.len()))
        .into_iter()
        .fold(0, usize::max);
    if decimals > STEP_DECIMALS {
        return raw;
    }
    format!("{raw:.decimals$}").parse().unwrap_or(raw)
}

/// Fold a locale-typed numeric string back to the ASCII form
/// [`std::str::FromStr`] accepts, reading the locale's OWN
/// symbols (`openapp_i18n::format::number::symbols`): its digits → ASCII, its
/// decimal mark → `.`, its grouping mark (and the spaces / apostrophes that
/// stand for it) stripped, bidi controls and `_` stripped. An ASCII `.` is also
/// a decimal point where the locale's decimal mark is neither `.` nor its group
/// is `.` (an `ar-EG` field accepts ASCII-typed `1234.5`); under `de` a `.` is
/// the grouping mark, so `1.234` is 1234. Any other character is kept and
/// fails the parse.
fn normalize_for_parse(s: &str, locale: &Locale) -> String {
    let s = s.trim();
    let sym = openapp_i18n::format::number::symbols(locale);
    let spacey = |c: char| matches!(c, ' ' | '\u{00A0}' | '\u{202F}' | '\u{2009}');
    let apostrophe = |c: char| matches!(c, '\'' | '\u{2019}');
    let is_group = |c: char| match sym.group {
        Some(g) if spacey(g) => spacey(c),
        Some(g) if apostrophe(g) => apostrophe(c),
        Some(g) => c == g,
        None => false,
    };
    let is_decimal =
        |c: char| c == sym.decimal || (c == '.' && sym.decimal != '.' && sym.group != Some('.'));
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_ascii_digit() {
            out.push(c);
        } else if let Some(i) = sym.digits.iter().position(|&g| g == c) {
            out.push((b'0' + i as u8) as char);
        } else if is_decimal(c) {
            out.push('.');
        } else if is_group(c)
            || c == '_'
            || matches!(
                c,
                '\u{200E}' | '\u{200F}' | '\u{061C}' | '\u{2066}'..='\u{2069}'
            )
        {
            continue;
        } else if c == '-' || c == '\u{2212}' {
            out.push('-');
        } else {
            out.push(c);
        }
    }
    out
}

/// The fraction bounds for `precision`: exactly `p` digits, or the shortest
/// form that reads back the same value.
fn fraction(precision: Option<u8>, grouping: bool) -> openapp_i18n::format::number::NumberOptions {
    let (min, max) = precision.map_or((0, u8::MAX), |p| (p, p));
    openapp_i18n::format::number::NumberOptions::frac(min, max).with_grouping(grouping)
}

mod sealed {
    /// The seal of [`super::Number`]: the primitive numbers below.
    pub trait Sealed {}
}

impl sealed::Sealed for f32 {}
impl sealed::Sealed for f64 {}

impl Number for f32 {
    const MIN: Self = f32::MIN;
    const MAX: Self = f32::MAX;
    const UNIT: Self = 1.0;

    fn parse(s: &str, locale: &Locale) -> Option<Self> {
        let normalized = normalize_for_parse(s, locale);
        normalized.parse::<f32>().ok().filter(|v| v.is_finite())
    }

    fn format_with(&self, locale: &Locale, precision: Option<u8>, grouping: bool) -> String {
        // Through the f32's own shortest decimal form, so `3.14_f32` stays
        // "3.14" rather than its f64 widening's 3.140000104904175.
        let value = format!("{self}").parse::<f64>().unwrap_or(*self as f64);
        openapp_i18n::format::value(
            &openapp_i18n::format::Value::number(value, fraction(precision, grouping)),
            locale,
        )
    }

    fn step_by(&self, step: Self) -> Self {
        // f32 step — IEEE-754 overflow → ±∞.
        // The widget clamps post-step; the saturating-to-finite
        // behavior is the consumer's clamp_to call site.
        decimal_step(self + step, [self, &step])
    }

    fn step_down_by(&self, step: Self) -> Self {
        // IEEE-754 underflow → -∞ (clamped post-step).
        decimal_step(self - step, [self, &step])
    }

    fn clamp_to(&self, min: Self, max: Self) -> Self {
        if self < &min {
            min
        } else if self > &max {
            max
        } else {
            *self
        }
    }

    fn to_f64(&self) -> f64 {
        *self as f64
    }

    fn from_f64(v: f64) -> Self {
        v as f32
    }
}

impl Number for f64 {
    const MIN: Self = f64::MIN;
    const MAX: Self = f64::MAX;
    const UNIT: Self = 1.0;

    fn parse(s: &str, locale: &Locale) -> Option<Self> {
        let normalized = normalize_for_parse(s, locale);
        normalized.parse::<f64>().ok().filter(|v| v.is_finite())
    }

    fn format_with(&self, locale: &Locale, precision: Option<u8>, grouping: bool) -> String {
        openapp_i18n::format::value(
            &openapp_i18n::format::Value::number(*self, fraction(precision, grouping)),
            locale,
        )
    }

    fn step_by(&self, step: Self) -> Self {
        decimal_step(self + step, [self, &step])
    }

    fn step_down_by(&self, step: Self) -> Self {
        decimal_step(self - step, [self, &step])
    }

    fn clamp_to(&self, min: Self, max: Self) -> Self {
        if self < &min {
            min
        } else if self > &max {
            max
        } else {
            *self
        }
    }

    fn to_f64(&self) -> f64 {
        *self
    }

    fn from_f64(v: f64) -> Self {
        v
    }
}

// ─────────────────────────────────────────────────────────────────────
// Integer impls — i32, i64, u32, u64, isize, usize
// ─────────────────────────────────────────────────────────────────────

macro_rules! impl_number_signed {
    ($t:ty) => {
        impl sealed::Sealed for $t {}
        impl Number for $t {
            const MIN: Self = <$t>::MIN;
            const MAX: Self = <$t>::MAX;
            const UNIT: Self = 1;

            fn parse(s: &str, locale: &Locale) -> Option<Self> {
                let normalized = normalize_for_parse(s, locale);
                // Integer impls reject decimal separators entirely —
                // typing `3.14` into an i32 NumberField is invalid.
                if normalized.contains('.') {
                    return None;
                }
                normalized.parse::<$t>().ok()
            }

            fn format_with(
                &self,
                locale: &Locale,
                _precision: Option<u8>,
                grouping: bool,
            ) -> String {
                // Exactly, through the one formatter (no f64 round trip).
                openapp_i18n::format::value(
                    &openapp_i18n::format::Value::integer(*self as i128, grouping),
                    locale,
                )
            }

            fn step_by(&self, step: Self) -> Self {
                self.saturating_add(step)
            }

            fn step_down_by(&self, step: Self) -> Self {
                self.saturating_sub(step)
            }

            fn clamp_to(&self, min: Self, max: Self) -> Self {
                if *self < min {
                    min
                } else if *self > max {
                    max
                } else {
                    *self
                }
            }

            fn to_f64(&self) -> f64 {
                *self as f64
            }

            fn from_f64(v: f64) -> Self {
                // Round to nearest; `f64 as {int}` saturates at the type
                // extrema (Rust ≥1.45), so an out-of-range AT payload clamps
                // rather than wraps/UB.
                v.round() as $t
            }
        }
    };
}

macro_rules! impl_number_unsigned {
    ($t:ty) => {
        impl sealed::Sealed for $t {}
        impl Number for $t {
            const MIN: Self = <$t>::MIN;
            const MAX: Self = <$t>::MAX;
            const UNIT: Self = 1;

            fn parse(s: &str, locale: &Locale) -> Option<Self> {
                let normalized = normalize_for_parse(s, locale);
                if normalized.contains('.') {
                    return None;
                }
                normalized.parse::<$t>().ok()
            }

            fn format_with(
                &self,
                locale: &Locale,
                _precision: Option<u8>,
                grouping: bool,
            ) -> String {
                openapp_i18n::format::value(
                    &openapp_i18n::format::Value::integer(*self as i128, grouping),
                    locale,
                )
            }

            fn step_by(&self, step: Self) -> Self {
                self.saturating_add(step)
            }

            fn step_down_by(&self, step: Self) -> Self {
                self.saturating_sub(step)
            }

            fn clamp_to(&self, min: Self, max: Self) -> Self {
                if *self < min {
                    min
                } else if *self > max {
                    max
                } else {
                    *self
                }
            }

            fn to_f64(&self) -> f64 {
                *self as f64
            }

            fn from_f64(v: f64) -> Self {
                // Round to nearest; `f64 as {uint}` saturates (a negative
                // value narrows to `0`, an over-range value to the max).
                v.round() as $t
            }
        }
    };
}

impl_number_signed!(i32);
impl_number_signed!(i64);
impl_number_signed!(isize);
impl_number_unsigned!(u32);
impl_number_unsigned!(u64);
impl_number_unsigned!(usize);

#[cfg(test)]
// The `3.14` literals below are deliberate format/parse round-trip TEST
// DATA (they must render to "3.14" / "3,14"), not an approximation of
// `std::f32::consts::PI` — suppress clippy 1.96 approx_constant for the
// module rather than perturb the asserted strings.
#[allow(clippy::approx_constant)]
mod tests {
    use super::*;
    use std::str::FromStr;

    /// en-US (`.` decimal, latn digits) — migrated from the retired
    /// `Locale::EnUs` stand-in to the geo BCP-47 type.
    fn en() -> Locale {
        Locale::from_str("en-US").expect("en-US is a valid BCP-47 tag")
    }

    /// fr-FR (`,` decimal via CLDR) — migrated from the retired
    /// `Locale::EuropeanComma` stand-in. CLDR fr-FR keeps
    /// the `,` decimal mark byte-for-byte for the simple `"3,14"` case.
    fn fr() -> Locale {
        Locale::from_str("fr-FR").expect("fr-FR is a valid BCP-47 tag")
    }

    // SEAM-TEST-TAXONOMY: cell=D2×L1; kind=mechanism-witness; mechanism=p4-14-number-f32-roundtrip-enus
    #[test]
    fn f32_roundtrip_enus() {
        let v: f32 = 3.14;
        let s = v.format(&en(), Some(2));
        assert_eq!(s, "3.14");
        let parsed = f32::parse(&s, &en()).unwrap();
        assert!((parsed - v).abs() < 1e-6);
    }

    // SEAM-TEST-TAXONOMY: cell=D2×L1; kind=mechanism-witness; mechanism=p4-14-number-f32-roundtrip-european-comma
    #[test]
    fn f32_roundtrip_european_comma() {
        let v: f32 = 3.14;
        let s = v.format(&fr(), Some(2));
        assert_eq!(s, "3,14");
        let parsed = f32::parse(&s, &fr()).unwrap();
        assert!((parsed - v).abs() < 1e-6);
    }

    // SEAM-TEST-TAXONOMY: cell=D2×L1; kind=mechanism-witness; mechanism=p4-14-number-f32-strip-trailing-zeros
    #[test]
    fn f32_strip_trailing_zeros_when_no_precision() {
        let v: f32 = 3.0;
        assert_eq!(v.format(&en(), None), "3");
        let w: f32 = 3.5;
        assert_eq!(w.format(&en(), None), "3.5");
    }

    // SEAM-TEST-TAXONOMY: cell=D2×L1; kind=mechanism-witness; mechanism=p4-14-number-i32-rejects-decimal
    #[test]
    fn i32_rejects_decimal() {
        assert_eq!(i32::parse("3.14", &en()), None);
        assert_eq!(i32::parse("42", &en()), Some(42));
    }

    // SEAM-TEST-TAXONOMY: cell=D2×L1; kind=mechanism-witness; mechanism=p4-14-number-i32-saturating-step
    #[test]
    fn i32_saturating_step() {
        let v: i32 = i32::MAX;
        assert_eq!(v.step_by(1), i32::MAX);
        let w: i32 = i32::MIN;
        assert_eq!(w.step_by(-1), i32::MIN);
    }

    // SEAM-TEST-TAXONOMY: cell=D2×L1; kind=mechanism-witness; mechanism=p4-14-number-clamp-to-bounds
    #[test]
    fn clamp_to_bounds() {
        let v: i32 = 100;
        assert_eq!(v.clamp_to(0, 50), 50);
        assert_eq!(v.clamp_to(0, 200), 100);
        assert_eq!((-5_i32).clamp_to(0, 50), 0);
        let f: f32 = 5.0;
        assert_eq!(f.clamp_to(0.0, 3.0), 3.0);
    }

    // SEAM-TEST-TAXONOMY: cell=D2×L1; kind=mechanism-witness; mechanism=p4-14-number-thousands-separator-stripped
    #[test]
    fn thousands_separator_stripped() {
        // en-US: `,` is a grouping separator (not the `.` decimal mark) →
        // stripped on parse.
        assert_eq!(i32::parse("1,234,567", &en()), Some(1_234_567));
        // fr-FR: `,` IS the CLDR decimal separator; the first `,` becomes the
        // decimal point. "3,14" → "3.14" → fails for i32 (has a decimal point).
        assert_eq!(i32::parse("3,14", &fr()), None);
        // u64 large value with underscores (Rust integer literal style).
        assert_eq!(u64::parse("1_234_567", &en()), Some(1_234_567));
    }

    // SEAM-TEST-TAXONOMY: cell=D2×L1; kind=mechanism-witness; mechanism=p4-14-number-all-eight-types-compile
    #[test]
    fn all_eight_types_compile_with_number_trait() {
        // Compile-check that each of the 8 named v0.1 numeric types
        // implements `Number`. Type-erasure via a generic helper that
        // requires the trait.
        fn require_number<T: Number>(v: T) -> T {
            v.clamp_to(v, v)
        }
        let _: f32 = require_number(0.0_f32);
        let _: f64 = require_number(0.0_f64);
        let _: i32 = require_number(0_i32);
        let _: i64 = require_number(0_i64);
        let _: u32 = require_number(0_u32);
        let _: u64 = require_number(0_u64);
        let _: isize = require_number(0_isize);
        let _: usize = require_number(0_usize);
    }
}
