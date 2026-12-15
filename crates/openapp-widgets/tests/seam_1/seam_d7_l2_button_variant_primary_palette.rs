//! **P3.5.2 mechanism witness — Primary-variant palette pin.**
//!
//! Asserts that `Button::variant(ButtonVariant::Primary)` resolves
//! the base background to AA primary blue `#0069DB` (light theme) +
//! `#0070E8` (dark theme) per `ButtonTheme::primary_light` +
//! `ButtonTheme::primary_dark`. Load-bearing per AP#18: reverting the
//! paint-body cross-product match (or removing the `primary_light` /
//! `primary_dark` constructors) flips this test RED.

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

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=mechanism-witness; mechanism=primary-variant-light-renders-007AFF-and-dark-renders-0A84FF
#[test]
fn seam_d7_l2_primary_variant_light_renders_apple_system_blue_light() {
    let root = ComputedStyle::from_theme(&Theme::light());
    let btn = Button::new("OK").variant(ButtonVariant::Primary);
    let cs = btn.computed_style_for_test(&root, 0, false);
    assert_eq!(
        solid_color(&cs.fill(&Theme::light())),
        Color::rgb(0x00, 0x69, 0xDB),
        "Primary × light must render `#0069DB`"
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=mechanism-witness; mechanism=primary-variant-dark-renders-0A84FF
#[test]
fn seam_d7_l2_primary_variant_dark_renders_apple_system_blue_dark() {
    let root = ComputedStyle::from_theme(&Theme::dark());
    let btn = Button::new("OK").variant(ButtonVariant::Primary);
    let cs = btn.computed_style_for_test(&root, 0, false);
    assert_eq!(
        solid_color(&cs.fill(&Theme::dark())),
        Color::rgb(0x00, 0x70, 0xE8),
        "Primary × dark must render `#0070E8`"
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=mechanism-witness; mechanism=primary-variant-default-equals-explicit-primary
#[test]
fn seam_d7_l2_primary_is_constructor_default() {
    // AC 9: `Button::new("X")` without `.variant(...)` preserves
    // pre-P3.5.2 visual treatment — defaults to Primary.
    let root = ComputedStyle::from_theme(&Theme::light());
    let default_btn = Button::new("OK");
    let explicit_primary = Button::new("OK").variant(ButtonVariant::Primary);
    let cs_default = default_btn.computed_style_for_test(&root, 0, false);
    let cs_explicit = explicit_primary.computed_style_for_test(&root, 0, false);
    assert_eq!(
        solid_color(&cs_default.fill(&Theme::light())),
        solid_color(&cs_explicit.fill(&Theme::light())),
        "Button::new(...) without .variant(...) must default to Primary"
    );
}
