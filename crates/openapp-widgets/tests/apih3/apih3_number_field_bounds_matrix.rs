//! api-harden Wave 3 — **`NumberField` explicit-bounds behavioral matrix**
//! (fills AROUND the Wave-2 `apih_numberfield_defaults.rs` default-bounds
//! witnesses, never over them).
//!
//! Wave-2 pinned the *default*-config footgun (unbounded sentinels, unit step,
//! non-degenerate AX range, real decrement). It did NOT exercise the
//! interplay once the developer sets EXPLICIT bounds:
//!
//! - scroll-tick / stepper saturation exactly AT an explicit boundary (no
//!   overshoot, no wraparound);
//! - `.precision(p)` rounding on the text-side commit (the formatted canonical
//!   value + the AccessKit `value` string);
//! - the AccessKit numeric range publishing the EXPLICIT min/max/step (Wave-2
//!   only asserted a default field's range is non-degenerate);
//! - the AT `SetValue` (`apply_set_value(f64)`) narrowing path clamping into
//!   `[min, max]` across integer and float fields;
//! - a property test for the integer `from_f64` round-then-saturating-cast
//!   composed with the clamp (synthesis proptest target #9): totality +
//!   bounds-containment for arbitrary f64 payloads, incl. ±Inf / NaN / far
//!   out-of-range, over i32 / i64 / u32 / u64.
//!
//! Every arm reads a REAL observable — the bound value `Signal` via `peek()`,
//! the derived text `Signal`, the shake state, or the published AccessKit
//! numeric node — never a source string (band-aid-immune). The proptest asserts
//! an INVARIANT (result always in `[min, max]`, never panics) over
//! proptest-generated payloads, capped so the file runs in seconds.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use openapp_widgets_testkit::NumberFieldProbe as _;

use common::on_main;

use openapp_signals::{Signal, SignalScope};
use openapp_widget::Widget;
use openapp_widgets::{number_field, NumberField};

use proptest::prelude::*;
use proptest::test_runner::Config;

// ─────────────────────────────────────────────────────────────────────────
// Scroll / stepper saturation exactly at an explicit boundary.
// ─────────────────────────────────────────────────────────────────────────

/// A stepper-up at the explicit max saturates AT the max — never overshoots
/// and never wraps. (i32 `step_by` is a `saturating_add`, then clamped.)
#[test]
fn stepper_up_saturates_at_explicit_max() {
    on_main(|| {
        let value: Signal<Option<i32>> = Signal::new(Some(10));
        let field: NumberField<i32> = number_field(value).min(0).max(10).step(1);
        field.probe_step_up();
        assert_eq!(
            field.value_signal().peek().unwrap(),
            10,
            "stepping up while already at the explicit max(10) must stay at 10 \
             (clamp holds the ceiling), never 11 or a wrap"
        );
    });
}

/// A stepper-down at the explicit min saturates AT the min.
#[test]
fn stepper_down_saturates_at_explicit_min() {
    on_main(|| {
        let value: Signal<Option<i32>> = Signal::new(Some(0));
        let field: NumberField<i32> = number_field(value).min(0).max(10).step(1);
        field.probe_step_down();
        assert_eq!(
            field.value_signal().peek().unwrap(),
            0,
            "stepping down while already at the explicit min(0) must stay at 0"
        );
    });
}

/// A scroll tick with a LARGE step is clamped to the explicit bound on the
/// first tick — the scroll path shares the same `[min, max]` clamp as the
/// steppers (`apply_scroll_tick`, positive dy = up).
#[test]
fn scroll_tick_up_clamps_to_explicit_max() {
    on_main(|| {
        let value: Signal<Option<i32>> = Signal::new(Some(8));
        // Step of 50 would land at 58 unclamped; max(10) holds it at 10.
        let field: NumberField<i32> = number_field(value).min(0).max(10).step(50);
        field.probe_scroll_tick(1.0);
        assert_eq!(
            field.value_signal().peek().unwrap(),
            10,
            "a scroll-up with an oversized step must clamp to the explicit max(10)"
        );
    });
}

/// A scroll tick DOWN with a large step clamps to the explicit min.
#[test]
fn scroll_tick_down_clamps_to_explicit_min() {
    on_main(|| {
        let value: Signal<Option<i32>> = Signal::new(Some(3));
        let field: NumberField<i32> = number_field(value).min(0).max(10).step(50);
        field.probe_scroll_tick(-1.0);
        assert_eq!(
            field.value_signal().peek().unwrap(),
            0,
            "a scroll-down with an oversized step must clamp to the explicit min(0)"
        );
    });
}

