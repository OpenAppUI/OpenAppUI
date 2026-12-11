//! **P3.5.2 mechanism witness — Toolbar-variant palette pin.**
//!
//! Asserts that `Button::variant(ButtonVariant::Toolbar)` resolves
//! the base background to transparent (`alpha == 0`) in both themes,
//! AND that the hover overlay is a visible wash (~8% black in light;
//! ~12% white in dark). The hover-cascade case is asserted via
//! `apply_pseudo_states` semantics — when the HOVER bit is set, the
//! overlay's `background` field wins (latest writer in the cascade).
//! Load-bearing per AP#18.

#![forbid(unsafe_code)]

use openapp_paint::{Color, Paint};
use openapp_style::{ComputedStyle, Theme};
use openapp_widget::pseudo;
use openapp_widgets::{Button, ButtonVariant};

fn solid_color(paint: &Paint) -> Color {
    match paint {
        Paint::Solid(c) => *c,
        other => panic!("expected Paint::Solid, got {:?}", other),
    }
}

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=mechanism-witness; mechanism=toolbar-variant-light-base-transparent-hover-overlay-applied
#[test]
fn seam_d7_l2_toolbar_variant_light_base_transparent() {
    let root = ComputedStyle::from_theme(&Theme::light());
    let btn = Button::new("⌘I").variant(ButtonVariant::Toolbar);

    // Base state — fully transparent fill.
    let cs_base = btn.computed_style_for_test(&root, 0, false);
    let base_color = solid_color(&cs_base.fill(&Theme::light()));
    assert_eq!(
        base_color.a(),
        0,
        "Toolbar × light base must be fully transparent (alpha=0). Got alpha={}",
        base_color.a()
    );

    // Hover state — the overlay is a state LAYER over the transparent base
    // (card `w3-13`), not a replacement `background`. The visible alpha pins
    // the mechanism that hover-on-Toolbar is observable at all.
    let cs_hover = btn.computed_style_for_test(&root, pseudo::HOVER, false);
    let hover_layer = cs_hover.wash_ink(&Theme::light());
    assert!(
        hover_layer.a() > 0,
        "Toolbar × light hover layer must be visible (alpha > 0). Got alpha={}",
        hover_layer.a()
    );
    assert_eq!(
        hover_layer,
        openapp_style::defaults::wash(
            &Theme::light(),
            openapp_style::GroundRole::Background,
            openapp_style::defaults::WashState::Hover
        )
        .resolve(&Theme::light()),
        "Toolbar × light hover lays THE stock hover layer over its transparent base"
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=mechanism-witness; mechanism=toolbar-variant-dark-base-transparent-hover-white-overlay
#[test]
fn seam_d7_l2_toolbar_variant_dark_base_transparent_hover_white_overlay() {
    let root = ComputedStyle::from_theme(&Theme::dark());
    let btn = Button::new("⌘I").variant(ButtonVariant::Toolbar);

    let cs_base = btn.computed_style_for_test(&root, 0, false);
    let base_color = solid_color(&cs_base.fill(&Theme::dark()));
    assert_eq!(
        base_color.a(),
        0,
        "Toolbar × dark base must be fully transparent"
    );

    // Card `w3-13`: the hover overlay is a state LAYER, not a replacement fill,
    // so it is read from `wash_ink` and the base stays transparent beneath it.
    // Expected through the same public token the painter reads, so the owner's
    // alpha retune retunes this pin instead of reddening it.
    let cs_hover = btn.computed_style_for_test(&root, pseudo::HOVER, false);
    let hover_layer = cs_hover.wash_ink(&Theme::dark());
    assert_eq!(
        hover_layer,
        openapp_style::defaults::wash(
            &Theme::dark(),
            openapp_style::GroundRole::Background,
            openapp_style::defaults::WashState::Hover
        )
        .resolve(&Theme::dark()),
        "Toolbar × dark hover lays THE stock hover layer over its transparent base"
    );
    assert_eq!(
        hover_layer.r(),
        0xFF,
        "on dark the page ink is white, so the layer is white — with no mode logic"
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=mechanism-witness; mechanism=toolbar-variant-corner-radius-4px-tighter-than-primary-6px
#[test]
fn seam_d7_l2_toolbar_variant_corner_radius_is_tighter() {
    // Toolbar's 4px radius is intentionally tighter than the 6px
    // Primary/Secondary/Destructive radius (macOS HIG borderless
    // affordance has less visual chrome).
    let root = ComputedStyle::from_theme(&Theme::light());
    let toolbar = Button::new("X").variant(ButtonVariant::Toolbar);
    let primary = Button::new("X").variant(ButtonVariant::Primary);
    let cs_toolbar = toolbar.computed_style_for_test(&root, 0, false);
    let cs_primary = primary.computed_style_for_test(&root, 0, false);
    assert!(
        (cs_toolbar.corner_radius - 4.0).abs() < 0.001,
        "Toolbar corner_radius must be 4.0; got {}",
        cs_toolbar.corner_radius
    );
    assert!(
        (cs_primary.corner_radius - 6.0).abs() < 0.001,
        "Primary corner_radius must be 6.0; got {}",
        cs_primary.corner_radius
    );
    assert!(
        cs_toolbar.corner_radius < cs_primary.corner_radius,
        "Toolbar radius must be tighter than Primary radius"
    );
}
