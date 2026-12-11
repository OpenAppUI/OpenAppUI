//! MTB/cell_value — `Display` boundary/arm-routing, derived `PartialEq` (cross-
//! and same-variant + IEEE corners), `CellKind` distinctness, `kind()` payload-
//! independence, and `Clone` fidelity. All band-aid-immune.
//!
//! Every observable is the **actual rendered string** (for `Display`) or the
//! **actual derived comparison result on constructed values** (for `PartialEq`
//! / `CellKind` / `Clone`) — never a bare bool the production code sets. The
//! shipped `cell_value_display_and_kind.rs` pins each variant's string with
//! values (`3.5`, `25`, `"hi"`, …) that a Debug-vs-Display swap or an arm-merge
//! cannot distinguish; these close that gap with discriminating inputs.
//!
//! Oracle strings verified against `rustc`:
//!   `1.0f64`→"1", `INFINITY`→"inf", `NEG_INFINITY`→"-inf", `NAN`→"NaN",
//!   `-0.0`→"-0", `i64::MIN`→"-9223372036854775808",
//!   `i64::MAX`→"9223372036854775807".

use openapp_model::{CellKind, CellValue};

// --------------------------------------------------------------------------
// Display for Float — boundary / special values; Debug-vs-Display swap.
// --------------------------------------------------------------------------

/// An INTEGER-VALUED float (`1.0`) is the decisive Debug-vs-Display discriminator
/// the shipped `3.5` misses: `Display` renders `"1"`, `Debug` renders `"1.0"`,
/// while BOTH render `3.5` as `"3.5"`. Kills a Float-arm `Display::fmt`→`Debug::fmt`
/// swap. The remaining specials (`inf`/`-inf`/`NaN`/`-0`/negative) pin that no
/// arm special-cases or normalizes them.
#[test]
fn display_float_specials_and_integer_valued() {
    // Debug-vs-Display discriminator: Display "1" vs Debug "1.0".
    assert_eq!(CellValue::Float(1.0).to_string(), "1");
    // Infinities and NaN are delegated verbatim, not special-cased.
    assert_eq!(CellValue::Float(f64::INFINITY).to_string(), "inf");
    assert_eq!(CellValue::Float(f64::NEG_INFINITY).to_string(), "-inf");
    assert_eq!(CellValue::Float(f64::NAN).to_string(), "NaN");
    // Sign-of-zero survives formatting.
    assert_eq!(CellValue::Float(-0.0).to_string(), "-0");
    // Negative finite renders with its sign.
    assert_eq!(CellValue::Float(-3.5).to_string(), "-3.5");
}

// --------------------------------------------------------------------------
// Display for Int — boundary magnitudes (no high-bit truncation).
// --------------------------------------------------------------------------

/// The i64 boundary magnitudes pin that the FULL payload survives `Display`. A
/// mutant that masks/truncates before formatting (e.g. `Display::fmt(&(n as i32),
/// f)`) is invisible to the shipped small `25`/`-7`/`0` values but corrupts these.
#[test]
fn display_int_boundary_magnitudes_are_not_truncated() {
    assert_eq!(CellValue::Int(i64::MIN).to_string(), "-9223372036854775808");
    assert_eq!(CellValue::Int(i64::MAX).to_string(), "9223372036854775807");
}

// --------------------------------------------------------------------------
// Display for Text — verbatim write_str (no Debug escaping), multibyte.
// --------------------------------------------------------------------------

/// A string containing a double-quote AND a backslash — the exact chars `Debug`
/// would escape — renders VERBATIM. The shipped `"hi"` has no quotable chars, so
/// a half-broken `f.write_str(&format!("{:?}", s))` body (Debug-escape, then
/// strip outer quotes) would still pass `"hi"`. The embedded `"`/`\` make the
/// escaping observable; a multibyte char confirms `write_str` is byte-faithful.
#[test]
fn display_text_is_byte_faithful_no_debug_escaping() {
    // Stored a"b\c renders as a"b\c (no escaping). Oracle verified via rustc:
    // Display verbatim == `a"b\c`, Debug would be `"a\"b\\c"`.
    assert_eq!(CellValue::Text("a\"b\\c".into()).to_string(), "a\"b\\c");
    // Multibyte (2-byte UTF-8) char passes through untouched.
    assert_eq!(CellValue::Text("é".into()).to_string(), "é");
}

// --------------------------------------------------------------------------
// Display arm-routing — each variant routes to its OWN formatter.
// --------------------------------------------------------------------------

/// A heterogeneous oracle (distinct payloads → distinct expected strings) pins
/// that the four `Display` match arms route to DISTINCT formatters. An arm-swap
/// or arm-merge mutant (e.g. routing `Float` through the `Int` arm, or
/// `Bool(b) => Display::fmt(&0i64, f)`) only matches when the correct arm is
/// taken, so it goes RED on at least one pair here.
#[test]
fn display_arms_route_to_distinct_formatters() {
    let oracle: [(CellValue, &str); 4] = [
        (CellValue::Text("x".into()), "x"),
        (CellValue::Int(7), "7"),
        (CellValue::Float(7.5), "7.5"),
        (CellValue::Bool(true), "true"),
    ];
    for (value, expected) in oracle {
        assert_eq!(value.to_string(), expected, "arm mis-routed for {value:?}");
    }
}

// --------------------------------------------------------------------------
// derived PartialEq — cross-variant inequality.
// --------------------------------------------------------------------------

