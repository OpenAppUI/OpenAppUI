//! Application-defined numeric spelling, shared by every NumberField path.
use super::{Locale, Number};
use std::rc::Rc;

/// Why a number field's text is not a value; see [`NumberInputError::kind`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NumberInputErrorKind {
    /// The text does not spell a number in the field's locale and policy.
    Unparsable,
    /// The text parsed to an infinite or NaN value.
    NotFinite,
    /// The application's parser refused text it could read (a unit, range or expression rule).
    Rejected,
}
/// Why a number field's text is not a value. [`kind`](Self::kind) says why;
/// [`Display`](std::fmt::Display) gives the localized, actionable message the
/// field shows. Returned by a [`NumberInputPolicy`]'s parser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NumberInputError {
    kind: NumberInputErrorKind,
    message: String,
}
impl NumberInputError {
    /// An error of `kind` carrying `message`, the text the field shows the user.
    pub fn new(kind: NumberInputErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }
    /// Why the text is not a value.
    pub const fn kind(&self) -> NumberInputErrorKind {
        self.kind
    }
    /// The message, as text.
    pub fn message(&self) -> &str {
        &self.message
    }
}
impl std::fmt::Display for NumberInputError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for NumberInputError {}

type Parser<T> = dyn Fn(&str, &Locale) -> Result<T, NumberInputError>;
type Formatter<T> = dyn Fn(T, &Locale, Option<u8>, bool) -> String;

/// Parsing and presentation policy for a numeric field. The stored value remains
/// a primitive number in application-defined canonical units. This policy does
/// not bypass the field's finite-value check, bounds or submission mechanism.
#[derive(Clone)]
pub struct NumberInputPolicy<T: Number> {
    parse: Rc<Parser<T>>,
    format: Rc<Formatter<T>>,
    pub(super) retain_invalid: bool,
}

impl<T: Number> Default for NumberInputPolicy<T> {
    fn default() -> Self {
        Self::new(
            |text, locale| {
                T::parse(text, locale).ok_or_else(|| {
                    NumberInputError::new(
                        NumberInputErrorKind::Unparsable,
                        crate::bundled_i18n::tr!("number-field-invalid-number"),
                    )
                })
            },
            |value, locale, precision, grouped| value.format_with(locale, precision, grouped),
        )
    }
}

impl<T: Number> NumberInputPolicy<T> {
    /// Display a unit suffix while storing a number in that unit. Both `12` and
    /// `12 mm` are accepted by `unit("mm")`; other suffixes are rejected by the
    /// normal locale parser. For unit conversion or expressions, use `new`.
    pub fn unit(unit: impl Into<String>) -> Self {
        let unit = unit.into().trim().to_owned();
        let parse_unit = unit.clone();
        Self::new(
            move |text, locale| {
                let text = text.trim();
                let number = text.strip_suffix(&parse_unit).unwrap_or(text).trim();
                T::parse(number, locale).ok_or_else(|| {
                    NumberInputError::new(
                        NumberInputErrorKind::Unparsable,
                        crate::bundled_i18n::tr!("number-field-invalid-number"),
                    )
                })
            },
            move |value, locale, precision, grouped| {
                let mut number = value.format_with(locale, precision, grouped);
                if !unit.is_empty() {
                    number.reserve(1 + unit.len());
                    number.push(' ');
                    number.push_str(&unit);
                }
                number
            },
        )
    }

    /// Define a pure parser and formatter. `grouped` is false while editing.
    /// Return a localized, actionable error from the parser on invalid input.
    pub fn new(
        parse: impl Fn(&str, &Locale) -> Result<T, NumberInputError> + 'static,
        format: impl Fn(T, &Locale, Option<u8>, bool) -> String + 'static,
    ) -> Self {
        Self {
            parse: Rc::new(parse),
            format: Rc::new(format),
            retain_invalid: false,
        }
    }

    /// Preserve invalid text instead of restoring the last valid spelling.
    /// The bound value and submission events remain unchanged on failure.
    pub fn retain_invalid(mut self, retain: bool) -> Self {
        self.retain_invalid = retain;
        self
    }

    /// Whether invalid text stays in the field ([`Self::retain_invalid`]).
    pub(super) fn retains_invalid(&self) -> bool {
        self.retain_invalid
    }

    /// Parse a finite canonical value. Bounds are enforced by NumberField.
    pub fn parse(&self, text: &str, locale: &Locale) -> Result<T, NumberInputError> {
        let value = (self.parse)(text, locale)?;
        if !value.to_f64().is_finite() {
            return Err(NumberInputError::new(
                NumberInputErrorKind::NotFinite,
                crate::bundled_i18n::tr!("number-field-not-finite"),
            ));
        }
        Ok(value)
    }

    /// Format a canonical value using the same policy as the field.
    pub fn format(
        &self,
        value: T,
        locale: &Locale,
        precision: Option<u8>,
        grouped: bool,
    ) -> String {
        (self.format)(value, locale, precision, grouped)
    }
}
