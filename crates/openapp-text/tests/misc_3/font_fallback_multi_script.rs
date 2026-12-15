//! §8.3 test #10 — multi-script paragraph renders without missing glyphs.
//!
//! Cross-card seam (SA19 #7): this test consumes
//! `TextLayoutEngine::with_font_collection(FontCollection)` — the
//! canonical production constructor that lands in P2.3 (Wave-1 sibling
//! of P2.4). When P2.4 is verified, P2.3 must be merged to main first
//! so this test compiles. No test-only helper exists; the seam is the
//! production path P2.7 / P2.8 widgets will consume in Wave 4.
//!
//! The `.notdef` detection relies on Skia's textlayout shaping output
//! (the only path that produces shaped glyphs in v0.1); skia-textlayout
//! is a hard dependency of the crate, so this always runs.

use openapp_paint::Color;
use openapp_text::{FontCollection, LaidOutParagraph, TextLayoutEngine, TextStyle};

/// §8.3 test #10 — multi-script paragraph renders without missing glyphs.
///
/// Render Latin + Cyrillic + Greek + Hebrew + Arabic + Devanagari +
/// Han + Hiragana + Katakana + Hangul + emoji in a single paragraph;
/// assert ZERO `.notdef` glyphs in the shaped output.
///
/// Detection method: [`LaidOutParagraph::notdef_glyph_count`] (SA19 #8)
/// walks Skia's `Paragraph::visit` glyph stream and counts glyph-id-0
/// (`.notdef`) occurrences. Glyph id 0 is `.notdef` per the OpenType
/// spec (true for every typeface).
///
/// Fallback path under test: [`FontCollection::with_default_chain`]
/// registers the macOS chain; the engine built with
/// [`TextLayoutEngine::with_font_collection`] tries each range's families
/// (those the host has) before the platform fallback, so no codepoint is left
/// as `.notdef`. Which face shapes a range is pinned by
/// `behav_font_fallback_chain_shapes`.
#[test]
fn multi_script_paragraph_has_zero_notdef_glyphs() {
    // Latin "Hello", Cyrillic "Привет", Greek "Γεια", Hebrew "שלום",
    // Arabic "مرحبا", Devanagari "नमस्ते", Han "你好", Hiragana
    // "こんにちは", Katakana "コンニチハ", Hangul "안녕", emoji "👋🌍".
    let multi_script = "Hello Привет Γεια שלום مرحبا नमस्ते 你好 \
                        こんにちは コンニチハ 안녕 👋🌍";

    let fc = FontCollection::with_default_chain();
    // SA19 #7 — production constructor lands in P2.3 (the
    // `TextLayoutEngine::with_font_collection(FontCollection)` seam).
    // No test helper required.
    let engine = TextLayoutEngine::with_font_collection(fc);
    let mut para: LaidOutParagraph = engine.layout(
        multi_script,
        &TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );

    // `notdef_glyph_count` takes `&mut self` per skia-safe 0.93's
    // `Paragraph::visit` FFI requirement (deviation from card §
    // "Public API items required" → see paragraph.rs doc-block).
    let notdef_count = para.notdef_glyph_count();
    let msg = format!(
        "multi-script paragraph produced {} .notdef glyphs; \
         FontCollection::with_default_chain failed to cover all scripts. \
         Text: {:?}",
        notdef_count, multi_script
    );
    // One-line assertion form (per AC #31 single-line grep pattern).
    assert_eq!(notdef_count, 0, "{}", msg);
}
