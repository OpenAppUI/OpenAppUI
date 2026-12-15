//! Phase 6.6 AIRTIGHT — Wave 3 (Coverage). Targeted behavioral coverage for
//! `crates/openapp-style/src/dimension.rs`.
//!
//! # Why this file exists (the measured gap)
//!
//! When `dimension.rs` is measured by the INTEGRATION test suite alone (the
//! crate's `tests/` binaries — the lib is linked WITHOUT `cfg(test)`, so the
//! in-module `mod tests { default_is_auto, … }` unit tests do NOT participate),
//! the two `From` conversions are exercised (by
//! `tests/p66_dimension_from_value.rs`) but the **`Default` impl** is not: NO
//! integration test routes a value through `Dimension::default()`. The existing
//! `Dimension::Auto` references in the integration suite all construct the
//! variant directly (`Dimension::Auto`), never through the `Default` trait, so
//! the `fn default()` body at `dimension.rs:23` stays uncovered and the file
//! reads ~66.67% (2 of its 3 non-test fns) under integration-only measurement.
//!
//! This file closes that gap with a REAL observable: it drives the genuine
//! `Dimension::default()` production path and asserts the produced enum value,
//! and re-pins the `From<f32>`/`From<i32>` conversions as a property over a wide
//! input space so the coverage is robust, not a single hand-picked literal.
//!
//! # Band-aid-immunity
//!
//! Every assertion is on a PRODUCED `Dimension` value compared via the crate's
//! own value-`PartialEq`, never a source-string scrape or a return-value proxy:
//!
//!   - `Default` arm: `Dimension::default() == Dimension::Auto`, plus NEGATIVE
//!     assertions that it is NOT `Px(0.0)` and NOT `Percent(0.0)` — so a band-aid
//!     that changed the default to a zero-pixel/zero-percent value (which would
//!     still be "a sensible default") is caught, not just an `Auto`→`Px`
//!     flip. The reset-default of `Auto` is the documented ARCH §8.3 contract
//!     (a fixed `Px(0.0)` default would silently break cascade reset).
//!   - `From` arms: bare numbers map to `Px` with the value preserved, and are
//!     explicitly NOT `Percent`/`Auto` — pinning the documented footgun cut
//!     (bare = pixels, `Percent` is the explicit-fraction path).
//!
//! # Scope (no production edits)
//!
//! Coverage-only: this file adds NO production code and asserts only already-
//! shipped behavior. It does NOT duplicate the source-presence witnesses
//! (`spec_red_p66_dimension_from_impls.rs`) — those scrape source text; this
//! drives the runtime values.

#![forbid(unsafe_code)]

use openapp_style::Dimension;
use proptest::prelude::*;

/// The `Default` impl (`dimension.rs:20-26`) — the integration-only coverage
/// gap. Drives the REAL `Dimension::default()` path and asserts the produced
/// value is exactly `Auto` (the cascade-reset default, ARCH §8.3).
///
/// The negative assertions make this band-aid-immune to a default that was
/// quietly changed to a zero-valued `Px`/`Percent`: those would compile and look
/// reasonable but would break the documented reset contract, and they would NOT
/// equal `Auto`, so this test would catch them.
#[test]
fn default_is_auto_via_default_impl() {
    let d: Dimension = Dimension::default();

    assert_eq!(
        d,
        Dimension::Auto,
        "Dimension::default() must produce the cascade-reset default `Auto` \
         (ARCH §8.3) — it is the value every reset-category sizing field falls \
         back to when a child sets no explicit width/height."
    );

    // A zero-valued fixed/fractional default is the realistic band-aid (it
    // "looks like a default"); these pin that bare `Auto` is the only correct
    // answer.
    assert_ne!(
        d,
        Dimension::Px(0.0),
        "Dimension::default() must NOT be a fixed zero-pixel value — a `Px(0.0)` \
         default would collapse every un-sized box to zero instead of deferring \
         to the layout engine."
    );
    assert_ne!(
        d,
        Dimension::Percent(0.0),
        "Dimension::default() must NOT be a zero fraction — `Percent(0.0)` would \
         resolve to zero of the parent rather than auto-sizing."
    );
}

