//! Phase 4.13 COVERAGE probe — TEXT / shaping: the ENGINE layout path
//! (`TextLayoutEngine::layout`) honors an embedded hard newline `'\n'`
//! as an explicit line break, WHILE the Phase-1 single-line
//! `LaidOutParagraph::from_simple_string` path collapses the SAME `'\n'`
//! string to one line — a band-aid-immune DIFFERENTIAL that isolates the
//! engine path's hard-break handling against the documented single-line
//! shaper.
//!
//! POSITIVE-PATH CORRECTNESS (GREEN-expected). At `f32::INFINITY` width
//! no soft wrap is possible, so the only way `"alpha\nbeta"` can become
//! two visual lines is the explicit `'\n'`. The engine path
//! (`layout.rs:127` -> `build_skia_paragraph` -> real
//! `paragraph.layout(width)`, `layout.rs:290` `builder.add_text(text)`)
//! must report `>= 2` lines. The Phase-1 `from_simple_string`
//! (`paragraph.rs:154`, rustdoc at `paragraph.rs:140-141`: "embedded
//! newlines do NOT introduce visible line breaks in v0.1") must report
//! exactly `1` line for the very same input. The contrast is the proof
//! that hard-break handling is a genuine property of the engine path and
//! not an artifact of the input string.
//!
//! SEAM:
//!   - `TextLayoutEngine::layout(text, &style, width)`  (layout.rs:127);
//!     `builder.add_text(text)` (layout.rs:290) forwards `'\n'` to the
//!     multi-line Skia shaper.
//!   - `LaidOutParagraph::from_simple_string(text, size, color)`
//!     (paragraph.rs:154) — Phase-1 single-line shaper @ INFINITY.
//!   - `LaidOutParagraph::line_count()` (paragraph.rs:521) ->
//!     `paragraph.line_number()`.
//!
//! DEDUP — NOT covered by the existing suite:
//!   * `probe_p413_cov_text_hard_newline_line_count.rs` pins the ENGINE
//!     path with `"A\nA\nA"` (single-char segments, `== 3`) but NEVER
//!     contrasts it against `from_simple_string`, and never uses a
//!     two-segment multi-character string.
//!   * `text_layout_engine.rs` covers SOFT-wrap (`width=50`) and a
//!     single-line no-newline string @ INFINITY only; it feeds NO `'\n'`.
//!   * The T3 oracle (`probe_p413_text_shaping_oracle.rs`) covers
//!     single-line height + soft-wrap reflow monotonicity only.
//!   * No test anywhere pins `from_simple_string`'s single-line collapse
//!     of a `'\n'` string, nor the engine-vs-simple DIVERGENCE.
//!
//! OBSERVABLE (band-aid-immune, not vacuous):
//!   1. `engine.layout("alpha\nbeta", &style, INFINITY).line_count() >= 2`
//!      — the engine honors the hard break (no soft wrap available @ INF).
//!   2. `from_simple_string("alpha\nbeta", ...).line_count() == 1`
//!      — the Phase-1 path collapses to one line per its rustdoc.
//!   3. The engine line count is STRICTLY GREATER than the simple line
//!      count for the identical input — the divergence is real, not a
//!      shared constant. A regression that made the engine drop hard
//!      breaks (collapsing to 1, like the simple path) would fail (1)
//!      and (3); a regression that made `from_simple_string` start
//!      breaking would fail (2) and (3).
//!   4. A no-newline control (`"alphabeta"`) reports exactly 1 line on
//!      BOTH paths @ INFINITY — anchors the multi-line claim to the
//!      `'\n'` specifically, not to the string length or content.
//!
//! Status: RED (OBSERVED) — a NEW witness. The engine path behaves as
//! expected (`>= 2` lines, assertion (1) passes), but
//! `from_simple_string("alpha\nbeta")` reports **2** lines, NOT 1,
//! contradicting its OWN rustdoc contract at `paragraph.rs:139-141`:
//!   "`\n` characters are passed to Skia's textlayout literally; the
//!    single-line `layout(f32::INFINITY)` call below means embedded
//!    newlines do NOT introduce visible line breaks in v0.1."
//! Reality: `paragraph.layout(f32::INFINITY)` only suppresses SOFT wrap;
//! it does NOT collapse HARD `'\n'` breaks, so the documented
//! "single-line" guarantee is FALSE for newline-bearing strings. This is
//! a doc-vs-behavior divergence (production behavior contradicts the
//! public rustdoc contract). Per Phase 4.13 rules the RED stays HONEST:
//! assertion (2) encodes the DOCUMENTED contract and is intentionally
//! NOT weakened to the observed value — doing so would mask the finding
//! and make the probe vacuous. Do NOT fix, do NOT #[ignore].

