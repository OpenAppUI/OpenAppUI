//! **CARD B3 — `ThemeSpec` round-trips EVERY token through `resolve()`.**
//!
//! `ThemeSpec` is the token builder: `resolve()` builds the token sets (it
//! re-derives the `buttons` palette from the roles, D3). This witness pins that
//! every token role + ramp a spec can carry survives `resolve()` byte-for-byte —
//! so the hot-reload parser (which builds a `ThemeSpec` via `from_roles` then
//! `resolve()`) and any app builder chain both preserve the token they set.
//!
//! Each assertion observes a REAL resolved `Theme` field. Band-aid immunity:
//! a `resolve()` that dropped or defaulted a token field would flip the
//! corresponding assertion RED.

#![forbid(unsafe_code)]

use openapp_paint::Color;
use openapp_style::contrast::{selection_pair_nominal_target, SELECTION_GRAPHIC_TARGET};
use openapp_style::defaults::{self, WashState};
use openapp_style::{
    ElevationScale, GroundRole, RadiusScale, SpacingScale, Theme, ThemeSpec, TypeScale, WashScale,
};

const GREEN: Color = Color::rgb(0x00, 0xFF, 0x00);
const RED: Color = Color::rgb(0xFF, 0x00, 0x00);
const BLUE: Color = Color::rgb(0x00, 0x00, 0xFF);

#[test]
fn theme_spec_round_trips_every_color_role() {
    let t: Theme = ThemeSpec::light()
        .with_primary(GREEN)
        .with_secondary(RED)
        .with_error(BLUE)
        .with_on_primary(GREEN)
        .with_background(RED)
        .with_surface(BLUE)
        .with_on_background(GREEN)
        .resolve();
    assert_eq!(t.primary, GREEN, "primary role must round-trip");
    assert_eq!(t.secondary, RED, "secondary role must round-trip");
    assert_eq!(t.error, BLUE, "error role must round-trip");
    assert_eq!(t.on_primary, GREEN, "on_primary role must round-trip");
    assert_eq!(t.background, RED, "background role must round-trip");
    assert_eq!(t.surface, BLUE, "surface role must round-trip");
    assert_eq!(t.on_background, GREEN, "on_background role must round-trip");
}

/// theme-roles: the nine roles added beside the original seven round-trip
/// through their `ThemeSpec` setters too — each a distinct value, so a setter
/// wired to the wrong field is caught.
#[test]
fn theme_spec_round_trips_the_theme_roles_card_roles() {
    let c = |n: u8| Color::rgb(n, 0x40, 0x80);
    let t: Theme = ThemeSpec::dark()
        .with_on_secondary(c(1))
        .with_on_background_muted(c(2))
        .with_on_error(c(3))
        .with_success(c(4))
        .with_on_success(c(5))
        .with_warning(c(6))
        .with_on_warning(c(7))
        .with_info(c(8))
        .with_on_info(c(9))
        .resolve();
    let got = [
        t.on_secondary,
        t.on_background_muted,
        t.on_error,
        t.success,
        t.on_success,
        t.warning,
        t.on_warning,
        t.info,
        t.on_info,
    ];
    assert_eq!(got, std::array::from_fn(|i| c(i as u8 + 1)));
}

#[test]
fn theme_spec_round_trips_every_token_ramp() {
    let type_scale = TypeScale::baseline()
        .with_caption(10.0)
        .with_small(12.0)
        .with_body(15.0)
        .with_title(17.0)
        .with_heading(30.0);
    let spacing = SpacingScale::baseline()
        .with_xs(3.0)
        .with_sm(5.0)
        .with_md(9.0)
        .with_lg(13.0)
        .with_xl(17.0);
    let radius = RadiusScale::baseline()
        .with_sm(3.0)
        .with_md(5.0)
        .with_lg(7.0)
        .with_xl(9.0);
    let elevation = ElevationScale::baseline();

    let t: Theme = ThemeSpec::light()
        .with_type_scale(type_scale.clone())
        .with_spacing(spacing.clone())
        .with_radius(radius.clone())
        .with_elevation(elevation.clone())
        .resolve();

    assert_eq!(t.type_scale, type_scale, "type_scale ramp must round-trip");
    assert_eq!(t.spacing, spacing, "spacing ramp must round-trip");
    assert_eq!(t.radius, radius, "radius ramp must round-trip");
    assert_eq!(t.elevation, elevation, "elevation ramp must round-trip");
}

