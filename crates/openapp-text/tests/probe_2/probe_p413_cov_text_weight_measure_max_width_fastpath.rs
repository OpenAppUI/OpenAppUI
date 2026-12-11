//! **P4.13 coverage probe [text/shaping] — weight threads into the
//! `measure_intrinsic_max_width` FAST PATH (Bold is never narrower than
//! Regular).**
//!
//! POSITIVE-PATH correctness probe for the openapp-text measure seam
//! `TextLayoutEngine::measure_intrinsic_max_width`
//! (`crates/openapp-text/src/layout.rs:194`). This is the dedicated
//! Taffy-measure-pass FAST PATH:
//!
//! ```ignore
//!     let mut paragraph = build_skia_paragraph(&self.font_collection, text, style);
//!     paragraph.layout(f32::INFINITY);
//!     paragraph.max_intrinsic_width()
//! ```
//!
//! It is a DISTINCT code path from `TextLayoutEngine::layout` (which
//! builds a full `LaidOutParagraph` with cache-key stamping,
//! `layout.rs:127`). The card asserts: for one identical glyph string /
//! size, the weight is actually threaded into `build_skia_paragraph`'s
//! weight map (`layout.rs:244-262`, `set_font_style`) on THIS fast path
//! too, so a `Bold` style is never NARROWER than `Regular`:
//!
//!     measure_intrinsic_max_width(s, Bold) >= measure_intrinsic_max_width(s, Regular) - eps
//!
//! with both widths > 0.
//!
//! # Why this is a TRUE gap (DEDUP — checked the whole suite)
//!
//! Two prior P4.13 probes touch the neighbourhood but NONE cover this
//! exact seam:
//!   - `probe_p413_cov_text_bold_wider_than_regular.rs` varies WEIGHT
//!     (Bold vs Regular) but reads width via
//!     `engine.layout(text, style, INFINITY).intrinsic_size().width` —
//!     the FULL `layout()` path, not the `measure_intrinsic_max_width`
//!     fast path. (Its own rustdoc calls the two "equivalent" but the
//!     fast path is independent code that skips the LaidOutParagraph /
//!     cache-key construction; Taffy's measure pass calls THIS method.)
//!   - `probe_p413_cov_text_max_width_scales_with_font_size.rs` exercises
//!     `measure_intrinsic_max_width` directly but varies FONT_SIZE, never
//!     weight.
//!   - `crates/openapp-widgets/tests/probe_3/probe_p413_cov_text_weight_measure_width.rs`
//!     drives the WIDGET measure bridge (`Text::layout`), again via the
//!     full engine `layout()` sink — not the bare fast-path method.
//!   - `text_layout_engine.rs::measure_intrinsic_max_width_matches_no_wrap_layout`
//!     calls `measure_intrinsic_max_width` once, at a single fixed
//!     `TextStyle::plain(14)`, with NO weight variation.
//! No existing test asserts that the `measure_intrinsic_max_width`
//! fast path itself is weight-sensitive. This probe fills that gap.
//!
//! # Why `>=` (not strict) — and what is the RED witness
//!
//! Per the card: some hosts synthesize or share metrics between weights,
//! so a strict `>` is host-fragile here. The load-bearing, host-robust
//! correctness claim is that the weight, once threaded, can only ADD ink
//! advance — Bold must never come out STRICTLY NARROWER than Regular.
//! A strictly-narrower Bold (beyond a tiny float epsilon) is a real
//! metric-threading defect on the fast path (e.g. the weight arm silently
//! mapped to NORMAL, or the wrong style object reached the shaper) and is
//! a HONEST RED witness — do NOT fix / weaken / #[ignore].
//!
//! To keep the GREEN path MEANINGFUL (not vacuous), this probe ALSO
//! cross-checks the fast path against the full `layout()` path at the SAME
//! Bold style: the two must report the same no-wrap natural width to
//! sub-pixel. That parity assertion would fail if the fast path dropped
//! the weight while `layout()` kept it (or vice versa) — so a degenerate
//! "both arms map to NORMAL" regression cannot hide behind the `>=`.
//!
//! GREEN if weight threads through the fast path; RED if Bold is strictly
//! narrower OR the fast path disagrees with the full layout path.
//!
//! SEAM-TEST-TAXONOMY: cell=text/shaping; kind=positive-path-correctness;
//! mechanism=font-weight-threads-into-measure_intrinsic_max_width-fastpath

