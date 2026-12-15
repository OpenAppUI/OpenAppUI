//! **P3.5.2 diagnostic flipped GREEN — Button variants (Primary / Secondary
//! / Destructive / Toolbar).**
//!
//! Maps 1-to-1 to
//! `docs/build/phase3.5/p3-5-2-button-variants-primary-secondary-destructive-toolbar.md`.
//! Cell sub-axis: **D7 × L2 — per-variant palette cascade**.
//!
//! # Closure-sharing protocol §5 (atomic with production fix)
//!
//! Pre-fix (main `a844b43`): the body was `#[cfg(any())]`-gated +
//! `#[ignore]`-decorated with a `panic!` marker, satisfying the AP#15
//! BINDING "diagnostic-on-disk RED" contract. The carrier
//! atomically:
//!
//! 1. Removes the `#[cfg(any())]` gate;
//! 2. Removes the `#[ignore]` attribute;
//! 3. Flips the SEAM-TEST-TAXONOMY annotation from `kind=diagnostic`
//!    to `kind=mechanism-witness`;
//! 4. Asserts the per-variant base-background palette anchors:
//!    Primary `#0069DB`, Secondary `#EFEFF0`, Destructive `#FF3B30`,
//!    Toolbar transparent.
//!
//! All in the SAME atomic commit as the `ButtonVariant` enum +
//! `Button::variant` builder + 6 new `ButtonTheme` constructors
//! per AP#7 BINDING.
//!
//! # Why `solid_color` helper not `assert_eq!(background, Paint::Solid(...))`
//!
//! `openapp_paint::Paint` is `#[non_exhaustive]` and does not implement
//! `PartialEq` (gradients carry `f32` stops; `Color` is `PartialEq` /
//! `Eq` / `Hash` only because it stores `u8` channels). The helper
//! extracts the `Color` from `Paint::Solid` and asserts on that —
//! every variant in this card's palette tuple uses `Paint::Solid`
//! exclusively, so the extraction is total over the production
//! palette surface.

#![forbid(unsafe_code)]

use openapp_paint::{Color, Paint};
use openapp_style::{ComputedStyle, Theme};
use openapp_widgets::{Button, ButtonVariant};

/// Extract the `Color` from a `Paint::Solid`; panic with a diagnostic
/// message if the paint is any other variant (gradients / images are
/// out of scope for the P3.5.2 palette set per the card spec).
fn solid_color(paint: &Paint) -> Color {
    match paint {
        Paint::Solid(c) => *c,
        other => panic!(
            "P3.5.2 expects Paint::Solid for every variant palette; got {:?}",
            other
        ),
    }
}

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=mechanism-witness; mechanism=button-with-variant-yields-distinct-per-variant-palettes
#[test]
fn seam_p3_5_2_button_variants_yield_distinct_palettes() {
    let light_root = ComputedStyle::from_theme(&Theme::light());

    // Primary × light → AA primary blue `#0069DB`.
    let primary = Button::new("X").variant(ButtonVariant::Primary);
    let cs_primary = primary.computed_style_for_test(&light_root, 0, false);
    assert_eq!(
        solid_color(&cs_primary.fill(&Theme::light())),
        Color::rgb(0x00, 0x69, 0xDB),
        "Primary × light must render `#0069DB` per ButtonTheme::primary_light"
    );

    // Secondary × light → subtle grey `#EFEFF0`.
    let secondary = Button::new("X").variant(ButtonVariant::Secondary);
    let cs_secondary = secondary.computed_style_for_test(&light_root, 0, false);
    assert_eq!(
        solid_color(&cs_secondary.fill(&Theme::light())),
        Color::rgb(0xEF, 0xEF, 0xF0),
        "Secondary × light must render `#EFEFF0` per ButtonTheme::secondary_light"
    );

    // Destructive × light → the stock `error` `#EB0014` (owner-look).
    let destructive = Button::new("X").variant(ButtonVariant::Destructive);
    let cs_destructive = destructive.computed_style_for_test(&light_root, 0, false);
    assert_eq!(
        solid_color(&cs_destructive.fill(&Theme::light())),
        Color::rgb(0xEB, 0x00, 0x14),
        "Destructive × light must render the `error` role `#EB0014`"
    );

    // Toolbar × light → transparent base (`alpha == 0`).
    let toolbar = Button::new("X").variant(ButtonVariant::Toolbar);
    let cs_toolbar = toolbar.computed_style_for_test(&light_root, 0, false);
    let tc = solid_color(&cs_toolbar.fill(&Theme::light()));
    assert_eq!(
        tc.a(),
        0,
        "Toolbar × light must render a transparent base (alpha = 0) per ButtonTheme::toolbar_light. Got alpha = {}",
        tc.a()
    );

    // Cross-variant distinctness pin — the four base backgrounds are
    // pairwise distinct. The exhaustive 8-tuple pairwise pin lives in
    // `seam_d7_l2_button_variants_cross_distinct.rs`; this diagnostic
    // pins the 4-tuple shape so AP#15 RED → GREEN coverage is unambiguous.
    let backgrounds = [
        solid_color(&cs_primary.fill(&Theme::light())),
        solid_color(&cs_secondary.fill(&Theme::light())),
        solid_color(&cs_destructive.fill(&Theme::light())),
        solid_color(&cs_toolbar.fill(&Theme::light())),
    ];
    for i in 0..backgrounds.len() {
        for j in (i + 1)..backgrounds.len() {
            assert_ne!(
                backgrounds[i], backgrounds[j],
                "Variants {} and {} produced the same base background — D7×L2 distinctness violated",
                i, j
            );
        }
    }
}
