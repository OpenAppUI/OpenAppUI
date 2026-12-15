//! MTB/table SUITE — `ColumnWidth` payload equality / boundary / Debug, and
//! `ColumnSpec` derived `Clone` + `Debug`.
//!
//! Gap-map entries covered (Stage-A audit, subsystem "table"):
//!   * table.rs:143-152 `ColumnWidth` — `Flex(u16)` and `Fixed(f32)` payloads +
//!     `PartialEq`/`Clone`/`Copy`/`Debug`. Only `Auto` was ever compared; the
//!     two payload-carrying variants are constructed in fixtures but their values
//!     are never read back or compared, so a PartialEq-payload-drop mutant (for
//!     either `Flex` or `Fixed`), a discriminant-collapse mutant, and a Debug
//!     mutant all survive. Boundary values (`Flex(0)`, `Flex(u16::MAX)`,
//!     `Fixed(0.0)`, `Fixed(NaN)`) are untested.
//!   * table.rs:161-173 `ColumnSpec<Id>` — derived `Clone` + `Debug` (gated on
//!     `Id: Clone`/`Debug`) are NEVER exercised: no test clones a `ColumnSpec`
//!     or formats one with `{:?}`. A Clone mutant that drops/defaults a field, or
//!     a Debug mutant that omits a field, survives.
//!
//! `ColumnSpec` has no `PartialEq`, so the Clone witness compares the five fields
//! INDIVIDUALLY (band-aid-immune field readback), not via a single `==`.

use openapp_model::{ColumnSpec, ColumnWidth};

#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
enum Col {
    A,
}

// ===========================================================================
// 1. `ColumnWidth::Fixed(f32)` — payload equality, boundaries, NaN, Debug
// ===========================================================================

#[test]
fn fixed_payload_discriminates_equality() {
    assert_eq!(
        ColumnWidth::Fixed(80.0),
        ColumnWidth::Fixed(80.0),
        "equal Fixed payloads compare equal"
    );
    assert_ne!(
        ColumnWidth::Fixed(80.0),
        ColumnWidth::Fixed(81.0),
        "a PartialEq mutant that ignores the Fixed f32 payload dies here"
    );
}

#[test]
fn fixed_boundary_values() {
    assert_eq!(
        ColumnWidth::Fixed(0.0),
        ColumnWidth::Fixed(0.0),
        "Fixed(0.0)"
    );
    // -1.0 is a legal f32; it must compare equal to itself and unequal to 0.0.
    assert_eq!(ColumnWidth::Fixed(-1.0), ColumnWidth::Fixed(-1.0));
    assert_ne!(ColumnWidth::Fixed(-1.0), ColumnWidth::Fixed(0.0));
}

#[test]
fn fixed_nan_is_self_unequal_under_derived_partialeq() {
    // The derived `PartialEq` over `f32` inherits IEEE-754: NaN != NaN. This
    // documents the surprise AND pins that the derive really compares the f32
    // payload (a payload-drop mutant would make Fixed(NaN) == Fixed(NaN) true).
    assert_ne!(
        ColumnWidth::Fixed(f32::NAN),
        ColumnWidth::Fixed(f32::NAN),
        "Fixed(NaN) != Fixed(NaN) — derived PartialEq inherits NaN self-inequality"
    );
}

#[test]
fn fixed_debug_renders_the_payload() {
    assert_eq!(
        format!("{:?}", ColumnWidth::Fixed(80.0)),
        "Fixed(80.0)",
        "Debug renders the Fixed variant + its f32 payload"
    );
}

// ===========================================================================
// 2. `ColumnWidth::Flex(u16)` — payload equality, boundaries, Debug
// ===========================================================================

#[test]
fn flex_payload_discriminates_equality() {
    assert_eq!(
        ColumnWidth::Flex(1),
        ColumnWidth::Flex(1),
        "equal Flex payloads compare equal"
    );
    assert_ne!(
        ColumnWidth::Flex(1),
        ColumnWidth::Flex(2),
        "a PartialEq mutant that ignores the Flex u16 payload dies here"
    );
}

