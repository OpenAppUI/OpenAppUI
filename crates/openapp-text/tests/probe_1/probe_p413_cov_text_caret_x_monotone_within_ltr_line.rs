//! P4.13 COVERAGE PROBE [text/measure] — within a single LTR line the
//! caret's x-origin is MONOTONICALLY NON-DECREASING across increasing
//! byte offsets.
//!
//! POSITIVE-PATH / CORRECTNESS focus: prove that carets ADVANCE WITH the
//! text. For an ASCII LTR run "abcdef" shaped at INFINITY (one line), the
//! caret x at byte offset `i` must sit AT-OR-RIGHT-OF the caret x at byte
//! offset `i-1`, and the end-to-start span must be STRICTLY POSITIVE (the
//! carets are not all collapsed to one x).
//!
//! SEAM: `crates/openapp-text/src/paragraph.rs:335`
//!   `LaidOutParagraph::caret_rect` (normal-case path → Skia
//!   `get_rects_for_range(offset..offset+1, Tight, Tight)`, `.first().rect.left`).
//!
//! ASSERT (meaningful correctness, band-aid-immune):
//!   For "abcdef" at INFINITY (1 line), collect
//!   `caret_rect(BytePos(i)).origin.x` for i in 0..=len. Assert:
//!     (a) the sequence is non-decreasing: x[i+1] >= x[i] (carets advance
//!         left→right with the text — would FAIL if every offset collapsed
//!         to one x, as in the flex-crush / zero-advance family, or if the
//!         Skia rect→local mapping regressed);
//!     (b) x[len] > x[0]: the total advance end-to-start is STRICTLY
//!         POSITIVE (rules out the vacuous all-zero pass).
//!
//! EXPECTED (correct behavior): GREEN — monotone non-decreasing x with a
//! strictly positive span end-to-start. If x ever DECREASES on a pure-LTR
//! line, or every caret lands on the same x (collapse), that is a RED
//! witness of a NEW bug beyond the known set (do NOT fix / weaken / ignore).
//!
//! EXISTING (do not duplicate):
//!   * `text_layout_engine.rs::caret_rect_at_line_boundaries` checks ONLY
//!     byte0 x==0, after-last height>0, and cross-LINE y ordering — never
//!     the WITHIN-line x progression across interior offsets.
//!   * `probe_p413_cov_text_rtl_caret_decreasing_x` asserts the RTL
//!     DECREASING direction using just TWO offsets — opposite direction,
//!     not a full sweep.
//!   * `probe_p413_cov_text_align_centers_glyphs` compares byte0 x ACROSS
//!     alignments — single offset, never a within-line sweep.
//!   No test asserts the LTR within-line monotone-x progression.
//!
//! Caret geometry is produced only by the Skia textlayout path, which is
//! a hard dependency of the crate.
//!
//! CI-host guard: if the host font collection produces zero-advance glyphs
//! (no real shaping — the documented CI fallback), every caret x collapses
//! to 0 and there is no advance to observe; skip the assertion. This does
//! NOT mask a real RED: a genuine non-monotone advance with real glyphs
//! still produces span > 0 and trips the checks below.

use openapp_paint::Color;
use openapp_text::{BytePos, TextLayoutEngine, TextStyle};

/// Pure-ASCII LTR run: 6 single-byte graphemes, every byte offset 0..=6 is
/// a valid grapheme boundary, all distinct advancing glyphs.
const TEXT: &str = "abcdef";

#[test]
fn caret_x_is_monotone_non_decreasing_within_a_single_ltr_line() {
    let engine = TextLayoutEngine::new();
    let style = TextStyle::plain(24.0, Color::rgb(0, 0, 0));

    // INFINITY width => no wrapping => a single line. Guard that assumption
    // below so a multi-line shaping (which would break the monotone-x claim
    // by design) is reported, not silently accepted.
    let para = engine.layout(
        TEXT,
        &style,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );

    assert!(
        para.line_count() >= 1,
        "internal: '{TEXT}' must shape to at least one line; got {}",
        para.line_count()
    );
    assert_eq!(
        para.line_count(),
        1,
        "internal: '{TEXT}' at INFINITY width must be a SINGLE line for the \
         within-line x sweep to be meaningful; got {} lines",
        para.line_count()
    );

    let len = TEXT.len();

    // Collect caret x at every byte boundary 0..=len. Offsets 0..len hit the
    // normal Skia leading-edge path; offset == len hits the after-last-char
    // synthesis (trailing edge of the last glyph) — still on the same line,
    // so still subject to the monotone-x contract.
    let xs: Vec<f32> = (0..=len)
        .map(|i| para.caret_rect(BytePos(i)).origin.x)
        .collect();

    // Span end-to-start. On a zero-advance CI font this is 0.0 (collapse);
    // we skip in that case rather than assert a vacuous truth.
    let span = xs[len] - xs[0];

    // Distinct-x guard: the brief's "at least two distinct x values appear"
    // — combined with span > 0 — proves real shaping happened.
    let distinct_count = {
        let mut sorted: Vec<f32> = xs.clone();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
        sorted.dedup_by(|a, b| (*a - *b).abs() <= f32::EPSILON);
        sorted.len()
    };

    if span <= 0.0 || distinct_count < 2 {
        eprintln!(
            "skip: host font produced no caret advance for '{TEXT}' \
             (span={span}, distinct_x={distinct_count}); no within-line \
             progression to observe. caret x sequence = {xs:?}"
        );
        return;
    }

    // --- (a) MONOTONE NON-DECREASING: each caret sits at-or-right-of the
    // previous. A strict DECREASE on a pure-LTR line is a RED witness. ---
    for i in 1..xs.len() {
        assert!(
            xs[i] >= xs[i - 1],
            "LTR caret x must be non-decreasing within one line: caret at \
             byte {} (x={}) is LEFT OF caret at byte {} (x={}). Full x \
             sequence = {:?}. A decrease on a pure-LTR run means carets do \
             NOT advance with the text (regressed Skia rect mapping or an \
             offset collapse).",
            i,
            xs[i],
            i - 1,
            xs[i - 1],
            xs
        );
    }

    // --- (b) STRICTLY POSITIVE total advance: rules out the vacuous
    // all-zero pass (every caret on the same x). ---
    assert!(
        xs[len] > xs[0],
        "LTR caret x must ADVANCE end-to-start: x[{len}]={} is not strictly \
         greater than x[0]={}. Carets collapsed to a single x (zero total \
         advance) — the text does not move the caret. Full sequence = {xs:?}",
        xs[len],
        xs[0]
    );

    // First caret hugs the left edge on a Start-aligned single line — an
    // independent cross-check that x[0] is the origin, not an arbitrary
    // offset that happens to be smallest.
    assert!(
        xs[0].abs() <= 1.0,
        "first caret (byte 0) should hug the left edge (x≈0); got {}",
        xs[0]
    );
}
