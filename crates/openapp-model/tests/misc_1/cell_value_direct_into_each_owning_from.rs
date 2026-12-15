//! MTCF/cell_value — the four DIRECT, identity/move `From<…> for CellValue`
//! impls (`i64`, `f64`, `bool`, owned `String`) executed at RUNTIME so their
//! bodies are genuinely entered (covers `cell_value.rs` 144-146 / 177-179 /
//! 185-187 / 193-195).
//!
//! # Why the shipped suite leaves these four at 0 coverage
//!
//! The shipped `cell_value_from_conversions.rs` converts each family through a
//! **constant literal** (`CellValue::from(25i64)`, `from(3.5f64)`, `from(true)`,
//! `from(String::from("bob"))`). Under the workspace `[profile.dev] opt-level =
//! 1` that `cargo-llvm-cov` instruments, the optimizer **const-folds** a `From`
//! call on a compile-time-constant argument straight to the result variant
//! (`CellValue::Int(25)`, …) and never executes the `From::from` symbol — so the
//! instrumented body shows 0 hits even though the assertion passes. (The other
//! integer/float/text impls happen to be reached transitively elsewhere; these
//! four identity/move bodies are the ones left uncovered.)
//!
//! # The fix: feed RUNTIME values through the conversion
//!
//! Every conversion here takes its source from `std::hint::black_box(...)`, an
//! optimization barrier that forces the value to be treated as unknown at compile
//! time. The compiler therefore cannot const-fold the `From` call away and must
//! emit + execute the real `From<i64>` / `From<f64>` / `From<bool>` /
//! `From<String>` body — genuinely entering lines 144-146 / 177-179 / 185-187 /
//! 193-195. This is honest coverage of production conversions a `#[derive(ModelRow)]`
//! field of each exact type lowers to, not a band-aid: the observable is still
//! the stored variant payload compared by value.
//!
//! # Band-aid-immune observable
//!
//! Each assertion compares the constructed `CellValue`'s **stored variant
//! payload** (derived `PartialEq`) — and for signed-zero, the exact `Display`
//! string. Boundary magnitudes (`i64::MIN/MAX`, `f64::MAX`, signed zero, both
//! bool polarities, empty + mixed-case-multibyte `String`) pin the identity/move
//! bodies so a constant / sign-drop / negate / case-fold mutant cannot survive.

use openapp_model::{CellKind, CellValue};
use std::hint::black_box;

/// `CellValue::kind()` maps each variant to its `CellKind` family — executed at
/// RUNTIME (the `black_box` receiver defeats the opt-level-1 const-fold that
/// elides the body when the receiver is a compile-time-constant `CellValue`, the
/// same fold that hid the four identity `From` bodies). All four match arms are
/// driven so a constant-returning / swapped-arm `kind()` mutant cannot survive.
#[test]
fn kind_maps_each_variant_family_runtime() {
    assert_eq!(black_box(CellValue::Int(7)).kind(), CellKind::Int);
    assert_eq!(black_box(CellValue::Float(1.5)).kind(), CellKind::Float);
    assert_eq!(black_box(CellValue::Bool(true)).kind(), CellKind::Bool);
    assert_eq!(
        black_box(CellValue::Text("z".into())).kind(),
        CellKind::Text
    );
}

/// `From<i64>` — identity move into `Int`, body executed at runtime via
/// `black_box`. The exact `25i64.into() == Int(25)` the deliverable names, plus
/// both `i64` extremes (only `From<i64>` carries them — every other integer impl
/// widens a narrower source) and a negative (kills `.abs()`/negate on the i64
/// body).
#[test]
fn from_i64_identity_into_int_runtime() {
    let v: CellValue = black_box(25i64).into();
    assert_eq!(v, CellValue::Int(25));

    assert_eq!(
        CellValue::from(black_box(i64::MIN)),
        CellValue::Int(i64::MIN)
    );
    assert_eq!(
        CellValue::from(black_box(i64::MAX)),
        CellValue::Int(i64::MAX)
    );
    assert_eq!(
        CellValue::from(black_box(-9_223_372_036i64)),
        CellValue::Int(-9_223_372_036)
    );
}

/// `From<f64>` — identity move into `Float`, body executed at runtime. The exact
/// `3.5f64.into() == Float(3.5)` the deliverable names, plus a non-dyadic
/// negative, `f64::MAX`, and signed-zero (sign invisible to `PartialEq`, observed
/// via `Display`).
#[test]
fn from_f64_identity_into_float_runtime() {
    let v: CellValue = black_box(3.5f64).into();
    assert_eq!(v, CellValue::Float(3.5));

    assert_eq!(
        CellValue::from(black_box(-7.25f64)),
        CellValue::Float(-7.25)
    );
    assert_eq!(
        CellValue::from(black_box(f64::MAX)),
        CellValue::Float(f64::MAX)
    );

    // Signed-zero survives the move. Oracle: (-0.0f64).to_string() == "-0".
    assert_eq!(CellValue::from(black_box(-0.0f64)).to_string(), "-0");
    assert_eq!(CellValue::from(black_box(0.0f64)).to_string(), "0");
}

/// `From<bool>` — the sole bool conversion, body executed at runtime for BOTH
/// polarities (kills `Bool(!b)` / `Bool(true)`-constant). The exact
/// `true.into() == Bool(true)` the deliverable names.
#[test]
fn from_bool_into_bool_both_polarities_runtime() {
    let t: CellValue = black_box(true).into();
    let f: CellValue = black_box(false).into();
    assert_eq!(t, CellValue::Bool(true));
    assert_eq!(f, CellValue::Bool(false));
    assert_eq!(CellValue::from(black_box(true)), CellValue::Bool(true));
    assert_eq!(CellValue::from(black_box(false)), CellValue::Bool(false));
}

/// `From<String>` — MOVES the owned `String` into `Text` verbatim, body executed
/// at runtime. The exact `String::from("x").into() == Text("x")` the deliverable
/// names, plus a mixed-case multibyte literal (kills case-fold/truncate/trim) and
/// the empty string (kills hardcoded-non-empty). This is the owned-`String` impl
/// specifically (distinct from the `&str`/`&String` clone/borrow siblings).
#[test]
fn from_string_moves_owned_into_text_verbatim_runtime() {
    let v: CellValue = black_box(String::from("x")).into();
    assert_eq!(v, CellValue::Text(String::from("x")));

    let m: CellValue = black_box(String::from("AbÇd  ")).into();
    assert_eq!(m, CellValue::Text("AbÇd  ".into()));

    let e: CellValue = black_box(String::new()).into();
    assert_eq!(e, CellValue::Text(String::new()));
}