/// Distinct variants carrying a "numerically/textually equal" payload must
/// compare UNEQUAL — the derived `PartialEq` discriminates by variant tag first.
/// A hand-written / mutated `PartialEq` that compared discriminant-erased
/// payloads (so `Int(1) == Float(1.0)`) survives every shipped same-variant
/// equality assert; these kill it.
#[test]
fn partial_eq_distinguishes_variants_with_equal_meaning() {
    assert_ne!(CellValue::Int(1), CellValue::Float(1.0));
    assert_ne!(CellValue::Int(1), CellValue::Bool(true));
    assert_ne!(CellValue::Int(1), CellValue::Text("1".into()));
    assert_ne!(CellValue::Bool(true), CellValue::Text("true".into()));
    assert_ne!(CellValue::Float(1.0), CellValue::Text("1".into()));
}

// --------------------------------------------------------------------------
// derived PartialEq — same-variant inequality + IEEE corners.
// --------------------------------------------------------------------------

/// Within a variant, unequal payloads compare unequal (the shipped suite only
/// asserts same-variant EQUALITY). And the IEEE corners of the derived `f64`
/// comparison are pinned: `NaN != NaN` (NaN never equals itself, even same
/// variant) and `-0.0 == 0.0` (sign-of-zero compares equal). A `PartialEq`
/// mutant comparing `Float` via `to_bits` would make `NaN == NaN` true and
/// `-0.0 != 0.0` — both go RED here. These IEEE semantics are load-bearing for
/// sort/dedup in the views.
#[test]
fn partial_eq_same_variant_inequality_and_ieee_corners() {
    assert_ne!(CellValue::Int(1), CellValue::Int(2));
    assert_ne!(CellValue::Text("a".into()), CellValue::Text("b".into()));

    // NaN is never equal to itself — even as the same variant. Constructing two
    // distinct values routes the comparison through the DERIVED `PartialEq::eq`
    // (not a literal `NaN == NaN`, which would trip the rustc lint).
    let nan_a = CellValue::Float(f64::NAN);
    let nan_b = CellValue::Float(f64::NAN);
    assert_ne!(nan_a, nan_b);

    // Signed-zero compares EQUAL under IEEE PartialEq (a to_bits compare would
    // make these unequal).
    assert_eq!(CellValue::Float(-0.0), CellValue::Float(0.0));
}

// --------------------------------------------------------------------------
// CellKind — pairwise distinctness + reflexivity (Eq).
// --------------------------------------------------------------------------

/// `CellKind`'s four tags are pairwise distinct and reflexive, asserted directly
/// on `CellKind` (decoupled from `CellValue::kind`). A manual
/// `impl PartialEq for CellKind { fn eq(&self,_)->bool { true } }` substitution
/// (always-equal) is killed by the `assert_ne!`s; reflexivity guards an
/// always-false mutant.
#[test]
fn cell_kind_tags_are_pairwise_distinct_and_reflexive() {
    // Pairwise distinct.
    assert_ne!(CellKind::Int, CellKind::Float);
    assert_ne!(CellKind::Int, CellKind::Text);
    assert_ne!(CellKind::Int, CellKind::Bool);
    assert_ne!(CellKind::Float, CellKind::Text);
    assert_ne!(CellKind::Float, CellKind::Bool);
    assert_ne!(CellKind::Text, CellKind::Bool);
    // Reflexive (Eq marker is exercised structurally by these equalities).
    assert_eq!(CellKind::Int, CellKind::Int);
    assert_eq!(CellKind::Float, CellKind::Float);
    assert_eq!(CellKind::Text, CellKind::Text);
    assert_eq!(CellKind::Bool, CellKind::Bool);
}

// --------------------------------------------------------------------------
// kind() — pure function of the discriminant (payload-independent).
// --------------------------------------------------------------------------

/// `kind()` ignores the payload: the boundary/extreme payloads map to the same
/// tag as any in-family value. Kills a hypothetical payload-conditional mutant
/// (e.g. `Int(n) if *n == 0 => CellKind::Int, Int(_) => CellKind::Float`).
#[test]
fn kind_is_payload_independent_at_extremes() {
    assert_eq!(CellValue::Int(i64::MAX).kind(), CellKind::Int);
    assert_eq!(CellValue::Int(i64::MIN).kind(), CellKind::Int);
    assert_eq!(CellValue::Int(0).kind(), CellKind::Int);

    assert_eq!(CellValue::Float(f64::NAN).kind(), CellKind::Float);
    assert_eq!(CellValue::Float(f64::INFINITY).kind(), CellKind::Float);
    assert_eq!(CellValue::Float(-0.0).kind(), CellKind::Float);

    assert_eq!(CellValue::Text(String::new()).kind(), CellKind::Text);
    assert_eq!(CellValue::Bool(false).kind(), CellKind::Bool);
}

// --------------------------------------------------------------------------
// derived Clone — deep, independent, faithful.
// --------------------------------------------------------------------------

/// `clone()` of a `Text` deep-clones the `String`: the clone stays equal to the
/// original payload even after the SOURCE is dropped — proving the clone owns an
/// independent buffer, not a share/alias. Kills a `Clone` mutant returning a
/// default/emptied payload (`Text(String::new())`). Non-`Text` variants clone
/// their boundary payload faithfully.
#[test]
fn clone_is_deep_independent_and_faithful() {
    let original = CellValue::Text("orig".into());
    let cloned = original.clone();
    assert_eq!(cloned, original);
    // Drop the source; the clone must remain a faithful, independent copy.
    drop(original);
    assert_eq!(cloned, CellValue::Text("orig".into()));

    // Non-Text variants clone their (boundary) payload exactly.
    assert_eq!(CellValue::Int(i64::MIN).clone(), CellValue::Int(i64::MIN));
    assert_eq!(CellValue::Float(-7.25).clone(), CellValue::Float(-7.25));
    assert_eq!(CellValue::Bool(true).clone(), CellValue::Bool(true));
}
