//! **P3.5.2 mechanism witness — Secondary-variant palette pin.**
//!
//! Asserts that `Button::variant(ButtonVariant::Secondary)`
//! resolves the base background to subtle light-grey `#EFEFF0` (light
//! theme) + dark-grey `#3A3A3C` (dark theme) per
//! `ButtonTheme::secondary_light` + `ButtonTheme::secondary_dark`.
//! Load-bearing per AP#18.

#![forbid(unsafe_code)]

use openapp_paint::{Color, Paint};
use openapp_style::{ComputedStyle, Theme};
use openapp_widgets::{Button, ButtonVariant};

fn solid_color(paint: &Paint) -> Color {
    match paint {
        Paint::Solid(c) => *c,
        other => panic!("expected Paint::Solid, got {:?}", other),
    }
}

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=mechanism-witness; mechanism=secondary-variant-light-renders-EFEFF0
#[test]
fn seam_d7_l2_secondary_variant_light_renders_subtle_grey() {
    let root = ComputedStyle::from_theme(&Theme::light());
    let btn = Button::new("Cancel").variant(ButtonVariant::Secondary);
    let cs = btn.computed_style_for_test(&root, 0, false);
    assert_eq!(
        solid_color(&cs.fill(&Theme::light())),
        Color::rgb(0xEF, 0xEF, 0xF0),
        "Secondary × light must render `#EFEFF0`"
    );
    assert_eq!(
        cs.ink(&Theme::light()),
        Color::rgb(0x00, 0x00, 0x00),
        "Secondary × light text must be black per ButtonTheme::secondary_light"
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=mechanism-witness; mechanism=secondary-variant-dark-renders-3A3A3C
#[test]
fn seam_d7_l2_secondary_variant_dark_renders_dark_grey() {
    let root = ComputedStyle::from_theme(&Theme::dark());
    let btn = Button::new("Cancel").variant(ButtonVariant::Secondary);
    let cs = btn.computed_style_for_test(&root, 0, false);
    assert_eq!(
        solid_color(&cs.fill(&Theme::dark())),
        Color::rgb(0x3A, 0x3A, 0x3C),
        "Secondary × dark must render `#3A3A3C`"
    );
    assert_eq!(
        cs.ink(&Theme::dark()),
        Color::rgb(0xFF, 0xFF, 0xFF),
        "Secondary × dark text must be white per ButtonTheme::secondary_dark"
    );
}
