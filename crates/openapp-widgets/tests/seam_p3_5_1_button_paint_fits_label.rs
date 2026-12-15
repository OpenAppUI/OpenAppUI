//! **P3.5.1 diagnostic — Button paint sizes to label content (GREEN state).**
//!
//! Maps 1-to-1 to `docs/build/phase3.5/p3-5-1-button-paint-fits-label.md`.
//! Cell sub-axis: **D3 × L5 — paint-fits-label**.
//!
//! # AP#15 BINDING — RED→GREEN transition
//!
//! Pre-P3.5.1 the test was `#[ignore]`'d on disk per the P3.5.0 RED-marker
//! pattern (P3.5.1 carrier removes the ignore atomically with the production
//! fix per closure-sharing protocol §5).
//!
//! Pre-fix mechanism: Button's `Renderable::layout` body in
//! `crates/openapp-widgets/src/button.rs:329-356` used a crude
//! `chars().count() * font_size * 0.6` estimate for label width.
//! Under a TIGHT parent constraint the constraint truncated the
//! intrinsic Size and the painted glyph paragraph extended past the
//! bounds — Skia silently clipped. The user-visible defect was
//! "Add Item" → "Adel" / "Clear Completed" → "lar Co" per
//! `examples/todo` screenshot review (audit F03).
//!
//! Post-fix mechanism: layout reads intrinsic width from
//! `LaidOutParagraph::from_simple_string` — the same primitive paint
//! already uses. Bounds honestly reflect what the rasterizer needs;
//! the parent flex/row reflows.

#![forbid(unsafe_code)]

use openapp_geo::{BoxConstraints, Size};
use openapp_paint::{Color, Paragraph};
use openapp_text::LaidOutParagraph;
use openapp_widgets::Button;

use common::solved_size;
#[allow(unused_imports)]
use openapp_widgets_testkit as common;

/// 1px tolerance — Skia's intrinsic-width measure is platform-dependent
/// (font-substitution + glyph metric rounding) but stable to <0.5px on
/// macOS system-ui. 1px swallows rounding noise across darwin minor
/// versions without admitting the 16+ px gap that the pre-fix crude
/// estimate produced.
const WIDTH_EPS: f32 = 1.0;
/// Padding the Button adds around its label (Insets { left: 12, right: 12 }).
const BUTTON_H_PADDING: f32 = 24.0;
/// Body font-size used by `ComputedStyle::root_default` (the test theme).
const BODY_FONT_SIZE: f32 = 14.0;

// SEAM-TEST-TAXONOMY: cell=D3×L5; kind=mechanism-witness; mechanism=button-layout-uses-font-metrics-measure-not-char-count-estimate
#[test]
fn seam_p3_5_1_button_label_renders_completely() {
    // Construct a Button with the canonical user-observable defect
    // surface ("Add Item" — 8 chars per `examples/todo` F03 audit).
    // Drive its layout body through an UNBOUNDED constraint so the
    // intrinsic width is reported faithfully.
    let unbounded = BoxConstraints {
        min: Size::default(),
        max: Size {
            width: f32::INFINITY,
            height: f32::INFINITY,
        },
    };

    let btn = || Button::new(String::from("Add Item"));
    let resolved = solved_size(unbounded, btn);

    // Independent font-metrics measure — mirrors the production-fix
    // mechanism (`LaidOutParagraph::from_simple_string` + intrinsic_size).
    // A revert of the production fix flips this assertion RED IMMEDIATELY:
    // the crude estimate yields `8 * 14 * 0.6 = 67.2`, the
    // font-metrics-measured width is ~51 px; the gap is ~16 px which
    // blows past the 1px tolerance.
    let probe = LaidOutParagraph::from_simple_string(
        "Add Item",
        BODY_FONT_SIZE,
        Color::rgb(0xFF, 0xFF, 0xFF),
        openapp_geo::LayoutDirection::Ltr,
    );
    let expected_width = probe.intrinsic_size().width + BUTTON_H_PADDING;

    assert!(
        (resolved.width - expected_width).abs() <= WIDTH_EPS,
        "Button(\"Add Item\").layout(unbounded).width = {} but the \
         font-metrics-measured intrinsic + padding = {} (delta = {}, \
         tolerance = {}). If the actual is far above the expected, the \
         crude character-count estimate is still in the layout body. \
         If the actual is far below, the intrinsic-width getter is \
         returning zero (the empty-paragraph path is being hit).",
        resolved.width,
        expected_width,
        (resolved.width - expected_width).abs(),
        WIDTH_EPS,
    );

    // Cross-check: the resolved height is at least the font's
    // line height (no zero-height collapse).
    assert!(
        resolved.height > BODY_FONT_SIZE,
        "Button height ({}) must exceed font_size ({})",
        resolved.height,
        BODY_FONT_SIZE,
    );
}
