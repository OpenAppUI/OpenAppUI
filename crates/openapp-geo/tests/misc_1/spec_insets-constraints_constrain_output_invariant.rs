//! W9 — `constrain` output invariant (PLAN §8.1 #4), STRENGTHENED across a
//! wider adversarial matrix than `properties.rs`.
//!
//! Contract (src/constraints.rs:50): the result always satisfies
//! `min <= field <= max.max(min)` and is never `NaN`. `properties.rs` exercises
//! this only for bounds in `0..200` with `any::<f32>()` inputs; this file
//! widens the INPUT distribution to explicitly include `f32::MAX`, subnormals
//! (`f32::MIN_POSITIVE`), `+/-inf`, `-0.0`, and zero, and widens BOUNDS into the
//! `f32::MAX` / subnormal / `+inf` range — while keeping bounds FINITE-or-+inf
//! and NON-NaN (NaN-min panics today; that is W1).
//!
//! CLASSIFICATION: GREEN_COVERAGE for non-NaN bounds.
//!
//! Comparisons use exact `<=`/`>=`/`!is_nan` (an invariant on a clamp result is
//! exact, not approximate).

use openapp_geo::{BoxConstraints, Size};
use proptest::prelude::*;

/// Adversarial scalar fixtures used both as inputs and (the non-NaN ones) as
/// bounds. NaN is deliberately excluded from the BOUND set (W1).
fn extreme_values() -> Vec<f32> {
    vec![
        0.0,
        -0.0,
        f32::MIN_POSITIVE, // smallest positive subnormal-adjacent normal
        1.0,
        100.0,
        f32::MAX,
        f32::INFINITY,
        f32::NEG_INFINITY,
        -1.0,
        -f32::MAX,
    ]
}

/// Exhaustive cross-product of extreme inputs over a set of non-NaN bound
/// combinations. Asserts the full output invariant on every cell.
#[test]
fn constrain_output_invariant_extreme_grid() {
    // Bounds drawn from finite/+inf extremes only (NO NaN — that is W1).
    let bound_vals = [0.0_f32, 1.0, 100.0, f32::MAX, f32::INFINITY];
    for &min_w in &bound_vals {
        for &max_w in &bound_vals {
            for &min_h in &bound_vals {
                for &max_h in &bound_vals {
                    let c = BoxConstraints {
                        min: Size {
                            width: min_w,
                            height: min_h,
                        },
                        max: Size {
                            width: max_w,
                            height: max_h,
                        },
                    };
                    for &in_w in &extreme_values() {
                        for &in_h in &extreme_values() {
                            let s = c.constrain(Size {
                                width: in_w,
                                height: in_h,
                            });
                            // Never NaN.
                            assert!(
                                !s.width.is_nan() && !s.height.is_nan(),
                                "NaN result for min=({min_w},{min_h}) \
                                 max=({max_w},{max_h}) in=({in_w},{in_h}) -> {s:?}"
                            );
                            // Never below min.
                            assert!(
                                s.width >= min_w && s.height >= min_h,
                                "below min for min=({min_w},{min_h}) \
                                 max=({max_w},{max_h}) in=({in_w},{in_h}) -> {s:?}"
                            );
                            // Never above max.max(min) (handles max<min).
                            assert!(
                                s.width <= max_w.max(min_w) && s.height <= max_h.max(min_h),
                                "above max.max(min) for min=({min_w},{min_h}) \
                                 max=({max_w},{max_h}) in=({in_w},{in_h}) -> {s:?}"
                            );
                        }
                    }
                }
            }
        }
    }
}

proptest! {
    /// Wider proptest than properties.rs: bounds span `0..f32::MAX` (finite,
    /// non-NaN), inputs are `any::<f32>()` mixed with explicit extremes via a
    /// `prop_oneof!` strategy.
    #[test]
    fn constrain_output_invariant_proptest(
        min_w in 0.0_f32..f32::MAX, min_h in 0.0_f32..f32::MAX,
        max_w in 0.0_f32..f32::MAX, max_h in 0.0_f32..f32::MAX,
        in_w in prop_oneof![
            Just(f32::INFINITY), Just(f32::NEG_INFINITY),
            Just(f32::MAX), Just(0.0_f32), Just(-0.0_f32),
            Just(f32::MIN_POSITIVE), any::<f32>(),
        ],
        in_h in prop_oneof![
            Just(f32::INFINITY), Just(f32::NEG_INFINITY),
            Just(f32::MAX), Just(0.0_f32), Just(-0.0_f32),
            Just(f32::MIN_POSITIVE), any::<f32>(),
        ],
    ) {
        let c = BoxConstraints {
            min: Size { width: min_w, height: min_h },
            max: Size { width: max_w, height: max_h },
        };
        let s = c.constrain(Size { width: in_w, height: in_h });
        prop_assert!(!s.width.is_nan() && !s.height.is_nan());
        prop_assert!(s.width  >= min_w && s.height >= min_h);
        prop_assert!(s.width  <= max_w.max(min_w));
        prop_assert!(s.height <= max_h.max(min_h));
    }
}
