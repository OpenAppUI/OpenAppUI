//! W1 — `BoxConstraints::constrain` must NEVER panic, including when the
//! `min` BOUND is `NaN`.
//!
//! CONTRACT (src/constraints.rs:50): "The function never panics and always
//! returns a `Size` whose fields satisfy `min <= field <= max.max(min)`."
//!
//! LATENT DEFECT (RED today): `constrain` sanitizes only the *input* `s`; the
//! *bounds* `self.min` / `self.max` flow into `f32::clamp` unsanitized. A
//! `NaN` in `self.min.{width,height}` reaches
//! `sanitize(s.X).clamp(self.min.X, max_X)` — and `f32::clamp` panics when the
//! lower bound is `NaN` ("min > max, or either was NaN"). This is a genuine
//! contract violation. (NaN in `self.max` is safely rescued, because the upper
//! bound is computed as `self.max.X.max(self.min.X)` and `f32::max` discards a
//! `NaN` operand, so `NaN.max(min) == min`.)
//!
//! CLASSIFICATION: RED_NEEDS_WIRING (wire-now — contract literally says "never
//! panics"). Greens when `constrain` also sanitizes its bounds, e.g.
//! ```ignore
//! let min_w = sanitize(self.min.width);
//! let min_h = sanitize(self.min.height);
//! let max_w = sanitize(self.max.width).max(min_w);
//! let max_h = sanitize(self.max.height).max(min_h);
//! let w = sanitize(s.width).clamp(min_w, max_w);
//! let h = sanitize(s.height).clamp(min_h, max_h);
//! ```
//! which preserves every documented behavior (NaN/neg input -> 0, +inf -> max,
//! max<min -> min) AND removes the NaN-min panic.

use openapp_geo::{BoxConstraints, Size};

const FINITE_FLOOR: f32 = 0.0;
const FINITE_CEIL: f32 = 1e30;

/// A finite, non-NaN result Size is the band-aid-immune observable: the
/// panic-free contract is meaningless unless the returned bound is *usable*.
fn assert_usable(s: Size) {
    assert!(
        s.width.is_finite() && !s.width.is_nan(),
        "constrain must return a finite, non-NaN width; got {}",
        s.width
    );
    assert!(
        s.height.is_finite() && !s.height.is_nan(),
        "constrain must return a finite, non-NaN height; got {}",
        s.height
    );
    // Spec post-condition: result stays within a sane finite envelope once the
    // bounds are sanitized (NaN-min -> 0). Pinned loosely so this asserts the
    // SHAPE of the fix, not one specific clamp value.
    assert!(
        (FINITE_FLOOR..=FINITE_CEIL).contains(&s.width),
        "width {} outside sane envelope",
        s.width
    );
    assert!(
        (FINITE_FLOOR..=FINITE_CEIL).contains(&s.height),
        "height {} outside sane envelope",
        s.height
    );
}

/// HEADLINE RED: NaN in `min.width` must not panic.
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
    let s = c.constrain(Size {
        width: 50.0,
        height: 50.0,
    });
    assert_usable(s);
    // height axis is well-formed: 50 in [10, 100] -> exactly 50 (exact clamp).
    assert_eq!(
        s.height, 50.0,
        "well-formed axis must be untouched by the fix"
    );
}

/// NaN in `min.height` must not panic (mirror axis).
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
    let s = c.constrain(Size {
        width: 50.0,
        height: 50.0,
    });
    assert_usable(s);
    assert_eq!(
        s.width, 50.0,
        "well-formed axis must be untouched by the fix"
    );
}

/// NaN in BOTH min axes must not panic.
#[test]
fn constrain_nan_min_both_does_not_panic() {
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
    let s = c.constrain(Size {
        width: 50.0,
        height: 50.0,
    });
    assert_usable(s);
}

/// NaN in the INPUT while `min` is also NaN — neither must panic.
#[test]
fn constrain_nan_input_and_nan_min_does_not_panic() {
    let c = BoxConstraints {
        min: Size {
            width: f32::NAN,
            height: f32::NAN,
        },
        max: Size {
            width: f32::NAN,
            height: f32::NAN,
        },
    };
    let s = c.constrain(Size {
        width: f32::NAN,
        height: f32::NAN,
    });
    assert_usable(s);
}

/// CONTROL (must already be GREEN): NaN in `max` only is safely rescued today,
/// because the upper bound `self.max.X.max(self.min.X)` discards the NaN and
/// falls back to `min`. This pins that the rescue path keeps working — so the
/// W1 fix must not regress it.
#[test]
fn constrain_nan_max_only_clamps_to_min_no_panic() {
    let c = BoxConstraints {
        min: Size {
            width: 10.0,
            height: 10.0,
        },
        max: Size {
            width: f32::NAN,
            height: f32::NAN,
        },
    };
    let s = c.constrain(Size {
        width: 50.0,
        height: 50.0,
    });
    assert_usable(s);
    // Upper bound collapses to min, so 50 clamps down to 10 on each axis (exact).
    assert_eq!(
        s,
        Size {
            width: 10.0,
            height: 10.0
        },
        "NaN-max must rescue to min (NaN.max(min) == min)"
    );
}
