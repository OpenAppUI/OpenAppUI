//! **CARD A1 — the token scales carry TODAY'S numbers; nothing renders
//! differently.**
//!
//! This wave RESTRUCTURES where type / spacing / radius / elevation values
//! live — it moves them onto named [`Theme`] token scales — WITHOUT changing a
//! single value. These witnesses pin that restructuring at the RESOLUTION
//! POINT: each token step must equal the exact constant the framework used
//! before the scale existed, the two built-in modes must carry the SAME
//! type/spacing/radius ramps (only colour and elevation tint may differ), and a
//! [`ThemeSpec`] token override must round-trip.
//!
//! Band-aid immunity: each assertion fails against a plausible wrong "fix"
//! (a token defined to a redesigned value, a mode-divergent ramp, a setter that
//! drops its value, an accessor un-welded from its token).

#![forbid(unsafe_code)]

use openapp_paint::Shadow;
use openapp_style::defaults;
use openapp_style::{
    ButtonVariantKind, Theme, ThemeSpec, TypeScale, DEFAULT_FONT_SIZE_BODY, MENU_ROW_FONT_SIZE,
};

// ─────────────────────────────────────────────────────────────────────────
// Type scale — every step is a size the framework resolves TODAY.
// ─────────────────────────────────────────────────────────────────────────

/// The `body` step is WELDED to [`DEFAULT_FONT_SIZE_BODY`] (14.0) — the size
/// the cascade root starts at — and the `small` step to [`MENU_ROW_FONT_SIZE`]
/// (13.0), the NSMenu row A5 will wire. The remaining steps are the caption
/// (11.0) and title/emphasis (16.0) faces the widgets resolve today, plus the
/// default heading (24.0).
#[test]
fn type_scale_steps_are_todays_faces() {
    for (mode, t) in [("light", Theme::light()), ("dark", Theme::dark())] {
        let ts = &t.type_scale;
        assert_eq!(
            ts.body, DEFAULT_FONT_SIZE_BODY,
            "{mode}: type_scale.body must stay welded to DEFAULT_FONT_SIZE_BODY"
        );
        assert_eq!(
            ts.small, MENU_ROW_FONT_SIZE,
            "{mode}: type_scale.small must equal the NSMenu row face (13.0)"
        );
        assert_eq!(ts.caption, 11.0, "{mode}: caption face is today's 11.0");
        assert_eq!(
            ts.title, 16.0,
            "{mode}: title/emphasis face is today's 16.0"
        );
        assert_eq!(ts.heading, 24.0, "{mode}: heading face is today's 24.0");
    }
}

