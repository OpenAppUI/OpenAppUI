//! W4 — `BoxConstraints::loose(max)` builds `{ min: Size::default(), max }`
//! VERBATIM, with no construction-time sanitization.
//!
//! Pins both the well-formed contract (ARCH §6.1) and the degenerate-arg
//! behavior: `loose` is a plain struct build, so a `NaN`/`inf`/negative `max`
//! is stored as-is — sanitization is `constrain`'s job, not the constructor's.
//!
//! CLASSIFICATION: GREEN_COVERAGE.
//!
//! Tolerances: `min` and the finite `max` checks are EXACT (zero is bit-exact;
//! struct copy is bit-exact). Degenerate fields use `is_nan` / `is_infinite`.

use openapp_geo::{BoxConstraints, Size};

/// Well-formed: `min` is the zero default, `max` is stored exactly.
#[test]
fn loose_builds_zero_min_and_exact_max() {
    let c = BoxConstraints::loose(Size {
        width: 100.0,
        height: 100.0,
    });
    assert_eq!(c.min, Size::default(), "loose min must be the zero default");
    assert_eq!(
        c.max,
        Size {
            width: 100.0,
            height: 100.0
        },
        "loose max must equal the argument verbatim"
    );
    // min is bit-exact +0.0, not -0.0.
    assert_eq!(c.min.width.to_bits(), 0.0_f32.to_bits());
    assert_eq!(c.min.height.to_bits(), 0.0_f32.to_bits());
}

/// Degenerate `max`: `+inf` is stored, NOT sanitized at construction.
#[test]
fn loose_does_not_sanitize_infinite_max() {
    let c = BoxConstraints::loose(Size {
        width: f32::INFINITY,
        height: 5.0,
    });
    assert!(c.max.width.is_infinite(), "loose must store +inf max as-is");
    assert_eq!(c.max.height, 5.0);
    assert_eq!(c.min, Size::default());
}

/// Degenerate `max`: `NaN` is stored, NOT sanitized at construction.
#[test]
fn loose_does_not_sanitize_nan_max() {
    let c = BoxConstraints::loose(Size {
        width: f32::NAN,
        height: 5.0,
    });
    assert!(c.max.width.is_nan(), "loose must store NaN max as-is");
    assert_eq!(c.max.height, 5.0);
    assert_eq!(c.min, Size::default());
}

/// Degenerate `max`: negative is stored, NOT sanitized at construction.
#[test]
fn loose_does_not_sanitize_negative_max() {
    let c = BoxConstraints::loose(Size {
        width: -5.0,
        height: 5.0,
    });
    assert_eq!(c.max.width, -5.0, "loose must store negative max as-is");
    assert_eq!(c.max.height, 5.0);
    assert_eq!(c.min, Size::default());
}

/// Round-trip: `loose(m).constrain(s)` clamps into `[0, m]` (exact).
#[test]
fn loose_then_constrain_clamps_into_zero_to_max() {
    let c = BoxConstraints::loose(Size {
        width: 100.0,
        height: 100.0,
    });
    // width below ceiling passes; height above ceiling clamps to max.
    assert_eq!(
        c.constrain(Size {
            width: 50.0,
            height: 200.0
        }),
        Size {
            width: 50.0,
            height: 100.0
        }
    );
    // negative input sanitizes to 0 (== the loose min).
    assert_eq!(
        c.constrain(Size {
            width: -1.0,
            height: -1.0
        }),
        Size {
            width: 0.0,
            height: 0.0
        }
    );
}
