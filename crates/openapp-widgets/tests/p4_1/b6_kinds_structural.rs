//! **CARD B6 — structural pin: exactly THREE part KINDS, and every part builder
//! takes one of them.**
//!
//! The PARTS axis unifies every part-shaped widget's parts through three shared
//! narrow structs — [`SurfaceStyle`] (SURFACE), [`InkSurfaceStyle`] (INK
//! SURFACE), [`HairlineStyle`] (HAIRLINE) — never a fresh per-widget struct.
//! This file is a COMPILE-TIME witness: each `*_style` builder is invoked with
//! its declared kind through a function that accepts ONLY that kind. If a
//! builder were re-typed to a different or a fourth kind, this file would fail
//! to compile — the band-aid-immune structural guard the card asks for.
//!
//! It also pins, at runtime, that each kind's `::new()` is the all-unset
//! identity (every resolver returns its default), so the kind set is closed:
//! three constructors, three identities.
//!
//! API heat 3 (lane P, audit A31): a part that cannot mean one of its kind's
//! fields takes a NARROWER kind without that field, instead of refusing it at
//! runtime — the slider track / fill take a `FillStyle` (no padding), its thumb
//! a `DiscStyle` (no padding, no corner radius). Each narrow kind converts into
//! the kind its widget resolves through, with the identity preserved
//! ([`narrow_kinds_convert_to_the_identity`]).

#![forbid(unsafe_code)]

use openapp_geo::Insets;
use openapp_paint::{Color, Paint, Shadow};
use openapp_signals::Signal;
use openapp_style::Border;
use openapp_widget::{
    DiscStyle, FillStyle, HairlineStyle, InkFillStyle, InkSurfaceStyle, RingStyle, SurfaceStyle,
};
use openapp_widgets::{Menu, ProgressBar, Slider};

// These three fns accept ONLY their kind. Passing a builder's argument through
// them pins the builder's parameter type to exactly one of the three kinds.
fn only_surface(s: SurfaceStyle) -> SurfaceStyle {
    s
}
fn only_ink(s: InkSurfaceStyle) -> InkSurfaceStyle {
    s
}
fn only_hairline(s: HairlineStyle) -> HairlineStyle {
    s
}
fn only_fill(s: FillStyle) -> FillStyle {
    s
}
fn only_disc(s: DiscStyle) -> DiscStyle {
    s
}

#[test]
fn every_part_builder_takes_one_of_the_three_kinds() {
    let v = Signal::new(0.5f32);
    // SLIDER — the strips are FILL (no content inset), the thumb a DISC
    // (api-h3: was SURFACE with a runtime refusal of padding / radius).
    let _ = Slider::new(v)
        .track_style(only_fill(FillStyle::new()))
        .track_fill_style(only_fill(FillStyle::new()))
        .thumb_style(only_disc(DiscStyle::new()));

    // PROGRESS BAR — the track and fill strips stay SURFACE.
    let _ = ProgressBar::new(Signal::new(0.4f32))
        .track_style(only_surface(SurfaceStyle::new()))
        .fill_style(only_surface(SurfaceStyle::new()));

    // DROPDOWN — family 3 retired `trigger_style`: the closed trigger is the
    // widget's PRIMARY surface, styled through its `Styleable` slots.

    // MENU — rows INK SURFACE, separator HAIRLINE. (styleable-adoption family
    // 4: the panel and the highlighted row are the menu's base / `selected`
    // SLOTS now, no longer parts.)
    let _ = Menu::new(vec![])
        .row_style(only_ink(InkSurfaceStyle::new()))
        .separator_style(only_hairline(HairlineStyle::new()));
}

