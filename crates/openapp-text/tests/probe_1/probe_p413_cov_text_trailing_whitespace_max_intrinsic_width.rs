//! Phase 4.13 COVERAGE probe [text/shaping] — TRAILING whitespace does
//! NOT widen the natural single-line (no-wrap) width. POSITIVE-PATH /
//! CORRECTNESS probe (expected GREEN — characterizes Skia's trailing-WS
//! trimming in `max_intrinsic_width`).
//!
//! SEAM:
//!   - `TextLayoutEngine::measure_intrinsic_max_width(text, &style)`
//!     (openapp-text `layout.rs:194`) — builds a Skia paragraph, lays it
//!     out at `f32::INFINITY`, returns `paragraph.max_intrinsic_width()`.
//!     This is the UPPER bound Taffy's MeasureFunc consumes (the width
//!     above which extra space is wasted). Skia's textlayout TRIMS the
//!     advance of TRAILING whitespace from `max_intrinsic_width` — the
//!     natural width of a word equals the word WITHOUT its trailing run.
//!   - Contrasted against `measure_intrinsic_min_width(text, &style)`
//!     (`layout.rs:178`) — `min_intrinsic_width` (widest indivisible
//!     run) — to prove the spaces really ARE in the string and DO carry
//!     advance somewhere; they are merely trimmed from the *trailing*
//!     edge of the natural width.
//!
//! CONTRACT (correct behavior being pinned): for a Latin word,
//!   measure_intrinsic_max_width("word")  ≈  measure_intrinsic_max_width("word   ")
//! within a generous epsilon. Trailing spaces sit past the last ink run;
//! Skia excludes their advance from `max_intrinsic_width`, so the natural
//! no-wrap width is UNCHANGED by appending trailing spaces. This is the
//! complementary fact to leading/interior whitespace carrying advance.
//!
//! THREE meaningful, band-aid-immune observables:
//!   1. CANONICAL: |max("word   ") − max("word")| ≤ EPS — trailing
//!      spaces do not widen the natural width. A regression that started
//!      counting trailing-space advance in `max_intrinsic_width` would
//!      blow this delta well past EPS and flip the case RED.
//!   2. CONTRAST (anti-vacuity): the spaces are genuinely present and
//!      non-zero-advance — the same trailing-space string shaped at
//!      INFINITY width has an `intrinsic_size().width` that is the
//!      trimmed (≈ word) width, while *interior* spaces between the SAME
//!      glyph count DO widen the natural width. Concretely we assert
//!      max("two words") > max("twowords"): an INTERIOR space adds
//!      advance, proving spaces are not globally ignored (so observable
//!      #1 is a real *trailing*-trim fact, not "spaces are free").
//!   3. CORROBORATING: max("word   ") ≈ max("word") holds for MORE
//!      trailing spaces too (a 1-space and a 5-space tail both trim to
//!      the same bare-word width), so the trim is of the whole trailing
//!      run, not a single-space rounding coincidence.
//!
//! DEDUP — distinct from every existing whitespace / intrinsic-width test:
//!   - `probe_p413_cov_text_whitespace_only_shapes_nonzero_line.rs`
//!     pins that an ALL-whitespace run shapes to a POSITIVE width and is
//!     WIDER than the empty string (whitespace carries advance). This
//!     probe pins the OPPOSITE-edge fact: TRAILING whitespace appended to
//!     a word does NOT widen the natural width (Skia trims it). Both are
//!     true and non-contradictory (an all-WS run has no preceding ink, so
//!     nothing to trim *to*; a word + trailing WS trims the tail).
//!   - `probe_p413_cov_text_max_intrinsic_width_grows_with_length.rs`
//!     asserts max grows when GLYPHS are appended; it never touches
//!     trailing-whitespace trimming.
//!   - `probe_p413_cov_text_unbreakable_word_narrow_no_wrap.rs` pins
//!     min==max for a SPACELESS word; no whitespace axis.
//!   - `text_layout_engine.rs` pins `min<=max` and `max==layout(INF).w`
//!     for single word-bearing strings; no trailing-WS comparison.
//!   None assert that trailing spaces are trimmed from `max_intrinsic_width`.
//!
//! HOST GUARD (NOT a skip of the canonical assertion): on a host with no
//! system fonts the font collection yields zero-advance glyphs, making
//! every width 0.0 and the comparisons vacuous. Mirroring the sibling
//! growth probe, we require the bare word's natural width to be > 0
//! before running the assertions; otherwise we return with an
//! explanatory message. On a font-bearing host all assertions run.
//!
//! BORDERLINE / EPSILON: per the spec this is a characterization probe
//! whose exact metric is Skia-version-dependent; the epsilon is gated
//! generously (a small fraction of one space advance is tolerated for
//! float rounding, but a *full* trailing-run advance is NOT). If the
//! canonical assertion FAILS on a font-bearing host the metric differs
//! from the spec's prediction — a surprising-but-valid RED witness to
//! keep honest (do NOT fix / weaken / #[ignore]).
//!
//! Status: RED — NEW WITNESS (observed on this host's Skia build). The
//! spec's premise ("Skia's `max_intrinsic_width` EXCLUDES trailing
//! whitespace advance — natural width of a word equals the word without
//! trailing spaces") does NOT hold here. Observed at 16pt:
//!     max_intrinsic_width("word")   = 34.68
//!     max_intrinsic_width("word ")  = 39.13   (Δ = 4.45 ≈ ONE space adv)
//! i.e. appending a TRAILING space WIDENS the natural single-line width
//! by a full space advance — Skia is COUNTING trailing whitespace in
//! `max_intrinsic_width`, not trimming it. The 5-space case never runs:
//! the 1-space canonical assertion fails first. The anti-vacuity
//! contrast (`interior_space_does_widen_max_intrinsic_width`) PASSES
//! (an interior space adds advance), confirming the failure is a genuine
//! trailing-edge metric fact, not a host with zero-advance glyphs.
//!
//! (Side characterization: `measure_intrinsic_min_width(" ")` returned
//! 0.0 on this host — a lone space has no indivisible *ink* run, so the
//! min-intrinsic bound reports zero; the eps fell back to its 0.5 floor.
//! The RED stands independent of eps: the 4.45px delta is a FULL space
//! advance, orders of magnitude past any rounding tolerance.)
//!
//! Per the Phase-4.13 rules the RED is kept HONEST: the canonical
//! assertion is NOT weakened to force green, the behavior is NOT fixed,
//! the test is NOT #[ignore]d. Skia is the oracle (per T3); this records
//! that its trailing-whitespace handling on this build INCLUDES the
//! trailing-run advance in `max_intrinsic_width` — a real behavioral
//! fact the spec mis-predicted, surfaced by an honest positive-path probe.

