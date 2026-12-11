//! **P3.5.1 mechanism-witness — Button intrinsic widths scale monotonically with label length.**
//!
//! Maps 1-to-1 to `docs/build/phase3.5/p3-5-1-button-paint-fits-label.md`
//! Sub-deliverable 6. Cell sub-axis: **D3 × L5 — paint-fits-label**.
//!
//! Constructs 5 buttons at varying label widths and asserts:
//!   (a) per-label intrinsic width matches the font-metrics measure (2px tol);
//!   (b) the sequence is monotonically non-decreasing in label length.
//!
//! The monotonic-non-decreasing assertion is structurally invariant under
//! any reasonable text-shaping engine, so this is BOTH a regression-catch
//! AND a forward-protection against a future maker swapping the shaping
//! engine to one with weird narrow-char behavior.

#![forbid(unsafe_code)]

use openapp_geo::{BoxConstraints, Size};
use openapp_paint::{Color, Paragraph};
use openapp_text::LaidOutParagraph;
use openapp_widgets::Button;

#[allow(unused_imports)]
use crate::common;
use common::solved_size;

/// 2px tolerance per spec Sub-deliverable 6 — wider than the
/// single-label pin's 1px because we cross-check against 5 labels with
/// different glyph metrics; round-tripping through Skia's intrinsic
/// width getter for varying scripts admits a slightly wider band.
const WIDTH_EPS: f32 = 2.0;
const BUTTON_H_PADDING: f32 = 24.0;
const BODY_FONT_SIZE: f32 = 14.0;

// SEAM-TEST-TAXONOMY: cell=D3×L5; kind=mechanism-witness; mechanism=button-layout-intrinsic-width-monotonic-non-decreasing-across-label-lengths
#[test]
fn seam_p3_5_1_button_cross_label_length_monotonic_non_decreasing() {
    // 5 labels at progressively wider glyph footprints. The label set
    // mirrors the spec's Sub-deliverable 6 enumeration: 1-char ("A"),
    // 2-char ("OK"), 4-char ("Save"), 8-char ("Add Item"), 15-char
    // ("Clear Completed" — the canonical defect-surface long label).
    let labels: &[&str] = &["A", "OK", "Save", "Add Item", "Clear Completed"];

    let unbounded = BoxConstraints {
        min: Size::default(),
        max: Size {
            width: f32::INFINITY,
            height: f32::INFINITY,
        },
    };

    let mut widths: Vec<f32> = Vec::with_capacity(labels.len());

    for label in labels {
        let btn = || Button::new(String::from(*label));
        let resolved = solved_size(unbounded, btn);

        // Independent font-metrics probe — the production fix must
        // produce the same width within tolerance.
        let probe = LaidOutParagraph::from_simple_string(
            label,
            BODY_FONT_SIZE,
            Color::rgb(0xFF, 0xFF, 0xFF),
            openapp_geo::LayoutDirection::Ltr,
        );
        let expected = probe.intrinsic_size().width + BUTTON_H_PADDING;

        assert!(
            (resolved.width - expected).abs() <= WIDTH_EPS,
            "Button({:?}).layout(unbounded).width = {} but \
             LaidOutParagraph intrinsic + padding = {} (delta = {}, \
             tolerance = {}). Production-fix must route layout-width \
             through `LaidOutParagraph::intrinsic_size().width`.",
            label,
            resolved.width,
            expected,
            (resolved.width - expected).abs(),
            WIDTH_EPS,
        );

        widths.push(resolved.width);
    }

    // Monotonic-non-decreasing pin. Each successive longer label MUST
    // produce a width that is >= the prior. (Strictly: equal is
    // permitted for adjacent labels with the same shaped footprint —
    // e.g. "Ll" vs "ll" — but the chosen set is monotonically wider so
    // the actual values must INCREASE strictly. We allow equality at
    // the tolerance level to avoid Skia rounding flake.)
    for win in widths.windows(2) {
        let prev = win[0];
        let next = win[1];
        assert!(
            next >= prev - WIDTH_EPS,
            "Cross-label monotonic-non-decreasing pin violated: \
             label sequence produced widths {:?} but pair ({prev}, {next}) \
             decreases by more than tolerance ({WIDTH_EPS}). The text-\
             shaping engine is producing weird wrap-on-narrow-char \
             behavior, OR the layout body is no longer routing through \
             the font-metrics measure.",
            widths,
        );
    }

    // Strict ordering: "Clear Completed" MUST be wider than "A" by a
    // wide margin (the defect-surface motivation — a 15-char vs 1-char
    // label difference is the entire reason this card exists).
    let a_width = widths[0];
    let cc_width = widths[widths.len() - 1];
    assert!(
        cc_width > a_width + 20.0,
        "\"Clear Completed\" width ({cc_width}) must exceed \"A\" width \
         ({a_width}) by at least 20 px — the multi-char label needs \
         visibly more paint footprint than the single-char one.",
    );
}
