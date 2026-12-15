//! **P3.5.2 mechanism witness — Per-variant cross-theme distinctness pin.**
//!
//! For each of the four variants, the light and dark palettes MUST be
//! distinguishable (with the documented Toolbar exception — Toolbar's
//! base alpha is 0 in both themes; the cross-theme distinction lives
//! in the hover overlay color). Load-bearing per AP#18. (That Destructive
//! follows a BRANDED `error` is witnessed through the runtime by
//! `behav_p57_custom_error_recolors_destructive_button_red`.)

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

fn variant_base_color(variant: ButtonVariant, theme: &Theme) -> Color {
    let root = ComputedStyle::from_theme(theme);
    let btn = Button::new("X").variant(variant);
    let cs = btn.computed_style_for_test(&root, 0, false);
    solid_color(&cs.fill(theme))
}

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=mechanism-witness; mechanism=primary-light-vs-dark-base-distinct-007AFF-vs-0A84FF
#[test]
fn seam_d7_l2_primary_light_differs_from_primary_dark() {
    let light = variant_base_color(ButtonVariant::Primary, &Theme::light());
    let dark = variant_base_color(ButtonVariant::Primary, &Theme::dark());
    assert_ne!(
        light, dark,
        "Primary × light/dark must differ — pre-fix would have rendered the same `#007AFF` regardless"
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=mechanism-witness; mechanism=secondary-light-vs-dark-base-distinct-EFEFF0-vs-3A3A3C
#[test]
fn seam_d7_l2_secondary_light_differs_from_secondary_dark() {
    let light = variant_base_color(ButtonVariant::Secondary, &Theme::light());
    let dark = variant_base_color(ButtonVariant::Secondary, &Theme::dark());
    assert_ne!(light, dark, "Secondary × light/dark must differ");
}

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=mechanism-witness; mechanism=destructive-light-and-dark-base-are-the-one-stock-red-EB0014
/// owner-look (2026-09-19): the Destructive base is the ONE stock red in both
/// appearances — equal by design, and equal to each theme's `error` role.
#[test]
fn seam_d7_l2_destructive_light_and_dark_are_the_one_stock_red() {
    let light = variant_base_color(ButtonVariant::Destructive, &Theme::light());
    let dark = variant_base_color(ButtonVariant::Destructive, &Theme::dark());
    assert_eq!(
        light, dark,
        "Destructive × light and × dark are the one stock red (`#EB0014`)"
    );
    assert_eq!(light, Theme::light().error);
}

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=mechanism-witness; mechanism=toolbar-light-vs-dark-hover-overlay-distinct
#[test]
fn seam_d7_l2_toolbar_light_hover_differs_from_toolbar_dark_hover() {
    // Toolbar bases share alpha=0 in both themes (intentional per
    // ButtonTheme::toolbar_{light,dark}); the cross-theme distinction
    // lives in the hover overlay (black wash vs white wash).
    let light_root = ComputedStyle::from_theme(&Theme::light());
    let dark_root = ComputedStyle::from_theme(&Theme::dark());
    let btn = Button::new("⌘I").variant(ButtonVariant::Toolbar);

    let cs_light_hover = btn.computed_style_for_test(&light_root, pseudo::HOVER, false);
    let cs_dark_hover = btn.computed_style_for_test(&dark_root, pseudo::HOVER, false);
    // Card `w3-13`: the distinction lives in the state LAYER now, and it is not
    // a baked per-mode constant any more — the layer is the PAGE INK at the
    // token's alpha, so light and dark diverge because `on_background` does,
    // with no mode branch anywhere.
    let lc = cs_light_hover.wash_ink(&Theme::light());
    let dc = cs_dark_hover.wash_ink(&Theme::dark());
    assert_ne!(
        lc, dc,
        "Toolbar × light hover (`{:?}`) must differ from Toolbar × dark hover (`{:?}`)",
        lc, dc
    );
    // Light hover is black-tinted; dark hover is white-tinted.
    assert_eq!(
        lc.r(),
        0,
        "on light the page ink is black, so the layer is black"
    );
    assert_eq!(
        dc.r(),
        0xFF,
        "on dark it is white — the same expression, no mode logic"
    );
}
