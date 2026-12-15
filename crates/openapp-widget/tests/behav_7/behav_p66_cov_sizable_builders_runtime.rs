//! Phase 6.6 AIRTIGHT (Wave 3 — Coverage) — RUNTIME behavioral coverage for the
//! [`Sizable`] trait-default builder BODIES in
//! `crates/openapp-widget/src/sizable.rs`.
//!
//! # Why this file exists (the coverage gap it closes)
//! The landed witness `tests/spec_red_p66_sizable_trait.rs` is a SOURCE-PRESENCE
//! certificate: it proves the builder *signatures* exist in source text, but it
//! never *executes* the builder bodies, so the line-coverage measurer reports the
//! `min_height` / `max_height` (and the other four) builder bodies as uncovered —
//! `sizable.rs` measured 69.23% whole-file with only the min/max builders
//! genuinely unexercised. This file drives every trait default at RUNTIME through
//! a minimal test-local implementor and asserts on the PARSED [`Dimension`] values
//! the builders write into the [`Sizing`] carrier — a real observable, NOT a
//! source string — so it is band-aid-immune (AP#18): mutate a builder to write
//! the wrong field / wrong variant / drop the write, and the value assertion goes
//! RED. Reverting the production builder bodies re-REDs these.
//!
//! # What is exercised (every reachable line in sizable.rs)
//! - all 6 builders' bodies: `width` / `height` / `min_width` / `min_height` /
//!   `max_width` / `max_height` (the `self.sizing_mut().<field> = Some(value.into()); self`
//!   path), proving each writes its OWN field and NO other;
//! - the `impl Into<Dimension>` ergonomic via every `From` source: bare `f32`,
//!   bare `i32`, and an explicit `Dimension` (`Percent`);
//! - `into_layout_style(&self)` (the SOLE runtime read point) returning the
//!   `*self.sizing()` snapshot, including that it reflects accumulated builders;
//! - the two required accessors `sizing` / `sizing_mut` are driven by the above.
//!
//! There are no unreachable defensive arms in `sizable.rs` (the builders are
//! straight-line `Option` writes; `into_layout_style` is a `Copy` deref) — every
//! body line is reachable and is hit here. The `#[allow(clippy::wrong_self_convention)]`
//! on `into_layout_style` is an attribute, not a runtime branch.
//!
//! # Coverage-author rule
//! NEW behavioral test file only — NO production edits. Real observables
//! (`Dimension` values in the carrier), never source-string assertions.

use openapp_widget::{Dimension, LayoutStyle, Sizable};

/// Minimal test-local [`Sizable`] implementor: a bare carrier + the two required
/// accessors. This is exactly the per-widget pattern the trait is designed for
/// (one `sizing: Sizing` field + a 2-line `impl Sizable`), so driving the 6
/// default builders through it executes the ACTUAL production trait-default
/// bodies in `sizable.rs` — not a re-implementation.
#[derive(Default)]
struct Probe {
    sizing: LayoutStyle,
}

impl Sizable for Probe {
    fn sizing(&self) -> &LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut LayoutStyle {
        &mut self.sizing
    }
}

// ---------------------------------------------------------------------------
// Each builder writes ITS OWN field — and ONLY its own field.
// ---------------------------------------------------------------------------

#[test]
fn width_builder_sets_only_width_to_px() {
    let p = Probe::default().width(300.0);
    assert_eq!(
        p.sizing().width,
        Some(Dimension::Px(300.0)),
        "width() must store Some(Px(300.0)) (bare f32 = pixels via From<f32>)"
    );
    // No sibling field is touched.
    assert_eq!(p.sizing().height, None, "width() must not touch height");
    assert_eq!(
        p.sizing().min_width,
        None,
        "width() must not touch min_width"
    );
    assert_eq!(
        p.sizing().max_width,
        None,
        "width() must not touch max_width"
    );
}

#[test]
fn height_builder_sets_only_height_to_px() {
    let p = Probe::default().height(120);
    assert_eq!(
        p.sizing().height,
        Some(Dimension::Px(120.0)),
        "height() must store Some(Px(120.0)) (bare i32 = pixels via From<i32>)"
    );
    assert_eq!(p.sizing().width, None, "height() must not touch width");
    assert_eq!(
        p.sizing().min_height,
        None,
        "height() must not touch min_height"
    );
    assert_eq!(
        p.sizing().max_height,
        None,
        "height() must not touch max_height"
    );
}

#[test]
fn min_width_builder_sets_only_min_width() {
    let p = Probe::default().min_width(40.0);
    assert_eq!(p.sizing().min_width, Some(Dimension::Px(40.0)));
    assert_eq!(p.sizing().width, None, "min_width() must not touch width");
    assert_eq!(
        p.sizing().max_width,
        None,
        "min_width() must not touch max_width"
    );
    assert_eq!(
        p.sizing().min_height,
        None,
        "min_width() must not touch min_height"
    );
}

// The measurer flagged min_height / max_height as the genuinely-uncovered arms.
#[test]
fn min_height_builder_sets_only_min_height() {
    let p = Probe::default().min_height(64.0);
    assert_eq!(
        p.sizing().min_height,
        Some(Dimension::Px(64.0)),
        "min_height() must store Some(Px(64.0)) into the min_height field"
    );
    assert_eq!(
        p.sizing().height,
        None,
        "min_height() must not touch height"
    );
    assert_eq!(
        p.sizing().max_height,
        None,
        "min_height() must not touch max_height"
    );
    assert_eq!(
        p.sizing().min_width,
        None,
        "min_height() must not touch min_width"
    );
}

