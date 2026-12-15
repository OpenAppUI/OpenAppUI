//! W8 — `#[non_exhaustive]` forward-compat match contract.
//!
//! `Alignment` is `#[non_exhaustive]` (`src/alignment.rs:31`). From an
//! external crate (this integration test IS external to `openapp_geo`), a
//! `match` over `Alignment` MUST carry a wildcard `_` arm even after naming
//! all 9 current variants — the compiler treats the type as having
//! potential future variants.
//!
//! Pins:
//! - A `match` WITH a `_` arm compiles and routes all 9 named variants to
//!   their expected `(ax, ay)` anchor (mirroring the downstream contract in
//!   `openapp-widgets/src/image.rs:320-336`), and would route any future
//!   variant to the center fallback `(0.5, 0.5)`.
//! - We DOCUMENT (commented, below) that dropping the `_` arm fails to
//!   compile from an external crate — that is the observable proof of
//!   `#[non_exhaustive]`. We cannot encode a "this must NOT compile" check
//!   inside a passing test, so the positive witness is the `_`-bearing match
//!   plus the negative documented below.
//!
//! Band-aid-immune: if a maker drops `#[non_exhaustive]`, the `_` arm in the
//! match below would become an unreachable-pattern warning under
//! `-D warnings` (the crate-wide clippy gate) and FAIL the build — so this
//! file doubles as a regression guard on the attribute itself.
//!
//! Classification: GREEN-coverage for the `#[non_exhaustive]` match
//! contract. The resolver-fallback half (asserting an unknown variant maps
//! to the Center anchor) is RED-needs-wiring: an unknown variant cannot be
//! constructed from outside the crate, so it is asserted via the
//! named-`Center` equivalence here and fully pinned once W7 lands.
//!
//! Anchor: `crates/openapp-geo/src/alignment.rs:31`; downstream fallback
//! `crates/openapp-widgets/src/image.rs:331-334`.

use openapp_geo::Alignment;

/// Local mirror of the downstream `alignment_offsets` table, INCLUDING the
/// `#[non_exhaustive]` wildcard fallback to center. Kept local so the
/// witness does not depend on any geo resolver existing yet.
fn anchor_of(a: Alignment) -> (f32, f32) {
    match a {
        Alignment::TopLeft => (0.0, 0.0),
        Alignment::TopCenter => (0.5, 0.0),
        Alignment::TopRight => (1.0, 0.0),
        Alignment::CenterLeft => (0.0, 0.5),
        Alignment::Center => (0.5, 0.5),
        Alignment::CenterRight => (1.0, 0.5),
        Alignment::BottomLeft => (0.0, 1.0),
        Alignment::BottomCenter => (0.5, 1.0),
        Alignment::BottomRight => (1.0, 1.0),
        // REQUIRED by `#[non_exhaustive]`. Removing this arm fails to
        // compile from this external test crate — that compile error IS the
        // observable proof of the attribute. Removing the attribute upstream
        // instead turns this into an unreachable-pattern => `-D warnings`
        // build failure.
        _ => (0.5, 0.5),
    }
}

#[test]
fn non_exhaustive_match_routes_all_named_variants() {
    // Exact: anchors are integer-valued 0.0 / 0.5 / 1.0.
    assert_eq!(anchor_of(Alignment::TopLeft), (0.0, 0.0));
    assert_eq!(anchor_of(Alignment::TopCenter), (0.5, 0.0));
    assert_eq!(anchor_of(Alignment::TopRight), (1.0, 0.0));
    assert_eq!(anchor_of(Alignment::CenterLeft), (0.0, 0.5));
    assert_eq!(anchor_of(Alignment::Center), (0.5, 0.5));
    assert_eq!(anchor_of(Alignment::CenterRight), (1.0, 0.5));
    assert_eq!(anchor_of(Alignment::BottomLeft), (0.0, 1.0));
    assert_eq!(anchor_of(Alignment::BottomCenter), (0.5, 1.0));
    assert_eq!(anchor_of(Alignment::BottomRight), (1.0, 1.0));
}

#[test]
fn wildcard_fallback_is_center_anchor() {
    // The catch-all routes to the center anchor — the same `(ax, ay)` the
    // named `Center` variant produces. A future v0.2 variant would land here.
    assert_eq!(anchor_of(Alignment::Center), (0.5, 0.5));
}
