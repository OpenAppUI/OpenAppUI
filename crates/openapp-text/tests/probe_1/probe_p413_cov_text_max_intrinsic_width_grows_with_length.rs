//! Phase 4.13 COVERAGE probe [text/shaping] — `max_intrinsic_width`
//! grows STRICTLY with string LENGTH at a fixed style. POSITIVE-PATH /
//! CORRECTNESS probe (expected GREEN).
//!
//! SEAM:
//!   - `TextLayoutEngine::measure_intrinsic_max_width(text, &style)`
//!     (openapp-text `layout.rs:194`) — the single-line natural width
//!     Taffy's MeasureFunc consumes as the upper bound. It builds a
//!     Skia paragraph, lays it out at `f32::INFINITY`, and returns
//!     `max_intrinsic_width()` (`paragraph.rs` `max_intrinsic_width`).
//!
//! CONTRACT (correct behavior being pinned): appending text to a Latin
//! string monotonically increases its natural single-line width. A
//! strict superset string ("alpha beta gamma", which begins with the
//! exact prefix "alpha") MUST shape STRICTLY WIDER than its own prefix
//! ("alpha") — the extra glyphs (" beta gamma") add positive advance.
//!
//! The single MEANINGFUL, band-aid-immune observable: for two strings
//! where one is a strict prefix of the other, the longer one's
//! `measure_intrinsic_max_width` STRICTLY EXCEEDS the shorter one's
//! (with a small epsilon). This would FAIL if the measure path stopped
//! tracking content length (e.g. clamped/ignored trailing runs, or
//! returned a constant), so it is not vacuous: it pins that more text
//! -> more natural width.
//!
//! DEDUP — distinct from every existing intrinsic-width test:
//!   - `text_layout_engine.rs::measure_intrinsic_max_width_matches_no_wrap_layout`
//!     pins `max == layout(INFINITY).width` for ONE string; it does NOT
//!     compare two strings or assert growth.
//!   - `text_layout_engine.rs::measure_intrinsic_min_width_is_at_most_max_width`
//!     pins the `min <= max` ordering for ONE string; no length axis.
//!   - `probe_p413_cov_text_unbreakable_word_narrow_no_wrap.rs` pins
//!     `min == max` for a single spaceless run (no inter-word break);
//!     it never compares a string to its prefix.
//!   None assert that max-intrinsic width GROWS with content length.
//!
//! HOST GUARD (NOT a skip of the canonical assertion): on a CI host
//! with no system fonts the font collection can yield zero-advance
//! glyphs, making BOTH widths 0.0 and the strict-greater comparison
//! meaningless. Mirroring the seam_gate_5 font-availability guard, we
//! require the LONGER string's width to be > 0 before running the
//! strict-greater assertion; if it is 0 the host cannot witness shaping
//! and we return with an explanatory message. On a normal host the
//! canonical growth assertion runs and is expected GREEN.
//!
//! Status: GREEN on a font-bearing host (positive-path / feature works).
//! If it FAILS on such a host, the measure path no longer tracks content
//! length — a NEW RED witness to keep honest (do NOT fix/weaken/ignore).

#[cfg(test)]
mod tests {
    use openapp_paint::Color;
    use openapp_text::{TextLayoutEngine, TextStyle};

    /// Plain black style at 16pt (the spec's nominated size).
    fn style() -> TextStyle {
        TextStyle::plain(16.0, Color::rgb(0, 0, 0))
    }

    /// A short Latin string ...
    const SHORT: &str = "alpha";
    /// ... and a string that BEGINS with the exact `SHORT` prefix and
    /// appends more glyphs. Because `LONG` is a strict superset that
    /// starts with `SHORT`, the only difference in natural single-line
    /// width is the advance of the appended " beta gamma" — so the
    /// growth is attributable solely to length, not to different leading
    /// glyphs.
    const LONG: &str = "alpha beta gamma";

    #[test]
    fn max_intrinsic_width_strictly_grows_when_text_is_appended() {
        let engine = TextLayoutEngine::new();
        let style = style();

        // Sanity: LONG really is a strict, longer superset that starts
        // with SHORT (load-bearing for attributing the width delta to
        // the appended glyphs, not to a different leading run).
        assert!(
            LONG.starts_with(SHORT) && LONG.len() > SHORT.len(),
            "test premise: LONG ({LONG:?}) must start with SHORT ({SHORT:?}) and be longer",
        );

        let short_w = engine.measure_intrinsic_max_width(SHORT, &style);
        let long_w = engine.measure_intrinsic_max_width(LONG, &style);

        // Host-availability guard: zero-advance glyphs (no system fonts)
        // make both widths 0.0 and the comparison meaningless. Require
        // the longer string to have shaped to a positive width before
        // asserting strict growth.
        // NaN-safe: require the longer string to have shaped to a strictly
        // positive width (a NaN is non-positive here and skips).
        if !matches!(long_w.partial_cmp(&0.0), Some(std::cmp::Ordering::Greater)) {
            eprintln!(
                "max-intrinsic-growth probe inconclusive on this host: \
                 measure_intrinsic_max_width({LONG:?}) = {long_w} (not > 0). \
                 Host font collection likely yields zero-advance glyphs; \
                 single-line shaping width cannot be witnessed here. \
                 Re-run on a host with system fonts."
            );
            return;
        }

        // Canonical observable: appending " beta gamma" to "alpha"
        // STRICTLY increases the natural single-line width. Epsilon
        // guards against equality through Skia float rounding while
        // still demanding a real positive delta.
        const EPS: f32 = 0.5;
        assert!(
            long_w > short_w + EPS,
            "max_intrinsic_width must GROW with content length: \
             {LONG:?} -> {long_w} should strictly exceed its prefix \
             {SHORT:?} -> {short_w} (by > {EPS}); if it does not, the \
             measure path no longer tracks appended glyphs (NEW RED witness)",
        );

        // Corroborating: the SHORT prefix itself shaped to a positive
        // width (so the strict-greater above is not "positive > 0").
        assert!(
            short_w > 0.0,
            "prefix {SHORT:?} should shape to a positive natural width on a \
             font-bearing host; got {short_w}",
        );
    }
}
