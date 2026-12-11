//! **P3.5.1 mechanism-witness — Button intrinsic-width matches font-metrics measure.**
//!
//! Maps 1-to-1 to `docs/build/phase3.5/p3-5-1-button-paint-fits-label.md`
//! Sub-deliverable 5. Cell sub-axis: **D3 × L5 — paint-fits-label**.
//!
//! Load-bearing audit hook: a revert of the production fix (the
//! `Renderable::layout` rewrite at `crates/openapp-widgets/src/button.rs:328-...`)
//! flips this test RED IMMEDIATELY — `cargo test` recognizes the
//! regression in < 1 minute.

#![forbid(unsafe_code)]

use openapp_geo::{BoxConstraints, Size};
use openapp_paint::{Color, Paragraph};
use openapp_text::LaidOutParagraph;
use openapp_widgets::Button;

#[allow(unused_imports)]
use crate::common;
use common::solved_size;

/// 1px tolerance — see sibling `seam_p3_5_1_button_paint_fits_label.rs`
/// rustdoc for the Skia metric-stability framing.
const WIDTH_EPS: f32 = 1.0;
const BUTTON_H_PADDING: f32 = 24.0;
const BODY_FONT_SIZE: f32 = 14.0;

// SEAM-TEST-TAXONOMY: cell=D3×L5; kind=mechanism-witness; mechanism=button-layout-intrinsic-width-equals-laidout-paragraph-intrinsic-size-plus-padding
#[test]
fn seam_p3_5_1_button_intrinsic_width_matches_font_metrics_measure() {
    openapp_text::test_font::install_test_font(); // dev-05b: bundled faces, host-independent
                                                  // Same canonical defect-surface label as the diagnostic test.
    let unbounded = BoxConstraints {
        min: Size::default(),
        max: Size {
            width: f32::INFINITY,
            height: f32::INFINITY,
        },
    };

    let btn = || Button::new(String::from("Add Item"));
    let resolved = solved_size(unbounded, btn);

    let probe = LaidOutParagraph::from_simple_string(
        "Add Item",
        BODY_FONT_SIZE,
        Color::rgb(0xFF, 0xFF, 0xFF),
        openapp_geo::LayoutDirection::Ltr,
    );
    let probe_width = probe.intrinsic_size().width;
    let expected = probe_width + BUTTON_H_PADDING;

    // The font-metrics-measured intrinsic for an 8-char latin label at
    // 14pt system-ui is approximately 47-55 px on darwin. The crude
    // pre-fix estimate (`8 * 14 * 0.6 = 67.2`) sits ~12 px ABOVE that
    // range — well outside the 1px tolerance window. So this assertion
    // is the load-bearing pin: it FAILS the moment anyone reverts to
    // the character-count estimate.
    assert!(
        (resolved.width - expected).abs() <= WIDTH_EPS,
        "Button(\"Add Item\").layout(unbounded).width = {} but \
         LaidOutParagraph intrinsic + padding = {} (probe.width = {}, \
         padding = {}, delta = {}, tolerance = {}). Production-fix \
         mechanism: `Renderable::layout` reads intrinsic width via \
         `LaidOutParagraph::from_simple_string(..., openapp_geo::LayoutDirection::Ltr).intrinsic_size()` \
         rather than the Phase-1 `chars().count() * font_size * 0.6` \
         estimate.",
        resolved.width,
        expected,
        probe_width,
        BUTTON_H_PADDING,
        (resolved.width - expected).abs(),
        WIDTH_EPS,
    );

    // Sanity: the crude estimate would have been `8 * 14 * 0.6 = 67.2`
    // (+24 padding = 91.2). The font-metrics measure must NOT match it
    // — otherwise the test admits the pre-fix shape.
    let crude_pre_fix = (8.0_f32 * BODY_FONT_SIZE * 0.6) + BUTTON_H_PADDING;
    assert!(
        (resolved.width - crude_pre_fix).abs() > 5.0,
        "Button(\"Add Item\") width ({}) is within 5px of the pre-fix \
         crude estimate ({}). Either the production fix did not land OR \
         the font-metrics measure has drifted to coincide with the crude \
         shape (extremely unlikely — investigate text-shaping engine \
         changes).",
        resolved.width,
        crude_pre_fix,
    );
}