/// A zero scroll delta is inert (the sign convention: `dy == 0.0` returns).
#[test]
fn scroll_tick_zero_delta_is_inert() {
    on_main(|| {
        let value: Signal<Option<i32>> = Signal::new(Some(5));
        let field: NumberField<i32> = number_field(value).min(0).max(10).step(1);
        field.probe_scroll_tick(0.0);
        assert_eq!(
            field.value_signal().peek().unwrap(),
            5,
            "a zero-magnitude scroll delta must not move the value"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// `.precision(p)` rounding on the text-side commit.
// ─────────────────────────────────────────────────────────────────────────

/// A float field with `.precision(2)` canonicalises a long-decimal typed
/// value on commit: the derived text re-formats to two places and the bound
/// value is the parsed (unrounded) number — the DISPLAY is rounded, the model
/// keeps the parsed value. Asserts the derived text `Signal` (a real
/// observable), not source.
#[test]
fn precision_reformats_committed_text_to_configured_places() {
    on_main(|| {
        let value: Signal<Option<f64>> = Signal::new(Some(0.0));
        let field: NumberField<f64> = number_field(value)
            .min(0.0)
            .max(10.0)
            .step(0.1)
            .precision(2);
        field.set_text_for_test("1.23456".to_string());
        field.commit_text_for_test();
        // Canonical re-format at precision 2 → "1.23".
        assert_eq!(
            field.text_signal_for_test().peek(),
            "1.23",
            "a precision(2) field must canonicalise the committed text to 2 \
             decimal places on commit"
        );
        // The bound value is the parsed number (in range → not clamped).
        assert!(
            (field.value_signal().peek().unwrap() - 1.23456).abs() < 1e-9,
            "the bound value keeps the parsed number; got {}",
            field.value_signal().peek().unwrap()
        );
    });
}

/// Precision rounds half-up in the display: "2.005" at precision(2) formats via
/// Rust's `{:.2}`. We assert the text is a 2-decimal spelling (exactly one dot,
/// two fractional digits) rather than pinning a fp-fragile literal — a totality
/// property of the canonical format, band-aid-immune.
#[test]
fn precision_two_yields_two_fractional_digits() {
    on_main(|| {
        let value: Signal<Option<f64>> = Signal::new(Some(0.0));
        let field: NumberField<f64> = number_field(value).max(100.0).precision(2);
        field.set_text_for_test("7.5".to_string());
        field.commit_text_for_test();
        let text = field.text_signal_for_test().peek();
        let frac = text.split_once('.').map(|(_, f)| f.len());
        assert_eq!(
            frac,
            Some(2),
            "precision(2) must format to exactly two fractional digits; got {text:?}"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// AccessKit numeric range for EXPLICIT bounds (Wave-2 only did the default).
// ─────────────────────────────────────────────────────────────────────────

/// A field with explicit `.min(-5).max(25).step(2)` publishes an AccessKit
/// SpinButton whose numeric range carries EXACTLY those explicit bounds + step
/// (not the type sentinels). Reads the published a11y node, never source.
#[test]
fn explicit_bounds_publish_exact_numeric_range() {
    on_main(|| {
        let value: Signal<Option<i32>> = Signal::new(Some(0));
        let field: NumberField<i32> = number_field(value).min(-5).max(25).step(2);
        let node = <NumberField<i32> as Widget>::accessibility(&field)
            .expect("numeric inputs publish an AccessKit node by default");
        let numeric = node.state.numeric.expect("SpinButton publishes AxNumeric");
        assert_eq!(
            numeric.min,
            Some(-5.0),
            "explicit min(-5) must publish as -5"
        );
        assert_eq!(
            numeric.max,
            Some(25.0),
            "explicit max(25) must publish as 25"
        );
        assert_eq!(
            numeric.step,
            Some(2.0),
            "explicit step(2) must publish as 2"
        );
        assert_eq!(
            numeric.value,
            Some(0.0),
            "the published numeric value tracks the current bound value"
        );
    });
}

/// A field with an explicit non-1 step publishes the step; a field left at the
/// unit-step default publishes step 1 (the default vs explicit distinction the
/// numeric channel must preserve).
#[test]
fn default_vs_explicit_step_publishes_distinctly() {
    on_main(|| {
        // Default unit step.
        let a: NumberField<i32> = number_field(Signal::new(Some(0))).min(0).max(10);
        let na = <NumberField<i32> as Widget>::accessibility(&a).expect("node");
        assert_eq!(
            na.state.numeric.and_then(|n| n.step),
            Some(1.0),
            "a field with no .step() publishes the unit step (1) on the a11y channel"
        );

        // Explicit step 5.
        let b: NumberField<i32> = number_field(Signal::new(Some(0))).min(0).max(10).step(5);
        let nb = <NumberField<i32> as Widget>::accessibility(&b).expect("node");
        assert_eq!(
            nb.state.numeric.and_then(|n| n.step),
            Some(5.0),
            "an explicit .step(5) publishes 5 on the a11y channel"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// AT `SetValue` narrowing path (`apply_set_value(f64)`) clamps into bounds.
// ─────────────────────────────────────────────────────────────────────────

/// An AT `SetValue` far above the explicit max narrows + clamps to the max
/// (integer field: `from_f64` rounds, `clamp_to` bounds).
#[test]
fn set_value_above_max_clamps_integer() {
    on_main(|| {
        let value: Signal<Option<i32>> = Signal::new(Some(5));
        let field: NumberField<i32> = number_field(value).min(0).max(10);
        field.probe_set_value(9_999.0);
        assert_eq!(
            field.value_signal().peek().unwrap(),
            10,
            "an AT SetValue above max(10) must clamp to 10"
        );
    });
}

/// An AT `SetValue` below the explicit min clamps to the min for a float field.
#[test]
fn set_value_below_min_clamps_float() {
    on_main(|| {
        let value: Signal<Option<f64>> = Signal::new(Some(5.0));
        let field: NumberField<f64> = number_field(value).min(1.0).max(9.0);
        field.probe_set_value(-100.0);
        assert!(
            (field.value_signal().peek().unwrap() - 1.0).abs() < 1e-9,
            "an AT SetValue below min(1.0) must clamp to 1.0; got {}",
            field.value_signal().peek().unwrap()
        );
    });
}

/// An AT `SetValue` of a non-finite payload (`f64::INFINITY`) on an integer
/// field must NOT panic and must land within `[min, max]` — the round-then-
/// saturating-cast (`v.round() as i32` saturates at the extrema) composed with
/// the clamp is total. This is the point-witness for synthesis proptest #9.
#[test]
fn set_value_non_finite_is_total_and_bounded_integer() {
    on_main(|| {
        let value: Signal<Option<i32>> = Signal::new(Some(5));
        let field: NumberField<i32> = number_field(value).min(0).max(10);
        field.probe_set_value(f64::INFINITY);
        let v = field.value_signal().peek().unwrap();
        assert!(
            (0..=10).contains(&v),
            "SetValue(+Inf) must saturate + clamp into [0, 10]; got {v}"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// PROPERTY (synthesis proptest #9) — integer `from_f64` ∘ clamp totality.
//
// For any finite-or-not f64 payload and any explicit `[min, max]` with
// min <= max, an AT SetValue lands the bound value strictly within [min, max]
// and never panics. Covers i32 / i64 / u32 / u64.
//
// miri-viable in spirit (the arithmetic is pure `round`/`as`/compare); the
// widget construction pulls Signal machinery, so this runs under the normal
// test profile, not miri.
// ─────────────────────────────────────────────────────────────────────────

macro_rules! prop_set_value_bounded {
    ($name:ident, $t:ty, $lo:expr, $hi:expr) => {
        #[test]
        fn $name() {
            on_main(|| {
                let mut runner = crate::common::property_runner!(Config {
                    cases: 384,
                    ..Config::default()
                });
                runner
                    .run(
                        &(
                            // arbitrary payload incl ±Inf/NaN/huge
                            prop_oneof![
                                any::<f64>(),
                                Just(f64::INFINITY),
                                Just(f64::NEG_INFINITY),
                                Just(f64::NAN),
                                (-1e300f64..1e300),
                            ],
                            // an ordered [min, max] window inside the type range
                            ($lo..=$hi, $lo..=$hi),
                        ),
                        |(payload, (a, b))| {
                            let (min, max) = if a <= b { (a, b) } else { (b, a) };
                            let out = {
                                let scope = SignalScope::new();
                                scope.run(|| {
                                    let field: NumberField<$t> =
                                        number_field(Signal::new(Some(min))).min(min).max(max);
                                    field.probe_set_value(payload);
                                    field.value_signal().peek().unwrap()
                                })
                            };
                            prop_assert!(
                                out >= min && out <= max,
                                "SetValue({}) on [{}, {}] escaped bounds: {}",
                                payload,
                                min,
                                max,
                                out
                            );
                            Ok(())
                        },
                    )
                    .expect("integer from_f64 ∘ clamp is total + bounded");
            });
        }
    };
}

prop_set_value_bounded!(prop_set_value_bounded_i32, i32, i32::MIN, i32::MAX);
prop_set_value_bounded!(prop_set_value_bounded_i64, i64, i64::MIN, i64::MAX);
prop_set_value_bounded!(prop_set_value_bounded_u32, u32, u32::MIN, u32::MAX);
prop_set_value_bounded!(prop_set_value_bounded_u64, u64, u64::MIN, u64::MAX);
