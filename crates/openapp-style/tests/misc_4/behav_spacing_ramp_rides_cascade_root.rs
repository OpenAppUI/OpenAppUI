//! Card `padding-defaults` — the spacing ramp is a LAYOUT-time token, so it
//! rides the cascade root exactly like `type_scale`: seeded by
//! `ComputedStyle::from_theme` (sanitized there), inherited unchanged by
//! `cascade`, preserved by pseudo-state overlays. An inset that is exactly half
//! or twice a step has ONE spelling (`SpacingScale::half` / `double`), and both
//! stay finite and non-negative for any input.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use openapp_style::{
    apply_pseudo_states, cascade, ComputedStyle, PseudoStates, SpacingScale, Style, Theme,
};

fn roomy() -> SpacingScale {
    SpacingScale::baseline()
        .with_xs(3.0)
        .with_sm(6.0)
        .with_md(12.0)
        .with_lg(18.0)
        .with_xl(24.0)
}

#[test]
fn half_and_double_are_the_one_spelling_of_the_stock_off_ramp_insets() {
    let s = SpacingScale::baseline();
    assert_eq!(SpacingScale::half(s.lg), 6.0);
    assert_eq!(SpacingScale::double(s.lg), 24.0);
    let r = roomy();
    assert_eq!(SpacingScale::half(r.lg), 9.0);
    assert_eq!(SpacingScale::double(r.lg), 36.0);
}

#[test]
fn half_and_double_stay_finite_and_non_negative() {
    for v in [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        -4.0,
        -0.0,
        f32::MAX,
    ] {
        for (name, out) in [
            ("half", SpacingScale::half(v)),
            ("double", SpacingScale::double(v)),
        ] {
            assert!(out.is_finite() && out >= 0.0, "{name}({v}) = {out}");
        }
    }
    assert_eq!(SpacingScale::double(f32::MAX), f32::MAX);
}

#[test]
fn a_malformed_step_falls_back_to_its_baseline_value() {
    let base = SpacingScale::baseline();
    let bad = SpacingScale::baseline()
        .with_xs(f32::NAN)
        .with_sm(-1.0)
        .with_md(f32::INFINITY)
        .with_lg(18.0)
        .with_xl(0.0);
    let clean = bad.sanitized();
    assert_eq!(clean.xs, base.xs);
    assert_eq!(clean.sm, base.sm);
    assert_eq!(clean.md, base.md);
    assert_eq!(clean.lg, 18.0, "a finite step is kept");
    assert_eq!(clean.xl, 0.0, "zero is a valid (tight) step");
}

#[test]
fn the_cascade_root_carries_the_themes_sanitized_ramp_and_children_inherit_it() {
    assert_eq!(
        ComputedStyle::root_default().spacing,
        SpacingScale::baseline()
    );
    let mut theme = Theme::light();
    theme.spacing = roomy();
    theme.spacing.xs = f32::NAN;
    let root = ComputedStyle::from_theme(&theme);
    let expected = roomy().with_xs(SpacingScale::baseline().xs);
    assert_eq!(root.spacing, expected);
    let local = Style::default().with_padding(openapp_geo::Insets::uniform(9.0));
    let child = cascade(&root, &local);
    assert_eq!(
        child.spacing, expected,
        "a child inherits the ramp unchanged"
    );
    let hover = Style::default().with_opacity(0.5);
    let overlaid = apply_pseudo_states(
        &child,
        Some(&hover),
        None,
        None,
        None,
        None,
        PseudoStates::new().with_hover(true),
    );
    assert_eq!(
        overlaid.spacing, expected,
        "a pseudo-state overlay preserves it"
    );
}
