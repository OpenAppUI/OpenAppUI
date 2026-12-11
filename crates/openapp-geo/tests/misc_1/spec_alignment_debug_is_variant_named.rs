//! W3 — `Debug` renders each variant's source name verbatim.
//!
//! Pins (contract is EXACT — string equality):
//! - `format!("{v:?}")` equals the variant's source identifier for all 9
//!   variants (`"TopLeft"`, `"Center"`, ...). This is the derived `Debug`,
//!   used in diagnostics / panic messages / assert output throughout the
//!   stack.
//!
//! Band-aid-immune: a hand-rolled `Debug` that prints a constant (or a
//! reordered/renamed label) fails the exact per-variant match. The default
//! `Center` is checked too, so a `Debug` that special-cases the default
//! cannot hide.
//!
//! Classification: GREEN-coverage. Anchor: `crates/openapp-geo/src/alignment.rs:32`.

use openapp_geo::Alignment;

#[test]
fn debug_matches_source_variant_name() {
    let cases: [(Alignment, &str); 9] = [
        (Alignment::TopLeft, "TopLeft"),
        (Alignment::TopCenter, "TopCenter"),
        (Alignment::TopRight, "TopRight"),
        (Alignment::CenterLeft, "CenterLeft"),
        (Alignment::Center, "Center"),
        (Alignment::CenterRight, "CenterRight"),
        (Alignment::BottomLeft, "BottomLeft"),
        (Alignment::BottomCenter, "BottomCenter"),
        (Alignment::BottomRight, "BottomRight"),
    ];
    for (variant, expected) in cases {
        assert_eq!(
            format!("{variant:?}"),
            expected,
            "Debug for {expected} must render its source name verbatim"
        );
    }
}

#[test]
fn debug_of_default_is_center() {
    assert_eq!(format!("{:?}", Alignment::default()), "Center");
}