/// The state-layer token round-trips (card `w3-13`): `ThemeSpec::with_wash`
/// flows onto [`Theme::wash`], and the stock layer every pack declares reads
/// it — so a retune reaches every hovered / pressed surface from ONE place,
/// light and dark alike.
#[test]
fn theme_spec_round_trips_the_wash_token() {
    let wash = WashScale::baseline().with_hover(31).with_pressed(57);
    for spec in [ThemeSpec::light(), ThemeSpec::dark()] {
        let t: Theme = spec.with_wash(wash).resolve();
        assert_eq!(t.wash, wash, "the wash token must round-trip");
        for (state, alpha) in [
            (WashState::Hover, wash.hover),
            (WashState::Pressed, wash.pressed),
        ] {
            assert_eq!(
                defaults::wash(&t, GroundRole::Primary, state)
                    .resolve(&t)
                    .a(),
                alpha,
                "the stock {state:?} layer reads the token, not a literal"
            );
        }
    }
    assert_eq!(
        ThemeSpec::light().resolve().wash,
        WashScale::baseline(),
        "an untouched spec carries the baseline token"
    );
}

/// `font_family` + the light/dark mode bit round-trip. `font_family` flows via
/// `from_roles` (the base carries it); `is_dark` is stamped by `resolve()`.
#[test]
fn theme_spec_round_trips_font_family_and_mode() {
    let mut roles = Theme::light();
    roles.font_family = String::from("Iosevka");
    let t = ThemeSpec::from_roles(roles, true).resolve();
    assert_eq!(t.font_family, "Iosevka", "font_family must round-trip");
    assert!(
        t.is_dark(),
        "resolve() must stamp the authoritative dark mode bit"
    );

    let light = ThemeSpec::light().resolve();
    assert!(
        !light.is_dark(),
        "ThemeSpec::light() resolves to a light theme"
    );
}

/// A role override re-RESOLVES the button set (D3): a green `primary` role
/// yields a `buttons.primary` that differs from the default light set — the
/// palette can never desync from the role.
#[test]
fn theme_spec_resolve_rebuilds_button_set_from_roles() {
    let t = ThemeSpec::light().with_primary(GREEN).resolve();
    assert_eq!(t.primary, GREEN);
    // CARD B1: the Primary button pack derives its accent fill from the
    // `primary` role, resolved on read (`defaults::button_slots`), so an
    // overridden role flows to the pack — the palette can never desync.
    assert_ne!(
        openapp_style::defaults::button_slots(&t, openapp_style::ButtonVariantKind::Primary).base,
        openapp_style::defaults::button_slots(
            &Theme::light(),
            openapp_style::ButtonVariantKind::Primary
        )
        .base,
        "the Primary pack must follow the overridden role"
    );
}

/// Card `w3-03` — the selection pair round-trips when set explicitly, and an
/// explicit value wins over the derivation whatever the call order.
#[test]
fn theme_spec_round_trips_the_selection_pair() {
    let sel = Color::rgb(0x12, 0x34, 0x56);
    let ink = Color::rgb(0xFE, 0xDC, 0xBA);
    for spec in [
        ThemeSpec::light()
            .with_primary(GREEN)
            .with_selection(sel)
            .with_on_selection(ink),
        ThemeSpec::light()
            .with_selection(sel)
            .with_on_selection(ink)
            .with_primary(GREEN),
    ] {
        let t = spec.resolve();
        assert_eq!(t.selection, sel, "an explicit selection is kept");
        assert_eq!(t.on_selection, ink, "an explicit on_selection is kept");
    }
}