/// Each kind's `::new()` is the all-unset identity: every `resolve_*` returns
/// the default it is handed. Pins that a fresh part override contributes
/// nothing until a field is set (the base-only, override-else-default contract).
#[test]
fn each_kind_new_is_the_identity() {
    let d_paint = Paint::Solid(Color::rgba(1, 2, 3, 4));
    let d_border = Border::new(
        9.0,
        openapp_style::BorderStyle::Solid,
        Color::rgba(5, 6, 7, 8),
    );

    // The colour resolvers take the theme of the node they resolve AGAINST
    // (role-valued-colors half 2). An identity part carries no declaration, so
    // the theme cannot change the answer — that is the point of the arm.
    let theme = openapp_style::Theme::light();

    let s = SurfaceStyle::new();
    assert_eq!(
        s.resolve_corner_radius(4.0, &openapp_style::RadiusScale::baseline()),
        4.0
    );
    assert_eq!(
        s.resolve_padding(
            Insets::uniform(2.0),
            &openapp_style::SpacingScale::baseline()
        ),
        Insets::uniform(2.0)
    );
    assert!(
        matches!(s.resolve_background(d_paint.clone(), &theme), Paint::Solid(c) if c == Color::rgba(1, 2, 3, 4))
    );

    let i = InkSurfaceStyle::new();
    assert_eq!(
        i.resolve_font_size(13.0, &openapp_style::TypeScale::baseline()),
        13.0
    );
    assert_eq!(
        i.resolve_color(Color::rgba(9, 9, 9, 9), &theme),
        Color::rgba(9, 9, 9, 9)
    );
    assert_eq!(
        i.resolve_corner_radius(6.0, &openapp_style::RadiusScale::baseline()),
        6.0
    );

    let h = HairlineStyle::new();
    assert_eq!(h.resolve_thickness(1.0), 1.0);
    assert_eq!(h.resolve_inset(8.0), 8.0);
    assert_eq!(
        h.resolve_color(Color::rgba(3, 3, 3, 3), &theme),
        Color::rgba(3, 3, 3, 3)
    );

    // Reference the shadow/border resolvers so the whole SURFACE vocabulary is
    // exercised (identity in, identity out).
    assert_eq!(s.resolve_shadow(Shadow::NONE, &theme), Shadow::NONE);
    let _ = s.resolve_border(d_border);
}

/// The narrow kinds (api-h3) convert into the kind their widget resolves
/// through with every field unset: the conversion adds nothing, so a part
/// override that sets no field still resolves to the token default.
#[test]
fn narrow_kinds_convert_to_the_identity() {
    let theme = openapp_style::Theme::light();
    let spacing = openapp_style::SpacingScale::baseline();
    for s in [
        SurfaceStyle::from(FillStyle::new()),
        SurfaceStyle::from(DiscStyle::new()),
    ] {
        assert_eq!(
            s.resolve_corner_radius(4.0, &openapp_style::RadiusScale::baseline()),
            4.0
        );
        assert_eq!(
            s.resolve_padding(Insets::uniform(2.0), &spacing),
            Insets::uniform(2.0)
        );
        assert_eq!(s.resolve_shadow(Shadow::NONE, &theme), Shadow::NONE);
    }
    let i = InkSurfaceStyle::from(InkFillStyle::new());
    assert_eq!(
        i.resolve_font_size(13.0, &openapp_style::TypeScale::baseline()),
        13.0
    );
    assert_eq!(
        i.resolve_padding(Insets::uniform(3.0), &spacing),
        Insets::uniform(3.0)
    );
    let h = HairlineStyle::from(RingStyle::new().thickness(2.0));
    assert_eq!(h.resolve_thickness(1.0), 2.0, "a set field carries over");
    assert_eq!(
        h.resolve_inset(8.0),
        8.0,
        "a ring has no inset: the default stands"
    );
}

/// A part's corner radius is a logical-pixel length or a step of the theme's
/// radius ramp, like `Styled::corner_radius`: a pixel radius stays what it is,
/// a step follows the ramp it is resolved against, and a reactive source of
/// either re-resolves. Every part kind that carries a radius takes both.
#[test]
fn a_parts_corner_radius_follows_the_radius_ramp() {
    use openapp_style::{RadiusScale, RadiusStep};
    use openapp_widget::{InkFillStyle, InkStateStyle};

    let stock = RadiusScale::baseline();
    let rounder = RadiusScale::baseline().with_lg(20.0);

    let px = SurfaceStyle::new().corner_radius(5.0);
    assert_eq!(px.resolve_corner_radius(1.0, &stock), 5.0);
    assert_eq!(px.resolve_corner_radius(1.0, &rounder), 5.0);

    let step = SurfaceStyle::new().corner_radius(RadiusStep::Lg);
    assert_eq!(step.resolve_corner_radius(1.0, &stock), stock.lg);
    assert_eq!(step.resolve_corner_radius(1.0, &rounder), 20.0);

    let live = Signal::new(RadiusStep::Sm);
    let reactive = InkSurfaceStyle::new().corner_radius(live.clone());
    assert_eq!(reactive.resolve_corner_radius(1.0, &stock), stock.sm);
    live.set(RadiusStep::Xl);
    assert_eq!(reactive.resolve_corner_radius(1.0, &stock), stock.xl);

    // The narrow kinds carry the step into the kind their widget resolves.
    let fill = SurfaceStyle::from(FillStyle::new().corner_radius(RadiusStep::Md));
    assert_eq!(fill.resolve_corner_radius(1.0, &rounder), rounder.md);
    let _ = InkFillStyle::new().corner_radius(RadiusStep::Md);
    let state: openapp_style::StyleProps =
        InkStateStyle::new().corner_radius(RadiusStep::Lg).into();
    assert_eq!(
        state
            .corner_radius
            .map(|radius| radius.get().resolve(&rounder)),
        Some(20.0)
    );
}
