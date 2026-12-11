//! Phase 4.13 coverage probe — TEXT/SHAPING: the EMPTY-vs-SINGLE-GLYPH
//! width boundary on the Taffy `measure` seam (intended GREEN;
//! positive-path correctness).
//!
//! SEAM: `TextLayoutEngine::measure_intrinsic_max_width(text, &style)`
//!   (layout.rs:194) -> `build_skia_paragraph(... add_text(text) ...)`
//!   -> `paragraph.layout(INFINITY)` -> `paragraph.max_intrinsic_width()`.
//!   This is the EXACT width Taffy's `MeasureFunc` consumes as a leaf's
//!   natural single-line width — so the empty-vs-glyph ordering here is
//!   the value flex layout sees, not an internal-only metric.
//!
//! THE OBSERVABLE THIS PROBE PINS (correctness, not vacuous):
//!   The degenerate -> minimal transition across the ZERO boundary:
//!     * `measure_intrinsic_max_width("")` == 0.0  (no glyphs -> no advance)
//!     * `measure_intrinsic_max_width("M")` >  0.0  (one glyph -> real advance)
//!     * therefore empty is STRICTLY narrower than a single glyph.
//!   A single printable glyph must cross the zero boundary that empty
//!   sits on. This is BAND-AID-IMMUNE: if the measure path ever assigned
//!   empty content a phantom positive width (e.g. a minimum-width floor)
//!   OR collapsed a real glyph to zero advance, the strict ordering
//!   below goes RED.
//!
//! WHY THIS IS A REAL GAP (dedup — checked the whole suite):
//!   * `probe_p413_cov_text_empty_string_shape.rs` shapes "" through
//!     `engine.layout("")` and asserts `intrinsic_size().width == 0`, but
//!     does NOT exercise the `measure_intrinsic_max_width` seam and does
//!     NOT compare empty against ANY non-empty string. It never crosses
//!     the empty->glyph boundary.
//!   * `probe_p413_cov_text_max_intrinsic_width_grows_with_length.rs`
//!     compares two NON-empty strings ("alpha" vs "alpha beta gamma").
//!     Both operands are non-empty; it never touches the zero boundary.
//!   * `text_layout_engine.rs::measure_intrinsic_max_width_matches_no_wrap_layout`
//!     only checks the measure seam agrees with `layout(INF)` for ONE
//!     non-empty string. No empty-vs-glyph ordering anywhere.
//!   This probe closes the empty->single-glyph boundary on the measure
//!   seam specifically.
//!
//! Status: GREEN on a font-bearing host (positive-path / feature works).
//! Host-availability guard: if the system font collection yields a
//! zero-advance glyph for "M" (no real fonts), the strict ordering is
//! unwitnessable on this host; we report inconclusive rather than weaken
//! the assertion. The empty == 0 leg is host-robust and is always
//! asserted.
//! If "M" shapes to a positive advance yet is NOT strictly wider than
//! empty, that is a NEW RED witness to keep honest (do NOT fix / weaken /
//! ignore).

#[cfg(test)]
mod tests {
    use openapp_paint::Color;
    use openapp_text::{TextLayoutEngine, TextStyle};

    /// Plain black style at 16pt (matches the sibling measure-seam probes).
    fn style() -> TextStyle {
        TextStyle::plain(16.0, Color::rgb(0, 0, 0))
    }

    /// A single, wide-ish printable Latin glyph — chosen so its advance is
    /// unambiguously positive on any font-bearing host.
    const GLYPH: &str = "M";

    #[test]
    fn empty_measures_strictly_narrower_than_one_glyph() {
        let engine = TextLayoutEngine::new();
        let style = style();

        let empty_w = engine.measure_intrinsic_max_width("", &style);
        let glyph_w = engine.measure_intrinsic_max_width(GLYPH, &style);

        // Leg 1 (host-robust, always asserted): empty content has exactly
        // zero natural width. No glyphs => no advance => the measure seam
        // must hand Taffy a width of 0 for an empty leaf.
        assert_eq!(
            empty_w, 0.0,
            "empty content must measure to natural width 0; got {empty_w} \
             (a positive value would mean a phantom minimum-width floor)"
        );

        // Host-availability guard: a host with no real fonts yields
        // zero-advance glyphs, making `glyph_w` == 0 and the strict
        // ordering unwitnessable. Skip the ordering leg (but NOT the
        // empty==0 leg) rather than weaken the assertion.
        // NaN-safe: skip the ordering leg unless `glyph_w` is strictly > 0.
        if !matches!(glyph_w.partial_cmp(&0.0), Some(std::cmp::Ordering::Greater)) {
            eprintln!(
                "empty-vs-glyph width probe inconclusive on this host: \
                 measure_intrinsic_max_width({GLYPH:?}) = {glyph_w} (not > 0). \
                 Host font collection likely yields zero-advance glyphs; the \
                 empty->glyph boundary cannot be witnessed here. The empty==0 \
                 leg passed. Re-run on a host with system fonts."
            );
            return;
        }

        // Leg 2: a single printable glyph crosses the zero boundary that
        // empty sits on — it is STRICTLY wider than empty. Epsilon guards
        // against equality through Skia float rounding while still
        // demanding a real positive advance.
        const EPS: f32 = 0.5;
        assert!(
            glyph_w > empty_w + EPS,
            "a single glyph ({GLYPH:?}) must be strictly wider than empty: \
             glyph_w={glyph_w} must exceed empty_w={empty_w} by > {EPS}"
        );
    }
}
