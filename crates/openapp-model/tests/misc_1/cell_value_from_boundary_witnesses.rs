//! MTB/cell_value — band-aid-immune `From<…> for CellValue` BOUNDARY witnesses.
//!
//! The shipped `cell_value_from_conversions.rs` exercises every `From` impl with
//! the single sign-agnostic magic value `25` (plus `-7i32` and `u32::MAX`). That
//! input lies inside *every* integer type's range and is positive, so it cannot
//! distinguish true IEEE widening / lossless integer widening from a family of
//! plausible mutants:
//!   - `From<f32>`: `3.5f32` is exactly representable in BOTH `f32` and `f64`, so
//!     it cannot pin true IEEE widening (`f64::from`) vs. a reparse/round-trip or
//!     a `from_bits` "widening" bug, nor a sign-drop (`.abs()`) on negatives.
//!   - integer `From`s: `25` is in-range and positive for all widths, so a
//!     sign-extension / masking / truncation / `.abs()` mutant survives at every
//!     untested boundary (`i8`/`i16`/`i32`/`i64::MIN`, `u8`/`u16`/`u32::MAX`).
//!
//! Every observable here is the **actual stored payload** of the constructed
//! `CellValue` (compared by value via the derived `PartialEq`) or — for the
//! sign bit of `-0.0`, which `PartialEq` cannot see — the exact `Display` string.
//! Never a bare bool. Oracle values for the non-dyadic / sign-of-zero cases were
//! verified against `rustc` (`f64::from(0.1f32) == 0.10000000149011612`).

use openapp_model::CellValue;

// --------------------------------------------------------------------------
// From<f32> — true IEEE widening, not a transmute / reparse / sign-drop.
// --------------------------------------------------------------------------

/// A NON-DYADIC `f32` (`0.1f32`) widens via `f64::from` to the exact widened
/// double `0.10000000149011612`, and is **not** equal to the `0.1f64` literal.
///
/// `3.5f32` (the only shipped f32 input) is exactly representable in both widths,
/// so it equals a transmute, a cast-through-i64, and a string round-trip alike —
/// it cannot pin the widening semantics. `0.1f32` discriminates: it survives only
/// a true `f64::from(x)` widening, killing a `from_bits`/reparse/round-trip body.
#[test]
fn from_f32_widens_non_dyadic_value_by_ieee_not_reparse() {
    // Oracle: f64::from(0.1f32) == 0.10000000149011612 (verified via rustc).
    assert_eq!(
        CellValue::from(0.1f32),
        CellValue::Float(0.100_000_001_490_116_12)
    );
    // The widened double is NOT the f64 literal 0.1 — a body that round-tripped
    // through a string ("0.1".parse::<f64>()) would land on 0.1f64 and fail here.
    assert_ne!(CellValue::from(0.1f32), CellValue::Float(0.1f64));
}

/// A negative `f32` widens with its sign intact — kills an `.abs()` /
/// `.max(0.0)` sign-dropping widening body.
#[test]
fn from_f32_preserves_negative_sign() {
    // Oracle: f64::from(-2.5f32) == -2.5 (exactly representable, sign kept).
    assert_eq!(CellValue::from(-2.5f32), CellValue::Float(-2.5f64));
}

/// Signed-zero `f32` widens to a NEGATIVE zero `f64`. `PartialEq` reports
/// `-0.0 == 0.0`, so the sign bit is invisible to a value compare — the exact
/// `Display` string `"-0"` is the only observable that proves the sign survived.
/// Kills a body that normalizes `-0.0` to `+0.0` during widening.
#[test]
fn from_f32_preserves_negative_zero_sign_via_display() {
    // Oracle: (-0.0f64).to_string() == "-0", (0.0f64).to_string() == "0".
    assert_eq!(CellValue::from(-0.0f32).to_string(), "-0");
    // Guard the discriminator: positive zero must render "0", proving the "-0"
    // above is the sign, not a constant.
    assert_eq!(CellValue::from(0.0f32).to_string(), "0");
}

// --------------------------------------------------------------------------
// From<f64> — identity, not abs / negate / constant.
// --------------------------------------------------------------------------