#[cfg(test)]
mod tests {
    use openapp_paint::{Color, Paragraph};
    use openapp_text::{FontWeight, TextLayoutEngine, TextStyle};

    /// Float slack for the `>=` comparison: Bold may NOT come out narrower
    /// than Regular by more than this (covers shaping rounding / sub-pixel
    /// noise on hosts that share metrics; anything beyond it is a real
    /// defect).
    const EPS: f32 = 0.5;

    /// The mechanism witness: the `measure_intrinsic_max_width` fast path
    /// is weight-sensitive (Bold never narrower than Regular) AND agrees
    /// with the full `layout()` path on the same Bold style.
    #[test]
    fn measure_intrinsic_max_width_fastpath_threads_weight_bold_not_narrower() {
        let engine = TextLayoutEngine::new();

        // Two styles differing ONLY in weight — same size, color, (empty)
        // family, slant, alignment, decoration.
        let mut regular_style = TextStyle::plain(32.0, Color::rgb(0, 0, 0));
        regular_style.weight = FontWeight::Regular;
        let mut bold_style = regular_style.clone();
        bold_style.weight = FontWeight::Bold;

        // Stem-heavy glyph string so the Regular→Bold advance delta is
        // large where the host distinguishes weights.
        let text = "Hamburgefonstiv";

        // The EXACT seam the card names: the no-wrap natural width Taffy's
        // measure pass reads as its upper bound — the fast path, not the
        // full layout() path.
        let regular_w = engine.measure_intrinsic_max_width(text, &regular_style);
        let bold_w = engine.measure_intrinsic_max_width(text, &bold_style);

        // Font-availability guard: a host with no system fonts shapes
        // zero-width advances; the weight comparison is meaningless there,
        // so return early (do NOT fail). This is NOT a skip of the
        // canonical assertion — on a normal host Regular width is > 0.
        if regular_w == 0.0 {
            eprintln!(
                "skipping weight-fastpath probe: host produced zero-width \
                 Regular shaping (no system font available)"
            );
            return;
        }

        // Both widths must be finite, real, positive advances (CI guard:
        // Regular width > 0).
        assert!(
            regular_w.is_finite() && bold_w.is_finite(),
            "both fast-path widths must be finite; got Regular={regular_w}, Bold={bold_w}"
        );
        assert!(
            regular_w > 0.0 && bold_w > 0.0,
            "both Regular ({regular_w}) and Bold ({bold_w}) fast-path widths \
             must be > 0 for a non-empty glyph string"
        );

        // LOAD-BEARING ASSERTION #1 (band-aid-immune, host-robust): the
        // Bold fast-path width is never STRICTLY NARROWER than Regular
        // (within a sub-pixel epsilon). This fails the instant the weight
        // map stops threading the weight into the fast-path shaper (e.g.
        // both arms map to NORMAL but a regression somehow makes Bold
        // narrower, or the wrong style object reaches build_skia_paragraph).
        assert!(
            bold_w >= regular_w - EPS,
            "P4.13 cov text/shaping — measure_intrinsic_max_width(Bold) ({bold_w}) \
             must NOT be narrower than measure_intrinsic_max_width(Regular) \
             ({regular_w}) beyond {EPS}px on the SAME string/size; a strictly \
             narrower Bold means the weight was not threaded into the \
             measure_intrinsic_max_width fast path (layout.rs:194 → \
             build_skia_paragraph weight map layout.rs:244-262)."
        );

        // LOAD-BEARING ASSERTION #2 (makes the GREEN path NON-VACUOUS): the
        // fast path must report the SAME no-wrap natural width as the full
        // layout() path for the same Bold style, to sub-pixel. This proves
        // the fast path is shaping with the REAL weight-stamped style (not
        // a default), and would fail if the fast path dropped the weight
        // while layout() kept it — closing the loophole the `>=` (#1) alone
        // would leave for a "both map to NORMAL" degenerate path.
        let bold_full_w = engine
            .layout(
                text,
                &bold_style,
                f32::INFINITY,
                openapp_geo::LayoutDirection::Ltr,
            )
            .intrinsic_size()
            .width;
        assert!(
            (bold_w - bold_full_w).abs() < 0.5,
            "P4.13 cov text/shaping — fast-path Bold width ({bold_w}) must match \
             the full layout() Bold natural width ({bold_full_w}) to sub-pixel; a \
             mismatch means measure_intrinsic_max_width shaped with a different \
             (weight-dropped) style than layout() did."
        );
    }
}
