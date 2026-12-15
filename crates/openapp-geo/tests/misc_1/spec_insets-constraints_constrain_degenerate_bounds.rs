//! W3 — `constrain` under EXTREME bounds & inputs (degenerate matrix).
//!
//! Broadens the single-fixture coverage in `properties.rs` across the
//! load-bearing extremes for a geometry crate: `+inf` max passthrough,
//! `f32::MAX` everywhere (no overflow to inf), zero constraints, malformed
//! `max < min` ("min-wins") for inputs both below and inside the stale range,
//! and `+/-inf` inputs against finite bounds.
//!
//! CLASSIFICATION: GREEN_COVERAGE (all verified against current src). NaN
//! *bounds* are NOT exercised here — that is W1.
//!
//! All comparisons are EXACT: clamping finite values to finite bounds, and the
//! pass-through of a finite input under an infinite ceiling, are bit-exact.

use openapp_geo::{BoxConstraints, Size};

fn bc(min_w: f32, min_h: f32, max_w: f32, max_h: f32) -> BoxConstraints {
    BoxConstraints {
        min: Size {
            width: min_w,
            height: min_h,
        },
        max: Size {
            width: max_w,
            height: max_h,
        },
    }
}

/// `+inf` max = unbounded ceiling. A finite input must pass through verbatim.
#[test]
fn constrain_infinite_max_passes_finite_input_through() {
    let c = bc(0.0, 0.0, f32::INFINITY, f32::INFINITY);
    let s = c.constrain(Size {
        width: 12345.0,
        height: 67890.0,
    });
    assert_eq!(
        s,
        Size {
            width: 12345.0,
            height: 67890.0
        }
    );
}

/// `f32::MAX` everywhere must return `f32::MAX` with NO overflow to infinity.
#[test]
fn constrain_f32_max_everywhere_no_overflow() {
    let c = bc(f32::MAX, f32::MAX, f32::MAX, f32::MAX);
    let s = c.constrain(Size {
        width: f32::MAX,
        height: f32::MAX,
    });
    assert_eq!(s.width, f32::MAX);
    assert_eq!(s.height, f32::MAX);
    assert!(s.width.is_finite() && s.height.is_finite());
}

/// Zero constraints `min == max == ZERO`: every input collapses to `0.0`,
/// including a NaN input (sanitized to 0 first).
#[test]
fn constrain_zero_constraints_collapse_to_zero() {
    let c = bc(0.0, 0.0, 0.0, 0.0);
    let s = c.constrain(Size {
        width: 50.0,
        height: f32::NAN,
    });
    assert_eq!(
        s,
        Size {
            width: 0.0,
            height: 0.0
        }
    );
}

/// Malformed `max < min`: "min-wins" for an input BELOW the stale max.
#[test]
fn constrain_malformed_min_wins_below_range() {
    let c = bc(50.0, 50.0, 10.0, 10.0);
    let s = c.constrain(Size {
        width: 7.0,
        height: 7.0,
    });
    assert_eq!(
        s,
        Size {
            width: 50.0,
            height: 50.0
        }
    );
}

/// Malformed `max < min`: "min-wins" even for an input INSIDE the old
/// `[max, min]` interval — the upper bound is `max.max(min) == min`, so the
/// value is pulled UP to min, not left in the gap.
#[test]
fn constrain_malformed_min_wins_inside_stale_range() {
    let c = bc(50.0, 50.0, 10.0, 10.0);
    let s = c.constrain(Size {
        width: 30.0,
        height: 99.0,
    });
    assert_eq!(
        s,
        Size {
            width: 50.0,
            height: 50.0
        }
    );
}

/// `+/-inf` INPUTS against finite bounds: `+inf` -> max, `-inf` -> min.
#[test]
fn constrain_infinite_inputs_finite_bounds() {
    let c = bc(5.0, 5.0, 100.0, 100.0);
    let hi = c.constrain(Size {
        width: f32::INFINITY,
        height: f32::INFINITY,
    });
    assert_eq!(
        hi,
        Size {
            width: 100.0,
            height: 100.0
        }
    );
    let lo = c.constrain(Size {
        width: f32::NEG_INFINITY,
        height: f32::NEG_INFINITY,
    });
    assert_eq!(
        lo,
        Size {
            width: 5.0,
            height: 5.0
        }
    );
}

/// Mixed axis degeneracy: one finite-bounded axis, one `+inf`-ceiling axis.
#[test]
fn constrain_mixed_axis_degenerate() {
    let c = bc(10.0, 0.0, 50.0, f32::INFINITY);
    let s = c.constrain(Size {
        width: 1000.0,
        height: 1000.0,
    });
    assert_eq!(
        s,
        Size {
            width: 50.0,    // clamped to finite max
            height: 1000.0, // passes through unbounded ceiling
        }
    );
}
