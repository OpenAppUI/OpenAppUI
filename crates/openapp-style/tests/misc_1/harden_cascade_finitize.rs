//! CARD B fix[3] — defense-in-depth at the SSOT: `cascade()`,
//! `merge_overlay()` (via `apply_pseudo_states`), and
//! `cascade_with_accessibility()` MUST emit a finite `ComputedStyle` and
//! enforce the documented `opacity ∈ [0.0, 1.0]` invariant.
//!
//! ROOT DEFECT (worklist fix_items[3], cascade.rs:54/58/100/102 +
//! :270/274/286/288): `Style` `f32` fields (`font_size` / `line_height` /
//! `corner_radius` / `opacity`) and `Dimension::Px/Percent` inner values
//! were passed through verbatim. A `Some(NaN)` / `Some(Inf)` /
//! `opacity: Some(2.0)` overlay reached `ComputedStyle` unguarded, and
//! the documented `opacity ∈ [0,1]` contract was unenforced at the SSOT.
//!
//! FIX: a single `ComputedStyle::finitize()` normalizer called at the
//! tail of `cascade()` / `merge_overlay()` (through `apply_pseudo_states`)
//! / `cascade_with_accessibility()` — clamps `opacity` to `[0,1]`, floors
//! `corner_radius` / `line_height` at `0.0`, and sanitizes NaN/Inf
//! `font_size` / `line_height` / `corner_radius` / `opacity` to a finite
//! default. It touches ONLY `f32` fields — never the inherited
//! `Color`/`Paint` `surface`/`error` arms.
//!
//! # AP#18 revert-replay
//!
//! At HEAD, with `opacity: Some(2.0)` the resolved `opacity` is `2.0`
//! (RED — outside `[0,1]`); with `font_size: Some(NaN)` the resolved
//! `font_size` is NaN (RED — `!is_finite()`). Post-fix both are clamped /
//! finitized → GREEN. Reverting `finitize()` re-REDs.

use openapp_style::{apply_pseudo_states, cascade, ComputedStyle, PseudoStates, Style};
use std::panic::{catch_unwind, AssertUnwindSafe};

/// `cascade()` clamps an out-of-range `opacity` overlay into `[0,1]`.
/// RED at HEAD (raw `unwrap_or(1.0)` passes `2.0` / `-1.0` through).
#[test]
fn cascade_clamps_opacity_into_unit_range() {
    let parent = ComputedStyle::root_default();

    for over in [2.0_f32, 5.0, f32::INFINITY] {
        let local = Style::default().with_opacity(over);
        let out = cascade(&parent, &local);
        assert!(
            (0.0..=1.0).contains(&out.opacity),
            "cascade must clamp opacity {over} into [0,1]; got {}",
            out.opacity,
        );
    }

    for under in [-1.0_f32, f32::NEG_INFINITY] {
        let local = Style::default().with_opacity(under);
        let out = cascade(&parent, &local);
        assert!(
            (0.0..=1.0).contains(&out.opacity),
            "cascade must clamp opacity {under} into [0,1]; got {}",
            out.opacity,
        );
    }
}

/// `cascade()` sanitizes a NaN/Inf `font_size` / `line_height` /
/// `corner_radius` overlay to a finite value. RED at HEAD.
#[test]
fn cascade_finitizes_nan_inf_f32_fields() {
    let parent = ComputedStyle::root_default();
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let local = Style::default()
            .with_font_size(openapp_style::FontSize::Px(bad))
            .with_line_height(bad)
            .with_corner_radius(bad)
            .with_opacity(bad);
        let out = cascade(&parent, &local);
        assert!(
            out.font_size.is_finite(),
            "font_size must be finite (was {bad})"
        );
        assert!(
            out.font_size > 0.0,
            "font_size must be positive (was {bad})"
        );
        // EXACT target: a non-finite font_size falls back to
        // root_default().font_size (14.0). A `> 0.0` assertion alone would
        // let a mutated positive fallback (e.g. 7.0) survive.
        assert_eq!(
            out.font_size,
            ComputedStyle::root_default().font_size,
            "a non-finite font_size ({bad}) must fall back to \
             root_default().font_size (14.0)"
        );
        assert!(
            out.line_height.is_finite(),
            "line_height must be finite (was {bad})"
        );
        // EXACT target: a NON-FINITE line_height falls back to the
        // root_default (1.2), NOT to the negative-floor target 0.0.
        // MUTATION GAP (worklist `mutation_plan`, computed.rs:173): the
        // `!is_finite()` branch's target (`defaults.line_height`) was only
        // pinned by a `>= 0.0` assertion, so a `self.line_height = 0.0;`
        // mutant SURVIVED. Pin the exact documented value.
        assert_eq!(
            out.line_height,
            ComputedStyle::root_default().line_height,
            "a non-finite line_height ({bad}) must fall back to \
             root_default().line_height (1.2), NOT the negative-floor 0.0"
        );
        assert!(
            out.corner_radius.is_finite(),
            "corner_radius must be finite (was {bad})"
        );
        assert!(
            out.corner_radius >= 0.0,
            "corner_radius must be >= 0 (was {bad})"
        );
        assert!(
            out.opacity.is_finite(),
            "opacity must be finite (was {bad})"
        );
        assert!(
            (0.0..=1.0).contains(&out.opacity),
            "opacity in [0,1] (was {bad})"
        );
    }
}

