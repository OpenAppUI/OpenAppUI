//! The typed cell value of `#[derive(ModelRow)]`-generated rows and `RowsModel<R>`.
//!
//! [`CellValue`] is the `Item` every generated `cell()` returns and every
//! `TableView::cell_template(|_, _, value: &CellValue| …)` consumes.
//!
//! # Typed, not stringly
//!
//! A typed `Int(25)` cell can be right-aligned or sorted numerically by a view;
//! a stringly cell cannot. The conversion surface is an **explicit, per-type**
//! [`From`] set (not a blanket impl): an unsupported field type therefore has
//! **no** `From<…> for CellValue` in scope, so the derive's emitted
//! `field.into()` is a compile error, not a silent stringly or `Any` fallback.
//!
//! # Lossy integers are rejected on purpose
//!
//! `u64`, `i128`, and `u128` exceed `i64`'s positive range, so converting them
//! into [`CellValue::Int`] would silently truncate. This module therefore
//! provides **no** `From` impl for those three — a field of one of those types
//! fails to convert at compile time, and the field is narrowed to a lossless
//! type instead.

use core::fmt;

/// The typed value of one table cell.
///
/// Exhaustive: a `match` on a `CellValue` names every variant, so a variant
/// added later is a compile error at every downstream `match`, never a silent
/// `_ =>` arm.
///
/// Construct via the explicit per-type [`From`] impls
/// (e.g. `CellValue::from(25i32) == CellValue::Int(25)`); render via `Display`
/// ([`fmt::Display`]); branch on the variant family via
/// [`kind`](CellValue::kind).
#[derive(Clone, Debug, PartialEq)]
pub enum CellValue {
    /// A textual cell.
    Text(String),
    /// An integer cell. The integer family (`i8`/`i16`/`i32`/`i64`/`u8`/`u16`/
    /// `u32`) widens losslessly into `i64`.
    Int(i64),
    /// A floating-point cell. `f32` widens losslessly into `f64`.
    Float(f64),
    /// A boolean cell.
    Bool(bool),
}

/// A lightweight, `Copy` tag for [`CellValue::kind`].
///
/// Lets a view branch on the variant *family* without owning or matching the
/// payload — e.g. right-align + numeric-sort `Int`/`Float`, left-align the
/// rest. Exhaustive like [`CellValue`], with one family per `CellValue`
/// variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellKind {
    /// The [`CellValue::Text`] family.
    Text,
    /// The [`CellValue::Int`] family.
    Int,
    /// The [`CellValue::Float`] family.
    Float,
    /// The [`CellValue::Bool`] family.
    Bool,
}

impl CellValue {
    /// Compare scalars only when their kinds agree. NaN and unlike kinds
    /// have no ordering; there is no implicit numeric conversion.
    pub fn partial_cmp_same_kind(&self, other: &Self) -> Option<core::cmp::Ordering> {
        match (self, other) {
            (Self::Text(a), Self::Text(b)) => a.partial_cmp(b),
            (Self::Int(a), Self::Int(b)) => a.partial_cmp(b),
            (Self::Float(a), Self::Float(b)) => a.partial_cmp(b),
            (Self::Bool(a), Self::Bool(b)) => a.partial_cmp(b),
            _ => None,
        }
    }

    /// The [`CellKind`] family of this value.
    ///
    /// A view can `match value.kind()` to choose alignment or a sort key without
    /// owning the payload:
    ///
    /// ```
    /// use openapp_model::{CellValue, CellKind};
    /// assert_eq!(CellValue::Int(25).kind(), CellKind::Int);
    /// assert_eq!(CellValue::Text("hi".into()).kind(), CellKind::Text);
    /// ```
    pub fn kind(&self) -> CellKind {
        match self {
            CellValue::Text(_) => CellKind::Text,
            CellValue::Int(_) => CellKind::Int,
            CellValue::Float(_) => CellKind::Float,
            CellValue::Bool(_) => CellKind::Bool,
        }
    }
}

/// Faithful, non-`Debug` rendering for a view that wants a string
/// (`value.to_string()` inside a `cell_template`) without forcing the *stored*
/// cell to be stringly (DD-D):
///
/// - `Text` renders the string as-is (no surrounding quotes).
/// - `Int` / `Float` delegate to their own `Display`.
/// - `Bool` renders the lowercase Rust literal `"true"` / `"false"`.
impl fmt::Display for CellValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CellValue::Text(s) => f.write_str(s),
            CellValue::Int(n) => fmt::Display::fmt(n, f),
            CellValue::Float(x) => fmt::Display::fmt(x, f),
            CellValue::Bool(b) => fmt::Display::fmt(b, f),
        }
    }
}

// --- Integer family → Int(i64). Each source widens losslessly into i64 -------
//
// `u64` / `i128` / `u128` are DELIBERATELY ABSENT (DD-C): they exceed `i64`'s
// positive range, so a `From` impl would silently truncate. A field of one of
// those types fails to convert at compile time — that is the typed-not-stringly
// proof (W-22.3), not an oversight.

impl From<i8> for CellValue {
    fn from(n: i8) -> Self {
        CellValue::Int(i64::from(n))
    }
}

impl From<i16> for CellValue {
    fn from(n: i16) -> Self {
        CellValue::Int(i64::from(n))
    }
}

impl From<i32> for CellValue {
    fn from(n: i32) -> Self {
        CellValue::Int(i64::from(n))
    }
}

impl From<i64> for CellValue {
    fn from(n: i64) -> Self {
        CellValue::Int(n)
    }
}

impl From<u8> for CellValue {
    fn from(n: u8) -> Self {
        CellValue::Int(i64::from(n))
    }
}

impl From<u16> for CellValue {
    fn from(n: u16) -> Self {
        CellValue::Int(i64::from(n))
    }
}

impl From<u32> for CellValue {
    fn from(n: u32) -> Self {
        // `u32::MAX < i64::MAX`, so this widening is lossless.
        CellValue::Int(i64::from(n))
    }
}

// --- Float family → Float(f64). `f32` widens losslessly into `f64` -----------

impl From<f32> for CellValue {
    fn from(x: f32) -> Self {
        CellValue::Float(f64::from(x))
    }
}

impl From<f64> for CellValue {
    fn from(x: f64) -> Self {
        CellValue::Float(x)
    }
}

// --- Bool → Bool(bool) -------------------------------------------------------

impl From<bool> for CellValue {
    fn from(b: bool) -> Self {
        CellValue::Bool(b)
    }
}

// --- Text → Text(String). Each source clones/owns into `String` --------------

impl From<String> for CellValue {
    fn from(s: String) -> Self {
        CellValue::Text(s)
    }
}

impl From<&str> for CellValue {
    fn from(s: &str) -> Self {
        CellValue::Text(s.to_owned())
    }
}

impl From<&String> for CellValue {
    fn from(s: &String) -> Self {
        CellValue::Text(s.clone())
    }
}