#[test]
fn max_width_builder_sets_only_max_width() {
    let p = Probe::default().max_width(800);
    assert_eq!(p.sizing().max_width, Some(Dimension::Px(800.0)));
    assert_eq!(p.sizing().width, None, "max_width() must not touch width");
    assert_eq!(
        p.sizing().min_width,
        None,
        "max_width() must not touch min_width"
    );
    assert_eq!(
        p.sizing().max_height,
        None,
        "max_width() must not touch max_height"
    );
}

#[test]
fn max_height_builder_sets_only_max_height() {
    let p = Probe::default().max_height(480.0);
    assert_eq!(
        p.sizing().max_height,
        Some(Dimension::Px(480.0)),
        "max_height() must store Some(Px(480.0)) into the max_height field"
    );
    assert_eq!(
        p.sizing().height,
        None,
        "max_height() must not touch height"
    );
    assert_eq!(
        p.sizing().min_height,
        None,
        "max_height() must not touch min_height"
    );
    assert_eq!(
        p.sizing().max_width,
        None,
        "max_height() must not touch max_width"
    );
}

// ---------------------------------------------------------------------------
// The `impl Into<Dimension>` ergonomic — every From source reaches the field.
// ---------------------------------------------------------------------------

#[test]
fn builders_accept_explicit_dimension_percent() {
    // An already-built `Dimension` flows through `Into` (the identity `From`),
    // proving the `value.into()` call in each body is not f32/i32-specific.
    let p = Probe::default()
        .width(Dimension::Percent(0.5))
        .height(Dimension::Auto);
    assert_eq!(p.sizing().width, Some(Dimension::Percent(0.5)));
    assert_eq!(p.sizing().height, Some(Dimension::Auto));
}

#[test]
fn bare_f32_and_i32_both_resolve_to_the_same_px() {
    // The two From impls must agree: `.min_width(50)` and `.min_width(50.0)`
    // produce the identical stored `Px(50.0)`.
    let from_int = Probe::default().min_width(50);
    let from_float = Probe::default().min_width(50.0);
    assert_eq!(from_int.sizing().min_width, Some(Dimension::Px(50.0)));
    assert_eq!(from_int.sizing().min_width, from_float.sizing().min_width);
}

// ---------------------------------------------------------------------------
// Self-consuming chaining accumulates into ONE carrier (sizing_mut re-borrow).
// ---------------------------------------------------------------------------

#[test]
fn all_six_builders_chain_into_one_carrier() {
    let p = Probe::default()
        .width(300.0)
        .height(200.0)
        .min_width(40.0)
        .min_height(64.0)
        .max_width(800.0)
        .max_height(480.0);

    let s = p.sizing();
    assert_eq!(s.width, Some(Dimension::Px(300.0)));
    assert_eq!(s.height, Some(Dimension::Px(200.0)));
    assert_eq!(s.min_width, Some(Dimension::Px(40.0)));
    assert_eq!(s.min_height, Some(Dimension::Px(64.0)));
    assert_eq!(s.max_width, Some(Dimension::Px(800.0)));
    assert_eq!(s.max_height, Some(Dimension::Px(480.0)));
    // margin is NOT a Sizable builder — must remain the Default (None).
    assert_eq!(s.margin, None, "Sizable builders must never set margin");
}

#[test]
fn last_write_wins_when_a_builder_is_applied_twice() {
    // Each builder is an unconditional `= Some(..)` overwrite, so re-applying
    // replaces (it does not merge / accumulate).
    let p = Probe::default().max_height(100.0).max_height(250.0);
    assert_eq!(
        p.sizing().max_height,
        Some(Dimension::Px(250.0)),
        "a second max_height() must overwrite the first (last-write-wins)"
    );
}

// ---------------------------------------------------------------------------
// into_layout_style — the SOLE runtime read point — returns the live snapshot.
// ---------------------------------------------------------------------------

#[test]
fn into_layout_style_snapshots_the_accumulated_carrier() {
    let p = Probe::default()
        .width(300.0)
        .min_height(64.0)
        .max_height(480.0);

    let ls = p.into_layout_style();

    // It returns a `*self.sizing()` Copy snapshot — value-equal to the carrier.
    assert_eq!(
        ls,
        *p.sizing(),
        "into_layout_style must equal *self.sizing()"
    );
    // And it carries the builder-written fields through to the runtime read.
    assert_eq!(ls.width, Some(Dimension::Px(300.0)));
    assert_eq!(ls.min_height, Some(Dimension::Px(64.0)));
    assert_eq!(ls.max_height, Some(Dimension::Px(480.0)));
}

#[test]
fn into_layout_style_of_default_is_the_empty_contribution() {
    // A widget that touches no builder yields the empty (all-None) contribution —
    // byte-identical to a `LayoutStyle::default()`, the documented "no override"
    // semantics. This is the `*self.sizing()` deref of an unmodified carrier.
    let p = Probe::default();
    let ls = p.into_layout_style();
    assert_eq!(ls, LayoutStyle::default());
    assert_eq!(ls.width, None);
    assert_eq!(ls.height, None);
    assert_eq!(ls.min_width, None);
    assert_eq!(ls.min_height, None);
    assert_eq!(ls.max_width, None);
    assert_eq!(ls.max_height, None);
}

#[test]
fn into_layout_style_is_a_copy_not_an_alias() {
    // The read point returns an owned `Copy` (LayoutStyle is `Copy`); a later
    // builder on the source must NOT retroactively mutate an earlier snapshot.
    let mut p = Probe::default().width(100.0);
    let snapshot = p.into_layout_style();
    p = p.width(999.0);
    assert_eq!(
        snapshot.width,
        Some(Dimension::Px(100.0)),
        "an earlier into_layout_style snapshot must be independent of later writes"
    );
    assert_eq!(p.sizing().width, Some(Dimension::Px(999.0)));
}