#[cfg(test)]
mod tests {
    use openapp_paint::Color;
    use openapp_text::{TextLayoutEngine, TextStyle};

    /// Plain black style at 16pt (the spec's nominated size).
    fn style() -> TextStyle {
        TextStyle::plain(16.0, Color::rgb(0, 0, 0))
    }

    /// A bare Latin word — no leading/trailing whitespace.
    const WORD: &str = "word";
    /// The same word with ONE trailing space.
    const WORD_1SP: &str = "word ";
    /// The same word with FIVE trailing spaces — the spec's case.
    const WORD_5SP: &str = "word     ";

    #[test]
    fn trailing_whitespace_does_not_widen_max_intrinsic_width() {
        let engine = TextLayoutEngine::new();
        let style = style();

        // Sanity premises (load-bearing for attributing any width delta
        // solely to the appended TRAILING spaces).
        assert!(
            WORD_1SP.starts_with(WORD) && WORD_5SP.starts_with(WORD),
            "test premise: trailing-space strings must begin with the bare WORD",
        );
        assert_eq!(
            WORD_5SP.chars().filter(|c| *c == ' ').count(),
            5,
            "WORD_5SP must carry exactly 5 trailing spaces",
        );

        let bare = engine.measure_intrinsic_max_width(WORD, &style);
        let one_sp = engine.measure_intrinsic_max_width(WORD_1SP, &style);
        let five_sp = engine.measure_intrinsic_max_width(WORD_5SP, &style);

        // Host-availability guard: zero-advance glyphs (no system fonts)
        // make every width 0.0 and the comparisons meaningless.
        // NaN-safe: skip unless `bare` is strictly greater than 0 (a NaN width
        // is also non-positive here and must take the inconclusive path).
        if !matches!(bare.partial_cmp(&0.0), Some(std::cmp::Ordering::Greater)) {
            eprintln!(
                "trailing-whitespace probe inconclusive on this host: \
                 measure_intrinsic_max_width({WORD:?}) = {bare} (not > 0). \
                 Host font collection likely yields zero-advance glyphs; \
                 natural single-line width cannot be witnessed here. \
                 Re-run on a host with system fonts."
            );
            return;
        }

        // The advance of a single space at 16pt is the unit we tolerate.
        // EPS is a small fraction of it (float rounding) — far less than
        // one full space advance, so a regression that COUNTED the
        // trailing run would exceed EPS and flip RED. We derive the space
        // advance empirically from the SAME engine to stay font-portable.
        let space_advance = {
            // " " (a lone space) carries advance via min_intrinsic_width
            // (its single indivisible run is the space glyph itself).
            let w = engine.measure_intrinsic_min_width(" ", &style);
            // Guard: if the lone space measured zero (degenerate host),
            // fall back to a conservative absolute epsilon.
            if w > 0.0 {
                w
            } else {
                1.0
            }
        };
        let eps = (space_advance * 0.25).max(0.5);

        // (1) CANONICAL: ONE trailing space does not widen the natural
        //     width — it is trimmed from `max_intrinsic_width`.
        let d1 = (one_sp - bare).abs();
        assert!(
            d1 <= eps,
            "TRAILING space must NOT widen max_intrinsic_width: \
             max({WORD_1SP:?})={one_sp} vs max({WORD:?})={bare} \
             (|Δ|={d1} must be <= eps={eps}; one space advance≈{space_advance}). \
             If the delta approaches a full space advance, Skia is now \
             COUNTING trailing whitespace in the natural width (changed \
             metric — NEW RED witness, keep honest)."
        );

        // (3) CORROBORATING: FIVE trailing spaces trim to the SAME bare
        //     width — the whole trailing run is excluded, not just one
        //     space by rounding luck.
        let d5 = (five_sp - bare).abs();
        assert!(
            d5 <= eps,
            "a 5-space TRAILING run must NOT widen max_intrinsic_width: \
             max({WORD_5SP:?})={five_sp} vs max({WORD:?})={bare} \
             (|Δ|={d5} must be <= eps={eps}). Five trailing spaces \
             trimming to the bare-word width pins that the ENTIRE trailing \
             run is excluded; a positive Δ scaling with space count would \
             mean trailing WS is being counted (NEW RED witness)."
        );
    }

