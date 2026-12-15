//! **P2 pagination — `LaidOutParagraph::line_box` per-line geometry accessor.**
//!
//! P2 pagination splits a paragraph at line granularity: the block-tier splitter
//! walks visual lines `0..line_count()` and sums each line's `(top, height)` box
//! to find the largest prefix whose cumulative bottom fits the remaining column
//! height. [`LaidOutParagraph::line_box`] is that per-line geometry source. These
//! witnesses pin its contract:
//!
//! * **Coherence** — `line_box(i)` reports the SAME box as
//!   `line_box_for_byte(line_range(i).start)` (the existing byte-keyed accessor
//!   the painted caret + damage sliver already trust), within `0.01`px, on both a
//!   plain wrapped-Latin doc AND the multi-script SEED corpus (whose dropped tail
//!   drives the [`SyntheticGeometry`] path — a `line_box` that skipped that path
//!   would disagree with the caret on CJK/emoji docs).
//! * **Tiling** — the bottom of line `i` (`top + height`) meets the top of line
//!   `i + 1` within epsilon: the boxes stack with no overlap or gap.
//! * **Bounded last line** — the last line's bottom fits inside the paragraph's
//!   laid-out height, and is strictly positive for a non-empty paragraph.
//! * **Monotonic tops** — line tops strictly increase down the paragraph.
//! * **Empty paragraph** — an unshaped paragraph (`line_count() == 0`) answers
//!   ANY index with the graceful `(0.0, 0.0)` fallback, no panic.
//!
//! Font-flakiness guard (mirrors the sibling wrap witnesses): geometry
//! assertions skip on a fontless host (zero-advance shaping).

use openapp_paint::{Color, Paragraph as _};
use openapp_text::{BytePos, LaidOutParagraph, TextLayoutEngine, TextStyle};

/// A long single logical LATIN line that soft-wraps into many visual rows at a
/// narrow width (all one script, no synthetic tail — the reliable Skia path).
const LATIN: &str = "The quick brown fox jumps over the lazy dog while the industrious beaver diligently constructs an elaborate dam across the babbling brook near the ancient oak, and meanwhile several curious squirrels gather acorns for the impending winter season ahead.";

/// The multi-script editor seed (mirrors `text-playground`'s `SEED_TEXTAREA`,
/// reused from `behav_caret_row_from_true_glyph.rs`): mixes Latin / Chinese /
/// Japanese / Korean / Emoji so its tail can hit Skia's rect-enumeration cascade
/// and exercise the synthetic-geometry path.
const SEED: &str = "English: The quick brown fox jumps over the lazy dog.\n中文 (Simplified Chinese): 敏捷的棕色狐狸跳过了那只懒狗。\n日本語 (Japanese): 素早い茶色のキツネが怠け者の犬を飛び越えます。\n한국어 (Korean): 빠른 갈색 여우가 게으른 개를 뛰어넘습니다.\nEmoji: 🦊 🐕 ✨";

/// Coherence tolerance: `line_box` and `line_box_for_byte` derive the box from
/// the SAME line metric via the SAME `(baseline - ascent, ascent + descent)`
/// arithmetic, so agreement is expected to be exact; `0.01`px absorbs only the
/// f64→f32 cast noise while still catching a whole-row (>= one advance, ~14px)
/// disagreement.
const COHERE_EPS: f32 = 0.01;

/// Tiling / last-line tolerance: consecutive boxes abut; a sub-pixel slack
/// absorbs cast noise + any font line-gap rounding without admitting a full-row
/// gap.
const TILE_EPS: f32 = 1.0;

fn shape(text: &str, width: f32) -> LaidOutParagraph {
    let engine = TextLayoutEngine::new();
    let style = TextStyle::plain(14.0, Color::rgb(0, 0, 0));
    engine.layout(text, &style, width, openapp_geo::LayoutDirection::Ltr)
}

fn host_has_real_font(para: &LaidOutParagraph) -> bool {
    let w = para.intrinsic_size().width;
    let h = para.caret_rect(BytePos(0)).size.height;
    w > 0.0 && h > 0.0
}

/// Assert `line_box(i)` equals `line_box_for_byte(line_range(i).start)` for every
/// visual line, within `COHERE_EPS`.
fn assert_coherent(para: &LaidOutParagraph, corpus: &str, ctx: &str) {
    let n = para.line_count();
    assert!(n >= 1, "{ctx}: expected >= 1 shaped line (got {n})");
    for i in 0..n {
        let start = para.line_range(i).start;
        let by_byte = para.line_box_for_byte(BytePos(start)).unwrap_or_else(|| {
            panic!("{ctx}: line_box_for_byte({start}) returned None for line {i}")
        });
        let by_line = para.line_box(i);
        assert!(
            (by_line.0 - by_byte.0).abs() < COHERE_EPS
                && (by_line.1 - by_byte.1).abs() < COHERE_EPS,
            "{ctx}: line_box({i}) = {by_line:?} disagrees with \
             line_box_for_byte(line_range({i}).start = {start}) = {by_byte:?} \
             (Δtop={:.3}, Δheight={:.3}). The per-line accessor must report the \
             SAME box the byte-keyed accessor (which the painted caret trusts) \
             does — otherwise pagination splits a paragraph on a different visual \
             row than the user sees. Corpus len={}.",
            (by_line.0 - by_byte.0).abs(),
            (by_line.1 - by_byte.1).abs(),
            corpus.len(),
        );
    }
}

