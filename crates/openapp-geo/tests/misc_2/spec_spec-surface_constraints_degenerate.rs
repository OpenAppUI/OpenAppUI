//! Spec-surface conformance: `BoxConstraints::constrain` under degenerate /
//! extreme bounds AND inputs.
//!
//! Contract (src/constraints.rs:38-51): `constrain` is documented to
//! **never panic** and to always return a `Size` whose fields satisfy
//! `min <= field <= max.max(min)` (component-wise). The doc enumerates the
//! adversarial-input handling: NaN input -> 0, negative input -> 0, `+inf`
//! input -> clamps to max, malformed `max < min` -> contracts to `min`.
//!
//! GAP this file pins: the existing proptest (`properties.rs:344-359`) only
//! draws *finite, non-negative* `min`/`max` bounds (`0.0..50.0`, `0.0..200.0`)
//! and so never exercises a degenerate **bound**. The sanitizer in
//! `constrain` cleans only the *input* `s`, not the `min`/`max` clamp bounds.
//! When `min` is `NaN`, `f32::clamp(_, NaN, _)` panics with
//! "min > max, or either was NaN" — a direct violation of the never-panic
//! contract. W1/W2 below are the RED witnesses for that fix: they require
//! sanitizing the `min` (and `max`) clamp bounds before clamping.
//!
//! Band-aid immunity: W2 draws `any::<f32>()` for BOTH min and max (not just
//! the input), so a fix that only special-cases one literal NaN cannot pass.

use openapp_geo::{BoxConstraints, Size};
use proptest::prelude::*;

/// Helper: run `constrain` capturing any panic as `Err`.
fn try_constrain(min: Size, max: Size, input: Size) -> Result<Size, ()> {
    std::panic::catch_unwind(|| BoxConstraints { min, max }.constrain(input)).map_err(|_| ())
}

// ---- W1: constrain with NaN `min` must NOT panic, and must return a finite,
// in-range Size (sanitized-min treated as 0). -------------------------------

/// W1: `min.width = NaN` MUST NOT panic. Post-wire the NaN min bound is
/// sanitized to 0, so the result clamps the well-behaved input into
/// `[0, max]` on that axis and respects the finite min on the other axis.
#[test]
fn constrain_nan_min_width_does_not_panic() {
    let c = BoxConstraints {
        min: Size {
            width: f32::NAN,
            height: 10.0,
        },
        max: Size {
            width: 100.0,
            height: 100.0,
        },
    };
    let r = std::panic::catch_unwind(|| {
        c.constrain(Size {
            width: 50.0,
            height: 50.0,
        })
    });
    let s = r.expect("constrain must NOT panic on NaN min (contract: never panics)");
    // NaN min -> sanitized to 0 -> input 50 clamps within [0, 100].
    assert!(
        s.width.is_finite(),
        "result width must be finite, got {}",
        s.width
    );
    assert!(
        (0.0..=100.0).contains(&s.width),
        "width {} out of [0,100]",
        s.width
    );
    // The finite-min axis is untouched: 50 is within [10, 100].
    assert_eq!(s.height, 50.0);
}

/// W1b: NaN on the *height* min axis is the same defect — pin it independently
/// so a width-only fix cannot pass.
#[test]
fn constrain_nan_min_height_does_not_panic() {
    let c = BoxConstraints {
        min: Size {
            width: 10.0,
            height: f32::NAN,
        },
        max: Size {
            width: 100.0,
            height: 100.0,
        },
    };
    let r = std::panic::catch_unwind(|| {
        c.constrain(Size {
            width: 50.0,
            height: 50.0,
        })
    });
    let s = r.expect("constrain must NOT panic on NaN min height");
    assert!(
        s.height.is_finite(),
        "result height must be finite, got {}",
        s.height
    );
    assert!((0.0..=100.0).contains(&s.height));
    assert_eq!(s.width, 50.0);
}

/// W1c: both axes NaN min, with an adversarial NaN/inf input on top. Must not
/// panic; both result fields finite and within `[0, max]`.
#[test]
fn constrain_nan_min_both_axes_with_adversarial_input() {
    let c = BoxConstraints {
        min: Size {
            width: f32::NAN,
            height: f32::NAN,
        },
        max: Size {
            width: 100.0,
            height: 100.0,
        },
    };
    let r = std::panic::catch_unwind(|| {
        c.constrain(Size {
            width: f32::NAN,
            height: f32::INFINITY,
        })
    });
    let s = r.expect("constrain must NOT panic on NaN min + NaN/inf input");
    assert!(s.width.is_finite() && s.height.is_finite());
    assert!((0.0..=100.0).contains(&s.width));
    assert!((0.0..=100.0).contains(&s.height));
}

// ---- W2: total-domain proptest over ALL of min, max, and input. ------------

proptest! {
    /// W2: For ANY `min`, `max`, and input drawn from the full f32 domain
    /// (NaN, +/-inf, MIN, MAX, subnormals), `constrain`:
    ///   1. never panics,
    ///   2. never returns NaN,
    ///   3. returns a result within `[sanitized_min, max.max(sanitized_min)]`,
    /// where `sanitized_min` maps NaN/negative min to 0 (the documented
    /// adversarial-input rule applied to the *bound*).
    ///
    /// This draws min AND max from `any::<f32>()`, so a fix that only guards
    /// one literal NaN bound cannot satisfy it.
    #[test]
    fn constrain_total_domain_never_panics_never_nan(
        min_w in any::<f32>(), min_h in any::<f32>(),
        max_w in any::<f32>(), max_h in any::<f32>(),
        in_w  in any::<f32>(), in_h  in any::<f32>(),
    ) {
        let min = Size { width: min_w, height: min_h };
        let max = Size { width: max_w, height: max_h };
        let input = Size { width: in_w, height: in_h };

        let r = try_constrain(min, max, input);
        prop_assert!(r.is_ok(), "constrain panicked on min={min:?} max={max:?} input={input:?}");
        let s = r.unwrap();

        // Never NaN (the never-panic + always-a-Size contract is only useful
        // if that Size is meaningful).
        prop_assert!(!s.width.is_nan(),  "NaN width from min={min:?} max={max:?} input={input:?}");
        prop_assert!(!s.height.is_nan(), "NaN height from min={min:?} max={max:?} input={input:?}");

        // Bound check using the documented sanitizer applied to the min bound.
        let san = |v: f32| if v.is_nan() || v < 0.0 { 0.0 } else { v };
        let smin_w = san(min_w);
        let smin_h = san(min_h);
        // max bound: NaN/neg max sanitizes too, then floored at sanitized min.
        let smax_w = san(max_w).max(smin_w);
        let smax_h = san(max_h).max(smin_h);

        // Result never below sanitized min.
        prop_assert!(s.width  >= smin_w, "width {} < min {}", s.width, smin_w);
        prop_assert!(s.height >= smin_h, "height {} < min {}", s.height, smin_h);
        // Result never above sanitized-max-or-min.
        prop_assert!(s.width  <= smax_w, "width {} > max {}", s.width, smax_w);
        prop_assert!(s.height <= smax_h, "height {} > max {}", s.height, smax_h);
    }
}