/// A stock spec (no brand fill set) resolves the stock selection pair
/// unchanged — a stock spec re-derives nothing (the stock fill already IS its
/// primary's derivation). The stock pair clears its bar; as a graphic the dark
/// stock fill misses 3:1 on the DARK SURFACE (popup rows), where the pair won
/// — and `diagnostics()` names that fill at the ratios it reaches (card
/// `w3-03`, ruled).
#[test]
fn a_stock_spec_keeps_the_stock_selection_pair() {
    for (spec, stock) in [
        (ThemeSpec::light(), Theme::light()),
        (ThemeSpec::dark(), Theme::dark()),
    ] {
        let t = spec.resolve();
        assert_eq!(t.selection, stock.selection);
        assert_eq!(t.on_selection, stock.on_selection);
        assert!(ratio(t.on_selection, t.selection) >= 4.5);
    }
    assert!(ThemeSpec::light().diagnostics().is_empty());
    let dark = Theme::dark();
    assert!(
        ratio(dark.selection, dark.surface) < SELECTION_GRAPHIC_TARGET,
        "precondition"
    );
    let diagnostics = ThemeSpec::dark().diagnostics();
    let [openapp_style::ThemeDiagnostic::SelectionGraphicBarUnmet {
        fill,
        vs_background,
        vs_surface,
        ..
    }] = diagnostics.as_slice()
    else {
        panic!(
            "the stock dark pair gives up the surface graphic bar, and says so: {diagnostics:?}"
        );
    };
    assert_eq!(
        (*fill, *vs_background, *vs_surface),
        (
            dark.selection,
            ratio(dark.selection, dark.background),
            ratio(dark.selection, dark.surface),
        ),
        "the stock dark pair gives up the surface graphic bar, and says so"
    );
}

fn ratio(a: Color, b: Color) -> f64 {
    (a).contrast_against(b)
}

/// A brand `primary` recolours the selection: `on_selection` follows
/// `on_primary`, and `selection` is the smallest step of `primary` toward
/// `on_background` that clears 3:1 on the background AND the surface with the
/// pair at the NOMINAL target (whose rendered label clears 4.5:1). A dark
/// amber under black ink (4.14:1) has to move; a deep light-theme blue
/// already clears both and stays.
#[test]
fn a_brand_primary_derives_the_selection_pair() {
    let amber = Color::rgb(0x8A, 0x6A, 0x00);
    let black = Color::rgb(0x00, 0x00, 0x00);
    let spec = ThemeSpec::dark().with_primary(amber).with_on_primary(black);
    assert!(
        spec.diagnostics().is_empty(),
        "the amber has a window: {:?}",
        spec.diagnostics()
    );
    let t = spec.resolve();
    assert!(
        ratio(black, amber) < selection_pair_nominal_target(black),
        "precondition"
    );
    assert_ne!(t.selection, amber, "a pair short of the target must move");
    assert!(ratio(t.selection, t.background) >= SELECTION_GRAPHIC_TARGET);
    assert!(ratio(t.selection, t.surface) >= SELECTION_GRAPHIC_TARGET);
    assert!(ratio(t.on_selection, t.selection) >= selection_pair_nominal_target(black));
    assert_eq!(t.on_selection, t.on_primary);

    // A deep blue already clears the pair target (5.25 under white ink) and
    // 3:1 on the light grounds: it is kept. (The stock `#0069DB` at 5.19:1
    // moves one step — a blue loses less to antialiasing than the worst hue
    // the target covers; its rendered bar is the command-palette probes'.)
    let deep_blue = Color::rgb(0x00, 0x60, 0xCC);
    let t = ThemeSpec::light().with_primary(deep_blue).resolve();
    assert_eq!(
        t.selection, deep_blue,
        "a primary that clears both bars is kept"
    );
}

/// When NO colour between `primary` and `on_background` clears both bars (a
/// dark theme whose surface is too light for the 3:1 graphic under white
/// ink), the PAIR wins and `diagnostics()` names the graphic bar it gave up.
#[test]
fn a_brand_primary_with_no_window_reports_the_graphic_bar_it_gave_up() {
    let spec = ThemeSpec::dark()
        .with_surface(Color::rgb(0x4A, 0x4A, 0x4A))
        .with_primary(Color::rgb(0x00, 0x70, 0xE8));
    let diagnostics = spec.diagnostics();
    let t = spec.resolve();
    assert!(
        ratio(t.on_selection, t.selection) >= selection_pair_nominal_target(t.on_selection),
        "the pair always holds"
    );
    assert!(
        ratio(t.selection, t.surface) < 3.0,
        "precondition: no window"
    );
    assert!(
        matches!(
            diagnostics.as_slice(),
            [openapp_style::ThemeDiagnostic::SelectionGraphicBarUnmet { fill, vs_surface, .. }]
                if *fill == t.selection && *vs_surface < 3.0
        ),
        "the shortfall is reported: {diagnostics:?}"
    );
}