/// `From<f64>` is identity at the boundaries `3.5` cannot reach: negative,
/// signed-zero, and `f64::MAX`. Kills `Float(x.abs())`, `Float(-x)`,
/// `Float(0.0)` constant-substitution bodies that survive the shipped `3.5`.
#[test]
fn from_f64_is_identity_at_boundaries() {
    assert_eq!(CellValue::from(-7.25f64), CellValue::Float(-7.25));
    assert_eq!(CellValue::from(f64::MAX), CellValue::Float(f64::MAX));
    // Sign-of-zero: invisible to PartialEq, observed via Display.
    assert_eq!(CellValue::from(-0.0f64).to_string(), "-0");
    assert_eq!(CellValue::from(0.0f64).to_string(), "0");
}

// --------------------------------------------------------------------------
// Integer family — lossless widening at every width boundary.
// --------------------------------------------------------------------------

/// Signed integer `From` impls widen the FULL magnitude at both MIN and MAX of
/// each width. The shipped magic `25` is in-range and positive for every type,
/// so a sign-extension / masking / truncation mutant (e.g.
/// `i64::from(n) as i32 as i64`, `i64::from(n) & 0xFF`, `i64::from(n).abs()`)
/// survives it; the boundary magnitudes are the band-aid-immune discriminator.
#[test]
fn signed_from_widens_full_magnitude_at_each_width_boundary() {
    assert_eq!(CellValue::from(i8::MIN), CellValue::Int(-128));
    assert_eq!(CellValue::from(i8::MAX), CellValue::Int(127));

    assert_eq!(CellValue::from(i16::MIN), CellValue::Int(-32_768));
    assert_eq!(CellValue::from(i16::MAX), CellValue::Int(32_767));

    assert_eq!(CellValue::from(i32::MIN), CellValue::Int(-2_147_483_648));
    assert_eq!(CellValue::from(i32::MAX), CellValue::Int(2_147_483_647));

    assert_eq!(CellValue::from(i64::MIN), CellValue::Int(i64::MIN));
    assert_eq!(CellValue::from(i64::MAX), CellValue::Int(i64::MAX));
}

/// Each signed width is exercised with a NEGATIVE input. The shipped suite only
/// converts `i32` with a negative (`-7`); `i8`/`i16`/`i64` are only ever given
/// the positive `25`, so a per-width sign-dropping body (`.unsigned_abs() as
/// i64`, `.abs()`) survives on those three. A simple `-1` per width kills it.
#[test]
fn signed_from_preserves_sign_per_width() {
    assert_eq!(CellValue::from(-1i8), CellValue::Int(-1));
    assert_eq!(CellValue::from(-1i16), CellValue::Int(-1));
    assert_eq!(CellValue::from(-1i64), CellValue::Int(-1));
    // i32 already has -7 in the shipped suite; included for symmetry/completeness.
    assert_eq!(CellValue::from(-1i32), CellValue::Int(-1));
}

/// Unsigned integer `From` impls widen the FULL magnitude at each width's MAX.
/// `u8::MAX`/`u16::MAX` are untested in the shipped suite (only `u32::MAX` is).
/// The MAX magnitudes kill a sign-misinterpretation mutant (`(n as i8) as i64`,
/// which would corrupt `u8::MAX` 255 → -1) and a masking/truncation mutant.
#[test]
fn unsigned_from_widens_full_magnitude_at_each_width_max() {
    assert_eq!(CellValue::from(u8::MAX), CellValue::Int(255));
    assert_eq!(CellValue::from(u16::MAX), CellValue::Int(65_535));
    // u32::MAX is in the shipped suite; re-pinned here as an absolute literal so
    // a mutant cannot game the shipped `i64::from(u32::MAX)` self-referential RHS.
    assert_eq!(CellValue::from(u32::MAX), CellValue::Int(4_294_967_295));
    // Smallest unsigned value at each width stays exactly 0 (no off-by-one).
    assert_eq!(CellValue::from(u8::MIN), CellValue::Int(0));
    assert_eq!(CellValue::from(u16::MIN), CellValue::Int(0));
}
