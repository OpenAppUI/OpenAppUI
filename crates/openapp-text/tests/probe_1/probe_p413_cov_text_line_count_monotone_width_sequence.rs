//! Phase 4.13 COVERAGE probe — TEXT / shaping: `line_count` is monotone
//! NON-DECREASING as the wrap width SHRINKS across a DESCENDING SEQUENCE
//! of widths (intended GREEN — Skia's shaper is the oracle).
//!
//! SEAM:
//!   - `TextLayoutEngine::layout(text, &style, width)`  (layout.rs:127)
//!     -> `Skia paragraph.layout(width)`               (layout.rs:131)
//!   - `LaidOutParagraph::line_count()`                 (paragraph.rs:521)
//!
//! WHAT THIS PROVES (meaningful correctness, band-aid-immune):
//!   Narrowing a layout constraint can only ever ADD soft line breaks —
//!   it can NEVER remove one. So for a fixed multi-word (space-separated)
//!   string laid out at a strictly DESCENDING vector of widths, the
//!   reported `line_count()` must be MONOTONE NON-DECREASING:
//!       lc(INF) <= lc(200) <= lc(120) <= lc(60) <= lc(30)
//!   and the narrowest width must yield STRICTLY MORE lines than the
//!   infinite-width control (otherwise the assertion is vacuous — the
//!   string never actually wrapped). This is a real reflow property: a
//!   regression that mis-orders the break logic (e.g. a width that
//!   *drops* a line as the budget shrinks, or a non-monotone cache) is
//!   caught precisely here.
//!
//! DEDUP — none of the existing suite walks a width SEQUENCE for
//! `line_count` monotonicity:
//!   * `text_layout_engine.rs::layout_engine_lays_out_multi_line_text_under_width_constraint`
//!     asserts only `wrapped(50) >= 2` and `single(INF) == 1` — TWO
//!     isolated points, no pairwise ordering across a descending vector.
//!   * `probe_p413_text_shaping_oracle.rs` asserts HEIGHT-monotone at
//!     INF vs a single narrow width (60), plus `line_count(60) >= 2` as
//!     a non-vacuity guard — it never compares `line_count` pairwise
//!     across MULTIPLE narrowing widths.
//!   * `probe_p413_cov_text_hard_newline_line_count.rs` covers HARD
//!     `\n` breaks at INFINITY width (no soft wrap at all).
//!   * `probe_p413_cov_text_unbreakable_word_narrow_no_wrap.rs` uses a
//!     SPACELESS word and asserts it STAYS one line / overflows; it is
//!     about the no-inter-word-break case, the opposite of this multi-
//!     word reflow sequence.
//!
//! EXPECTED: GREEN — soft wrapping is monotone in width. If this trips,
//! a NEW reflow defect has been surfaced (keep the RED honest).
//!
//! Status: probe.

#[cfg(test)]
mod tests {
    use openapp_paint::Color;
    use openapp_text::{TextLayoutEngine, TextStyle};

    /// A plain black style at the given size — same constructor the
    /// shaping-oracle probe uses.
    fn style_at(font_size: f32) -> TextStyle {
        TextStyle::plain(font_size, Color::rgb(0, 0, 0))
    }

    #[test]
    fn line_count_is_monotone_nondecreasing_as_width_shrinks() {
        let engine = TextLayoutEngine::new();
        let style = style_at(16.0);

        // A genuinely multi-word string with many inter-word break
        // opportunities (spaces) so that NARROWING the budget keeps
        // finding new places to break. Each word is short enough to fit
        // a small budget on its own, so the wrap behaviour is driven by
        // the WIDTH, not by an unbreakable run.
        let text = "the quick brown fox jumps over the lazy dog and \
                    then runs back home again before dusk";

        // Strictly DESCENDING widths. The first is the no-wrap control.
        let widths: [f32; 5] = [f32::INFINITY, 200.0, 120.0, 60.0, 30.0];

        // Collect the laid-out line_count at each width.
        let line_counts: Vec<usize> = widths
            .iter()
            .map(|&w| {
                engine
                    .layout(text, &style, w, openapp_geo::LayoutDirection::Ltr)
                    .line_count()
            })
            .collect();

        // PAIRWISE MONOTONICITY: as width DECREASES (we walk the vector
        // left -> right, narrowing each step), line_count must never
        // DROP. lc[i+1] >= lc[i] for every adjacent pair.
        for i in 0..widths.len() - 1 {
            assert!(
                line_counts[i + 1] >= line_counts[i],
                "line_count must be monotone NON-DECREASING as width \
                 shrinks: at width={} lc={} but at the NARROWER width={} \
                 lc DROPPED to {} (a narrower budget can only ADD breaks, \
                 never remove them). Full sequence widths={:?} \
                 line_counts={:?}",
                widths[i],
                line_counts[i],
                widths[i + 1],
                line_counts[i + 1],
                widths,
                line_counts,
            );
        }

        // NON-VACUITY: the narrowest width must yield STRICTLY MORE
        // lines than the infinite-width control. If it did not, the
        // string never actually wrapped and the monotonicity check
        // above would be trivially true.
        let inf_lc = line_counts[0];
        let narrowest_lc = *line_counts.last().unwrap();
        assert!(
            narrowest_lc > inf_lc,
            "narrowest width={} must produce STRICTLY MORE lines ({}) \
             than the INFINITY-width control ({}) — otherwise the \
             monotonicity assertion is vacuous (the string never \
             wrapped). Full sequence widths={:?} line_counts={:?}",
            widths.last().unwrap(),
            narrowest_lc,
            inf_lc,
            widths,
            line_counts,
        );

        // GUARD against a single-line oracle: even the narrowest width
        // must report >= 2 lines (real wrapping occurred). Anchors the
        // probe against a hypothetical degenerate shaper that reports
        // everything as one line.
        assert!(
            narrowest_lc >= 2,
            "narrowest width={} must genuinely WRAP (>= 2 lines); got \
             line_count={} — the multi-word reflow never happened. \
             Full sequence widths={:?} line_counts={:?}",
            widths.last().unwrap(),
            narrowest_lc,
            widths,
            line_counts,
        );
    }
}
