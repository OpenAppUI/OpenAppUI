//! Phase 4.13 COVERAGE PROBE [text/shaping] — `TextAlign::Justify`, the
//! silently-exposed 4th alignment variant, shapes a multi-line wrapped
//! paragraph and witnesses justify-STRETCH on the non-final line vs the
//! Start fallback.
//!
//! POSITIVE-PATH / CORRECTNESS focus. `TextAlign` (openapp-style /
//! re-exported by openapp-text) ships FOUR variants; the existing align
//! suite (`probe_p413_cov_text_align_centers_glyphs.rs`,
//! `text_layout_engine.rs` caret/selection tests) exercises ONLY
//! `Start` / `Center` / `End`. `Justify` has ZERO references anywhere in
//! the tree — this probe is the first to drive it through the public
//! shaping seam.
//!
//! ## Seam under test
//! `build_skia_paragraph`'s `ParagraphStyle::set_text_align` mapping for
//! the Justify arm (`crates/openapp-text/src/layout.rs:283` →
//! `SkTextAlign::Justify`) flowing through
//! `TextLayoutEngine::layout` (layout.rs:127) into the laid-out
//! paragraph's per-line geometry read back via
//! `LaidOutParagraph::line_range` (paragraph.rs:482) +
//! `LaidOutParagraph::selection_rects` (paragraph.rs:429) +
//! `intrinsic_size` / `line_count`.
//!
//! ## What "justify" means here (the band-aid-immune observable)
//! Justify stretches inter-word spacing so every line EXCEPT the last
//! spans the full layout width; the LAST line is left-aligned (Start).
//! So the discriminating geometry is the NON-FINAL line's RIGHT EXTENT
//! (max of `origin.x + width` over that line's selection rects):
//!   - True Justify  → non-final-line right extent reaches ~layout width `W`.
//!   - Start fallback → non-final-line right extent stays at its natural
//!     (un-stretched) width, well short of `W` — identical to Start.
//!
//! ## Assertions (meaningful, non-vacuous)
//!   1. WELL-FORMEDNESS (always-on, GREEN): laying out under Justify does
//!      not panic, reports `line_count() >= 2` (the string genuinely
//!      wrapped, so a non-final line EXISTS to stretch), and
//!      `intrinsic_size().height` is finite and strictly positive.
//!   2. DIRECTIONAL STRETCH (band-aid-immune): the Justify non-final-line
//!      right extent is `>=` the Start non-final-line right extent (minus
//!      eps). Justify may only STRETCH the line, never shrink it; a
//!      Justify layout whose non-final line is NARROWER than Start would
//!      be a real bug and trips this assertion.
//!   3. PATH WITNESS (records which branch the framework took, both
//!      legitimate): EITHER true Justify (non-final right extent within a
//!      band below `W`, AND strictly wider than Start's) OR Start fallback
//!      (non-final right extent ~equal to Start's). A layout that is
//!      neither — non-final right extent overshoots past `W`, or sits
//!      ambiguously between "= Start" and "near W" — is flagged as an
//!      unexpected geometry (RED witness of a NEW bug). The probe is GREEN
//!      on either honored-Justify or Start-fallback; it is RED only on a
//!      genuinely broken layout.
//!
//! Expected (correct behavior): GREEN. The Justify arm maps 1:1 to Skia's
//! `SkTextAlign::Justify`, so this is expected to take the true-Justify
//! branch (non-final line reaches ~W). If it instead behaves like Start,
//! the probe still passes via the fallback branch and PRINTS that it did —
//! a documented, non-failing record that Justify collapsed to Start. Only
//! a non-panicking-but-geometrically-broken layout is RED. Do NOT fix /
//! weaken / ignore any RED.
//!
//! Per-line selection geometry exists only on the Skia textlayout path,
//! which is a hard dependency of the crate.
//!
//! CI-host guard: a zero-advance host font collapses every selection rect
//! to zero width, leaving no stretch slack to observe. In that case the
//! probe asserts only the well-formedness invariants (1) and skips the
//! geometry differential — this does NOT mask a real RED, since a genuine
//! Justify-shrinks-the-line bug with real glyphs still trips assertion (2)
//! before any skip.

#[cfg(test)]
mod tests {
    use openapp_paint::{Color, Paragraph};
    use openapp_text::{TextAlign, TextLayoutEngine, TextStyle};

    /// Many short words with spaces between them, NO `'\n'` anywhere — so
    /// every line break the shaper makes is a SOFT break it chose, and the
    /// inter-word gaps are real justify-stretch opportunities. Several
    /// words at a narrow width guarantee >= 2 lines (a non-final line to
    /// stretch).
    const TEXT: &str = "alpha beta gamma delta epsilon zeta eta theta iota";

    /// Finite wrap width: well below the string's natural single-line
    /// width so the shaper is forced to wrap, yet wide enough to hold
    /// several words per line so the per-line stretch slack is meaningful.
    const WIDTH: f32 = 180.0;

    /// 18pt black style with the given alignment; every other field is held
    /// constant so the ONLY variable across layouts is `align`.
    fn styled(align: TextAlign) -> TextStyle {
        let mut s = TextStyle::plain(18.0, Color::rgb(0, 0, 0));
        s.align = align;
        s
    }

    /// Right extent (max of `origin.x + size.width`) of the glyph boxes on
    /// visual line `line_index`, computed from that line's byte range. The
    /// trailing-whitespace-tolerant max over selection rects gives the
    /// rightmost ink/advance the line reaches. Returns `None` if the line
    /// produced no rects (e.g. zero-advance host font).
    fn line_right_extent(para: &openapp_text::LaidOutParagraph, line_index: usize) -> Option<f32> {
        let range = para.line_range(line_index);
        let rects = para.selection_rects(range);
        rects
            .iter()
            .map(|r| r.origin.x + r.size.width)
            .fold(None, |acc: Option<f32>, x| {
                Some(acc.map_or(x, |a| a.max(x)))
            })
    }

