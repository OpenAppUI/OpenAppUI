//! W2 — the 9 `Alignment` variants are mutually distinct, and the type is
//! `Copy` + `Eq` + `Hash`-usable.
//!
//! Pins (contract is EXACT — value/identity semantics):
//! - All 9 named variants are pairwise `!=`. A maker that collapses two arms
//!   to the same discriminant (or aliases one to another) drops the
//!   `HashSet` cardinality below 9.
//! - `Alignment: Copy` — a `let b = a; use(a); use(b);` witness compiles only
//!   when the type is `Copy` (no move-out). If `Copy` is removed, this file
//!   FAILS TO COMPILE (the strongest band-aid guard).
//! - `Alignment: Eq + Hash` — insertion into a `HashSet` requires both.
//!
//! Classification: GREEN-coverage. NOTE: `Hash` is NOT currently derived on
//! `Alignment` (`src/alignment.rs:32` derives Debug/Clone/Copy/PartialEq/Eq/
//! Default only). This file therefore avoids `HashSet` (which would be a
//! COMPILE_FAIL_NEGATIVE on missing `Hash`) and pins cardinality via an
//! explicit pairwise-distinct sweep instead, which only needs `Eq`.
//! Anchor: `crates/openapp-geo/src/alignment.rs:31-53`.

use openapp_geo::Alignment;

/// All 9 named variants, in source order.
const ALL: [Alignment; 9] = [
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

#[test]
fn all_nine_variants_pairwise_distinct() {
    // O(n^2) sweep: every distinct index pair must compare `!=`.
    // Collapsing any two arms to the same value fails exactly one pair.
    for (i, a) in ALL.iter().enumerate() {
        for (j, b) in ALL.iter().enumerate() {
            if i == j {
                assert_eq!(a, b, "a variant must equal itself: {a:?}");
            } else {
                assert_ne!(a, b, "variants {a:?} and {b:?} must be distinct");
            }
        }
    }
}

#[test]
fn alignment_is_copy() {
    // Band-aid-immune: removing `Copy` from the derive makes the second use
    // of `a` a use-after-move => compile error in this file.
    let a = Alignment::BottomRight;
    let b = a; // Copy, not move.
    assert_eq!(a, b);
    assert_eq!(a, Alignment::BottomRight);
    assert_eq!(b, Alignment::BottomRight);
}

#[test]
fn alignment_eq_is_reflexive_over_all_variants() {
    for v in ALL {
        let copy = v; // exercises Copy + Eq together
        assert_eq!(v, copy);
    }
}
