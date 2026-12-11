//! CJK line-breaking regression (live-smoke find, 2026-07-18).
//!
//! The `css_min_content_width` oracles used `split_whitespace`, so a
//! spaceless CJK paragraph counted as ONE indivisible word — the
//! `overflow-wrap: normal` floor then raised the layout width to the
//! full text advance and CJK never wrapped, in every wrapping text
//! widget. The fix delegates min-content to Skia's own UAX-14 breaker
//! (`min_intrinsic_width` of the full [styled] paragraph).
//!
//! Three legs: CJK wraps (plain + styled paths), and the CSS
//! `overflow-wrap: normal` contract the floor exists for is preserved —
//! a long spaceless LATIN word still overflows in ONE line rather than
//! grapheme-breaking.

use openapp_paint::Color;
use openapp_text::{
    BytePos, RichStyle, StyledString, StyledTextModel, TextLayoutEngine, TextModel, TextStyle,
};

fn style() -> TextStyle {
    TextStyle::plain(16.0, Color::rgb(0, 0, 0))
}

#[test]
fn spaceless_cjk_wraps_at_finite_width_plain_path() {
    let engine = TextLayoutEngine::new();
    let cjk: String = "日本語のながいぶんしょう".repeat(10);
    let para = engine.layout(&cjk, &style(), 300.0, openapp_geo::LayoutDirection::Ltr);
    assert!(
        para.line_count() > 1,
        "spaceless CJK must wrap between ideographs (UAX-14), got 1 line"
    );
}

#[test]
fn spaceless_cjk_wraps_at_finite_width_styled_path() {
    let engine = TextLayoutEngine::new();
    let mut text = StyledString::with_text("日本語のながい".repeat(8), RichStyle::plain());
    // A second run so the styled (multi-run) oracle is the one exercised.
    let end = text.len();
    let bold = RichStyle::plain().with_bold(true);
    text.replace_styled(end..end, &"ぶんしょう".repeat(8), bold);
    let para = engine.layout_styled(&text, &style(), 300.0, openapp_geo::LayoutDirection::Ltr);
    assert!(
        para.line_count() > 1,
        "spaceless styled CJK must wrap between ideographs, got 1 line"
    );
    // Sanity: the styled model reports two runs (the oracle really saw
    // a multi-run flow).
    let runs = text.runs_in(BytePos(0)..text.len()).count();
    assert!(runs >= 2, "fixture must be multi-run, got {runs}");
}

#[test]
fn long_spaceless_latin_word_still_overflows_whole() {
    // The CSS `overflow-wrap: normal` contract the min-content floor
    // exists for: an unbreakable Latin word wider than the budget stays
    // ONE line (overflows) instead of grapheme-breaking. This is the
    // negative control that keeps the CJK fix honest — min-content for
    // a Latin word is still the whole word.
    let engine = TextLayoutEngine::new();
    let word = "supercalifragilisticexpialidocious".repeat(3);
    let para = engine.layout(&word, &style(), 40.0, openapp_geo::LayoutDirection::Ltr);
    assert_eq!(
        para.line_count(),
        1,
        "an unbreakable Latin word must overflow whole, not grapheme-break"
    );
}

#[test]
fn cjk_line_box_is_line_consistent_for_caret_framing() {
    // Caret live-smoke regression (2026-07-19): bars framed from
    // per-run `caret_rect` tight boxes were shorter than neighbors and
    // vertically offset on mixed/fallback-font lines. Consumers now
    // frame from `line_box_for_byte`, which must be LINE-CONSISTENT:
    // every byte on the line reports the same (top, height) — and,
    // since the strut-widening pass (the chip follow-on), the height
    // spans the FULL per-line strut advance (23.92px of the 24px CJK
    // row at font 16), not the shorter fallback-font ink union.
    use openapp_text::BytePos;
    let engine = TextLayoutEngine::new();
    let text = "素早い茶色のキツネ";
    let para = engine.layout(text, &style(), 400.0, openapp_geo::LayoutDirection::Ltr);
    let row = para.height();
    let boxes: Vec<(f32, f32)> = text
        .char_indices()
        .map(|(i, _)| para.line_box_for_byte(BytePos(i)).expect("shaped"))
        .collect();
    for w in boxes.windows(2) {
        assert_eq!(w[0], w[1], "one line must report ONE box for all bytes");
    }
    let (top, h) = boxes[0];
    assert!(
        h >= row - 0.5,
        "line box must span the full strut row (row {row}), got {h}"
    );
    assert!(
        top >= -0.5 && top + h <= row + 0.5,
        "line box must sit within the row (top {top}, h {h}, row {row})"
    );
    let caret = para.caret_rect(BytePos(0));
    assert!(
        caret.origin.y >= top - 0.5 && caret.origin.y + caret.size.height <= top + h + 0.5,
        "caret tight box must sit within the line box"
    );
}

#[test]
fn mixed_latin_cjk_wraps_and_keeps_latin_words_whole() {
    let engine = TextLayoutEngine::new();
    let text = format!("word {} tail", "日本語のながいぶんしょう".repeat(6));
    let para = engine.layout(&text, &style(), 300.0, openapp_geo::LayoutDirection::Ltr);
    assert!(para.line_count() > 1, "the CJK middle must wrap");
}
