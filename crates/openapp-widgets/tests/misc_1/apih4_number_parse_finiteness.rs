//! apih4 mutation-kill — the float `Number::parse` **finiteness** guard.
//!
//! Wave-4 mutation verification found a GENUINE GAP: dropping the
//! `.filter(|v| v.is_finite())` arm from the `f32` / `f64`
//! [`Number::parse`] impls (`number/number_trait.rs`) survived the whole
//! landed number suite (`apih_numberfield_defaults`, the three
//! `apih3_number_*` files, and all 11 `*number_field*` behavior targets).
//!
//! The guard is load-bearing because `std`'s `FromStr for f64` ACCEPTS
//! `"inf"` / `"infinity"` / `"NaN"` (case-insensitive) and quietly maps an
//! over-range decimal literal (`"1e400"`) to `+∞`. Without the filter those
//! spellings reach the §34 commit engine:
//!
//! - `"inf"` parses to `+∞`, whose `clamp_to(T::MIN, T::MAX)` upper arm
//!   fires — so typing three letters **catapults the bound `Signal<f64>`
//!   from 2.5 to `f64::MAX`** and fires `on_change` with it.
//! - `"NaN"` parses to `NaN`, which compares false against everything, so
//!   `same_value` reports "unchanged" and the value silently survives — but
//!   the canonical re-format writes `"NaN"` into the derived text signal and
//!   into `last_valid`, permanently poisoning the parse-failure revert
//!   target instead of reverting to the last good spelling.
//!
//! Band-aid-immune: every arm asserts a real observable — the `Option`
//! returned by the public trait method, the bound value `Signal` via
//! `peek()`, or the derived text / `last_valid` strings — never a source
//! string. Re-applying the mutant (deleting either `.filter(..)`) re-REDs
//! this file.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_signals::Signal;
use openapp_widgets::{number_field, Locale, Number, NumberField};

use common::on_main;

/// Every `std`-accepted non-finite float spelling must be REJECTED by the
/// locale-aware `Number::parse`, for both float impls.
#[test]
fn float_parse_rejects_non_finite_spellings() {
    let en = Locale::EN_US;
    for s in [
        "NaN",
        "nan",
        "NAN",
        "inf",
        "Inf",
        "-inf",
        "+inf",
        "infinity",
        "-Infinity",
    ] {
        assert_eq!(
            <f64 as Number>::parse(s, &en),
            None,
            "f64::parse({s:?}) must be None — a non-finite value must never \
             reach the NumberField commit engine"
        );
        assert_eq!(
            <f32 as Number>::parse(s, &en),
            None,
            "f32::parse({s:?}) must be None — a non-finite value must never \
             reach the NumberField commit engine"
        );
    }
}

/// An over-range DECIMAL literal is the silent channel: `"1e400"` is not a
/// keyword, `FromStr` returns `Ok(+∞)`, and only the finiteness filter
/// rejects it.
#[test]
fn float_parse_rejects_overflowing_decimal_literals() {
    let en = Locale::EN_US;
    assert_eq!(
        <f64 as Number>::parse("1e400", &en),
        None,
        "f64::parse(\"1e400\") overflows to +inf in std — must be rejected"
    );
    assert_eq!(
        <f64 as Number>::parse("-1e400", &en),
        None,
        "f64::parse(\"-1e400\") overflows to -inf in std — must be rejected"
    );
    assert_eq!(
        <f32 as Number>::parse("1e40", &en),
        None,
        "f32::parse(\"1e40\") overflows f32 to +inf — must be rejected"
    );
    // Sanity: the guard rejects ONLY non-finite results; ordinary finite
    // spellings still parse (the filter is not a blanket reject).
    assert_eq!(<f64 as Number>::parse("3.5", &en), Some(3.5));
    assert_eq!(<f32 as Number>::parse("-0.25", &en), Some(-0.25));
}

/// **The damage arm.** Typing `"inf"` into a bare (unbounded-default)
/// `NumberField<f64>` must be a parse FAILURE — value untouched, text
/// reverted. Without the finiteness filter the parsed `+∞` clamps to
/// `f64::MAX`, so the bound signal jumps 2.5 → `f64::MAX`.
#[test]
fn typing_inf_does_not_catapult_the_bound_value_to_max() {
    on_main(|| {
        let value: Signal<Option<f64>> = Signal::new(Some(2.5));
        let field: NumberField<f64> = number_field(value);
        // Establish a good `last_valid` through a real successful commit.
        field.set_text_for_test("2.5".to_string());
        field.commit_text_for_test();
        assert_eq!(field.value_signal().peek().unwrap(), 2.5, "precondition");

        field.set_text_for_test("inf".to_string());
        field.commit_text_for_test();

        assert_eq!(
            field.value_signal().peek().unwrap(),
            2.5,
            "typing \"inf\" must be a parse failure — the bound value stays \
             2.5, NOT f64::MAX (the +inf clamp_to upper arm)"
        );
        assert_eq!(
            field.text_signal_for_test().peek(),
            "2.5",
            "a parse failure reverts the derived text to last_valid"
        );
    });
}

/// **The poisoning arm.** `"NaN"` slips past `same_value` (NaN compares
/// false against everything), so the value looks unchanged — but the
/// canonical re-format would write `"NaN"` into the text signal AND into
/// `last_valid`, destroying the parse-failure revert target.
#[test]
fn typing_nan_does_not_poison_last_valid() {
    on_main(|| {
        let value: Signal<Option<f64>> = Signal::new(Some(2.5));
        let field: NumberField<f64> = number_field(value);
        field.set_text_for_test("2.5".to_string());
        field.commit_text_for_test();
        assert_eq!(field.last_valid_for_test(), "2.5", "precondition");

        field.set_text_for_test("NaN".to_string());
        field.commit_text_for_test();

        assert_eq!(
            field.last_valid_for_test(),
            "2.5",
            "a \"NaN\" entry is a parse failure — last_valid must keep the \
             last GOOD spelling, never become \"NaN\""
        );
        assert_eq!(
            field.text_signal_for_test().peek(),
            "2.5",
            "the failed \"NaN\" entry reverts to last_valid"
        );
        assert!(
            field.value_signal().peek().unwrap().is_finite(),
            "the bound value must never become non-finite via typed text"
        );
    });
}
