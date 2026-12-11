//! Spec-surface conformance: `Alignment` enum surface.
//!
//! Contract (src/alignment.rs): a `#[non_exhaustive]` 9-variant enum deriving
//! `Debug, Clone, Copy, PartialEq, Eq, Default` with `Center` as the default.
//! All nine physical variants must be constructible; `#[non_exhaustive]`
//! forces downstream `match` to carry a catch-all arm.
//!
//! DOC-DRIFT FLAG (human, not test-fixable here): `Alignment` is implemented
//! and re-exported (`lib.rs:51`) but is ABSENT from the CRATES.md L106-113
//! public-API re-export block. CRATES.md is stale on this type. This witness
//! pins the in-code surface so the drift is caught when docs are reconciled.
//!
//! All assertions EXACT (enum discriminants, no float math).

use openapp_geo::Alignment;

/// All nine variants are constructible and mutually distinct.
#[test]
fn nine_variants_constructible_and_distinct() {
    let all = [
        Alignment::TopLeft,
        Alignment::TopCenter,
        Alignment::TopRight,
        Alignment::CenterLeft,
        Alignment::Center,
        Alignment::CenterRight,
        Alignment::BottomLeft,
        Alignment::BottomCenter,
        Alignment::BottomRight,
    ];
    // Pairwise distinct (PartialEq/Eq).
    for (i, a) in all.iter().enumerate() {
        for (j, b) in all.iter().enumerate() {
            if i == j {
                assert_eq!(a, b);
            } else {
                assert_ne!(a, b, "variants {i} and {j} must be distinct");
            }
        }
    }
}

/// `Default` is `Center`.
#[test]
fn default_is_center() {
    assert_eq!(Alignment::default(), Alignment::Center);
}

/// `Copy`: a variant survives being passed by value.
#[test]
fn alignment_is_copy() {
    let a = Alignment::BottomRight;
    let _moved = a;
    assert_eq!(a, Alignment::BottomRight);
}

/// `Debug` is derived and prints the variant name.
#[test]
fn alignment_debug_prints_variant() {
    assert_eq!(format!("{:?}", Alignment::TopLeft), "TopLeft");
    assert_eq!(format!("{:?}", Alignment::Center), "Center");
}

/// `Eq`: usable as a map key / in equality-driven control flow.
#[test]
fn alignment_eq_usable() {
    fn is_center(a: Alignment) -> bool {
        a == Alignment::Center
    }
    assert!(is_center(Alignment::default()));
    assert!(!is_center(Alignment::TopLeft));
}

/// `#[non_exhaustive]` forces a catch-all arm: a match over the known nine
/// variants must still include `_ =>` to compile. This test pins that the
/// match is total only WITH the wildcard — exercising every named arm plus the
/// catch-all (which is unreachable today but required for SemVer stability).
#[test]
fn non_exhaustive_requires_catch_all() {
    fn label(a: Alignment) -> &'static str {
        match a {
            Alignment::TopLeft => "tl",
            Alignment::TopCenter => "tc",
            Alignment::TopRight => "tr",
            Alignment::CenterLeft => "cl",
            Alignment::Center => "c",
            Alignment::CenterRight => "cr",
            Alignment::BottomLeft => "bl",
            Alignment::BottomCenter => "bc",
            Alignment::BottomRight => "br",
            // Required by #[non_exhaustive]: a future variant lands here
            // without breaking this crate's build.
            _ => "?",
        }
    }
    assert_eq!(label(Alignment::Center), "c");
    assert_eq!(label(Alignment::BottomRight), "br");
}
