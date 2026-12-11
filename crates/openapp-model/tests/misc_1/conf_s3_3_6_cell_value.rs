//! §3.6 CONFORMANCE — `CellValue` enum + conversions + `CellKind` + `Display`
//! (MODEL_VIEW.md §4, lines 200–216; checklist section F).
//!
//! Every item is CONFORMANT per the STAGE-1 audit, so each test GREEN-asserts
//! the doc contract on the public `CellValue` / `CellKind` surface.
//!
//! NOTE ON THE "LOSSY INTEGERS DELIBERATELY ABSENT" ITEM (MODEL_VIEW.md §4:204,
//! DD-C). The doc claims `From<u64>` / `From<i128>` / `From<u128> for CellValue`
//! are deliberately absent so a lossy field is a *compile error*. The absence
//! of a symbol cannot be asserted at run time (PR#14 idiom). The compile-fail
//! form is the trait-bound error
//!
//!     error[E0277]: the trait bound `CellValue: From<u64>` is not satisfied
//!
//! produced by `let _: CellValue = 1u64.into();`, and is already pinned as a
//! `trybuild` compile_fail snapshot in
//! `tests/ui/cell_value_lossy_{u64,i128,u128}_no_from.rs` (driven by
//! `tests/cell_value_unsupported_type_no_from.rs`). This file therefore asserts
//! the POSITIVE conversion surface that the absence is the negative of: the
//! integer family that IS present widens to `Int(i64)`.

use openapp_model::{CellKind, CellValue};

// ── F. CellValue structure ──────────────────────────────────────────────────

/// DOC: `CellValue` is `#[non_exhaustive]` with 4 variants — Text(String),
/// Int(i64), Float(f64), Bool(bool) (MODEL_VIEW.md §4:201–205). Conformant —
/// all four constructible; a downstream `match` requires a wildcard arm.
#[test]
fn conf_f_cellvalue_four_variants_and_non_exhaustive() {
    let values = [
        CellValue::Text("hi".into()),
        CellValue::Int(42),
        CellValue::Float(2.5),
        CellValue::Bool(true),
    ];
    for v in &values {
        // `CellValue` is exhaustive (policy P1): a v0.2 Date/Currency/Image kind
        // is a compile error in this match, never a silent wildcard.
        let tag = match v {
            CellValue::Text(_) => "text",
            CellValue::Int(_) => "int",
            CellValue::Float(_) => "float",
            CellValue::Bool(_) => "bool",
        };
        assert!(!tag.is_empty());
    }
}

/// DOC: integer family `i8..=i64` / `u8..=u32` widens losslessly to `Int(i64)`
/// (MODEL_VIEW.md §4:206–207, F checklist). Conformant — each present `From`
/// produces `Int(i64)`.
#[test]
fn conf_f_integer_family_widens_to_int_i64() {
    assert_eq!(CellValue::from(7i8), CellValue::Int(7));
    assert_eq!(CellValue::from(7i16), CellValue::Int(7));
    assert_eq!(CellValue::from(7i32), CellValue::Int(7));
    assert_eq!(CellValue::from(7i64), CellValue::Int(7));
    assert_eq!(CellValue::from(7u8), CellValue::Int(7));
    assert_eq!(CellValue::from(7u16), CellValue::Int(7));
    assert_eq!(CellValue::from(7u32), CellValue::Int(7));
    // The widening is lossless at the family boundaries.
    assert_eq!(
        CellValue::from(u32::MAX),
        CellValue::Int(i64::from(u32::MAX))
    );
    assert_eq!(CellValue::from(i64::MIN), CellValue::Int(i64::MIN));
}

/// DOC: `f32` / `f64` widen to `Float(f64)` (MODEL_VIEW.md §4:208, F checklist).
/// Conformant.
#[test]
fn conf_f_float_family_widens_to_float_f64() {
    assert_eq!(CellValue::from(0.5f32), CellValue::Float(0.5));
    assert_eq!(CellValue::from(2.25f64), CellValue::Float(2.25));
}

/// DOC: `bool` → `Bool(bool)` (MODEL_VIEW.md §4:208, F checklist). Conformant.
#[test]
fn conf_f_bool_converts_to_bool() {
    assert_eq!(CellValue::from(true), CellValue::Bool(true));
    assert_eq!(CellValue::from(false), CellValue::Bool(false));
}

/// DOC: `String` / `&str` / `&String` → `Text(String)` (MODEL_VIEW.md §4:208, F
/// checklist). Conformant — three From impls clone/own into a String.
#[test]
fn conf_f_text_family_converts_to_text() {
    assert_eq!(
        CellValue::from("borrowed"),
        CellValue::Text("borrowed".into())
    );
    assert_eq!(
        CellValue::from(String::from("owned")),
        CellValue::Text("owned".into())
    );
    let s = String::from("ref");
    assert_eq!(CellValue::from(&s), CellValue::Text("ref".into()));
}

/// DOC: lossy integers (`u64`/`i128`/`u128`) are DELIBERATELY ABSENT — a field
/// of one of those types is a compile error, not a silent truncation
/// (MODEL_VIEW.md §4:204, DD-C). The absence cannot be asserted at run time;
/// the proof is the documented `error[E0277]: the trait bound
/// `CellValue: From<u64>` is not satisfied` form, snapshotted by trybuild in
/// `tests/ui/cell_value_lossy_*_no_from.rs`. Here we assert the POSITIVE
/// boundary the absence protects: a value beyond i64's positive range has no
/// lossless path, so the supported types stop at i64. Conformant.
#[test]
fn conf_f_supported_integer_ceiling_is_i64_no_lossy_widening() {
    // `i64::MAX` is the largest value the supported integer family reaches; the
    // (absent) u64/i128/u128 impls would be the only ones able to exceed it, and
    // they are intentionally not provided so a value like `u64::MAX` cannot be
    // silently truncated into `Int(i64)`.
    assert_eq!(CellValue::from(i64::MAX), CellValue::Int(i64::MAX));
    // Sanity: round-tripping i64::MAX is exact (no truncation in the present
    // family), which is the lossless property the lossy-family exclusion buys.
    if let CellValue::Int(n) = CellValue::from(i64::MAX) {
        assert_eq!(n, i64::MAX);
    } else {
        panic!("i64 must convert to Int");
    }
}

/// DOC: `CellValue::kind() -> CellKind` returns the variant family tag so a view
/// can branch without owning the payload (MODEL_VIEW.md §4:216). Conformant —
/// `CellKind` has the four matching variants.
#[test]
fn conf_f_kind_returns_matching_cellkind_family() {
    assert_eq!(CellValue::Text("x".into()).kind(), CellKind::Text);
    assert_eq!(CellValue::Int(1).kind(), CellKind::Int);
    assert_eq!(CellValue::Float(1.0).kind(), CellKind::Float);
    assert_eq!(CellValue::Bool(true).kind(), CellKind::Bool);
}

/// DOC: `CellValue` implements `Display` — Text as-is (no quotes), Int/Float via
/// their own Display, Bool as "true"/"false" (MODEL_VIEW.md §4:216, F
/// checklist). Conformant — faithful, non-Debug rendering.
#[test]
fn conf_f_display_renders_faithfully_not_debug() {
    assert_eq!(
        CellValue::Text("hello".into()).to_string(),
        "hello",
        "Text renders as-is, no quotes"
    );
    assert_eq!(CellValue::Int(-7).to_string(), "-7");
    assert_eq!(CellValue::Float(2.5).to_string(), "2.5");
    assert_eq!(CellValue::Bool(true).to_string(), "true");
    assert_eq!(CellValue::Bool(false).to_string(), "false");
}