/// Card `w3-03` — THE disabled dim is a token: it round-trips through
/// `ThemeSpec`, and `defaults::disabled_opacity` is its one reader (clamped to
/// `[0, 1]`, a non-finite token reads as the theme's own derivation).
#[test]
fn theme_spec_round_trips_the_disabled_opacity_token() {
    let t = ThemeSpec::dark().with_disabled_opacity(0.37).resolve();
    assert_eq!(t.disabled_opacity, 0.37);
    assert_eq!(defaults::disabled_opacity(&t), 0.37);
    let light = Theme::light();
    for (token, read) in [
        (1.7, 1.0),
        (-0.2, 0.0),
        (f32::NAN, light.derived_disabled_opacity()),
    ] {
        let t = ThemeSpec::light().with_disabled_opacity(token).resolve();
        assert_eq!(defaults::disabled_opacity(&t), read, "token {token}");
    }
    for t in [Theme::light(), Theme::dark()] {
        assert_eq!(t.disabled_opacity, t.derived_disabled_opacity());
    }
}

/// Every stock pack's `disabled` rung declares exactly the token, and moving
/// the token moves the rung.
#[test]
fn the_stock_disabled_rung_reads_the_token() {
    let t = ThemeSpec::light().with_disabled_opacity(0.3).resolve();
    let slot = defaults::disabled_slot(&t);
    assert_eq!(slot.opacity, Some(0.3));
    assert_eq!(
        slot,
        openapp_style::Style::default().with_opacity(0.3),
        "one field per rung: the disabled rung declares nothing but the dim"
    );
}

/// Increase-contrast FLOORS the disabled dim (0.7, provisional) — a theme that
/// dims less keeps its own value.
#[test]
fn increase_contrast_floors_the_disabled_dim() {
    let mut p = openapp_style::AccessibilityPreferences::default();
    p.increase_contrast = true;
    let floored = ThemeSpec::light()
        .with_disabled_opacity(0.4)
        .resolve()
        .adapted_for_accessibility(&p);
    assert_eq!(
        floored.disabled_opacity,
        openapp_style::stock_literals::HIGH_CONTRAST_DISABLED_OPACITY
    );
    let kept = ThemeSpec::light()
        .with_disabled_opacity(0.8)
        .resolve()
        .adapted_for_accessibility(&p);
    assert_eq!(kept.disabled_opacity, 0.8);
}

/// Card `w3-03` — THE secondary-ink opacity is a token: it round-trips through
/// `ThemeSpec`, and `defaults::muted_ink` is its one reader — the
/// `on_background_muted` ROLE on the page and surfaces, the ground's OWN ink at
/// the token on every other ground (clamped; non-finite reads as stock).
#[test]
fn muted_ink_is_the_muted_role_on_the_page_and_the_grounds_ink_elsewhere() {
    use openapp_style::{ColorRole, GroundRole, ThemeColor};
    let t = ThemeSpec::light().with_muted_opacity(0.4).resolve();
    assert_eq!(t.muted_opacity, 0.4);
    for ground in [GroundRole::Background, GroundRole::Surface] {
        assert_eq!(
            defaults::muted_ink(&t, ground),
            ThemeColor::from(ColorRole::OnBackgroundMuted),
            "{ground:?}: the page's secondary ink is the muted ROLE"
        );
    }
    for &ground in GroundRole::all() {
        if matches!(ground, GroundRole::Background | GroundRole::Surface) {
            continue;
        }
        assert_eq!(
            defaults::muted_ink(&t, ground),
            ThemeColor::RoleAlpha(ground.ink(), 102),
            "{ground:?}: its own ink at the token (0.4 of 255)"
        );
    }
    for (token, alpha) in [
        (1.7, 255u8),
        (-0.2, 0),
        (
            f32::NAN,
            (openapp_style::stock_literals::STOCK_MUTED_OPACITY * 255.0).round() as u8,
        ),
    ] {
        let t = ThemeSpec::light().with_muted_opacity(token).resolve();
        assert_eq!(
            defaults::muted_ink(&t, GroundRole::Primary),
            ThemeColor::RoleAlpha(ColorRole::OnPrimary, alpha),
            "token {token}"
        );
    }
    assert_eq!(
        Theme::light().muted_opacity,
        openapp_style::stock_literals::STOCK_MUTED_OPACITY
    );
    assert_eq!(
        Theme::dark().muted_opacity,
        openapp_style::stock_literals::STOCK_MUTED_OPACITY
    );
    let mut p = openapp_style::AccessibilityPreferences::default();
    p.increase_contrast = true;
    assert_eq!(
        Theme::light().adapted_for_accessibility(&p).muted_opacity,
        openapp_style::stock_literals::HIGH_CONTRAST_MUTED_OPACITY
    );
}