// ---------------------------------------------------------------------------
// Coherence — plain wrapped Latin (the reliable Skia path, no synthetic tail).
// ---------------------------------------------------------------------------
#[test]
fn line_box_coherent_with_byte_accessor_latin() {
    let para = shape(LATIN, 180.0);
    if !host_has_real_font(&para) {
        eprintln!("skip: fontless host");
        return;
    }
    assert!(
        para.line_count() >= 4,
        "internal: LATIN must soft-wrap into >= 4 visual rows (got {})",
        para.line_count()
    );
    assert_coherent(&para, LATIN, "LATIN@180");
}

// ---------------------------------------------------------------------------
// Coherence — multi-script SEED (drives the synthetic-geometry path; both
// accessors must consult it identically). Swept over widths so at least one
// exercises genuine multi-row wrapping.
// ---------------------------------------------------------------------------
#[test]
fn line_box_coherent_with_byte_accessor_multiscript() {
    let widths = [409.0, 450.0, 300.0];
    let mut asserted = false;
    for &w in &widths {
        let para = shape(SEED, w);
        if !host_has_real_font(&para) {
            eprintln!("skip: fontless host");
            return;
        }
        assert!(
            para.line_count() >= 5,
            "internal: SEED at width {w} must lay out as >= 5 visual rows (got {})",
            para.line_count()
        );
        assert_coherent(&para, SEED, &format!("SEED@{w}"));
        asserted = true;
    }
    assert!(asserted, "internal: no width asserted");
}

// ---------------------------------------------------------------------------
// Tiling + monotonic tops + bounded last line — plain wrapped Latin.
// ---------------------------------------------------------------------------
#[test]
fn line_box_tiles_monotonic_and_bounded_latin() {
    let para = shape(LATIN, 180.0);
    if !host_has_real_font(&para) {
        eprintln!("skip: fontless host");
        return;
    }
    let n = para.line_count();
    assert!(
        n >= 4,
        "internal: LATIN must soft-wrap into >= 4 visual rows (got {n})"
    );

    // Monotonic tops: strictly increasing down the paragraph.
    for i in 1..n {
        let prev = para.line_box(i - 1).0;
        let cur = para.line_box(i).0;
        assert!(
            cur > prev,
            "LATIN: line tops not strictly increasing: line {}.top = {prev:.2} \
             >= line {}.top = {cur:.2}",
            i - 1,
            i
        );
    }

    // Tiling: bottom of line i meets top of line i+1 within TILE_EPS.
    for i in 0..n - 1 {
        let (top_i, h_i) = para.line_box(i);
        let bottom_i = top_i + h_i;
        let top_next = para.line_box(i + 1).0;
        assert!(
            (bottom_i - top_next).abs() < TILE_EPS,
            "LATIN: line {i} bottom ({bottom_i:.2}) does not meet line {} top \
             ({top_next:.2}) within {TILE_EPS}px — the per-line boxes overlap or \
             leave a gap (Δ={:.3}).",
            i + 1,
            (bottom_i - top_next).abs(),
        );
    }

    // Bounded last line: bottom fits inside the paragraph height, strictly > 0.
    let (last_top, last_h) = para.line_box(n - 1);
    let last_bottom = last_top + last_h;
    let height = para.height();
    assert!(
        last_bottom > 0.0,
        "LATIN: last line bottom ({last_bottom:.2}) must be > 0 for a non-empty \
         paragraph"
    );
    assert!(
        last_bottom <= height + 0.5,
        "LATIN: last line bottom ({last_bottom:.2}) exceeds paragraph height \
         ({height:.2}) + 0.5 — the summed line boxes overrun the laid-out height"
    );
}

// ---------------------------------------------------------------------------
// Empty / unshaped paragraph — any index answers with the graceful fallback,
// no panic (line_count() == 0).
// ---------------------------------------------------------------------------
#[test]
fn line_box_empty_paragraph_graceful_fallback() {
    let para = LaidOutParagraph::new_empty();
    assert_eq!(para.line_count(), 0, "new_empty must report 0 lines");
    assert_eq!(
        para.line_box(0),
        (0.0, 0.0),
        "empty paragraph line_box(0) must be the (0.0, 0.0) fallback"
    );
    // Any out-of-range index is also safe (no panic, same fallback).
    assert_eq!(
        para.line_box(7),
        (0.0, 0.0),
        "empty paragraph line_box(7) must be the (0.0, 0.0) fallback"
    );
}
