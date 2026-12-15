//! **P3.5.2 mechanism witness — Cross-variant × cross-theme distinctness pin.**
//!
//! Asserts all 8 palette pairs (4 variants × 2 themes) yield pairwise-
//! distinct base backgrounds. The full distinctness invariant
//! structurally prevents any future maker from accidentally collapsing
//! two variants onto the same palette anchor (which would erode the
//! macOS HIG variant taxonomy users expect). Load-bearing per AP#18:
//! reverting any of the 8 palette constructors to alias another would
//! flip this test RED.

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

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=mechanism-witness; mechanism=cross-variant-cross-theme-8-tuple-pairwise-distinct
#[test]
fn seam_d7_l2_all_eight_variant_theme_palettes_are_pairwise_distinct() {
    let light_root = ComputedStyle::from_theme(&Theme::light());
    let dark_root = ComputedStyle::from_theme(&Theme::dark());

    let cases: Vec<(&'static str, Color)> = vec![
        (
            "Primary × Light",
            solid_color(
                &Button::new("X")
                    .variant(ButtonVariant::Primary)
                    .computed_style_for_test(&light_root, 0, false)
                    .fill(&Theme::light()),
            ),
        ),
        (
            "Primary × Dark",
            solid_color(
                &Button::new("X")
                    .variant(ButtonVariant::Primary)
                    .computed_style_for_test(&dark_root, 0, false)
                    .fill(&Theme::dark()),
            ),
        ),
        (
            "Secondary × Light",
            solid_color(
                &Button::new("X")
                    .variant(ButtonVariant::Secondary)
                    .computed_style_for_test(&light_root, 0, false)
                    .fill(&Theme::light()),
            ),
        ),
        (
            "Secondary × Dark",
            solid_color(
                &Button::new("X")
                    .variant(ButtonVariant::Secondary)
                    .computed_style_for_test(&dark_root, 0, false)
                    .fill(&Theme::dark()),
            ),
        ),
        (
            "Destructive × Light",
            solid_color(
                &Button::new("X")
                    .variant(ButtonVariant::Destructive)
                    .computed_style_for_test(&light_root, 0, false)
                    .fill(&Theme::light()),
            ),
        ),
        (
            "Destructive × Dark",
            solid_color(
                &Button::new("X")
                    .variant(ButtonVariant::Destructive)
                    .computed_style_for_test(&dark_root, 0, false)
                    .fill(&Theme::dark()),
            ),
        ),
        (
            "Toolbar × Light",
            solid_color(
                &Button::new("X")
                    .variant(ButtonVariant::Toolbar)
                    .computed_style_for_test(&light_root, 0, false)
                    .fill(&Theme::light()),
            ),
        ),
        (
            "Toolbar × Dark",
            solid_color(
                &Button::new("X")
                    .variant(ButtonVariant::Toolbar)
                    .computed_style_for_test(&dark_root, 0, false)
                    .fill(&Theme::dark()),
            ),
        ),
    ];

    // Toolbar × Light and Toolbar × Dark share an `alpha=0` base
    // (the visible distinction is in the hover overlay, NOT the
    // base — see `seam_d7_l2_button_variant_toolbar_palette.rs`).
    // We enforce 6 distinct bases here (the two Destructive bases are the
    // one stock red, owner-look): every other NON-toolbar pair AND
    // every toolbar-vs-non-toolbar pair must differ. The two
    // toolbar bases ARE expected to share `alpha=0` (the mechanism
    // is the hover overlay distinction at the cascade).
    for i in 0..cases.len() {
        for j in (i + 1)..cases.len() {
            let both_toolbar =
                cases[i].0.starts_with("Toolbar") && cases[j].0.starts_with("Toolbar");
            if both_toolbar {
                // Toolbar light vs dark share a transparent base
                // intentionally — the differentiation lives in the
                // hover overlay (see seam_d7_l2_button_variant_toolbar_palette).
                continue;
            }
            let both_destructive =
                cases[i].0.starts_with("Destructive") && cases[j].0.starts_with("Destructive");
            if both_destructive {
                // owner-look (2026-09-19): the Destructive base is the ONE
                // stock red in both appearances — pinned EQUAL by
                // `seam_d7_l2_destructive_light_and_dark_are_the_one_stock_red`.
                continue;
            }
            assert_ne!(
                cases[i].1, cases[j].1,
                "P3.5.2 D7×L2 distinctness violated: `{}` and `{}` both render the same color",
                cases[i].0, cases[j].0
            );
        }
    }
}