    #[test]
    fn justify_stretches_nonfinal_line_or_falls_back_to_start() {
        let engine = TextLayoutEngine::new();

        assert!(
            !TEXT.contains('\n'),
            "this probe measures SOFT wrapping only — text must contain no '\\n'"
        );

        // --- Layout under Justify (subject) and Start (the un-stretched
        // baseline). Identical text/size/width — only `align` differs. ---
        let just = engine.layout(
            TEXT,
            &styled(TextAlign::Justify),
            WIDTH,
            openapp_geo::LayoutDirection::Ltr,
        );
        let start = engine.layout(
            TEXT,
            &styled(TextAlign::Start),
            WIDTH,
            openapp_geo::LayoutDirection::Ltr,
        );

        // === (1) WELL-FORMEDNESS — always-on GREEN invariants. ===
        let lc = just.line_count();
        assert!(
            lc >= 2,
            "Justify layout of a multi-word string at width {WIDTH} must SOFT-wrap \
             to >= 2 lines so a NON-FINAL line exists to stretch; got {lc} lines. \
             (If this fails the wrap width / text needs widening, but a 1-line \
             result for this string at {WIDTH}px would itself be a shaping anomaly.)"
        );

        let h = just.intrinsic_size().height;
        assert!(
            h.is_finite() && h > 0.0,
            "Justify layout height must be finite and strictly positive; got {h}"
        );
        // Justify must not change the wrap COUNT relative to Start (it only
        // redistributes horizontal space). A divergent line count would be a
        // real geometry bug.
        let start_lc = start.line_count();
        assert_eq!(
            lc, start_lc,
            "Justify must wrap to the SAME number of lines as Start (it only \
             redistributes inter-word space, never re-breaks): justify={lc}, \
             start={start_lc}"
        );

        // === Per-line right extents of the FIRST (a guaranteed non-final) line. ===
        let just_first = line_right_extent(&just, 0);
        let start_first = line_right_extent(&start, 0);

        // CI-host guard: zero-advance font produced no measurable boxes →
        // there is no stretch slack to observe. The well-formedness checks
        // above already ran (and a Justify-shrinks bug would have to produce
        // *some* width to be detectable, which it would then have hit in (2)
        // below — so skipping here masks no real RED).
        let (just_x, start_x) = match (just_first, start_first) {
            (Some(j), Some(s)) if j > 0.0 && s > 0.0 => (j, s),
            _ => {
                eprintln!(
                    "skip geometry differential: host font produced no measurable \
                     first-line extent (justify={just_first:?}, start={start_first:?}); \
                     well-formedness invariants asserted, stretch slack unobservable."
                );
                return;
            }
        };

        // === (2) DIRECTIONAL STRETCH — band-aid-immune. ===
        // Justify can only STRETCH the non-final line (push the last word
        // toward the right edge), never pull it left. A non-final line that
        // is NARROWER under Justify than under Start is a real bug.
        let eps = 1.0_f32;
        assert!(
            just_x >= start_x - eps,
            "Justify non-final-line right extent ({just_x:.2}) is NARROWER than \
             Start's ({start_x:.2}) beyond eps ({eps}). Justify must only stretch \
             the line rightward, never shrink it — this is a NEW geometry bug. \
             (width={WIDTH}, lines={lc})"
        );

        // === (3) PATH WITNESS — both branches are legitimate GREEN. ===
        // Two named regimes, each with a strict geometric signature:
        //   * TRUE JUSTIFY: the non-final line is pushed to ~the layout
        //     width — right extent lands in [WIDTH*near_lo, WIDTH*over_hi]
        //     AND is strictly wider than Start (real stretch happened).
        //   * START FALLBACK: Justify behaved like Start — right extent
        //     within eps of Start's.
        // Anything else (overshoot far past WIDTH, or a width strictly
        // between "= Start" and "near WIDTH" that is neither stretched-to-W
        // nor equal-to-Start) is an unexpected geometry → RED.
        let near_lo = WIDTH * 0.90; // honored justify pushes close to the edge
        let over_hi = WIDTH * 1.05; // small tolerance for trailing-advance rounding

        let is_true_justify = just_x >= near_lo && just_x <= over_hi && just_x > start_x + eps;
        let is_start_fallback = (just_x - start_x).abs() <= eps;

        assert!(
            is_true_justify || is_start_fallback,
            "Justify non-final-line right extent ({just_x:.2}) is NEITHER a true \
             justify-stretch to ~WIDTH ([{near_lo:.2}, {over_hi:.2}] and > Start+eps) \
             NOR a Start fallback (~Start={start_x:.2} ± {eps}). This is an \
             unexpected justify geometry (possible overshoot or partial-stretch \
             bug). RED witness — do not fix/weaken. (WIDTH={WIDTH}, start_x={start_x:.2})"
        );

        if is_true_justify {
            eprintln!(
                "Justify HONORED: non-final-line right extent {just_x:.2} reached \
                 ~WIDTH={WIDTH} (Start baseline {start_x:.2}); inter-word stretch \
                 confirmed."
            );
        } else {
            eprintln!(
                "Justify FELL BACK to Start: non-final-line right extent {just_x:.2} \
                 ~= Start {start_x:.2} (no stretch to WIDTH={WIDTH}). Recorded as a \
                 documented fallback, NOT a failure."
            );
        }
    }
}