#[test]
fn flex_boundary_values() {
    assert_eq!(ColumnWidth::Flex(0), ColumnWidth::Flex(0), "Flex(0)");
    assert_eq!(
        ColumnWidth::Flex(u16::MAX),
        ColumnWidth::Flex(u16::MAX),
        "Flex(u16::MAX) equals itself"
    );
    assert_ne!(
        ColumnWidth::Flex(0),
        ColumnWidth::Flex(u16::MAX),
        "the two extreme Flex weights are unequal"
    );
}

#[test]
fn flex_debug_renders_the_payload() {
    assert_eq!(
        format!("{:?}", ColumnWidth::Flex(7)),
        "Flex(7)",
        "Debug renders the Flex variant + its u16 payload"
    );
}

// ===========================================================================
// 3. `ColumnWidth` cross-variant discriminant — Fixed vs Flex vs Auto
// ===========================================================================
//
// Numerically-coincident payloads across different variants must NOT collapse to
// equal. A discriminant-collapse mutant survives without this.

#[test]
fn cross_variant_discriminant_is_pinned() {
    assert_ne!(
        ColumnWidth::Flex(0),
        ColumnWidth::Auto,
        "Flex(0) != Auto — discriminant, not payload"
    );
    assert_ne!(
        ColumnWidth::Fixed(0.0),
        ColumnWidth::Flex(0),
        "Fixed(0.0) != Flex(0) — distinct variants with numerically-coincident 0"
    );
    assert_ne!(
        ColumnWidth::Fixed(0.0),
        ColumnWidth::Auto,
        "Fixed(0.0) != Auto"
    );
    assert_eq!(ColumnWidth::Auto, ColumnWidth::Auto, "Auto equals itself");
    assert_eq!(format!("{:?}", ColumnWidth::Auto), "Auto");
}

// ===========================================================================
// 4. `ColumnWidth` is `Copy` — a copy equals the original
// ===========================================================================

#[test]
fn columnwidth_copy_roundtrip_equals_original() {
    let w = ColumnWidth::Flex(7);
    let copy = w; // `Copy`, so `w` is still usable below.
    assert_eq!(w, copy, "a Copy of a ColumnWidth equals the original");
    // `w` is still live (proves Copy, not move) and still carries its payload.
    assert_eq!(w, ColumnWidth::Flex(7));

    let f = ColumnWidth::Fixed(12.5);
    let fc = f;
    assert_eq!(f, fc);
}

// ===========================================================================
// 5. `ColumnSpec<Id>` — derived `Clone` (field-exact) + `Debug`
// ===========================================================================
//
// `ColumnSpec` has no `PartialEq`, so the Clone witness compares the five fields
// individually: a Clone mutant that drops/defaults any one field is caught by
// the corresponding per-field assertion. The Debug witness pins that every field
// appears in the rendering.

fn sample_spec() -> ColumnSpec<Col> {
    ColumnSpec::new(Col::A, "N".to_string(), ColumnWidth::Flex(3)).with_sortable(true)
}

#[test]
fn columnspec_clone_copies_every_field() {
    let spec = sample_spec();
    let c2 = spec.clone();

    // Compare each field of the clone against the expected original value — a
    // Clone mutant that drops/defaults any single field is caught by exactly one
    // of these assertions.
    assert_eq!(c2.id, Col::A, "clone preserves `id`");
    assert_eq!(c2.label, "N".to_string(), "clone preserves `label`");
    assert_eq!(c2.width, ColumnWidth::Flex(3), "clone preserves `width`");
    assert!(c2.sortable, "clone preserves `sortable = true`");
    assert!(!c2.resizable, "clone preserves `resizable = false`");

    // The original is untouched by the clone (a deep, independent copy of the
    // String label).
    assert_eq!(spec.label, "N".to_string());
}

#[test]
fn columnspec_debug_renders_every_field() {
    let spec = sample_spec();
    let s = format!("{spec:?}");

    assert!(s.contains("ColumnSpec"), "Debug names the struct: {s}");
    assert!(s.contains("id: A"), "Debug includes the id: {s}");
    assert!(s.contains("label: \"N\""), "Debug includes the label: {s}");
    assert!(
        s.contains("Flex(3)"),
        "Debug includes the width payload: {s}"
    );
    assert!(s.contains("sortable: true"), "Debug includes sortable: {s}");
    assert!(
        s.contains("resizable: false"),
        "Debug includes resizable: {s}"
    );
}