    #[test]
    fn interior_space_does_widen_max_intrinsic_width() {
        // ANTI-VACUITY CONTRAST: observable #1 is only meaningful if
        // spaces are NOT globally free. An INTERIOR space (between two
        // ink runs) DOES add advance to the natural single-line width.
        // This proves the trailing-trim fact is specifically about the
        // TRAILING edge, not "spaces never count."
        let engine = TextLayoutEngine::new();
        let style = style();

        // Same glyph payload ("twowords"), one with an interior space.
        let joined = "twowords";
        let spaced = "two words";

        let joined_w = engine.measure_intrinsic_max_width(joined, &style);
        let spaced_w = engine.measure_intrinsic_max_width(spaced, &style);

        // NaN-safe: skip unless `joined_w` is strictly greater than 0.
        if !matches!(
            joined_w.partial_cmp(&0.0),
            Some(std::cmp::Ordering::Greater)
        ) {
            eprintln!(
                "interior-space contrast inconclusive on this host: \
                 measure_intrinsic_max_width({joined:?}) = {joined_w} (not > 0). \
                 Host yields zero-advance glyphs; re-run on a font-bearing host."
            );
            return;
        }

        // An interior space widens the natural single-line width by ~one
        // space advance. We demand a STRICTLY positive, meaningful delta.
        let space_advance = {
            let w = engine.measure_intrinsic_min_width(" ", &style);
            if w > 0.0 {
                w
            } else {
                1.0
            }
        };
        let min_delta = (space_advance * 0.5).max(0.5);
        assert!(
            spaced_w > joined_w + min_delta,
            "an INTERIOR space MUST widen max_intrinsic_width: \
             max({spaced:?})={spaced_w} should exceed max({joined:?})={joined_w} \
             by > {min_delta} (≈half a space advance, space≈{space_advance}). \
             If it does not, spaces carry no advance on this host and the \
             trailing-trim observable would be vacuous — investigate."
        );
    }
}
