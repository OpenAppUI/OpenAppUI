//! **Phase 4.13 invariant T-INV-WRAP-ANTITONE** — both `line_count()`
//! and `intrinsic_size().height` are NON-INCREASING (antitone) as the
//! wrap width GROWS, over RANDOM multi-word content. Reflow can only
//! REMOVE line breaks as more horizontal room is given; it can never add
//! a line by widening the budget.
//!
//! SEAM (the openapp-text shaping ORACLE):
//!   `TextLayoutEngine::layout(text, &style, width)` then
//!   `LaidOutParagraph::line_count()` (`paragraph.rs:543`) +
//!   `LaidOutParagraph::intrinsic_size().height` (`paragraph.rs:657`,
//!   the `Paragraph` trait method).
//!
//! COMPREHENSIVE COVERAGE: the content is RANDOM multi-word text (>= 3
//! words drawn from a Latin alphabet, lengths varying), and the width
//! sweep DELIBERATELY spans the wrapping regime — from a tight width
//! (well below the natural single-line advance, forcing several lines)
//! up to and beyond the full max-content width (one line), INCLUDING
//! `f32::INFINITY`. So the suite exercises real Text content that
//! genuinely wraps to multiple lines, not toy single-line fixtures.
//!
//! PROPERTY (band-aid-immune, non-vacuous):
//!   (1) ANTITONE — along a SORTED ascending width sweep, both
//!       `line_count` and `height` are non-increasing (with a host
//!       epsilon on height for sub-pixel line-metric jitter; line_count
//!       is an integer so it is exact).
//!   (2) NON-VACUITY — the tightest width in the sweep must produce a
//!       STRICTLY larger line_count than the widest (>= 2 vs the
//!       single-line >= 1), i.e. the generator genuinely forced a wrap.
//!       A property that only ever saw single-line text would be
//!       INCOMPLETE; this guard rejects that case rather than passing
//!       vacuously (it `prop_assume!`s a multi-line tight regime,
//!       re-drawing inputs that cannot wrap — e.g. a lone short word).
//!   (3) NO PANIC at width 0 / negative / INFINITY (the documented
//!       clamp contract).
//!
//! Pure engine seam. The Defect-A crush lives in the DOWNSTREAM Taffy
//! consumer (covered by the LAYOUT-side L-INV8 / L-INV10), NOT here, so
//! this engine antitone law is expected GREEN on both branches.

use openapp_paint::{Color, Paragraph};
use openapp_text::{TextLayoutEngine, TextStyle};
use proptest::prelude::*;

const CASES: u32 = 32;

/// Host epsilon for the height antitone direction (line-metric rounding).
const HEIGHT_EPS: f32 = 0.5;

/// A single visible word (>= 2 chars so it has real advance), Latin.
fn word() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop::sample::select("abcdefghijklmnopqrstuvwxyz".chars().collect::<Vec<_>>()),
        2..=10usize,
    )
    .prop_map(|cs| cs.into_iter().collect())
}

/// RANDOM multi-word phrase: 3..=8 words joined by single spaces.
/// Guarantees inter-word break opportunities so a tight width wraps.
fn multi_word_phrase() -> impl Strategy<Value = String> {
    proptest::collection::vec(word(), 3..=8usize).prop_map(|ws| ws.join(" "))
}

proptest! {
    #![proptest_config(ProptestConfig { cases: CASES, ..ProptestConfig::default() })]

    #[test]
    fn linecount_and_height_antitone_in_wrap_width(
        text in multi_word_phrase(),
        font_size in 12.0_f32..32.0,
    ) {
        let engine = TextLayoutEngine::new();
        let style = TextStyle::plain(font_size, Color::rgb(0, 0, 0));

        // Natural single-line advance (max-content) defines the top of
        // the sweep; the bottom is a tight fraction of it that must wrap.
        let max_content = engine.measure_intrinsic_max_width(&text, &style);

        // Font-availability guard: zero-advance host cannot wrap.
        prop_assume!(max_content > 1.0);

        // Build a SORTED ascending width sweep that spans the wrapping
        // regime: a tight width (~30% of natural width) up through the
        // full natural width and then INFINITY (no-wrap). Several mid
        // points exercise intermediate line counts.
        let mut widths: Vec<f32> = vec![
            (max_content * 0.30).max(1.0),
            (max_content * 0.50).max(1.0),
            (max_content * 0.75).max(1.0),
            max_content * 1.05,
            f32::INFINITY,
        ];
        // Ensure strictly ascending (finite portion) so antitone is a
        // real ordered claim, not comparing equal widths.
        widths.sort_by(|a, b| a.partial_cmp(b).unwrap());

        let measured: Vec<(f32, usize, f32)> = widths
            .iter()
            .map(|&w| {
                let p = engine.layout(&text, &style, w, openapp_geo::LayoutDirection::Ltr);
                (w, p.line_count(), p.intrinsic_size().height)
            })
            .collect();

        let tight_lines = measured.first().unwrap().1;
        let wide_lines = measured.last().unwrap().1;

        // NON-VACUITY: the tight width must genuinely force a wrap onto
        // strictly more lines than the wide (infinite) width. If the
        // randomly-drawn phrase is so short it fits on one line even at
        // 30% width, this case cannot test antitone meaningfully — assume
        // it away (proptest re-draws). This is what makes the suite
        // exercise REAL wrapping content, not single-line toys.
        prop_assume!(wide_lines >= 1 && tight_lines > wide_lines);

        // (1) line_count antitone (exact — integer) along ascending width.
        for pair in measured.windows(2) {
            prop_assert!(
                pair[1].1 <= pair[0].1,
                "line_count INCREASED as wrap width GREW (antitone violated): \
                 width {} -> {} gave lines {} -> {}; text={:?} size={}",
                pair[0].0, pair[1].0, pair[0].1, pair[1].1, text, font_size
            );
        }

        // (2) height antitone (epsilon for line-metric rounding).
        for pair in measured.windows(2) {
            prop_assert!(
                pair[1].2 <= pair[0].2 + HEIGHT_EPS,
                "height INCREASED as wrap width GREW (antitone violated): \
                 width {} -> {} gave height {} -> {}; text={:?} size={}",
                pair[0].0, pair[1].0, pair[0].2, pair[1].2, text, font_size
            );
        }
    }

    /// Width clamp contract: 0 / negative / INFINITY never panic and
    /// produce a finite, sane geometry.
    #[test]
    fn extreme_widths_do_not_panic(
        text in multi_word_phrase(),
        font_size in 12.0_f32..32.0,
    ) {
        let engine = TextLayoutEngine::new();
        let style = TextStyle::plain(font_size, Color::rgb(0, 0, 0));

        for &w in &[0.0_f32, -10.0, f32::INFINITY] {
            let p = engine.layout(&text, &style, w, openapp_geo::LayoutDirection::Ltr);
            let h = p.intrinsic_size().height;
            prop_assert!(
                h.is_finite() && h >= 0.0,
                "non-finite/negative height {} at width {} (text={:?})",
                h, w, text
            );
            // line_count is always >= 1 for non-empty visible content.
            prop_assert!(
                p.line_count() >= 1,
                "non-empty text reported {} lines at width {} (text={:?})",
                p.line_count(), w, text
            );
        }
    }
}
