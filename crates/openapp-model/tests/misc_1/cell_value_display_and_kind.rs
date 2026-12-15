//! W-22.2 — exact `Display` strings + `kind()` → `CellKind` mapping.
//!
//! Band-aid-immune observable: the *exact rendered string* (DD-D) and the
//! *introspected `CellKind`* (DD-E) — never a bool. `is_red: true`: this is GREEN
//! against the DD-D `Display` (Text as-is / Int·Float via their own `Display` /
//! Bool → `"true"`/`"false"`) and the DD-E `kind()` mapping, but goes RED under
//! wrong-fixes:
//!   - a `Display` that `Debug`-formats would render `Bool(true)` → `"Bool(true)"`
//!     or `Text("hi")` → `"\"hi\""` (quoted), failing the exact-string asserts;
//!   - a `kind()` returning a constant or the wrong tag fails the kind asserts.

use openapp_model::{CellKind, CellValue};

#[test]
fn display_renders_exact_strings_not_debug() {
    // Text renders the string as-is — NOT the `Debug` quoted form `"\"hi\""`.
    assert_eq!(CellValue::Text("hi".into()).to_string(), "hi");
    // An empty text renders to an empty string.
    assert_eq!(CellValue::Text(String::new()).to_string(), "");

    // Int delegates to `i64`'s own `Display`, including the sign.
    assert_eq!(CellValue::Int(25).to_string(), "25");
    assert_eq!(CellValue::Int(-7).to_string(), "-7");
    assert_eq!(CellValue::Int(0).to_string(), "0");

    // Float delegates to `f64`'s own `Display`.
    assert_eq!(CellValue::Float(3.5).to_string(), "3.5");

    // Bool renders the lowercase Rust literal — NOT `"Bool(true)"`.
    assert_eq!(CellValue::Bool(true).to_string(), "true");
    assert_eq!(CellValue::Bool(false).to_string(), "false");
}

#[test]
fn kind_maps_each_variant_to_its_family() {
    assert_eq!(CellValue::Int(0).kind(), CellKind::Int);
    assert_eq!(CellValue::Text(String::new()).kind(), CellKind::Text);
    assert_eq!(CellValue::Float(0.0).kind(), CellKind::Float);
    assert_eq!(CellValue::Bool(false).kind(), CellKind::Bool);
}

#[test]
fn kind_is_not_a_constant() {
    // A `kind()` that returned a single constant tag would satisfy at most one
    // of the four above; pin that the mapping discriminates by gathering all
    // four distinct kinds from four distinct values.
    let kinds = [
        CellValue::Text("x".into()).kind(),
        CellValue::Int(1).kind(),
        CellValue::Float(1.0).kind(),
        CellValue::Bool(true).kind(),
    ];
    assert_eq!(
        kinds,
        [
            CellKind::Text,
            CellKind::Int,
            CellKind::Float,
            CellKind::Bool
        ]
    );
}
