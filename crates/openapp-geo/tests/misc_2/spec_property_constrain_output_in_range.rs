//! Property witness — `BoxConstraints::constrain` output stays in range over
//! the FINITE-bound domain.
//!
//!   W8  for finite min/max and ARBITRARY input size `s`:
//!         min <= out <= max.max(min)   componentwise, and out is never NaN.
//!
//! This re-states the in-range invariant on the *safe* domain (finite bounds),
//! deliberately disjoint from the NaN/inf-in-`min` panic case which lives in
//! `spec_property_no_panic_extreme_floats.rs` (W10). Keeping them apart means
//! this file stays GREEN even while W10 is RED, so a regression here is
//! unambiguously an in-range failure, not the known panic.
//!
//! Differs from `properties.rs::box_constraints_constrain_handles_adversarial_inputs`
//! by (a) widening the input `s` to the full `any::<f32>()` extreme domain
//! INCLUDING NaN/inf (which the bounds being finite must still absorb), and
//! (b) asserting the documented `min <= out` lower bound holds even when `s`
//! is adversarial.
//!
//! FLOAT DISCIPLINE: comparisons are order relations against the (finite)
//! bounds — no float-equality, no tolerance needed; the contract is exact
//! ordering plus `!is_nan`.

use openapp_geo::{BoxConstraints, Size};
use proptest::prelude::*;

// -----------------------------------------------------------------
// W8 — output in [min, max.max(min)] and finite, for finite bounds + any s.
// -----------------------------------------------------------------
#[test]
fn constrain_output_in_range_finite_bounds() {
    proptest!(|(
        // FINITE bounds (the safe domain). Includes the malformed max<min
        // case, which must contract to min.
        min_w in 0.0_f32..1000.0, min_h in 0.0_f32..1000.0,
        max_w in 0.0_f32..1000.0, max_h in 0.0_f32..1000.0,
        // Input size is fully adversarial — NaN/±inf/MAX all in scope.
        in_w in any::<f32>(), in_h in any::<f32>(),
    )| {
        let bc = BoxConstraints {
            min: Size { width: min_w, height: min_h },
            max: Size { width: max_w, height: max_h },
        };
        let out = bc.constrain(Size { width: in_w, height: in_h });

        // Never below min.
        prop_assert!(out.width  >= min_w, "w {} < min {}", out.width, min_w);
        prop_assert!(out.height >= min_h, "h {} < min {}", out.height, min_h);
        // Never above max-or-min (covers malformed max < min).
        prop_assert!(out.width  <= max_w.max(min_w));
        prop_assert!(out.height <= max_h.max(min_h));
        // Output is always a real number — sanitization absorbed the input.
        prop_assert!(!out.width.is_nan());
        prop_assert!(!out.height.is_nan());
        prop_assert!(out.width.is_finite());
        prop_assert!(out.height.is_finite());
    });
}
