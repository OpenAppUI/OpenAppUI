//! **Phase 4.13 invariant T-INV-ALIGN-ALG** — the ENGINE-side text
//! alignment ALGEBRA: for a single-line paragraph laid out at a finite
//! width `W` wider than its content `c`, the leading-edge x-offset of
//! the first glyph satisfies `0 <= offset <= W - c` and is MONOTONE
//! across `Start <= Center <= End`, with `Center` strictly between the
//! two when the slack `W - c` is non-trivial.
//!
//! SEAM (the openapp-text shaping ORACLE):
//!   `TextLayoutEngine::layout(text, &style, W)` then the line's leading
//!   edge read via `LaidOutParagraph::caret_rect(BytePos(0)).origin.x`
//!   (`paragraph.rs:357`), CROSS-CHECKED against
//!   `selection_rects(0..len).first().origin.x` (`paragraph.rs:451`).
//!   Content width `c = measure_intrinsic_max_width` (`layout.rs:254`).
//!
//! This pins the ENGINE alignment algebra (Skia honors `set_text_align`
//! at the paragraph-style level — see `build_skia_paragraph`,
//! layout.rs:352). The WIDGET-side `Text::paint` align drop is a
//! SEPARATE invariant (T-INV-ALIGN-PX). The engine align worked
//! pre-fix, so this is expected GREEN on BOTH branches; it is the
//! oracle the pixel invariant is diffed against. A RED here is an honest
//! witness of a NEW engine-align regression — do NOT weaken it.
//!
//! NON-VACUITY: the generator FORCES a WIDE box (`W >= c + 8`, ranging up
//! to 800px) so there is real slack to distribute. A tight box (W == c)
//! makes Start/Center/End all coincide and the monotone claim vacuous;
//! such draws are excluded by construction. Content is short (1..=12
//! visible glyphs, no leading/trailing whitespace) so `c` is a clean
//! single-line advance and the first-glyph read is unambiguous.

use openapp_paint::Color;
use openapp_text::{BytePos, TextAlign, TextLayoutEngine, TextStyle};
use proptest::prelude::*;

const CASES: u32 = 32;

/// Host epsilon for the offset bound + monotone comparisons (line-metric
/// + advance rounding between the `c` measure path and the laid-out line).
const EPS: f32 = 1.5;

/// A short single visible word, NO leading/trailing/interior whitespace
/// (1..=12 Latin glyphs) — keeps `c` a clean single-line advance and the
/// first-glyph leading edge well-defined.
fn short_word() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop::sample::select("abcdefghijklmnopqrstuvwxyz".chars().collect::<Vec<_>>()),
        1..=12usize,
    )
    .prop_map(|cs| cs.into_iter().collect())
}

/// Read the line's leading-edge x via caret_rect at byte 0, cross-checked
/// against the first selection rect's left edge. Returns the caret value
/// (the canonical first-glyph leading edge) and asserts the two agree.
fn leading_edge_x(p: &openapp_text::LaidOutParagraph, len: usize) -> f32 {
    let caret_x = p.caret_rect(BytePos(0)).origin.x;
    let sel = p.selection_rects(0..len);
    if let Some(first) = sel.first() {
        // The selection's left edge should match the caret leading edge
        // (both are the first glyph's leading x in line-local coords).
        assert!(
            (first.origin.x - caret_x).abs() <= EPS,
            "caret_rect(0).x ({}) disagrees with selection_rects(0..{}).first().x ({})",
            caret_x,
            len,
            first.origin.x
        );
    }
    caret_x
}

proptest! {
    #![proptest_config(ProptestConfig { cases: CASES, ..ProptestConfig::default() })]

    #[test]
    fn align_offset_in_slack_and_monotone(
        text in short_word(),
        font_size in 12.0_f32..40.0,
        // Slack added ABOVE content width, up to a wide box. >= 8px slack
        // guarantees a non-trivial distribution to observe.
        slack in 8.0_f32..760.0,
    ) {
        let engine = TextLayoutEngine::new();
        let style = TextStyle::plain(font_size, Color::rgb(0, 0, 0));
        let len = text.len();

        let c = engine.measure_intrinsic_max_width(&text, &style);
        // Skip degenerate zero-advance content (font-less host or a
        // string that shaped to nothing) — slack distribution is then
        // meaningless.
        prop_assume!(c > 0.5);

        let w = c + slack;

        let offset_for = |align: TextAlign| -> f32 {
            let mut s = style.clone();
            s.align = align;
            let p = engine.layout(&text, &s, w, openapp_geo::LayoutDirection::Ltr);
            leading_edge_x(&p, len)
        };

        let off_start = offset_for(TextAlign::Start);
        let off_center = offset_for(TextAlign::Center);
        let off_end = offset_for(TextAlign::End);

        // (1) Each offset lies within the available slack [0, W - c].
        for (label, off) in [("Start", off_start), ("Center", off_center), ("End", off_end)] {
            prop_assert!(
                off >= -EPS && off <= (w - c) + EPS,
                "{} align offset {} out of slack [0, {}] (W={}, c={}); text={:?}",
                label, off, w - c, w, c, text
            );
        }

        // (2) Monotone Start <= Center <= End.
        prop_assert!(
            off_start <= off_center + EPS,
            "Start offset ({}) not <= Center offset ({}); W={} c={} text={:?}",
            off_start, off_center, w, c, text
        );
        prop_assert!(
            off_center <= off_end + EPS,
            "Center offset ({}) not <= End offset ({}); W={} c={} text={:?}",
            off_center, off_end, w, c, text
        );

        // (3) Anti-vacuity: when the slack is non-trivial (>= 4px),
        // Center must be STRICTLY between Start and End — proving the
        // three aligns genuinely produce DISTINCT offsets, not a
        // collapsed Start-everywhere fallback. With wide slack:
        //   Start ~ 0, Center ~ slack/2, End ~ slack.
        let avail = w - c;
        if avail >= 4.0 {
            prop_assert!(
                off_center > off_start + EPS && off_center < off_end - EPS,
                "Center offset ({}) not strictly between Start ({}) and \
                 End ({}) with slack {}; aligns collapsed? W={} c={} text={:?}",
                off_center, off_start, off_end, avail, w, c, text
            );
            // End should consume ~all the slack (first glyph flush right).
            prop_assert!(
                (off_end - avail).abs() <= EPS.max(avail * 0.02),
                "End offset ({}) should ~= full slack ({}); W={} c={} text={:?}",
                off_end, avail, w, c, text
            );
            // Center should be ~ half the slack.
            prop_assert!(
                (off_center - avail / 2.0).abs() <= EPS.max(avail * 0.02),
                "Center offset ({}) should ~= half slack ({}); W={} c={} text={:?}",
                off_center, avail / 2.0, w, c, text
            );
        }
    }
}
