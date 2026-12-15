//! W5 — `Insets::ZERO` is the bit-exact all-`+0.0` value and equals `Default`,
//! and is usable in `const` context.
//!
//! The ZERO const is a documented invariant (ARCH §8.3, parallel to
//! `Point::ZERO`) consumed by the cascade reset; its exactness is contractual
//! (zero is bit-exact), so all comparisons are EXACT.
//!
//! CLASSIFICATION: GREEN_COVERAGE (src/insets.rs:38).

use openapp_geo::Insets;

/// `Insets::ZERO == Insets::default()` (exact).
#[test]
fn insets_zero_equals_default() {
    assert_eq!(Insets::ZERO, Insets::default());
}

/// Each edge of `ZERO` is exactly `0.0`.
#[test]
fn insets_zero_all_edges_zero() {
    let z = Insets::ZERO;
    assert_eq!(z.top, 0.0);
    assert_eq!(z.right, 0.0);
    assert_eq!(z.bottom, 0.0);
    assert_eq!(z.left, 0.0);
}

/// Sign-exactness: every edge is `+0.0`, never `-0.0`. `PartialEq` treats
/// `+0.0 == -0.0`, so this guard inspects raw bits to rule out a `-0.0`
/// regression slipping past the equality checks above.
#[test]
fn insets_zero_is_positive_zero_bits() {
    let z = Insets::ZERO;
    let pos = 0.0_f32.to_bits();
    assert_eq!(z.top.to_bits(), pos, "top must be +0.0, not -0.0");
    assert_eq!(z.right.to_bits(), pos, "right must be +0.0, not -0.0");
    assert_eq!(z.bottom.to_bits(), pos, "bottom must be +0.0, not -0.0");
    assert_eq!(z.left.to_bits(), pos, "left must be +0.0, not -0.0");
}

/// `ZERO` must be usable to initialise other `const` items (its stated reason
/// for existing as a `const` rather than just `Default`).
#[test]
fn insets_zero_usable_in_const_context() {
    const X: Insets = Insets::ZERO;
    assert_eq!(X, Insets::default());
}