/// The `font_size_body()` / `font_size_heading()` accessors are pure reads over
/// the scale — the SSOT. They cannot diverge from the token (no dual path):
/// the accessor equals the token equals the historic constant.
#[test]
fn size_accessors_are_pure_reads_over_the_scale() {
    for (mode, t) in [("light", Theme::light()), ("dark", Theme::dark())] {
        assert_eq!(
            t.font_size_body(),
            t.type_scale.body,
            "{mode}: font_size_body() must be a pure read of type_scale.body"
        );
        assert_eq!(
            t.font_size_body(),
            DEFAULT_FONT_SIZE_BODY,
            "{mode}: body weld"
        );
        assert_eq!(
            t.font_size_heading(),
            t.type_scale.heading,
            "{mode}: font_size_heading() must be a pure read of type_scale.heading"
        );
        assert_eq!(t.font_size_heading(), 24.0, "{mode}: heading weld");
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Radius scale — grounded at the sub-theme RESOLUTION POINTS it was drawn
// from (the radii the built-in themes actually carry), not bare literals.
// ─────────────────────────────────────────────────────────────────────────

/// Each radius token equals the corner radius the corresponding widget's
/// token-driven DEFAULT pack (`openapp_style::defaults`) resolves today. If a
/// token drifts from its default pack, or a default radius changes without the
/// token, this fails. (CARD B1: the sub-theme structs are gone; the packs are
/// the resolution point.)
#[test]
fn radius_steps_match_todays_default_pack_radii() {
    for (mode, t) in [("light", Theme::light()), ("dark", Theme::dark())] {
        let r = &t.radius;
        // The slider track uses `radius.sm` as its geometry radius (the widget
        // rounds the track to it); no style slot carries it now, so pin the value.
        assert_eq!(
            r.sm, 2.0,
            "{mode}: radius.sm is the slider track radius (2.0)"
        );
        assert_eq!(
            defaults::text_field_slots(&t)
                .base
                .and_then(|s| s.corner_radius),
            Some(r.md.into()),
            "{mode}: text-field radius IS radius.md (4.0)"
        );
        assert_eq!(
            defaults::button_slots(&t, ButtonVariantKind::Primary)
                .base
                .and_then(|s| s.corner_radius),
            Some(r.lg.into()),
            "{mode}: primary button radius IS radius.lg (6.0)"
        );
        assert_eq!(
            defaults::menu_panel(&t).corner_radius,
            Some(r.lg.into()),
            "{mode}: menu panel radius IS radius.lg"
        );
        // w3-02 retired `MENU_PANEL_CORNER_RADIUS`: the menu panel names no
        // constant any more, it resolves `radius.lg` — which the assertion
        // above already pins at the RESOLUTION POINT, where it belongs.
        assert_eq!(
            defaults::dialog_surface(&t).corner_radius,
            Some(r.xl.into()),
            "{mode}: dialog radius IS radius.xl (8.0)"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Spacing scale — today's recurring spacing values (no cascade consumer yet;
// pinned by value + mode parity).
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn spacing_steps_are_todays_values() {
    let t = Theme::light();
    let s = &t.spacing;
    assert_eq!(s.xs, 2.0);
    assert_eq!(s.sm, 4.0);
    assert_eq!(s.md, 8.0);
    assert_eq!(s.lg, 12.0);
    assert_eq!(s.xl, 16.0);
}

// ─────────────────────────────────────────────────────────────────────────
// Elevation scale — the two real shadow presets, pinned at the sub-theme
// RESOLUTION POINT (the shadow the built-in themes carry). w3-02 retired the
// third step, `none`: it had no reader, and the absence of elevation is not a
// value a theme sets.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn elevation_steps_are_todays_shadow_presets() {
    for (mode, t) in [("light", Theme::light()), ("dark", Theme::dark())] {
        assert_eq!(
            Some(openapp_style::ShadowStyle::from(t.elevation.dialog)),
            defaults::dialog_surface(&t).shadow,
            "{mode}: elevation.dialog IS the shadow the dialog card carries"
        );
        assert_eq!(
            Some(openapp_style::ShadowStyle::from(t.elevation.menu)),
            defaults::menu_panel(&t).shadow,
            "{mode}: elevation.menu IS the shadow the menu panel carries"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Mode parity — light and dark carry the SAME type / spacing / radius ramps.
// (Colour and elevation tint MAY differ per the card; not pinned equal here.)
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn light_and_dark_share_type_spacing_radius_ramps() {
    let l = Theme::light();
    let d = Theme::dark();
    assert_eq!(l.type_scale, d.type_scale, "type ramp is mode-independent");
    assert_eq!(l.spacing, d.spacing, "spacing ramp is mode-independent");
    assert_eq!(l.radius, d.radius, "radius ramp is mode-independent");
}

// ─────────────────────────────────────────────────────────────────────────
// ThemeSpec — the scales are settable through the spec like other roles, and
// round-trip through resolve().
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn theme_spec_round_trips_a_type_scale_override() {
    let custom = TypeScale::baseline().with_body(20.0);
    let t = ThemeSpec::light().with_type_scale(custom.clone()).resolve();
    assert_eq!(
        t.type_scale, custom,
        "with_type_scale must round-trip through resolve()"
    );
    // The accessor + cascade-root read follow the overridden token (no dual path).
    assert_eq!(
        t.font_size_body(),
        20.0,
        "the body accessor follows the override"
    );
}

#[test]
fn theme_spec_round_trips_spacing_radius_elevation_overrides() {
    let base = Theme::light();

    let mut spacing = base.spacing.clone();
    spacing.md = 9.0;
    let t = ThemeSpec::light().with_spacing(spacing.clone()).resolve();
    assert_eq!(t.spacing, spacing);

    let mut radius = base.radius.clone();
    radius.lg = 7.0;
    let t = ThemeSpec::light().with_radius(radius.clone()).resolve();
    assert_eq!(t.radius, radius);

    let mut elevation = base.elevation.clone();
    elevation.dialog = Shadow::NONE;
    let t = ThemeSpec::light()
        .with_elevation(elevation.clone())
        .resolve();
    assert_eq!(t.elevation, elevation);
}