/// Same `Default` route via the fully-qualified trait call, so the coverage is
/// not accidentally a method-resolution artifact of the inherent path and the
/// `<Dimension as Default>` instantiation is exercised explicitly.
#[test]
fn default_via_qualified_trait_call_is_auto() {
    assert_eq!(<Dimension as Default>::default(), Dimension::Auto);
}

/// `Default::default()` is idempotent / pure — two independent calls produce
/// equal values (it carries no state). A real observable on the produced
/// values, not the impl text.
#[test]
fn default_is_stable_across_calls() {
    assert_eq!(Dimension::default(), Dimension::default());
    assert_eq!(Dimension::default(), Dimension::Auto);
}

proptest! {
    /// `From<f32>` totality + value preservation across the full finite `f32`
    /// space: every bare float becomes `Px` carrying the SAME bits, and never a
    /// `Percent`/`Auto`. Drives the real `Dimension::from` conversion (not a
    /// proxy), so it exercises the `From<f32>` body for arbitrary inputs.
    #[test]
    fn from_f32_always_px_preserving_value(v in proptest::num::f32::NORMAL | proptest::num::f32::ZERO | proptest::num::f32::SUBNORMAL) {
        let d = Dimension::from(v);
        prop_assert_eq!(d, Dimension::Px(v));
        // Bare floats are PIXELS, never fractions or auto.
        prop_assert_ne!(d, Dimension::Percent(v));
        prop_assert_ne!(d, Dimension::Auto);
        // The stored value round-trips exactly.
        match d {
            Dimension::Px(stored) => prop_assert_eq!(stored, v),
            other => prop_assert!(false, "expected Px, got {:?}", other),
        }
    }

    /// `From<i32>` totality + widening across the full `i32` range: every bare
    /// integer becomes `Px(i as f32)`, never `Percent`/`Auto`. Pins the `as f32`
    /// widening as the real observable (the produced stored value equals the
    /// widened input).
    #[test]
    fn from_i32_always_px_widened(v in any::<i32>()) {
        let d = Dimension::from(v);
        prop_assert_eq!(d, Dimension::Px(v as f32));
        prop_assert_ne!(d, Dimension::Auto);
        match d {
            Dimension::Px(stored) => prop_assert_eq!(stored, v as f32),
            other => prop_assert!(false, "expected Px, got {:?}", other),
        }
    }

    /// `impl Into<Dimension>` — the actual call-site shape the `Sizable` builders
    /// use (`fn width(impl Into<Dimension>)`). A bare `f32`/`i32` flowing through
    /// `.into()` must resolve to the SAME `Px` value as the explicit
    /// `Dimension::from`, proving the `From` impls are what powers `.into()`.
    #[test]
    fn into_dimension_matches_from(v in any::<i32>()) {
        let via_into: Dimension = v.into();
        let via_from = Dimension::from(v);
        prop_assert_eq!(via_into, via_from);
        prop_assert_eq!(via_into, Dimension::Px(v as f32));

        let f = v as f32;
        let via_into_f: Dimension = f.into();
        prop_assert_eq!(via_into_f, Dimension::Px(f));
    }
}

/// Cross-variant value-`PartialEq` totality: the derived `PartialEq` on
/// `Dimension` distinguishes variants and values. This pins that `Default`'s
/// `Auto` is genuinely a distinct value from any `Px`/`Percent`, reinforcing the
/// `Default` arm's negative assertions over a small fixed matrix.
#[test]
fn variants_are_mutually_distinct() {
    let auto = Dimension::default();
    for px in [Dimension::Px(0.0), Dimension::Px(1.0), Dimension::Px(-3.5)] {
        assert_ne!(auto, px, "Auto must differ from every Px");
    }
    for pct in [Dimension::Percent(0.0), Dimension::Percent(1.0)] {
        assert_ne!(auto, pct, "Auto must differ from every Percent");
    }
    // Same-tag different-value must differ; same-tag same-value must match.
    assert_ne!(Dimension::Px(1.0), Dimension::Px(2.0));
    assert_eq!(Dimension::Px(1.0), Dimension::Px(1.0));
    assert_ne!(Dimension::Px(1.0), Dimension::Percent(1.0));
}
