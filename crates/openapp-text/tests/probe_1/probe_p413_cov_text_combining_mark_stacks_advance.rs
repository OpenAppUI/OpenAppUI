//! Phase 4.13 coverage probe — TEXT/SHAPING: a combining-mark cluster
//! (base `e` + COMBINING ACUTE ACCENT U+0301) shapes to ~the SAME advance
//! width as the PRECOMPOSED form (`é` U+00E9), and BOTH are narrower than
//! two base letters (`ee`). Intended GREEN; positive-path correctness.
//!
//! SEAM: `TextLayoutEngine::measure_intrinsic_max_width(text, &style)`
//!   (layout.rs:194) -> `build_skia_paragraph(... add_text(text) ...)`
//!   (layout.rs:214) -> `paragraph.layout(INFINITY)` ->
//!   `paragraph.max_intrinsic_width()`. This is the EXACT natural
//!   single-line width Taffy's `MeasureFunc` consumes for a text leaf,
//!   so the cluster width witnessed here is the value flex layout sees.
//!
//! THE OBSERVABLE THIS PROBE PINS (correctness, not vacuous):
//!   A combining mark STACKS on its base glyph rather than contributing a
//!   second horizontal advance. The portable, host-font-independent way
//!   to assert this is the precomposed-vs-decomposed RELATIVE oracle:
//!     * width("e\u{0301}")  ≈  width("é")   (decomposed ≈ precomposed)
//!     * width("e\u{0301}")  <  width("ee")  (one cluster, not two letters)
//!   The first leg proves the shaper treats `e` + U+0301 as a single
//!   stacked grapheme cluster (same advance as the single precomposed
//!   codepoint). The second proves the combining mark did NOT add its own
//!   advance — if it had, the decomposed form would be ≈ two letters wide.
//!   BAND-AID-IMMUNE: if the shaper ever laid the combining mark out as a
//!   standalone advancing glyph, leg 1 (≈ precomposed) and/or leg 2
//!   (< two letters) goes RED.
//!
//! WHY THIS IS A REAL GAP (dedup — checked the whole suite):
//!   * `grapheme.rs::combining_mark_walked_as_one_cluster` asserts the
//!     CURSOR boundary positions (next/prev grapheme boundary over the
//!     UTF-8 of "e\u{0301}") — that is the unicode-segmentation TextModel
//!     layer, NOT the Skia SHAPING advance. It never measures any width.
//!   * No existing probe compares a decomposed combining sequence against
//!     its precomposed codepoint, and none asserts the combining cluster
//!     is narrower than two base letters. This probe closes the
//!     combining-mark SHAPED-ADVANCE gap on the measure seam.
//!
//! EXPECTED (correct behavior): GREEN — decomposed and precomposed
//! acute-e shape to near-identical advance; both strictly narrower than
//! "ee". A decomposed width ≈ "ee" would be a HONEST RED witness that the
//! combining mark added its own advance instead of stacking — keep it red
//! (do NOT fix / weaken / ignore).
//!
//! Host-availability guard: a host with no real fonts yields zero-advance
//! glyphs, making the relative oracle unwitnessable; report inconclusive
//! rather than weaken the assertion.
//!
//! SEAM-TEST-TAXONOMY: cell=text/shaping; kind=positive-path-correctness;
//! mechanism=combining-mark-stacks-on-base-advance-vs-precomposed-and-two-letters

#[cfg(test)]
mod tests {
    use openapp_paint::Color;
    use openapp_text::{TextLayoutEngine, TextStyle};

    /// Plain black style at 32pt — a larger size widens the per-glyph
    /// advance so the "< two letters" margin and the precomposed-vs-
    /// decomposed agreement are well clear of Skia float rounding.
    fn style() -> TextStyle {
        TextStyle::plain(32.0, Color::rgb(0, 0, 0))
    }

    /// Base letter `e` + COMBINING ACUTE ACCENT (U+0301): one grapheme
    /// cluster, two codepoints, three UTF-8 bytes.
    const DECOMPOSED: &str = "e\u{0301}";
    /// Precomposed LATIN SMALL LETTER E WITH ACUTE (U+00E9 = `é`): the
    /// single-codepoint canonical equivalent.
    const PRECOMPOSED: &str = "\u{00e9}";
    /// Two plain base letters — width oracle for "two advances".
    const TWO_LETTERS: &str = "ee";

    #[test]
    fn combining_mark_stacks_to_one_cluster_advance() {
        let engine = TextLayoutEngine::new();
        let style = style();

        let decomposed_w = engine.measure_intrinsic_max_width(DECOMPOSED, &style);
        let precomposed_w = engine.measure_intrinsic_max_width(PRECOMPOSED, &style);
        let two_letters_w = engine.measure_intrinsic_max_width(TWO_LETTERS, &style);

        // Host-availability guard: no real fonts => zero-advance glyphs =>
        // the relative oracle is unwitnessable. Skip rather than weaken.
        if !(precomposed_w > 0.0 && two_letters_w > 0.0) {
            eprintln!(
                "combining-mark shaping probe inconclusive on this host: \
                 precomposed_w={precomposed_w}, two_letters_w={two_letters_w} \
                 (need both > 0). Host font collection likely yields zero-advance \
                 glyphs. Re-run on a host with system fonts."
            );
            return;
        }

        // Leg 1 (the stacking oracle): the DECOMPOSED base+combining
        // sequence shapes to ~the SAME advance as the single PRECOMPOSED
        // codepoint. They are canonically equivalent; a correct shaper
        // stacks the mark on the base and reports one cluster's advance.
        // Tolerance: 1px absolute (per the probe spec) — tight enough to
        // catch a stray second advance, loose enough for shaper rounding.
        const EQ_TOL: f32 = 1.0;
        let eq_delta = (decomposed_w - precomposed_w).abs();
        assert!(
            eq_delta <= EQ_TOL,
            "decomposed {DECOMPOSED:?} (w={decomposed_w}) must shape to ~the \
             same advance as precomposed {PRECOMPOSED:?} (w={precomposed_w}); \
             |delta|={eq_delta} must be <= {EQ_TOL}px. A larger delta means \
             the combining mark was NOT stacked onto the base (it added its \
             own advance or the base+mark were laid out as two clusters)."
        );

        // Leg 2 (the "one cluster, not two letters" oracle): the combining
        // form is a single stacked glyph cluster, so it must be STRICTLY
        // narrower than two plain base letters. If the mark had added its
        // own horizontal advance, the decomposed width would approach the
        // two-letter width — this leg pins that it does NOT. Margin guard
        // (> 1px) keeps it off float noise; "ee" being ~2x a single "e"
        // makes the real margin large.
        const LT_MARGIN: f32 = 1.0;
        assert!(
            decomposed_w + LT_MARGIN < two_letters_w,
            "combining-mark cluster {DECOMPOSED:?} (w={decomposed_w}) must be \
             strictly narrower than two base letters {TWO_LETTERS:?} \
             (w={two_letters_w}) by > {LT_MARGIN}px; it is one stacked cluster, \
             not two advances. A width approaching {two_letters_w} would mean \
             the combining mark added a second advance instead of stacking."
        );
    }
}
