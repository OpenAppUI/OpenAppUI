//! Byte-unit round-trip contract between `caret_rect` (byte → x) and
//! `hit_test` (x → byte) on MULTI-BYTE text.
//!
//! Origin: CodeArea live smoke (2026-07-15) — clicking a word AFTER an
//! em-dash (`—`, 3 UTF-8 bytes / 1 UTF-16 unit) selected ~2 bytes short.
//! Skia's `getGlyphPositionAtCoordinate` returns a **UTF-16 code-unit
//! index**; treating it as a byte offset only works on pure ASCII, which is
//! why every prior gate passed. This spec pins the byte-unit contract for
//! both directions so the mismatch can never ship silently again.

use openapp_paint::Color;
use openapp_text::{BytePos, TextLayoutEngine, TextStyle};

fn shape(text: &str) -> openapp_text::LaidOutParagraph {
    let engine = TextLayoutEngine::new();
    let style = TextStyle::plain(13.0, Color::rgb(0, 0, 0)).with_font_family("Menlo".to_string());
    engine.layout(
        text,
        &style,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    )
}

/// caret_rect(byte) → x, then hit_test(x + ε) must return the SAME byte.
fn assert_roundtrip(text: &str, byte: usize, what: &str) {
    let para = shape(text);
    let r = para.caret_rect(BytePos(byte));
    let hit = para
        .hit_test(openapp_geo::space::Point::new(
            r.origin.x + 1.0,
            r.origin.y + r.size.height / 2.0,
        ))
        .unwrap_or_else(|| panic!("hit_test missed the line for {what}"));
    assert_eq!(
        hit, byte,
        "{what}: caret_rect({byte}) placed x={}, but hit_test at that x returned byte {hit} \
         (a UTF-16/UTF-8 unit mismatch shifts every position after a multi-byte scalar)",
        r.origin.x
    );
}

#[test]
fn ascii_control_roundtrips() {
    let text = "/// Item 3 - generated demo content.";
    assert_roundtrip(text, text.find("generated").unwrap(), "ascii 'generated'");
}

#[test]
fn word_after_an_em_dash_roundtrips() {
    // The live-smoke line: em-dash = 3 bytes, 1 UTF-16 unit.
    let text = "/// Item 3 — generated demo content.";
    assert_roundtrip(
        text,
        text.find("generated").unwrap(),
        "post-em-dash 'generated'",
    );
}

/// Round-trip consistency alone can't catch BOTH APIs being shifted by the
/// same wrong unit — pin the ABSOLUTE geometry: in a monospace face, the
/// caret x of a byte offset is (visual column) × (single-char advance),
/// regardless of how many bytes the preceding scalars occupy.
#[test]
fn caret_rect_x_is_column_based_after_an_em_dash() {
    openapp_text::test_font::install_test_font(); // dev-05b: bundled faces, host-independent
    let text = "/// Item 3 — generated demo content.";
    let para = shape(text);
    let advance = para.caret_rect(BytePos(1)).origin.x; // one ASCII column
    assert!(advance > 1.0, "sanity: positive advance");
    // "/// Item 3 — " is 13 VISUAL columns (em-dash = 1 column in Menlo),
    // but 15 bytes. A byte-as-UTF-16 shift would put 'g' at 15 columns.
    let g = text.find("generated").unwrap();
    let x = para.caret_rect(BytePos(g)).origin.x;
    let cols = x / advance;
    assert!(
        (cols - 13.0).abs() < 0.5,
        "caret_rect(byte of 'g') must sit at visual column 13, got {cols:.2} \
         (15.0 would mean byte offsets are being consumed as UTF-16 units)"
    );
}

/// selection_rects must agree with caret_rect about where a byte range
/// sits — on a line where an em-dash is GLUED to a word (the live-smoke
/// edited line), the selection band appeared shifted +1 column.
#[test]
fn selection_rects_align_with_caret_rects_after_a_glued_em_dash() {
    let text = "/// Item 4 —erated demo content.";
    let para = shape(text);
    let w = text.find("content").unwrap();
    let rects = para.selection_rects(w..w + 7);
    assert_eq!(rects.len(), 1, "one line, one rect");
    let left = rects[0].origin.x;
    let right = left + rects[0].size.width;
    let caret_l = para.caret_rect(BytePos(w)).origin.x;
    let caret_r = para.caret_rect(BytePos(w + 7)).origin.x;
    assert!(
        (left - caret_l).abs() < 0.6 && (right - caret_r).abs() < 0.6,
        "selection band [{left:.1}..{right:.1}] must match caret rects \
         [{caret_l:.1}..{caret_r:.1}] for the same byte range"
    );
}

#[test]
fn hit_test_roundtrips_on_the_glued_em_dash_line() {
    let text = "/// Item 4 —erated demo content.";
    assert_roundtrip(text, text.find("content").unwrap(), "glued-dash 'content'");
    assert_roundtrip(
        text,
        text.find("content").unwrap() + 3,
        "glued-dash mid-'content'",
    );
}

#[test]
fn word_after_emoji_roundtrips() {
    // Emoji = 4 bytes, TWO UTF-16 units (surrogate pair) — catches a
    // "count chars, not UTF-16 units" half-fix.
    let text = "let x = \u{1F980} + crab;";
    assert_roundtrip(text, text.find("crab").unwrap(), "post-emoji 'crab'");
}
