//! COV — `BoxConstraints::constrain` signed-zero sanitization fidelity.
//!
//! Area: BoxConstraints — mutation-survivor kill. (`src/constraints.rs:80`.)
//!
//! ## Why this file exists
//!
//! A scoped `cargo-mutants` run over `constraints.rs` surfaced exactly one
//! killable survivor that the existing comprehensive suite (which compares with
//! `==` / `approx`) could not catch:
//!
//! ```text
//! crates/openapp-geo/src/constraints.rs:80:32:
//!     replace `<` with `<=` in BoxConstraints::constrain::sanitize
//! ```
//!
//! `sanitize(v) = if v.is_nan() || v < 0.0 { 0.0 } else { v }`. The only value
//! for which `v < 0.0` and `v <= 0.0` disagree is `v == -0.0`:
//!
//! - original (`<`):  `-0.0 < 0.0` is `false`  ⇒ `else` branch ⇒ returns `-0.0`
//!   (the **negative** zero is passed through unchanged).
//! - mutant   (`<=`): `-0.0 <= 0.0` is `true` ⇒ `then` branch ⇒ returns `+0.0`.
//!
//! Both results compare **equal** under f32 `PartialEq` (`-0.0 == 0.0`), so no
//! `assert_eq!`-based test distinguishes them — which is exactly why the broad
//! suite missed it. The difference is observable ONLY in the IEEE-754 **sign
//! bit**, so these tests assert on `f32::to_bits()` / `is_sign_negative()`.
//!
//! The current production contract (verified live) preserves the input sign of
//! a `-0.0` bound through `constrain`; pinning that bit pattern is what kills
//! the mutant. All tests are GREEN against the unmutated tree.
//!
//! Classification: GREEN_COVERAGE (mutation-survivor kill).

use openapp_geo::{BoxConstraints, Size};

/// Bit pattern of IEEE-754 negative zero / positive zero for f32.
const NEG_ZERO_BITS: u32 = 0x8000_0000;
const POS_ZERO_BITS: u32 = 0x0000_0000;

/// KILL: a `-0.0` `min` bound is passed through `constrain` with its sign bit
/// intact. The `<` → `<=` sanitize mutant normalises it to `+0.0`, flipping the
/// sign bit; `to_bits()` detects that even though `-0.0 == 0.0`.
#[test]
fn constrain_preserves_negative_zero_min_sign_bit() {
    let c = BoxConstraints {
        min: Size {
            width: -0.0,
            height: 5.0,
        },
        max: Size {
            width: 10.0,
            height: 10.0,
        },
    };
    // Feed a `-0.0` input width as well so the clamp lower bound is the carrier.
    let out = c.constrain(Size {
        width: -0.0,
        height: 5.0,
    });

    // Value contract still holds (this is what the broad suite already pins).
    assert_eq!(out.width, 0.0, "value is zero either way (-0.0 == 0.0)");

    // The sign bit is the discriminator the mutant cannot reproduce.
    assert_eq!(
        out.width.to_bits(),
        NEG_ZERO_BITS,
        "current code passes the negative-zero lower bound through unchanged; \
         the `<`→`<=` sanitize mutant would emit +0.0 (bits {POS_ZERO_BITS:#x})",
    );
    assert!(out.width.is_sign_negative());
}

/// KILL (corner form): `tight(-0.0)` forces a `-0.0` on BOTH min and max, and
/// any constrained input is pinned to that exact `-0.0`. The mutant emits `+0.0`.
#[test]
fn constrain_tight_negative_zero_pins_negative_zero() {
    let c = BoxConstraints::tight(Size {
        width: -0.0,
        height: -0.0,
    });
    let out = c.constrain(Size {
        width: 50.0,
        height: 50.0,
    });

    assert_eq!(out.width.to_bits(), NEG_ZERO_BITS);
    assert_eq!(out.height.to_bits(), NEG_ZERO_BITS);
    assert!(out.width.is_sign_negative() && out.height.is_sign_negative());
}

/// GUARD: a genuinely *negative* (non-zero) `min` is sanitized to **positive**
/// zero (`-1.0 < 0.0` is `true` ⇒ `then` branch ⇒ `0.0`). This is identical
/// under the mutant, but it fences the kill tests above: it proves the sign-bit
/// assertions are specifically about `-0.0` passthrough, not about every
/// negative bound. A regression that started normalising `-0.0` here would have
/// to break this row too to stay consistent.
#[test]
fn constrain_negative_nonzero_min_yields_positive_zero() {
    let c = BoxConstraints {
        min: Size {
            width: -1.0,
            height: -1.0,
        },
        max: Size {
            width: 10.0,
            height: 10.0,
        },
    };
    let out = c.constrain(Size {
        width: -5.0,
        height: -5.0,
    });
    assert_eq!(out.width.to_bits(), POS_ZERO_BITS);
    assert_eq!(out.height.to_bits(), POS_ZERO_BITS);
    assert!(out.width.is_sign_positive());
    assert!(out.height.is_sign_positive());
}

/// GUARD: a positive-zero `min` stays positive zero (no spurious sign flip in
/// the common case). `+0.0 < 0.0` is `false` either way ⇒ passthrough `+0.0`.
#[test]
fn constrain_positive_zero_min_stays_positive_zero() {
    let c = BoxConstraints {
        min: Size {
            width: 0.0,
            height: 0.0,
        },
        max: Size {
            width: 10.0,
            height: 10.0,
        },
    };
    let out = c.constrain(Size {
        width: 0.0,
        height: 0.0,
    });
    assert_eq!(out.width.to_bits(), POS_ZERO_BITS);
    assert_eq!(out.height.to_bits(), POS_ZERO_BITS);
}
