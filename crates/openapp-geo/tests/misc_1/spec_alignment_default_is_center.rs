//! W1 — `Alignment::default()` is `Center`, and ONLY `Center`.
//!
//! Pins (contract is EXACT — enum equality, integer-valued discriminants):
//! - `Alignment::default() == Alignment::Center` (the `#[default]` attribute
//!   sits on the `Center` arm — `src/alignment.rs:43-44`).
//! - The default is NOT any of the other 8 named variants. A maker that
//!   moves `#[default]` to a different arm (e.g. `TopLeft`) greens the first
//!   assert by accident if we only checked one variant — the exhaustive
//!   `!=` sweep over the other 8 catches that band-aid.
//!
//! Classification: GREEN-coverage (testable against the enum as-is).
//! Anchor: `crates/openapp-geo/src/alignment.rs:43-44`.

use openapp_geo::Alignment;

#[test]
fn default_equals_center() {
    assert_eq!(Alignment::default(), Alignment::Center);
}

#[test]
fn default_is_not_any_other_variant() {
    // Band-aid-immune: if `#[default]` migrates to another arm, `default()`
    // would equal one of these and the loop fails.
    let others = [
        Alignment::TopLeft,
        Alignment::TopCenter,
        Alignment::TopRight,
        Alignment::CenterLeft,
        Alignment::CenterRight,
        Alignment::BottomLeft,
        Alignment::BottomCenter,
        Alignment::BottomRight,
    ];
    for other in others {
        assert_ne!(
            Alignment::default(),
            other,
            "Alignment::default() must be Center, never {other:?}"
        );
    }
}
