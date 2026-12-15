//! **The real-frame smoke's p99 sampler** (P4.9.11 / perf-robust-5; cut down
//! by cards `w5-59` and `w5-64`).
//!
//! Included via `#[path = "perf_baselines/harness.rs"] mod perf_harness;`.
//! Pure-stdlib and self-contained.
//!
//! Every perf witness pins WORK now (evaluations, hit-test visits, layout
//! solves and measures, text shapes). The one wall-clock arm left, the
//! real-frame smoke, budgets from the ARCH §15.4 vsync interval and samples
//! its p99 here. There is no committed baseline, band factor or env arm.

#![allow(dead_code)]

use std::time::Instant;

/// Measure `body` over `iters` samples (after `warm` warm-ups) and return the
/// p99 sample wall-clock in nanoseconds. p99 (not max) absorbs the occasional
/// scheduler hiccup on a shared host while still catching a graded slowdown
/// across the bulk of samples.
pub fn measure_p99_ns(warm: usize, iters: usize, mut body: impl FnMut()) -> u128 {
    for _ in 0..warm {
        body();
    }
    let mut samples: Vec<u128> = Vec::with_capacity(iters);
    for _ in 0..iters {
        let start = Instant::now();
        body();
        samples.push(start.elapsed().as_nanos());
    }
    samples.sort_unstable();
    // p99 index: ceil(0.99 * (n-1)).
    let idx = (((samples.len() - 1) as f64) * 0.99).ceil() as usize;
    samples[idx.min(samples.len() - 1)]
}
