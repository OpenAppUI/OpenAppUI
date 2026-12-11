//! MTB/cell_value — band-aid-immune `From<String>` / `From<&str>` / `From<&String>`
//! witnesses for empty / multibyte / verbatim-ownership / source-still-valid.
//!
//! The shipped suite converts each Text source with a DIFFERENT all-lowercase
//! ASCII literal (`"alice"` / `"bob"` / `"carol"`), so a case-folding, trimming,
//! or truncating body could survive on the value it happens to be tested with.
//! These pin verbatim ownership with a mixed-case multibyte literal (catches
//! case-fold / truncation / trim), the empty string (catches a hardcoded-
//! non-empty body), and — for the borrowing `&str` / `&String` impls — prove the
//! SOURCE is still readable after the conversion (a borrow + clone, not a move).
//!
//! Every observable is the constructed `CellValue::Text` payload compared by
//! value, plus the post-conversion readability of the borrowed source. No bools.

use openapp_model::CellValue;

/// `From<&str>` stores the source string VERBATIM: an empty `&str` yields an
/// empty `Text`, and a mixed-case multibyte literal is preserved exactly. The
/// mixed-case multibyte input is the discriminator the shipped all-lowercase
/// ASCII `"alice"` cannot provide — it kills `to_lowercase`/`to_uppercase`,
/// `[..n]` truncation, and `trim()` bodies.
#[test]
fn from_str_is_verbatim_empty_and_mixed_case_multibyte() {
    assert_eq!(CellValue::from(""), CellValue::Text(String::new()));
    assert_eq!(CellValue::from("AbÇd"), CellValue::Text("AbÇd".into()));
    // Leading/trailing whitespace survives (kills a `trim()` body).
    assert_eq!(CellValue::from("  x  "), CellValue::Text("  x  ".into()));
}

/// `From<&str>` BORROWS its source: the `&str` is still usable after the
/// conversion (it is not consumed). Confirms the impl does not take ownership of
/// the underlying storage.
#[test]
fn from_str_borrows_source_still_readable() {
    let s = "keep";
    let cv = CellValue::from(s);
    // Source still readable after the conversion.
    assert_eq!(s, "keep");
    assert_eq!(cv, CellValue::Text("keep".into()));
}

/// `From<String>` moves the owned `String` in verbatim: empty and mixed-case
/// multibyte payloads survive without case-folding or truncation.
#[test]
fn from_string_is_verbatim_empty_and_mixed_case_multibyte() {
    assert_eq!(
        CellValue::from(String::new()),
        CellValue::Text(String::new())
    );
    assert_eq!(
        CellValue::from(String::from("AbÇd")),
        CellValue::Text("AbÇd".into())
    );
}

/// `From<&String>` CLONES its source: an empty `&String` yields an empty `Text`
/// (kills a hardcoded-non-empty body), and the borrowed `&String` source is
/// still readable afterwards — proving a borrow + clone, not a move/`mem::take`.
#[test]
fn from_string_ref_clones_and_leaves_source_readable() {
    // Empty case: pins clone-not-truncate / not-a-constant.
    let empty = String::new();
    assert_eq!(CellValue::from(&empty), CellValue::Text(String::new()));
    assert_eq!(empty, ""); // source untouched.

    // Non-empty: source still readable after the conversion (borrow + clone).
    let s = String::from("keep");
    let cv = CellValue::from(&s);
    assert_eq!(s, "keep");
    assert_eq!(cv, CellValue::Text("keep".into()));

    // Mixed-case multibyte through the &String path stays verbatim.
    let m = String::from("AbÇd");
    assert_eq!(CellValue::from(&m), CellValue::Text("AbÇd".into()));
    assert_eq!(m, "AbÇd");
}
