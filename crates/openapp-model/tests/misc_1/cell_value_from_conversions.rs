//! W-22.1 — explicit-`From`-set captured-by-value variant assertions.
//!
//! Band-aid-immune observable: each assertion *constructs* a `CellValue` via the
//! explicit per-type `From` impl (DD-B) and compares it to the expected variant
//! payload by value — never a bool the code sets. Before p5m-22 lands `CellValue`
//! these conversions are a compile error, so `is_red: false` (compile-then-behave
//! per the P5.0.2 §3.4 greenfield doctrine).
//!
//! Greening mechanism: the explicit per-type `From` impls widen the source into
//! the variant payload (`i32` → `Int(i64)`, `f32` → `Float(f64)`, `&str` →
//! `Text(String)`, …). The captured variant is the observable.

use openapp_model::CellValue;

#[test]
fn integer_family_converts_to_int_variant() {
    // Signed integers widen losslessly into `Int(i64)`.
    assert_eq!(CellValue::from(25i8), CellValue::Int(25));
    assert_eq!(CellValue::from(25i16), CellValue::Int(25));
    assert_eq!(CellValue::from(25i32), CellValue::Int(25));
    assert_eq!(CellValue::from(25i64), CellValue::Int(25));
    // Negative values survive the widening (not a `u*`-style wrap).
    assert_eq!(CellValue::from(-7i32), CellValue::Int(-7));

    // Unsigned integers up to `u32` widen losslessly into `Int(i64)`.
    assert_eq!(CellValue::from(25u8), CellValue::Int(25));
    assert_eq!(CellValue::from(25u16), CellValue::Int(25));
    assert_eq!(CellValue::from(25u32), CellValue::Int(25));

    // The lossless cutoff is exactly at `u32::MAX` — it must not wrap.
    assert_eq!(
        CellValue::from(u32::MAX),
        CellValue::Int(i64::from(u32::MAX))
    );
}

#[test]
fn float_family_converts_to_float_variant() {
    // `f32` widens losslessly into `Float(f64)`; 3.5 is exactly representable.
    assert_eq!(CellValue::from(3.5f32), CellValue::Float(3.5));
    assert_eq!(CellValue::from(3.5f64), CellValue::Float(3.5));
}

#[test]
fn bool_converts_to_bool_variant() {
    assert_eq!(CellValue::from(true), CellValue::Bool(true));
    assert_eq!(CellValue::from(false), CellValue::Bool(false));
}

#[test]
fn text_family_converts_to_text_variant() {
    // `&str`, owned `String`, and `&String` all own into `Text(String)`.
    assert_eq!(CellValue::from("alice"), CellValue::Text("alice".into()));
    assert_eq!(
        CellValue::from(String::from("bob")),
        CellValue::Text("bob".into())
    );
    let owned = String::from("carol");
    assert_eq!(CellValue::from(&owned), CellValue::Text("carol".into()));
}

#[test]
fn into_at_a_cellvalue_type_annotation_resolves_each_family() {
    // Exercise the `.into()` path the p5m-21 derive emits (`field.into()`),
    // proving the `From` set is reachable through `Into<CellValue>`.
    let i: CellValue = 25i32.into();
    let f: CellValue = 3.5f32.into();
    let b: CellValue = true.into();
    let t: CellValue = "alice".into();
    assert_eq!(i, CellValue::Int(25));
    assert_eq!(f, CellValue::Float(3.5));
    assert_eq!(b, CellValue::Bool(true));
    assert_eq!(t, CellValue::Text("alice".into()));
}
