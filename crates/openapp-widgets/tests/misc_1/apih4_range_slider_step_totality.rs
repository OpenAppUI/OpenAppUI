//! **public-widget-API airtight — `RangeSlider::clamp_quantize` STEP-channel
//! totality (sibling-mirror of the Slider/Dial `step.is_finite()` gate).**
//!
//! `Slider::clamp_quantize` (`slider.rs`) and `Dial::clamp_quantize`
//! (`dial.rs`) both quantize ONLY for a FINITE positive step
//! (`self.step > 0.0 && self.step.is_finite()`) and re-clamp with
//! `.max(lo).min(hi)` rather than `f32::clamp`. `RangeSlider::clamp_quantize`
//! (`range_slider.rs`) alone omitted that gate: `if self.step > 0.0 { … }`
//! plus a bare `.clamp(lo, hi)`.
//!
//! With a non-finite POSITIVE step (`+Inf`), the un-gated arm computes
//! `steps = ((clamped - lo) / Inf).round() == 0.0`, then
//! `lo + steps * step == lo + 0.0 * Inf == lo + NaN == NaN`, and
//! `NaN.clamp(lo, hi)` returns `NaN` (a `NaN` self survives `f32::clamp` —
//! only the BOUNDS are asserted). So `clamp_quantize` — the single source of
//! truth for "what value does this raw position resolve to" — returns `NaN`.
//!
//! This is latent, not dead: the public drag/keyboard paths route the result
//! through `write_thumb_raw`'s `min_distance` cross-clamp
//! (`raw.min(cur_hi - md).max(min)` / `raw.max(cur_lo + md).min(max)`), whose
//! `f32::min`/`f32::max` pins DISCARD a `NaN` operand and thereby MASK the
//! non-total helper today. The fix is a one-line sibling-mirror: gate the
//! quantize on `self.step.is_finite()` and re-clamp with `.max(lo).min(hi)`.
//!
//! Observable is band-aid-immune: the value `clamp_quantize` resolves to,
//! read straight off the private SSOT via `clamp_quantize_for_test`.
//!
//! AP#18: reverting the `&& self.step.is_finite()` gate (or the
//! `.max(lo).min(hi)` re-clamp) in `RangeSlider::clamp_quantize` re-REDs the
//! `+Inf`-step cases here.

#![forbid(unsafe_code)]

use openapp_signals::{Signal, SignalScope};
use openapp_widgets::RangeSlider;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Every step shape a computed/hostile caller can hand `.step(..)`, paired
/// with the resolved-value expectation. A non-finite or non-positive step is
/// CONTINUOUS (no quantization): `clamp_quantize(raw) == raw.clamp(min, max)`.
/// A finite positive step quantizes to the nearest multiple from `min`.
#[test]
fn range_slider_clamp_quantize_is_total_over_every_step() {
    on_main(|| {
        // raw = 37.0 inside the domain [0, 100]; a continuous resolve leaves
        // it at 37.0, a step-of-10 resolve snaps it to 40.0.
        const RAW: f32 = 37.0;
        // (step, expected resolved value).
        let cases: [(f32, f32); 6] = [
            (10.0, 40.0),             // finite positive → quantize to 40
            (0.0, RAW),               // zero → continuous
            (-5.0, RAW),              // negative → continuous
            (f32::INFINITY, RAW),     // +Inf → MUST stay continuous, not NaN
            (f32::NAN, RAW),          // NaN → continuous (already excluded by >0)
            (f32::NEG_INFINITY, RAW), // -Inf → continuous
        ];
        for (step, expected) in cases {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::new((20.0_f32, 80.0_f32));
                let rs = RangeSlider::new(value).range(0.0, 100.0).step(step);
                let resolved = rs.clamp_quantize_for_test(RAW);
                assert!(
                    resolved.is_finite(),
                    "RangeSlider::clamp_quantize resolved a NON-FINITE {resolved} \
                     for step={step} (the internal SSOT is non-total — a non-finite \
                     step poisons the resolved value; masked live only by the \
                     min_distance cross-clamp)"
                );
                assert_eq!(
                    resolved, expected,
                    "RangeSlider::clamp_quantize(step={step}) resolved {resolved}, \
                     expected {expected}"
                );
            });
        }
    });
}