/// `cascade()` floors a negative-but-finite `corner_radius` /
/// `line_height` at EXACTLY `0.0`. RED at HEAD (passed through verbatim).
///
/// MUTATION GAP (worklist `mutation_plan`, computed.rs:175): the floor
/// TARGET for a negative-but-finite `line_height` must be `0.0`, NOT
/// `root_default().line_height` (`1.2`). A `>= 0.0` assertion alone left a
/// `self.line_height = defaults.line_height` mutant SURVIVING (1.2 >= 0.0).
/// Assert the EXACT value so the floor-vs-default-reset distinction is
/// pinned. (`corner_radius`'s default IS `0.0`, so its target is
/// unambiguous, but we assert exact for symmetry.)
#[test]
fn cascade_floors_negative_corner_radius_and_line_height() {
    let parent = ComputedStyle::root_default();
    let local = Style::default()
        .with_corner_radius(-4.0)
        .with_line_height(-1.0);
    let out = cascade(&parent, &local);
    assert_eq!(
        out.corner_radius, 0.0,
        "negative corner_radius must floor to EXACTLY 0.0 (got {})",
        out.corner_radius
    );
    assert_eq!(
        out.line_height, 0.0,
        "negative-but-finite line_height must floor to EXACTLY 0.0, NOT \
         the root_default 1.2 (got {})",
        out.line_height
    );
}

/// `cascade()` resets a FINITE-but-non-positive `font_size` (`0.0` /
/// negative) to a positive default — the `|| self.font_size <= 0.0`
/// clause in `finitize`, distinct from the `!is_finite()` clause.
///
/// MUTATION GAP (worklist `mutation_plan`, computed.rs:167): dropping the
/// `<= 0.0` disjunct (leaving only `!is_finite()`) SURVIVED the suite —
/// the NaN/±Inf finitize cases above don't exercise a finite, non-positive
/// size, and the `from_theme` finiteness tests reach a SEPARATE guard
/// (computed.rs:269), never this one. A `font_size: Some(0.0)` /
/// `Some(-5.0)` `Style` overlay through `cascade()` is the only path that
/// pins this clause.
///
/// Band-aid-immune: a small POSITIVE size (`0.001`) must be PRESERVED, so
/// the fix cannot be a blunt "any small value → default" clamp.
#[test]
fn cascade_resets_finite_nonpositive_font_size_to_positive_default() {
    let parent = ComputedStyle::root_default();
    let default_font = ComputedStyle::root_default().font_size;

    for bad in [0.0_f32, -5.0, -0.001] {
        let local = Style::default().with_font_size(openapp_style::FontSize::Px(bad));
        let out = cascade(&parent, &local);
        assert!(
            out.font_size > 0.0,
            "cascade must reset a finite non-positive font_size {bad} to a \
             positive value; got {}",
            out.font_size
        );
        assert_eq!(
            out.font_size, default_font,
            "a finite non-positive font_size {bad} must fall back to \
             root_default().font_size ({default_font}); got {}",
            out.font_size
        );
    }

    // NEGATIVE CONTROL: a small POSITIVE size is preserved (the `<= 0.0`
    // clause must not over-trigger).
    let small_positive = Style::default().with_font_size(openapp_style::FontSize::Px(0.001));
    let out = cascade(&parent, &small_positive);
    assert!(
        (out.font_size - 0.001).abs() < 1e-9,
        "a small POSITIVE font_size 0.001 must be preserved (the fix is the \
         `<= 0.0` boundary, not a blunt small-value clamp); got {}",
        out.font_size
    );
}

/// `apply_pseudo_states` (which folds through `merge_overlay`) finitizes
/// + clamps the result of a hostile overlay too. RED at HEAD.
#[test]
fn apply_pseudo_states_finitizes_and_clamps() {
    let base = ComputedStyle::root_default();
    let active = Style::default()
        .with_opacity(2.0)
        .with_font_size(openapp_style::FontSize::Px(f32::NAN))
        .with_corner_radius(-3.0);
    let out = apply_pseudo_states(
        &base,
        None,
        None,
        Some(&active),
        None,
        None,
        PseudoStates::new().with_active(true),
    );
    assert!(
        (0.0..=1.0).contains(&out.opacity),
        "opacity clamped, got {}",
        out.opacity
    );
    assert!(
        out.font_size.is_finite() && out.font_size > 0.0,
        "font_size finite>0, got {}",
        out.font_size
    );
    assert!(
        out.corner_radius >= 0.0,
        "corner_radius floored, got {}",
        out.corner_radius
    );
}

/// TOTALITY: for hostile overlays (NaN/±Inf `f32` fields),
/// `catch_unwind(cascade / apply_pseudo_states)` is `Ok` AND every output
/// `f32` is finite AND `opacity ∈ [0,1]`. (`catch_unwind` Ok is the
/// no-panic totality contract — the cascade has no panic site today, so
/// this is a forward guard, not a RED-at-HEAD pin.)
#[test]
fn cascade_totality_no_panic_finite_output() {
    let parent = ComputedStyle::root_default();
    let local = Style::default()
        .with_font_size(openapp_style::FontSize::Px(f32::NAN))
        .with_line_height(f32::NEG_INFINITY)
        .with_corner_radius(f32::NAN)
        .with_opacity(f32::INFINITY);

    let result = catch_unwind(AssertUnwindSafe(|| {
        let c = cascade(&parent, &local);
        let p = apply_pseudo_states(
            &c,
            Some(&local),
            None,
            None,
            None,
            None,
            PseudoStates::new().with_hover(true),
        );
        (c, p)
    }));
    assert!(
        result.is_ok(),
        "cascade/apply_pseudo_states must not panic on hostile input"
    );
    let (c, p) = result.unwrap();
    for cs in [&c, &p] {
        assert!(cs.font_size.is_finite() && cs.font_size > 0.0);
        assert!(cs.line_height.is_finite() && cs.line_height >= 0.0);
        assert!(cs.corner_radius.is_finite() && cs.corner_radius >= 0.0);
        assert!(cs.opacity.is_finite() && (0.0..=1.0).contains(&cs.opacity));
    }
}
