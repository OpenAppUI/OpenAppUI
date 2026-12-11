//! PROPERTY-ORACLE — `CellValue` conversion + kind + Display totality.
//!
//! Subsystem: `property-oracle` (model-testing Stage-B). Covers property-oracle
//! gap entry **#14 — CELLVALUE conversion + kind + Display totality:** every
//! `From` impl produces the right variant with lossless widening; `kind()` and
//! `Display` are total over all variants.
//!
//! Proptest STRATEGY: random values of every supported source type
//! (`i8`/`i16`/`i32`/`i64`/`u8`/`u16`/`u32`/`f32`/`f64`/`bool`/`String`/`&str`).
//! INVARIANTS:
//!   * `CellValue::from(n: iN/uN) == Int(n as i64)` AND the `i64` round-trips
//!     back to the source losslessly;
//!   * `from(f32) == Float(f64::from(f))`; `from(f64) == Float(f)`;
//!   * `from(bool) == Bool(b)`; `from(&str/String) == Text(s)` preserved exactly;
//!   * `kind()` returns the matching `CellKind` for every variant;
//!   * `Display`: `Text => raw` (no quotes), `Int/Float => their Display`,
//!     `Bool => "true"/"false"` lowercase.
//!
//! Band-aid-immune: the observable is the EXACT `CellValue` variant + payload
//! (`==` against an independently-constructed expected variant) and the exact
//! `Display`/`kind()` output — a widening `as`-truncation, a wrong `kind()` arm,
//! or a quoting `Display` all diverge.

#[allow(unused_imports)]
use crate::common;

use openapp_model::{CellKind, CellValue};
use proptest::prelude::*;

proptest! {
    // =======================================================================
    // #14(a) — INTEGER family widens losslessly into Int(i64) and round-trips.
    // =======================================================================
    #[test]
    fn int_family_widens_losslessly_and_roundtrips(
        a in any::<i8>(), b in any::<i16>(), c in any::<i32>(), d in any::<i64>(),
        e in any::<u8>(), f in any::<u16>(), g in any::<u32>(),
    ) {
        // Each From produces Int(source as i64) — pinned against an
        // independently-widened expected value, and the i64 round-trips back.
        prop_assert_eq!(CellValue::from(a), CellValue::Int(i64::from(a)));
        prop_assert_eq!(CellValue::from(b), CellValue::Int(i64::from(b)));
        prop_assert_eq!(CellValue::from(c), CellValue::Int(i64::from(c)));
        prop_assert_eq!(CellValue::from(d), CellValue::Int(d));
        prop_assert_eq!(CellValue::from(e), CellValue::Int(i64::from(e)));
        prop_assert_eq!(CellValue::from(f), CellValue::Int(i64::from(f)));
        prop_assert_eq!(CellValue::from(g), CellValue::Int(i64::from(g)));

        // Lossless round-trip: the stored i64 reproduces the source value.
        if let CellValue::Int(n) = CellValue::from(a) { prop_assert_eq!(n, i64::from(a)); }
        if let CellValue::Int(n) = CellValue::from(g) { prop_assert_eq!(i64::from(g), n); prop_assert_eq!(n as u32, g); }

        // kind() is Int for every integer source.
        prop_assert_eq!(CellValue::from(c).kind(), CellKind::Int);
        prop_assert_eq!(CellValue::from(g).kind(), CellKind::Int);
    }

    // =======================================================================
    // #14(b) — FLOAT family: f32 widens to Float(f64::from(f)); f64 is verbatim.
    // =======================================================================
    #[test]
    fn float_family_widens_and_kind_is_float(x in any::<f32>(), y in -1e12f64..1e12) {
        // f32 -> Float(f64::from(x)) — the lossless widening (use bit-exact
        // compare via the constructed expected, sidestepping NaN equality by
        // restricting f32 to finite via prop filter below).
        prop_assume!(x.is_finite());
        prop_assert_eq!(CellValue::from(x), CellValue::Float(f64::from(x)));
        prop_assert_eq!(CellValue::from(y), CellValue::Float(y));

        prop_assert_eq!(CellValue::from(x).kind(), CellKind::Float);
        prop_assert_eq!(CellValue::from(y).kind(), CellKind::Float);

        // Display delegates to f64's Display.
        let cv = CellValue::from(y);
        prop_assert_eq!(cv.to_string(), y.to_string());
    }

    // =======================================================================
    // #14(c) — BOOL: from(b) == Bool(b); kind Bool; Display lowercase literal.
    // =======================================================================
    #[test]
    fn bool_conversion_kind_and_display(b in any::<bool>()) {
        prop_assert_eq!(CellValue::from(b), CellValue::Bool(b));
        prop_assert_eq!(CellValue::from(b).kind(), CellKind::Bool);
        // Display is the lowercase Rust literal.
        prop_assert_eq!(CellValue::from(b).to_string(), if b { "true" } else { "false" });
    }

    // =======================================================================
    // #14(d) — TEXT: from(&str)/from(String) preserve the string exactly;
    // kind Text; Display is the raw string (NO surrounding quotes).
    // =======================================================================
    #[test]
    fn text_conversion_preserves_string_and_display_has_no_quotes(s in ".{0,40}") {
        // From<&str>
        let from_str = CellValue::from(s.as_str());
        prop_assert_eq!(from_str.clone(), CellValue::Text(s.clone()));
        // From<String>
        let from_string = CellValue::from(s.clone());
        prop_assert_eq!(from_string.clone(), CellValue::Text(s.clone()));
        // From<&String>
        let from_string_ref = CellValue::from(&s);
        prop_assert_eq!(from_string_ref, CellValue::Text(s.clone()));

        // kind() is Text.
        prop_assert_eq!(from_str.kind(), CellKind::Text);

        // Display renders the string AS-IS — no quotes, no Debug escaping.
        prop_assert_eq!(from_string.to_string(), s.clone());
    }

    // =======================================================================
    // #14(e) — Int Display delegates to i64's Display (decimal, signed).
    // =======================================================================
    #[test]
    fn int_display_is_decimal(n in any::<i64>()) {
        prop_assert_eq!(CellValue::from(n).to_string(), n.to_string());
    }

    // =======================================================================
    // #14(f) — kind() is TOTAL: every constructed CellValue maps to the matching
    // CellKind (a single round-trip table over all four variants).
    // =======================================================================
    #[test]
    fn kind_total_over_all_variants(
        n in any::<i64>(), x in -1e9f64..1e9, b in any::<bool>(), s in ".{0,16}",
    ) {
        prop_assert_eq!(CellValue::Int(n).kind(), CellKind::Int);
        prop_assert_eq!(CellValue::Float(x).kind(), CellKind::Float);
        prop_assert_eq!(CellValue::Bool(b).kind(), CellKind::Bool);
        prop_assert_eq!(CellValue::Text(s).kind(), CellKind::Text);
    }
}
