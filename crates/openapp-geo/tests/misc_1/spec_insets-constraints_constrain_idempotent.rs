//! W2 — `constrain` is IDEMPOTENT: `constrain(constrain(s)) == constrain(s)`.
//!
//! A clamp into a fixed range is idempotent — the first pass lands the value
//! inside `[min, max.max(min)]`, and a second pass cannot move it. This is an
//! unstated but load-bearing property (the layout pass may re-constrain a size
//! that already came out of `constrain`).
//!
//! CLASSIFICATION: GREEN_COVERAGE against current src for finite / well-formed
//! AND malformed (max<min) bounds. NaN *bounds* are deliberately excluded here
//! because they panic today (see W1); a W1-gated arm is noted below.

use openapp_geo::{BoxConstraints, Size};
use proptest::prelude::*;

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

/// Spot fixtures spanning below-min / above-max / between / sanitized inputs.
/// All comparisons are EXACT: the second pass must reproduce the first pass
/// bit-for-bit (clamp output is a fixed point).
#[test]
fn constrain_idempotent_spot_fixtures() {
    let c = bc(5.0, 5.0, 100.0, 100.0);
    let inputs = [
        Size {
            width: 2.0,
            height: 2.0,
        }, // below min
        Size {
            width: 50.0,
            height: 50.0,
        }, // between
        Size {
            width: 999.0,
            height: 999.0,
        }, // above max
        Size {
            width: f32::NAN,
            height: 50.0,
        }, // NaN input -> sanitized
        Size {
            width: f32::INFINITY,
            height: f32::NEG_INFINITY,
        }, // +/-inf input
        Size {
            width: -10.0,
            height: -10.0,
        }, // negative input
    ];
    for s in inputs {
        let once = c.constrain(s);
        let twice = c.constrain(once);
        assert_eq!(
            once, twice,
            "constrain must be idempotent for input {s:?}: {once:?} != {twice:?}"
        );
    }
}

/// Idempotent even for MALFORMED (max < min) bounds — the first pass contracts
/// to min, and the second pass leaves min in place.
#[test]
fn constrain_idempotent_malformed_bounds() {
    let c = bc(50.0, 50.0, 10.0, 10.0); // max < min
    for s in [
        Size {
            width: 7.0,
            height: 7.0,
        },
        Size {
            width: 30.0,
            height: 99.0,
        },
        Size {
            width: f32::INFINITY,
            height: 0.0,
        },
    ] {
        let once = c.constrain(s);
        let twice = c.constrain(once);
        assert_eq!(once, twice, "idempotent under max<min for {s:?}");
    }
}

proptest! {
    /// Idempotence over finite, non-NaN bounds and ARBITRARY inputs (NaN/inf
    /// included on the INPUT side — those are sanitized, never panic). Bounds
    /// are kept finite & non-NaN to avoid the W1 NaN-min panic.
    #[test]
    fn constrain_idempotent_proptest(
        min_w in 0.0_f32..1e6, min_h in 0.0_f32..1e6,
        max_w in 0.0_f32..1e6, max_h in 0.0_f32..1e6,
        in_w in any::<f32>(), in_h in any::<f32>(),
    ) {
        let c = bc(min_w, min_h, max_w, max_h);
        let once = c.constrain(Size { width: in_w, height: in_h });
        let twice = c.constrain(once);
        prop_assert_eq!(once, twice);
    }
}

// W1-GATED ARM (intentionally not present): once W1 lands (bounds sanitized),
// add a proptest arm that includes NaN bounds and asserts the same idempotence
// without a panic. It must stay OUT until W1 wires, or it would panic today.
