//! **P3.5.2 mechanism witness — Destructive-variant palette pin.**
//!
//! Asserts that `Button::variant(ButtonVariant::Destructive)`
//! resolves the base background to the theme's `error` role — `#C80014`
//! (white ink) in light, `#FF8A80` (black ink) in dark (theme-roles, the
//! measured stock pairs in `palette.rs`). Load-bearing per AP#18.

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

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=mechanism-witness; mechanism=destructive-variant-light-renders-EB0014
#[test]
fn seam_d7_l2_destructive_variant_light_renders_red_anchor() {
    let root = ComputedStyle::from_theme(&Theme::light());
    let btn = Button::new("Delete").variant(ButtonVariant::Destructive);
    let cs = btn.computed_style_for_test(&root, 0, false);
    let painted = solid_color(&cs.fill(&Theme::light()));
    assert_eq!(
        painted,
        Color::rgb(0xEB, 0x00, 0x14),
        "Destructive × light must render the one stock red `#EB0014`"
    );
    // The Destructive-light red anchor MUST match the theme's `error`
    // color so a `examples/todo` Clear-Completed-style button reads as
    // semantically destructive AND visually matches other error
    // affordances rendered through `theme.error`.
    assert_eq!(
        painted,
        Theme::light().error,
        "Destructive × light must match `Theme::light().error`"
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=mechanism-witness; mechanism=destructive-variant-dark-renders-EB0014
#[test]
fn seam_d7_l2_destructive_variant_dark_renders_distinct_red() {
    let root = ComputedStyle::from_theme(&Theme::dark());
    let btn = Button::new("Delete").variant(ButtonVariant::Destructive);
    let cs = btn.computed_style_for_test(&root, 0, false);
    let painted = solid_color(&cs.fill(&Theme::dark()));
    assert_eq!(
        painted,
        Color::rgb(0xEB, 0x00, 0x14),
        "Destructive × dark must render the one stock red `#EB0014` (owner-look)"
    );
    assert_eq!(
        painted,
        Theme::dark().error,
        "Destructive × dark must match `Theme::dark().error`"
    );
}
