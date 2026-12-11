//! **Phase 6.6 AIRTIGHT — fix unit `reactive` (RTP-2) TOTALITY property.**
//!
//! `ProgressBar::accessibility()` publishes a determinate fraction as the
//! AccessKit numeric value. For ANY `f32` on the bound `progress` signal —
//! including NaN, ±Inf, and arbitrary out-of-range magnitudes — the published
//! numeric value must be:
//!
//! 1. **FINITE** (never NaN / ±Inf reaching `accesskit::Node::set_numeric_value`);
//! 2. **in the unit interval** `[0.0, 1.0]` (the documented saturate contract);
//! 3. **consistent** with the `"NN%"` percent readout — both saturate the same
//!    way, so the two AT announcements never diverge (the RTP-2 defect was a
//!    NaN that published `f64::NAN` numeric while the readout collapsed to "0%").
//!
//! This is the band-aid-immune totality invariant for the RTP-2 finitization
//! (`progress.rs` accessibility read): a bare `.clamp(0.0, 1.0)` is a NO-OP on
//! NaN, so a non-finite fraction would violate (1)+(3). Reverting the finitize
//! re-REDs this (the NaN/±Inf cases fail finiteness).
//!
//! Signal ops run on the singleton worker thread (`on_main`) so the
//! main-thread-pinned signals runtime stays happy; one `TestRunner` inside a
//! single `on_main` keeps every iteration on the worker.
//!
//! DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.

#![forbid(unsafe_code)]

use openapp_signals::{Signal, SignalScope};
use openapp_widget::Widget;
use openapp_widgets::ProgressBar;
use proptest::prelude::*;
use proptest::test_runner::Config;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Parse the published `"NN%"` readout back to its integer percent.
fn percent_of(readout: &str) -> i64 {
    readout
        .strip_suffix('%')
        .and_then(|n| n.parse::<i64>().ok())
        .unwrap_or_else(|| panic!("malformed percent readout {readout:?}"))
}

#[test]
fn progressbar_a11y_numeric_value_is_total_finite_and_consistent() {
    on_main(|| {
        let mut runner = crate::common::property_runner!(Config {
            cases: 512,
            ..Config::default()
        });

        // Explicitly weight the pathological / boundary values into the
        // strategy so EVERY run exercises NaN / ±Inf (a bare `any::<f32>()`
        // almost never draws them, and they are exactly the inputs the RTP-2
        // finitize defends — a band-aid-immune proptest must hit them).
        let strategy = prop_oneof![
            4 => any::<f32>(),
            1 => Just(f32::NAN),
            1 => Just(f32::INFINITY),
            1 => Just(f32::NEG_INFINITY),
            1 => Just(0.0f32),
            1 => Just(1.0f32),
            1 => -1.0e30f32..1.0e30f32,
        ];
        runner
            .run(&strategy, |frac| {
                let scope = SignalScope::new();
                scope.run(|| {
                    let bar = ProgressBar::new(Signal::new(frac));
                    let node = <ProgressBar as Widget>::accessibility(&bar)
                        .expect("a determinate ProgressBar always publishes a node");
                    let numeric = node
                        .state
                        .numeric
                        .expect("a determinate ProgressBar carries a numeric range");
                    let value = numeric.value.expect("the numeric range carries a value");

                    // (1) totality: always finite — no NaN/±Inf reaches AccessKit.
                    prop_assert!(
                        value.is_finite(),
                        "RTP-2 totality — numeric value must be finite for any \
                         f32 fraction (frac={frac}); got {value}"
                    );
                    // (2) saturated into the unit interval.
                    prop_assert!(
                        (0.0..=1.0).contains(&value),
                        "RTP-2 — numeric value must saturate into [0.0, 1.0] \
                         (frac={frac}); got {value}"
                    );

                    // (3) consistency with the percent readout: the readout is
                    // well-formed and agrees with the numeric value to within the
                    // 1-percent quantization granularity. (The readout rounds the
                    // finitized f32 in f32; the numeric value is its f64
                    // round-trip — at a `.5` boundary the f32-vs-f64 round can
                    // differ by one percent, which is the genuine quantization
                    // step, not a divergence. The RTP-2 defect was a > 1.0
                    // divergence: NaN numeric vs "0%" readout.)
                    let readout = node.value.expect("determinate bar carries a readout");
                    let pct = percent_of(&readout);
                    prop_assert!(
                        (0..=100).contains(&pct),
                        "RTP-2 — percent readout must be in 0..=100 (frac={frac}); \
                         got {readout:?}"
                    );
                    let divergence = (pct as f64 - value * 100.0).abs();
                    prop_assert!(
                        divergence <= 1.0,
                        "RTP-2 — the percent readout ({readout}) and the numeric \
                         value ({value}) must announce the SAME saturated progress \
                         to within the 1-percent quantization step (frac={frac}); \
                         divergence={divergence}"
                    );
                    Ok(())
                })?;
                Ok(())
            })
            .unwrap();
    });
}
