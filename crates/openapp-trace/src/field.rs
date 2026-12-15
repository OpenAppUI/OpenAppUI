//! Field values attached to spans and events.
//!
//! `FieldValue<'a>` is the borrow-form variant the emit macros build on the
//! stack. Subscribers that need to retain values must copy them — see the
//! `OwnedFieldValue` shape in `test_subscriber.rs`.

use std::fmt;

/// A field value attached to a span or event. Borrowed to avoid allocation
/// at the emit site; subscribers that need to retain values copy them.
///
/// All field values flow through this enum on the hot path. The `Debug`
/// variant carries a `&dyn fmt::Debug` so callers can attach arbitrary
/// types without committing them to one of the numeric or string forms;
/// subscribers that retain the value typically format it via `format!` at
/// capture time (see `OwnedFieldValue::Debug` under the `testing` feature).
pub enum FieldValue<'a> {
    /// Signed 64-bit integer.
    I64(i64),
    /// Unsigned 64-bit integer.
    U64(u64),
    /// Double-precision floating point.
    F64(f64),
    /// Boolean.
    Bool(bool),
    /// Borrowed UTF-8 string.
    Str(&'a str),
    /// Arbitrary value carried as a `&dyn fmt::Debug`. Subscribers that
    /// retain the value should call `format!("{:?}", v)` at capture time.
    Debug(&'a dyn fmt::Debug),
}

impl fmt::Debug for FieldValue<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FieldValue::I64(v) => write!(f, "I64({v})"),
            FieldValue::U64(v) => write!(f, "U64({v})"),
            FieldValue::F64(v) => write!(f, "F64({v})"),
            FieldValue::Bool(v) => write!(f, "Bool({v})"),
            FieldValue::Str(v) => write!(f, "Str({v:?})"),
            FieldValue::Debug(v) => write!(f, "Debug({v:?})"),
        }
    }
}

/// A `(name, value)` pair attached to a span or event. Names are
/// `&'static str` (no per-emit allocation); values borrow per-emit data.
pub type Field<'a> = (&'static str, FieldValue<'a>);

// -- From impls so emit macros can write `("k", v.into())` for common types --

impl From<i64> for FieldValue<'_> {
    fn from(v: i64) -> Self {
        FieldValue::I64(v)
    }
}
impl From<i32> for FieldValue<'_> {
    fn from(v: i32) -> Self {
        FieldValue::I64(i64::from(v))
    }
}
impl From<u64> for FieldValue<'_> {
    fn from(v: u64) -> Self {
        FieldValue::U64(v)
    }
}
impl From<u32> for FieldValue<'_> {
    fn from(v: u32) -> Self {
        FieldValue::U64(u64::from(v))
    }
}
impl From<usize> for FieldValue<'_> {
    fn from(v: usize) -> Self {
        FieldValue::U64(v as u64)
    }
}
impl From<f64> for FieldValue<'_> {
    fn from(v: f64) -> Self {
        FieldValue::F64(v)
    }
}
impl From<f32> for FieldValue<'_> {
    fn from(v: f32) -> Self {
        FieldValue::F64(f64::from(v))
    }
}
impl From<bool> for FieldValue<'_> {
    fn from(v: bool) -> Self {
        FieldValue::Bool(v)
    }
}
impl<'a> From<&'a str> for FieldValue<'a> {
    fn from(v: &'a str) -> Self {
        FieldValue::Str(v)
    }
}
impl<'a> From<&'a String> for FieldValue<'a> {
    fn from(v: &'a String) -> Self {
        FieldValue::Str(v.as_str())
    }
}
// The ONLY producer path into `FieldValue::Debug` (ARCH §15:5757-5773).
// Reached ONLY by an explicit `&dyn fmt::Debug` coercion at the emit site
// (`"k" => (x as &dyn fmt::Debug)`, or a binding already typed
// `&dyn fmt::Debug`). A concrete `&str` still selects `From<&'a str>` and a
// concrete `&String` still selects `From<&'a String>` (both → `Str`), because
// `dyn fmt::Debug` is a DISTINCT concrete type from `str`/`String`. This is
// deliberately NOT a blanket `From<&T: Debug>`: such a blanket would overlap
// `From<&str>`/`From<&String>` (both are themselves `Debug`), breaking
// coherence AND the §15:5865-5874 redaction coupling (string payloads MUST
// stay `Str` so the redactor does not content-scan them; only structured
// non-string payloads route through `Debug`).
impl<'a> From<&'a dyn fmt::Debug> for FieldValue<'a> {
    fn from(v: &'a dyn fmt::Debug) -> Self {
        FieldValue::Debug(v)
    }
}

#[cfg(test)]
mod field_tests {
    use super::*;

    #[test]
    fn from_impls_route_to_correct_variant() {
        let v: FieldValue<'_> = 7_i64.into();
        assert!(matches!(v, FieldValue::I64(7)));
        let v: FieldValue<'_> = 8_u64.into();
        assert!(matches!(v, FieldValue::U64(8)));
        let v: FieldValue<'_> = true.into();
        assert!(matches!(v, FieldValue::Bool(true)));
        let s = "hi";
        let v: FieldValue<'_> = s.into();
        assert!(matches!(v, FieldValue::Str("hi")));
    }
}
