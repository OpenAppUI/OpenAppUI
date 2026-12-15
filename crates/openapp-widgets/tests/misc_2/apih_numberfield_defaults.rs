//! api-harden CARD-4 — `NumberField` default-bounds / default-step footgun.
//!
//! Regression witnesses for
//! `pickers:numberfield-default-bounds-silently-pin-value`.
//!
//! Pre-fix, `NumberField::new` seeded `min == max == step == initial`
//! (the seed value read from the bound `Signal<T>`), a degenerate
//! `[a, a]` clamp with a zero-magnitude step. The observable damage:
//!
//! 1. Setting only `.max(v)` left `min == initial`, so typing an
//!    in-range value BELOW the seed clamped back to the seed (and shook).
//! 2. Omitting `.step(..)` left `step == initial`, so every stepper /
//!    scroll tick was `self + initial` → often a no-op (frozen steppers).
//! 3. A default-configured field published a degenerate `min == max`
//!    numeric range to AccessKit.
//!
//! The owner-approved fix defaults `min`/`max` to the numeric type's
//! natural unbounded sentinels (`Number::MIN`/`Number::MAX`) and `step`
//! to the per-type unit (`Number::UNIT` = 1 / 1.0), and reconciles the
//! stepper-down path to a real decrement (never a snap to the unbounded
//! `min`).
//!
//! Band-aid-immune: every arm asserts a real observable — the bound
//! value `Signal` via `peek()`, the shake state, or the published
//! AccessKit numeric range — never a source string.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use openapp_widgets_testkit::NumberFieldProbe as _;

use openapp_signals::Signal;
use openapp_widget::Widget;
use openapp_widgets::{number_field, NumberField};

use common::on_main;

/// **Arm 1 — `.max()` only must not pin against the seed.** A field
/// seeded at 50 with only `.max(100)` set (no `.min`) must accept a
/// typed in-range value of 10 on commit — the default lower bound is
/// the type's unbounded sentinel, NOT the seed. Pre-fix `min == 50`, so
/// `clamp_to(50, 100)` pulled the typed 10 back to 50.
#[test]
fn max_only_does_not_pin_typed_value_to_seed() {
    on_main(|| {
        let value: Signal<Option<i32>> = Signal::new(Some(50));
        let field: NumberField<i32> = number_field(value).max(100);
        // Drive the §34 text-side commit path with a typed in-range value.
        field.set_text_for_test("10".to_string());
        field.commit_text_for_test();
        assert_eq!(
            field.value_signal().peek().unwrap(),
            10,
            "a field seeded at 50 with only .max(100) must accept a typed 10 \
             (default min is the type's unbounded sentinel, not the seed 50)"
        );
    });
}

/// **Arm 1b — the pin also must not fire the out-of-range shake.** The
/// typed 10 is in range under an unbounded min, so committing it must
/// NOT trigger the clamp shake. Pre-fix the clamp moved 10 → 50 and
/// kicked the shake track. `None` here means no clamp ever shook (the
/// track is minted lazily on the first clamp-moved commit).
#[test]
fn max_only_in_range_commit_does_not_shake() {
    on_main(|| {
        let value: Signal<Option<i32>> = Signal::new(Some(50));
        let field: NumberField<i32> = number_field(value).max(100);
        field.set_text_for_test("10".to_string());
        field.commit_text_for_test();
        assert_eq!(
            field.shake_state_for_test(),
            None,
            "an in-range typed commit must not clamp, so the shake track must \
             never be minted (pre-fix the seed floor clamped 10 → 50 and shook)"
        );
    });
}

/// **Arm 2 — a field without `.step()` must still step.** A field with
/// explicit `.min(0).max(100)` but NO `.step(..)` must move on
/// stepper-up: the default step is the per-type unit (1), not the seed.
/// Pre-fix `step == 0` so `step_by(0)` was inert and the steppers were
/// dead.
#[test]
fn default_step_moves_the_value() {
    on_main(|| {
        let value: Signal<Option<i32>> = Signal::new(Some(0));
        let field: NumberField<i32> = number_field(value).min(0).max(100);
        field.probe_step_up();
        assert_eq!(
            field.value_signal().peek().unwrap(),
            1,
            "a field with no .step() must default to a unit step (1) so \
             stepper-up moves 0 → 1 (pre-fix step == 0 froze the steppers)"
        );
    });
}

