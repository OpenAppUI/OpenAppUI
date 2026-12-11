//! Phase 4.13 COVERAGE probe — TEXT / measure: a SOFT-WRAPPED
//! paragraph's measured height tracks `line_count * single_line_height`
//! (linear per-line stacking, no collapse and no runaway leading).
//!
//! POSITIVE-PATH CORRECTNESS (GREEN-expected; the shaper is the
//! oracle). When a multi-word string is laid out at a NARROW width, the
//! shaper SOFT-WRAPS it onto some number of visual lines that it
//! *reports* via `line_count()`. The measured `intrinsic_size().height`
//! must then equal that reported line count times the per-line height —
//! i.e. the paragraph is exactly as tall as the lines it says it has.
//!
//! SEAM:
//!   - `TextLayoutEngine::layout(text, &style, width)`  (layout.rs:127)
//!     — soft-wraps at `width`.
//!   - `LaidOutParagraph::line_count()`  (paragraph.rs:521 ->
//!     `paragraph.line_number()`) — INCLUDES soft-wrapped lines (its
//!     own doc: "a single hard-newline-terminated line can wrap into
//!     multiple visual lines").
//!   - `Paragraph::intrinsic_size().height`  (paragraph.rs:635-642 ->
//!     Skia `paragraph.height()`) — the laid-out height at `width`.
//!
//! DEDUP — this case is NOT covered by the existing suite:
//!   * T3 oracle (`probe_p413_text_shaping_oracle.rs`) asserts only a
//!     >=2-line FLOOR (`narrow >= infinite * 2.0`) and reflow
//!     MONOTONICITY. It never reads the ACTUAL `line_count` nor pins the
//!     height to a PER-LINE proportionality — a paragraph that wraps to
//!     5 lines but is only ~2x tall (every line after the 2nd lost its
//!     height) would PASS T3 yet FAIL here.
//!   * `probe_p413_cov_text_hard_newline_line_count.rs` asserts ~3x for
//!     HARD `'\n'` breaks at INFINITY width — the line count is FORCED
//!     by the newlines, not MEASURED from soft wrapping, and the case is
//!     pinned to exactly 3. This probe instead lets the shaper CHOOSE
//!     the wrap count and asserts proportionality to whatever it reports.
//!   * `max_intrinsic_width` / `bold_wider` / `font_size` probes cover
//!     WIDTH, not the height/line-count relationship.
//!
//! OBSERVABLE (band-aid-immune, not vacuous):
//!   1. CONTROL: a single short word at INFINITY width is exactly ONE
//!      line with a genuine non-collapsed height (`>= font_size`). This
//!      anchors the multiple to a real baseline, not 0-vs-0.
//!   2. The narrow layout genuinely SOFT-WRAPS: `line_count >= 2` (else
//!      the proportionality check is vacuous) and the text has NO `'\n'`
//!      (so every break is a soft break the shaper chose).
//!   3. PROPORTIONALITY: `wrapped_height` is inside the band
//!      `[lc * single * 0.85 ..= lc * single * 1.25]`. The lower bound
//!      rejects a collapse where lines after the first contribute no
//!      height (Defect-A-flavored crush, were it to reach the shaper);
//!      the upper bound rejects runaway leading that multiplies with
//!      line count. A vacuous "height > 0" cannot pass either edge.
//!
//! Status: GREEN expected (Skia stacks soft-wrapped lines linearly).

#[cfg(test)]
mod tests {
    use openapp_paint::{Color, Paragraph};
    use openapp_text::{TextLayoutEngine, TextStyle};

    /// Plain black style at the given size.
    fn style_at(font_size: f32) -> TextStyle {
        TextStyle::plain(font_size, Color::rgb(0, 0, 0))
    }

    /// Lower / upper proportionality bounds around `lc * single`.
    /// Inter-line leading is added once per line, so the realized
    /// ratio can drift modestly below/above the naive product; the
    /// band is wide enough to be font-portable yet tight enough that a
    /// collapsed line (lines contributing ~0 height) or a runaway
    /// (>=1.25x per line) is rejected.
    const BAND_LO: f32 = 0.85;
    const BAND_HI: f32 = 1.25;

    #[test]
    fn soft_wrapped_height_tracks_line_count_times_single_line_height() {
        let engine = TextLayoutEngine::new();
        // 24pt: per-line height is comfortably above sub-pixel rounding
        // so the band math is not dominated by 1px slop.
        let style = style_at(24.0);

        // A run of short, individually-narrow words. NO '\n' anywhere —
        // every line break in the narrow layout is a SOFT break the
        // shaper itself chose. Many words guarantee several wrap lines.
        let text = "alpha beta gamma delta epsilon zeta eta theta iota kappa";
        assert!(
            !text.contains('\n'),
            "this probe must measure SOFT wrapping only — text must contain no '\\n'"
        );

        // --- CONTROL: the per-line (single-line) height oracle. ---
        // A single short word at INFINITY width is guaranteed to stay on
        // ONE line, so its height IS the per-visual-line height.
        let single_para = engine.layout(
            "alpha",
            &style,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        );
        let single_lc = single_para.line_count();
        let single_h = single_para.intrinsic_size().height;

        assert_eq!(
            single_lc, 1,
            "control: single word at INFINITY must be exactly 1 line; got {single_lc}"
        );
        assert!(
            single_h >= style.font_size,
            "control single-line height must be a real (non-collapsed) line \
             >= font_size ({}); got {single_h}",
            style.font_size
        );

        // --- SUBJECT: the full string soft-wrapped at a narrow width. ---
        // Width chosen well below the natural single-line width so the
        // shaper is forced to wrap onto several lines. We do NOT hard-code
        // the wrap count — we read whatever the shaper reports and assert
        // the height tracks IT.
        let wrapped = engine.layout(text, &style, 90.0, openapp_geo::LayoutDirection::Ltr);
        let lc = wrapped.line_count();
        let wrapped_h = wrapped.intrinsic_size().height;

        // Genuine soft wrap occurred (else proportionality is vacuous).
        assert!(
            lc >= 2,
            "width=90 must force the string to SOFT-wrap (>= 2 lines) for the \
             proportionality test to be meaningful; got {lc} lines"
        );

        // --- PROPORTIONALITY: height ~= line_count * single_line_height. ---
        let expected = lc as f32 * single_h;
        let lo = expected * BAND_LO;
        let hi = expected * BAND_HI;

        assert!(
            wrapped_h >= lo,
            "soft-wrapped height must be >= {BAND_LO} * line_count * single_line_height \
             (no per-line collapse): wrapped_h={wrapped_h}, line_count={lc}, \
             single_h={single_h}, expected~={expected}, lo={lo}"
        );
        assert!(
            wrapped_h <= hi,
            "soft-wrapped height must be <= {BAND_HI} * line_count * single_line_height \
             (no runaway leading): wrapped_h={wrapped_h}, line_count={lc}, \
             single_h={single_h}, expected~={expected}, hi={hi}"
        );
    }
}