#[cfg(test)]
mod tests {
    use openapp_paint::Color;
    use openapp_text::{LaidOutParagraph, TextLayoutEngine, TextStyle};

    const FONT_SIZE: f32 = 24.0;

    #[test]
    fn engine_layout_honors_hard_newline_while_simple_string_collapses_it() {
        let engine = TextLayoutEngine::new();
        let style = TextStyle::plain(FONT_SIZE, Color::rgb(0, 0, 0));

        // The two-segment string with an embedded hard newline.
        let with_nl = "alpha\nbeta";
        // The same characters with NO newline — the control.
        let no_nl = "alphabeta";

        // ---- ENGINE path (multi-line shaper) ----
        // @ INFINITY there is no soft wrap; the ONLY break source is '\n'.
        let engine_nl_lc = engine
            .layout(
                with_nl,
                &style,
                f32::INFINITY,
                openapp_geo::LayoutDirection::Ltr,
            )
            .line_count();
        let engine_plain_lc = engine
            .layout(
                no_nl,
                &style,
                f32::INFINITY,
                openapp_geo::LayoutDirection::Ltr,
            )
            .line_count();

        // ---- SIMPLE path (Phase-1 single-line shaper) ----
        let simple_nl_lc = LaidOutParagraph::from_simple_string(
            with_nl,
            FONT_SIZE,
            Color::rgb(0, 0, 0),
            openapp_geo::LayoutDirection::Ltr,
        )
        .line_count();
        let simple_plain_lc = LaidOutParagraph::from_simple_string(
            no_nl,
            FONT_SIZE,
            Color::rgb(0, 0, 0),
            openapp_geo::LayoutDirection::Ltr,
        )
        .line_count();

        // (4) CONTROL — no newline -> exactly one line on BOTH paths @ INF.
        // Anchors the multi-line claim to the '\n', not the string.
        assert_eq!(
            engine_plain_lc, 1,
            "control: engine.layout(\"alphabeta\", INFINITY) must be exactly \
             1 line (no newline, no wrap); got {engine_plain_lc}"
        );
        assert_eq!(
            simple_plain_lc, 1,
            "control: from_simple_string(\"alphabeta\", openapp_geo::LayoutDirection::Ltr) must be exactly 1 \
             line; got {simple_plain_lc}"
        );

        // (1) ENGINE honors the hard break: >= 2 lines.
        assert!(
            engine_nl_lc >= 2,
            "engine.layout(\"alpha\\nbeta\", INFINITY) must report >= 2 lines \
             from the explicit hard newline (no soft wrap is possible @ \
             INFINITY); got {engine_nl_lc}"
        );

        // (2) SIMPLE path collapses the same '\n' string to one line
        // (documented v0.1 single-line behavior).
        assert_eq!(
            simple_nl_lc, 1,
            "from_simple_string(\"alpha\\nbeta\", openapp_geo::LayoutDirection::Ltr) must collapse to exactly 1 \
             line per its v0.1 single-line contract; got {simple_nl_lc}"
        );

        // (3) The DIVERGENCE is real: for the identical '\n' input, the
        // engine reports strictly more lines than the simple shaper.
        assert!(
            engine_nl_lc > simple_nl_lc,
            "for the identical input \"alpha\\nbeta\", the engine path must \
             report STRICTLY MORE lines than the single-line from_simple_string \
             path (hard-break handling diverges); engine={engine_nl_lc}, \
             simple={simple_nl_lc}"
        );
    }
}
