//! SYNTHESIS probe — resolve the Q3(unshaped-collapse) vs Q4(paragraph-truncation)
//! tension for the exact playground seed at the editor's 409px width, using ONLY
//! the public / doc-hidden accessor surface (skia_paragraph is pub(crate)).
//!
//! DECISIVE QUESTION: are logical lines 3 (Korean [221..301)) and 4 (Emoji
//! [302..322)) laid out at all?
//!   * glyph_boxes_for_test(start,end) = Skia get_rects_for_range (the RELIABLE
//!     byte->coord oracle). If it returns boxes for the Korean/Emoji spans, the
//!     glyphs SHAPED and the lines EXIST -> fix is in MAPPING.
//!     If it returns EMPTY for them, either the glyphs are .notdef/unshaped OR
//!     the lines were truncated.
//!   * caret_rect(byte) for a Korean/Emoji byte: if it gives a y BELOW the
//!     Japanese block, a band exists; if it collapses onto the Japanese band
//!     (~y 93..116), the line has no distinct band.
//!   * line_count() vs the 5 logical lines (Japanese wraps -> >=6 visual rows;
//!     if Korean/Emoji have bands the count is >=8).

use openapp_paint::Color;
use openapp_text::{BytePos, TextLayoutEngine, TextStyle};

const SEED: &str = "English: The quick brown fox jumps over the lazy dog.\n中文 (Simplified Chinese): 敏捷的棕色狐狸跳过了那只懒狗。\n日本語 (Japanese): 素早い茶色のキツネが怠け者の犬を飛び越えます。\n한국어 (Korean): 빠른 갈색 여우가 게으른 개를 뛰어넘습니다.\nEmoji: 🦊 🐕 ✨";

#[test]
fn synth_are_korean_and_emoji_lines_laid_out() {
    let eng = TextLayoutEngine::new();
    let para = eng.layout(
        SEED,
        &TextStyle::plain(14.0, Color::rgb(0, 0, 0)),
        409.0,
        openapp_geo::LayoutDirection::Ltr,
    );

    assert_eq!(SEED.len(), 322, "seed byte len");
    let korean = 221usize..301usize;
    let emoji = 302usize..322usize;
    let japanese_tail = 129usize..220usize;

    eprintln!("=== line_count() = {} ===", para.line_count());

    // Oracle boxes per logical span
    let boxes_of = |r: &std::ops::Range<usize>| -> Vec<(f32, f32, f32, f32)> {
        para.glyph_boxes_for_test(r.start, r.end)
    };
    let jp = boxes_of(&japanese_tail);
    let ko = boxes_of(&korean);
    let em = boxes_of(&emoji);
    let miny = |v: &[(f32, f32, f32, f32)]| v.iter().map(|b| b.1).fold(f32::INFINITY, f32::min);
    let maxy = |v: &[(f32, f32, f32, f32)]| v.iter().map(|b| b.3).fold(f32::NEG_INFINITY, f32::max);
    eprintln!(
        "oracle boxes: japanese_tail={} y[{:.2}..{:.2}]  korean={} y[{:.2}..{:.2}]  emoji={} y[{:.2}..{:.2}]",
        jp.len(), miny(&jp), maxy(&jp),
        ko.len(), miny(&ko), maxy(&ko),
        em.len(), miny(&em), maxy(&em),
    );

    // caret_rect y-band for a representative byte on each line
    let cr = |b: usize| -> (f32, f32, f32) {
        let r = para.caret_rect(BytePos(b));
        (r.origin.x, r.origin.y, r.origin.y + r.size.height)
    };
    // byte 187 = Japanese '者' (from Q2/Q3), 221 = Korean start, 302 = Emoji start, 322 = doc end
    for &b in &[187usize, 221, 260, 302, 315, 322] {
        let (x, t, bot) = cr(b);
        eprintln!("caret_rect(byte {b}) x={x:.2} y[{t:.2}..{bot:.2}]");
    }

    // line_box_for_byte for the same bytes (the collapse witness)
    for &b in &[187usize, 221, 302] {
        match para.line_box_for_byte(BytePos(b)) {
            Some((top, bottom)) => eprintln!("line_box_for_byte({b}) = [{top:.2}..{bottom:.2}]"),
            None => eprintln!("line_box_for_byte({b}) = None"),
        }
    }

    // line_range coverage of Korean/Emoji
    let lc = para.line_count();
    let mut max_covered = 0usize;
    for i in 0..lc {
        let r = para.line_range(i);
        eprintln!("line_range({i}) = {:?}", r);
        max_covered = max_covered.max(r.end);
    }
    eprintln!("=== max byte covered by any line_range = {max_covered} ===");

    // ---- CONTRACT: every logical line must be laid out below the one above ----
    // Distinguish the two theories via the ORACLE. If the Korean/Emoji spans have
    // ZERO oracle boxes, they did not shape into visible geometry.
    let korean_has_geometry = !ko.is_empty();
    let emoji_has_geometry = !em.is_empty();

    // If they DO have geometry, then their y must be strictly below the Japanese
    // block (mapping bug). If they have NO geometry, layout produced nothing for
    // them (truncation OR unshaped .notdef).
    if korean_has_geometry {
        // Compared by box CENTRE: a tight glyph box spans its face's full
        // ascent..descent, which overhangs R15's 1.2 em row (more for the CJK
        // fallback faces), so the raw boxes of consecutive rows overlap by a
        // px or more; the half-leading-centred box centre stays in its row.
        let min_centre = |v: &[(f32, f32, f32, f32)]| {
            v.iter()
                .map(|b| (b.1 + b.3) / 2.0)
                .fold(f32::INFINITY, f32::min)
        };
        let max_centre = |v: &[(f32, f32, f32, f32)]| {
            v.iter()
                .map(|b| (b.1 + b.3) / 2.0)
                .fold(f32::NEG_INFINITY, f32::max)
        };
        assert!(
            min_centre(&ko) > max_centre(&jp),
            "Korean geometry exists but sits at/above Japanese -> MAPPING bug (rows exist, mis-assigned)"
        );
    }

    assert!(
        korean_has_geometry && emoji_has_geometry,
        "NO ORACLE GEOMETRY for Korean(boxes={}) / Emoji(boxes={}): lines 3-4 produced no visible glyph boxes at width 409 (max line_range end={max_covered}). Either Skia truncated the paragraph or the glyphs shaped to .notdef; EITHER WAY the byte->visual-row mapping has no lower band to bind Korean/Emoji clicks to, so a click at y~108 (inside the ~116px Japanese-terminal height) resolves to the Japanese wrap row (byte 187). ROOT is at/below the paragraph LAYOUT+geometry seam, upstream of hit_test/caret.",
        ko.len(), em.len()
    );
}
