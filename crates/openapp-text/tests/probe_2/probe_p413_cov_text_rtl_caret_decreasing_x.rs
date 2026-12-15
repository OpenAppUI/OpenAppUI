//! P4.13 COVERAGE PROBE [text/shaping] — RTL (Hebrew/Arabic) caret &
//! selection geometry is laid out RIGHT-TO-LEFT.
//!
//! POSITIVE-PATH / CORRECTNESS focus: prove that for a pure-RTL word the
//! bidi reorder is actually applied at the geometry seam —
//! `caret_rect(BytePos)` x DECREASES as the logical byte offset
//! INCREASES (visual order is reversed), and the full-range
//! `selection_rects` cover positive width.
//!
//! SEAM: `crates/openapp-text/src/paragraph.rs`
//!   - `LaidOutParagraph::caret_rect` (:335) → Skia
//!     `get_rects_for_range(offset..offset+1, Tight, Tight)` (the LEADING
//!     edge of the glyph at `offset`).
//!   - `LaidOutParagraph::selection_rects` (:429) → Skia
//!     `get_rects_for_range(start..end, ...)`.
//!
//! ASSERT (meaningful correctness, band-aid-immune):
//!   For a pure-Hebrew (fallback Arabic) word shaped at INF:
//!   take `caret_rect` at an EARLY grapheme byte offset and a LATER
//!   grapheme byte offset. For an RTL run the LATER offset's `rect.x` is
//!   STRICTLY LESS THAN the EARLIER offset's `rect.x` (x decreases as the
//!   logical index advances — the visual run is reversed). Also
//!   `selection_rects(0..len)` returns >= 1 rect with total width > 0.
//!
//! EXPECTED: GREEN if Skia applies bidi (RTL caret x decreases with
//! logical offset; selection covers positive width). If the caret x
//! INCREASES (LTR direction) for a pure-RTL string, that is a RED witness
//! of broken/absent bidi reordering in the v0.1 shaper.
//!
//! DEDUP: `text_layout_engine.rs::caret_rect_at_line_boundaries` and
//! `::selection_rects_spans_multiple_lines` exercise ONLY ASCII/Latin
//! (LTR) and never assert x-direction. `font_fallback_multi_script.rs`
//! asserts only `.notdef` glyph count, never rect geometry. No RTL
//! caret/selection geometry test exists anywhere.
//!
//! The geometry is produced only by the Skia textlayout path, a hard
//! dependency of the crate. CI-host guard: if the RTL word shapes to zero-width glyphs
//! (no system RTL font), skip the direction assertion (mirrors the
//! `line_count < 3` skip in
//! `text_layout_engine.rs::hit_test_finds_byte_offset_on_each_line`).

use openapp_paint::Color;
use openapp_text::{BytePos, LaidOutParagraph, TextLayoutEngine, TextStyle};

/// Collect ascending grapheme byte offsets (codepoint boundaries — each
/// Hebrew/Arabic letter is a single codepoint, so these ARE valid
/// grapheme boundaries) for `text`.
fn codepoint_offsets(text: &str) -> Vec<usize> {
    text.char_indices().map(|(i, _)| i).collect()
}

#[test]
fn rtl_caret_x_decreases_with_logical_offset_and_selection_has_width() {
    let engine = TextLayoutEngine::new();
    let style = TextStyle::plain(24.0, Color::rgb(0, 0, 0));

    // Pure-Hebrew word "שלום" (shalom). Primary RTL probe string.
    // Arabic "مرحبا" (marhaba) is the fallback if Hebrew is unavailable.
    let hebrew = "שלום";
    let arabic = "مرحبا";

    // Pick whichever pure-RTL word actually shapes to non-zero width on
    // this host (CI may lack one RTL font but have the other). If neither
    // shapes (no RTL font at all), skip the direction assertion but still
    // exercise the API contract.
    let candidates = [hebrew, arabic];
    let mut chosen: Option<(&str, LaidOutParagraph)> = None;
    for word in candidates {
        let para = engine.layout(
            word,
            &style,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        );
        // A shaped RTL run covers positive selection width. Use the full
        // range's selection_rects total width as the "did this host shape
        // real glyphs?" guard.
        let total_w: f32 = para
            .selection_rects(0..word.len())
            .iter()
            .map(|r| r.size.width)
            .sum();
        if total_w > 0.0 {
            chosen = Some((word, para));
            break;
        }
    }

    let (word, para) = match chosen {
        Some(v) => v,
        None => {
            // CI host without ANY RTL font: glyphs collapse to zero-width
            // advances. Skip the direction assertion; the API contract was
            // still exercised (layout + selection_rects did not panic).
            eprintln!(
                "skip: no RTL font on this host (Hebrew + Arabic both shaped \
                 to zero width); direction assertion not exercised"
            );
            return;
        }
    };

    // --- Selection covers positive width (always assertable once chosen). ---
    let sel = para.selection_rects(0..word.len());
    assert!(
        !sel.is_empty(),
        "selection_rects(0..{}) for RTL {:?} returned no rects",
        word.len(),
        word
    );
    let total_w: f32 = sel.iter().map(|r| r.size.width).sum();
    assert!(
        total_w > 0.0,
        "selection_rects for RTL {:?} must cover positive total width; got {}",
        word,
        total_w
    );

    // --- RTL direction: caret x DECREASES as logical offset INCREASES. ---
    // Take the caret at an EARLY grapheme offset and a LATER grapheme
    // offset (both valid boundaries, both < text.len() so we hit the
    // normal Skia leading-edge path, not the after-last-char synthesis).
    let offsets = codepoint_offsets(word);
    assert!(
        offsets.len() >= 3,
        "internal: RTL word {:?} must have >= 3 codepoints to compare \
         early vs late caret x; got {}",
        word,
        offsets.len()
    );

    // Early = the SECOND codepoint boundary (skip offset 0, which can be
    // the line's reordered run edge); Late = the SECOND-TO-LAST boundary
    // (strictly later in logical order, still an interior glyph).
    let early_off = offsets[1];
    let late_off = offsets[offsets.len() - 2];
    assert!(
        early_off < late_off,
        "internal: early_off {} must be logically before late_off {}",
        early_off,
        late_off
    );

    let early = para.caret_rect(BytePos(early_off));
    let late = para.caret_rect(BytePos(late_off));

    // Band-aid-immune correctness assertion: for an RTL visual run the
    // glyph drawn LATER in logical order sits to the LEFT, so the caret's
    // x at the later byte offset is STRICTLY LESS than at the earlier one.
    assert!(
        late.origin.x < early.origin.x,
        "RTL bidi NOT applied: for pure-RTL {:?}, caret x at LATER logical \
         offset {} (x={}) should be STRICTLY LEFT of (< ) caret x at EARLIER \
         offset {} (x={}). x increasing means the v0.1 shaper laid the run \
         out LEFT-TO-RIGHT (broken/absent bidi reordering). selection total \
         width = {}",
        word,
        late_off,
        late.origin.x,
        early_off,
        early.origin.x,
        total_w
    );
}