/// Card `w3-03` — the selection helpers read the ROLES: the selected-row pair
/// is `selection` / `on_selection` while focused and the quiet inactive
/// selection (the page ink at `SELECTION_INACTIVE_ALPHA`, under the page ink)
/// otherwise; text / cell selection are the `selection` role at their
/// alphas, so a brand's selection recolours all three.
#[test]
fn the_selection_helpers_follow_the_selection_role() {
    use openapp_style::{ColorRole, GroundRole, ThemeColor};
    let brand = openapp_paint::Color::rgb(0x1F, 0x7A, 0x3D);
    let t = ThemeSpec::light().with_selection(brand).resolve();
    let focused = defaults::selected_row(&t, true);
    assert_eq!(focused.background, Some(t.selection.into()));
    assert_eq!(focused.color, Some(t.on_selection.into()));
    let quiet = defaults::selected_row(&t, false);
    assert_eq!(
        quiet.background,
        Some(t.derived_selection_inactive().into())
    );
    assert_eq!(
        t.derived_selection_inactive(),
        ThemeColor::RoleAlpha(
            ColorRole::OnBackground,
            openapp_style::stock_literals::SELECTION_INACTIVE_ALPHA
        )
    );
    assert_eq!(quiet.color, Some(ColorRole::OnBackground.into()));
    assert_eq!(defaults::selection_ground(true), GroundRole::Selection);
    assert_eq!(defaults::selection_ground(false), GroundRole::Background);
    let text = defaults::text_selection(&t);
    assert_eq!(
        (text.r(), text.g(), text.b()),
        (brand.r(), brand.g(), brand.b())
    );
    assert_eq!(
        text.a(),
        openapp_style::stock_literals::TEXT_SELECTION_ALPHA
    );
    // w5-70 — the selected sheet cell's fill, from its ONE definition.
    let cell = match defaults::sheet_cell_slots(&t)
        .selected
        .and_then(|look| look.background)
    {
        Some(openapp_style::Background::Color(fill)) => fill.resolve(&t),
        _ => panic!("sheet_cell_slots declares its selected fill as a colour"),
    };
    assert_eq!(
        (cell.r(), cell.g(), cell.b()),
        (brand.r(), brand.g(), brand.b())
    );
    assert_eq!(
        cell.a(),
        openapp_style::stock_literals::CELL_SELECTION_ALPHA
    );
}

/// Card `w3-03` — the raised surface (the selected segment's pill, the active
/// tab) is the `surface` role where that is lighter than the track, else the
/// surface lifted toward the ink: EXACTLY the retired `#FFFFFF` / `#636365`
/// indicator pair on the stock themes, with no mode bit read.
#[test]
fn the_raised_surface_reproduces_the_stock_pill_and_follows_the_surface() {
    assert_eq!(
        defaults::raised_surface(&Theme::light()),
        Color::rgb(0xFF, 0xFF, 0xFF)
    );
    assert_eq!(
        defaults::raised_surface(&Theme::dark()),
        Color::rgb(0x63, 0x63, 0x65)
    );
    let t = ThemeSpec::dark()
        .with_surface(Color::rgb(0x10, 0x20, 0x30))
        .resolve();
    assert_ne!(
        defaults::raised_surface(&t),
        Color::rgb(0x63, 0x63, 0x65),
        "a brand surface moves the pill"
    );
}
