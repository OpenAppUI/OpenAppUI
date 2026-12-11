//! **P3.5.2 mechanism witness — P3.5.1 cross-pollination
//! (paint-fits-label × variant-specific corner_radius).**
//!
//! P3.5.1 closed the paint-fits-label sub-axis — the Button's
//! `Renderable::layout` body now measures the label via
//! `LaidOutParagraph::from_simple_string` and returns the intrinsic
//! size + padding. P3.5.2's variants each ship a `corner_radius`
//! (6.0 for Primary/Secondary/Destructive; 4.0 for Toolbar). The
//! ComputedStyle that emerges from the cascade carries the variant-
//! specific `corner_radius` regardless of label length — so the
//! per-variant palette pick AND the per-variant chrome (corner_radius)
//! are both honored at paint time for the same label. This pins the
//! orthogonal composition: paint-fits-label sizing × variant-specific
//! chrome.
//!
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

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=mechanism-witness; mechanism=variant-specific-corner-radius-survives-label-length-variation
#[test]
fn seam_d7_l2_variant_corner_radius_independent_of_label_length() {
    let root = ComputedStyle::from_theme(&Theme::light());

    let short_toolbar = Button::new("X").variant(ButtonVariant::Toolbar);
    let long_toolbar = Button::new("Find Next Occurrence").variant(ButtonVariant::Toolbar);
    let short_primary = Button::new("OK").variant(ButtonVariant::Primary);
    let long_primary = Button::new("Add Item Now").variant(ButtonVariant::Primary);

    let cs_short_toolbar = short_toolbar.computed_style_for_test(&root, 0, false);
    let cs_long_toolbar = long_toolbar.computed_style_for_test(&root, 0, false);
    let cs_short_primary = short_primary.computed_style_for_test(&root, 0, false);
    let cs_long_primary = long_primary.computed_style_for_test(&root, 0, false);

    // Variant-specific corner_radius — independent of label length.
    assert!(
        (cs_short_toolbar.corner_radius - 4.0).abs() < 0.001,
        "Short-label Toolbar must keep 4px corner_radius"
    );
    assert!(
        (cs_long_toolbar.corner_radius - 4.0).abs() < 0.001,
        "Long-label Toolbar must keep 4px corner_radius — label length must not perturb chrome"
    );
    assert!(
        (cs_short_primary.corner_radius - 6.0).abs() < 0.001,
        "Short-label Primary must keep 6px corner_radius"
    );
    assert!(
        (cs_long_primary.corner_radius - 6.0).abs() < 0.001,
        "Long-label Primary must keep 6px corner_radius"
    );

    // Variant-specific palette — also independent of label length.
    assert_eq!(
        solid_color(&cs_short_toolbar.fill(&Theme::light())).a(),
        0,
        "Short-label Toolbar base is transparent"
    );
    assert_eq!(
        solid_color(&cs_long_toolbar.fill(&Theme::light())).a(),
        0,
        "Long-label Toolbar base is transparent — label length must not perturb palette"
    );
    assert_eq!(
        solid_color(&cs_short_primary.fill(&Theme::light())),
        Color::rgb(0x00, 0x69, 0xDB),
        "Short-label Primary keeps `#0069DB`"
    );
    assert_eq!(
        solid_color(&cs_long_primary.fill(&Theme::light())),
        Color::rgb(0x00, 0x69, 0xDB),
        "Long-label Primary keeps `#0069DB` — paint-fits-label cascade does not flip variant palette"
    );
}