/// **Arm 2b — the default unit step for floats.** The per-type unit for
/// a float field is `1.0`; a bare float field steps by 1.0.
#[test]
fn default_step_moves_float_value() {
    on_main(|| {
        let value: Signal<Option<f64>> = Signal::new(Some(0.0));
        let field: NumberField<f64> = number_field(value).min(0.0).max(100.0);
        field.probe_step_up();
        assert!(
            (field.value_signal().peek().unwrap() - 1.0).abs() < 1e-9,
            "a bare float field must default to a 1.0 unit step; got {}",
            field.value_signal().peek().unwrap()
        );
    });
}

/// **Arm 3 — a default-configured field publishes a NON-degenerate
/// numeric range.** A field with no `.min`/`.max` must publish an
/// AccessKit numeric range with `min < max` (the unbounded sentinels),
/// not the degenerate `min == max == seed` VoiceOver would announce as a
/// zero-width range. Asserts the real published a11y node, not source.
#[test]
fn default_field_publishes_non_degenerate_numeric_range() {
    on_main(|| {
        let value: Signal<Option<i32>> = Signal::new(Some(50));
        let field: NumberField<i32> = number_field(value);
        let node = <NumberField<i32> as Widget>::accessibility(&field)
            .expect("numeric inputs publish an AccessKit node by default");
        let numeric = node
            .state
            .numeric
            .expect("SpinButton publishes an AxNumeric range");
        let min = numeric.min.expect("numeric range carries a min");
        let max = numeric.max.expect("numeric range carries a max");
        assert!(
            min < max,
            "a default-configured field must publish a non-degenerate numeric \
             range (unbounded sentinels), got min={min} max={max}"
        );
    });
}

/// **Arm 4 — stepper-down is a real decrement, never a snap to the
/// unbounded min.** With the default (unbounded) min, stepping down from
/// 50 by the unit step must yield 49 — NOT the type minimum. Pre-fix
/// `compute_step_down` snapped straight to `min`, which under the new
/// unbounded default would be catastrophic (`i32::MIN`).
#[test]
fn stepper_down_decrements_not_snaps_to_min() {
    on_main(|| {
        let value: Signal<Option<i32>> = Signal::new(Some(50));
        // No .min → unbounded; explicit unit step for clarity.
        let field: NumberField<i32> = number_field(value).step(1);
        field.probe_step_down();
        assert_eq!(
            field.value_signal().peek().unwrap(),
            49,
            "stepping down from 50 by 1 must yield 49 (a real decrement), \
             never a snap to the unbounded type minimum"
        );
    });
}

/// **Arm 5 — explicit bounds still clamp exactly as before.** The fix
/// must not disturb explicit-bounds semantics: an explicit `.min/.max`
/// field still clamps an out-of-range typed value on commit (and shakes).
#[test]
fn explicit_bounds_clamping_unchanged() {
    on_main(|| {
        let value: Signal<Option<i32>> = Signal::new(Some(5));
        let field: NumberField<i32> = number_field(value).min(0).max(10).step(1);
        // Type an over-range value → clamps to max 10 + shakes.
        field.set_text_for_test("99".to_string());
        field.commit_text_for_test();
        assert_eq!(
            field.value_signal().peek().unwrap(),
            10,
            "explicit .max(10) must still clamp a typed 99 down to 10 on commit"
        );
        let shake = field
            .shake_state_for_test()
            .expect("an out-of-range explicit-bounds clamp must mint the shake track");
        assert!(
            shake.0,
            "the explicit-bounds out-of-range clamp must kick the shake animation"
        );
    });
}
