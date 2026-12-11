//! **Empty-line synthetic band (engine-level contract witness).**
//!
//! These tests encode the CORRECT CONTRACT — NOT current code behavior. They
//! pin the fix for a user-reported, live-reproduced bug: in the multi-script
//! text-playground seed, pressing Enter at the end of the Korean line creates an
//! EMPTY logical line, but that empty line is DEAD — clicking it does not place
//! the caret in it, the caret for its byte paints on the Emoji row, and typing
//! goes into the Emoji line.
//!
//! ## Root cause (the layer these witnesses pin)
//!
//! The multi-script seed trips Skia's `get_rects_for_range` / `get_line_metrics`
//! rect-enumeration cascade, so `openapp-text` rebuilds the dropped tail's
//! geometry from the PAINT path (`Paragraph::visit`) into synthetic visual
//! bands (see `synthetic_geometry`). Bands are built from PAINTED GLYPH
//! positions — but an EMPTY logical line has NO glyphs, so it produced NO band
//! and its `\n` byte was folded (byte-contiguity) into the NEXT band's start.
//! Every query (`line_count`, `line_range`, `hit_test`, `caret_rect`,
//! `line_box_for_byte`) consults that band table, so the single construction gap
//! broke click + caret + typing on the empty line.
//!
//! ## The seed
//!
//! `SEED_EMPTY_AFTER_KOREAN` is the text-playground SEED with the empty logical
//! line inserted after the Korean line (what pressing Enter at the Korean line's
//! end produces). Byte 302 is the empty line's `\n` — its own logical line
//! `302..303`; byte 303 begins the Emoji line.
//!
//! ## The RAW SKIA oracle
//!
//! Skia's raw line metrics lay the empty row out CORRECTLY even in the blind
//! tail (a `start=end width=0.0` row with its own baseline between the Korean
//! and Emoji rows). Its metric indices are UTF-16 code units (NOT UTF-8 bytes),
//! so we compare only the raw ROW COUNT against the engine's `line_count`.

use openapp_paint::{Color, Paragraph as _};
use openapp_text::{hit_test_paragraph, BytePos, LaidOutParagraph, TextLayoutEngine, TextStyle};

const FONT_SIZE: f32 = 14.0;
const WRAP_WIDTH: f32 = 409.0;

/// The text-playground SEED with an EMPTY logical line inserted after the Korean
/// line (what Enter at the end of the Korean line produces). Byte 302 is the
/// empty line's `\n`.
fn seed_empty_after_korean() -> String {
    "English: The quick brown fox jumps over the lazy dog.\n\
     中文 (Simplified Chinese): 敏捷的棕色狐狸跳过了那只懒狗。\n\
     日本語 (Japanese): 素早い茶色のキツネが怠け者の犬を飛び越えます。\n\
     한국어 (Korean): 빠른 갈색 여우가 게으른 개를 뛰어넘습니다.\n\
     \n\
     Emoji: 🦊 🐕 ✨"
        .to_string()
}

/// A DOUBLE empty-line variant: two empty logical lines between Korean and
/// Emoji (`...습니다.\n\n\nEmoji...`). Each must get its OWN distinct band.
fn seed_double_empty_after_korean() -> String {
    "English: The quick brown fox jumps over the lazy dog.\n\
     中文 (Simplified Chinese): 敏捷的棕色狐狸跳过了那只懒狗。\n\
     日本語 (Japanese): 素早い茶色のキツネが怠け者の犬を飛び越えます。\n\
     한국어 (Korean): 빠른 갈색 여우가 게으른 개를 뛰어넘습니다.\n\
     \n\
     \n\
     Emoji: 🦊 🐕 ✨"
        .to_string()
}

fn engine_layout(text: &str, wrap: f32) -> LaidOutParagraph {
    let style = TextStyle::plain(FONT_SIZE, Color::rgb(0, 0, 0));
    TextLayoutEngine::new().layout(text, &style, wrap, openapp_geo::LayoutDirection::Ltr)
}

/// The RAW Skia visual-row count for `text` at `wrap` — the reliable ground
/// truth for how many rows (including the glyphless empty row) the paragraph
/// occupies. Skia's line metrics are NOT subject to the coordinate cascade for
/// the row COUNT (only the per-rect enumeration is blind), so the row count is
/// trustworthy even for the multi-script tail; the RAW probe confirmed the empty
/// row is present as a `width=0.0` metric.
fn raw_skia_line_count(text: &str, wrap: f32) -> usize {
    use skia_safe::textlayout::{
        FontCollection, ParagraphBuilder, ParagraphStyle, TextStyle as Sk,
    };
    use skia_safe::FontMgr;
    let mut fc = FontCollection::new();
    fc.set_default_font_manager(FontMgr::new(), None);
    let mut ps = ParagraphStyle::new();
    let mut ts = Sk::new();
    ts.set_font_size(FONT_SIZE);
    ps.set_text_style(&ts);
    let mut b = ParagraphBuilder::new(&ps, &fc);
    b.add_text(text);
    let mut p = b.build();
    p.layout(wrap);
    p.get_line_metrics().len()
}

/// Byte index of the char boundary strictly after `byte` in `s`.
fn next_char_byte(s: &str, byte: usize) -> usize {
    let mut i = byte + 1;
    while i < s.len() && !s.is_char_boundary(i) {
        i += 1;
    }
    i.min(s.len())
}

/// True glyph box `(left, top, right, bottom)` of the scalar starting at `byte`,
/// or `None` for a `\n` / a byte with no geometry.
fn glyph_box(para: &LaidOutParagraph, text: &str, byte: usize) -> Option<(f32, f32, f32, f32)> {
    let end = next_char_byte(text, byte);
    para.glyph_boxes_for_test(byte, end).into_iter().next()
}

/// The last content byte (before the terminating `\n`) of the Korean logical
/// line in the single-empty seed. The Korean `\n` is at 301; the line runs
/// 221..301, so its last char boundary is < 301.
fn korean_last_byte(text: &str) -> usize {
    // Korean `\n` at 301; step back to the last char boundary before it.
    let mut b = 300;
    while b > 0 && !text.is_char_boundary(b) {
        b -= 1;
    }
    b
}

/// The FIRST content byte of the Emoji logical line (byte 303 in the single
/// empty seed) — the `E` of "Emoji:".
fn emoji_first_byte() -> usize {
    // The empty `\n` is at 302; Emoji content starts at 303.
    303
}

// ─────────────────────────────────────────────────────────────────────────
// WITNESS 1 — LINE COUNT includes the empty row, and matches RAW SKIA at both
// the wrapped width and INF. RED at HEAD: the empty line's band was never built,
// so `line_count` under-counts by one (6 vs RAW 7 at 409; 5 vs RAW 6 at INF).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn empty_line_counted_matches_raw_skia() {
    let text = seed_empty_after_korean();
    for &wrap in &[WRAP_WIDTH, f32::INFINITY] {
        let para = engine_layout(&text, wrap);
        let engine = para.line_count();
        // Fontless-host guard: if the seed did not shape at all, skip.
        if para.intrinsic_size().height <= 40.0 {
            eprintln!("skip: seed did not shape on this host (width {wrap})");
            return;
        }
        let raw = raw_skia_line_count(&text, wrap);
        eprintln!("width {wrap}: engine line_count={engine} raw_skia={raw}");
        assert_eq!(
            engine, raw,
            "WITNESS 1 (width {wrap}): engine line_count {engine} must equal RAW Skia's \
             visual-row count {raw} — the empty logical line after Korean has its own \
             glyphless row and MUST be counted (at HEAD the empty row's band is never \
             built, so line_count under-counts)."
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────
// WITNESS 2 — the empty line owns byte span 302..303 as its OWN visual row.
// RED at HEAD: byte 302 is absorbed into the Emoji band (line_range last =
// 302..323).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn empty_line_range_is_its_own_row() {
    let text = seed_empty_after_korean();
    let para = engine_layout(&text, WRAP_WIDTH);
    if para.intrinsic_size().height <= 40.0 {
        eprintln!("skip: seed did not shape on this host");
        return;
    }
    let n = para.line_count();
    // Find the visual row whose range is exactly the empty line 302..303.
    let mut found = None;
    let mut ranges = Vec::new();
    for i in 0..n {
        let r = para.line_range(i);
        ranges.push((i, r.clone()));
        if r == (302..303) {
            found = Some(i);
        }
        // The empty line's byte 302 must NOT be swallowed into a later row's
        // START (the bug: the Emoji band began at 302).
        if r.start == 302 && r.end != 303 {
            panic!(
                "WITNESS 2: a visual row starts at the empty line's byte 302 but does \
                 NOT stop at 303 (row {i} = {r:?}) — the empty line's `\\n` was folded \
                 into that row's start instead of being its own line. All rows: {ranges:?}"
            );
        }
    }
    assert!(
        found.is_some(),
        "WITNESS 2: no visual row has the empty logical line's exact byte span \
         302..303 — the empty line after Korean was dropped from the band table. \
         Rows: {ranges:?}"
    );
    // The Emoji line must now begin at 303, not 302 (byte 302 no longer absorbed).
    let emoji_row = ranges.iter().find(|(_, r)| r.start == 303).map(|(i, _)| *i);
    assert!(
        emoji_row.is_some(),
        "WITNESS 2: no visual row begins at byte 303 (the Emoji line start) — the \
         empty line's byte 302 is still absorbed into the Emoji band. Rows: {ranges:?}"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// WITNESS 3 — HIT TEST: a click anywhere in the empty row's vertical band
// (x=1 and x=60) resolves to byte 302 (the empty line's start), not 303/314.
// RED at HEAD: the empty band does not exist, so a click in that y region lands
// on the Emoji band -> 303/314.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn click_in_empty_row_band_resolves_to_empty_line_byte() {
    let text = seed_empty_after_korean();
    let para = engine_layout(&text, WRAP_WIDTH);
    if para.intrinsic_size().height <= 40.0 {
        eprintln!("skip: seed did not shape on this host");
        return;
    }
    // The empty row's vertical band = the gap between the Korean band's bottom
    // and the Emoji band's top. Derive from real glyph boxes.
    let ko_box = glyph_box(&para, &text, korean_last_byte(&text))
        .expect("Korean line's last glyph must have a synthetic box");
    let emoji_box = glyph_box(&para, &text, emoji_first_byte())
        .expect("Emoji line's first glyph must have a synthetic box");
    let ko_bottom = ko_box.3;
    let emoji_top = emoji_box.1;
    eprintln!("Korean bottom={ko_bottom:.1} Emoji top={emoji_top:.1}");
    // The empty band sits strictly between them; probe its vertical midpoint.
    let y = (ko_bottom + emoji_top) * 0.5;
    for x in [1.0f32, 60.0] {
        let byte = hit_test_paragraph(
            &para,
            openapp_geo::space::Point::<openapp_geo::space::Local>::new(x, y),
        );
        assert_eq!(
            byte, 302,
            "WITNESS 3: a click in the empty row's band (x={x}, y={y:.1}, between \
             Korean bottom {ko_bottom:.1} and Emoji top {emoji_top:.1}) must resolve \
             to the empty line's byte 302, got {byte} (at HEAD it lands on the Emoji \
             band = 303/314 because the empty band does not exist)."
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────
// WITNESS 4 — CARET GEOMETRY: the caret for byte 302 sits in the empty row's
// OWN band — its y is between the Korean band's bottom and the Emoji band's top,
// NOT on the Emoji row. Exercises BOTH caret_rect and line_box_for_byte (the
// synthetic caret_box path).
// RED at HEAD: byte 302 is in the Emoji band, so its caret paints on the Emoji
// row (y >= Emoji top).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn caret_for_empty_line_byte_sits_in_its_own_band() {
    let text = seed_empty_after_korean();
    let para = engine_layout(&text, WRAP_WIDTH);
    if para.intrinsic_size().height <= 40.0 {
        eprintln!("skip: seed did not shape on this host");
        return;
    }
    let ko_bottom = glyph_box(&para, &text, korean_last_byte(&text))
        .expect("Korean box")
        .3;
    let emoji_top = glyph_box(&para, &text, emoji_first_byte())
        .expect("Emoji box")
        .1;

    // caret_rect path.
    let cr = para.caret_rect(BytePos(302));
    let caret_top = cr.origin.y;
    let caret_center = caret_top + cr.size.height * 0.5;
    eprintln!(
        "byte 302 caret_rect top={caret_top:.1} center={caret_center:.1}; \
         Korean bottom={ko_bottom:.1} Emoji top={emoji_top:.1}"
    );
    assert!(
        caret_center < emoji_top,
        "WITNESS 4 (caret_rect): the caret for the empty line (byte 302) must sit \
         ABOVE the Emoji row (center {caret_center:.1} < Emoji top {emoji_top:.1}); \
         at HEAD byte 302 is in the Emoji band so the caret paints ON the Emoji row."
    );
    assert!(
        caret_center >= ko_bottom - 1.0,
        "WITNESS 4 (caret_rect): the caret for the empty line (byte 302) must sit at \
         or below the Korean row's bottom (center {caret_center:.1} >= Korean bottom \
         {ko_bottom:.1})."
    );

    // line_box_for_byte (synthetic caret_box) path.
    let (lb_top, lb_adv) = para
        .line_box_for_byte(BytePos(302))
        .expect("line_box_for_byte(302) must be Some");
    let lb_center = lb_top + lb_adv * 0.5;
    eprintln!("byte 302 line_box top={lb_top:.1} adv={lb_adv:.1} center={lb_center:.1}");
    assert!(
        lb_center < emoji_top,
        "WITNESS 4 (line_box_for_byte): the empty line's row box (center {lb_center:.1}) \
         must sit ABOVE the Emoji row (top {emoji_top:.1})."
    );
    assert!(
        lb_center >= ko_bottom - 1.0,
        "WITNESS 4 (line_box_for_byte): the empty line's row box (center {lb_center:.1}) \
         must sit at or below the Korean row bottom {ko_bottom:.1}."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// WITNESS 5 — DOUBLE empty lines in the tail each get their OWN distinct band.
// The `...습니다.\n\n\nEmoji...` variant has TWO empty logical lines; they must
// be two separate visual rows with distinct byte spans and distinct y.
// RED at HEAD: both empty `\n`s absorbed into the Emoji band.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn double_empty_lines_each_get_own_band() {
    let text = seed_double_empty_after_korean();
    let para = engine_layout(&text, WRAP_WIDTH);
    if para.intrinsic_size().height <= 40.0 {
        eprintln!("skip: seed did not shape on this host");
        return;
    }
    // Locate the two consecutive empty `\n`s: the Korean `\n`, then two more.
    let nls: Vec<usize> = text
        .bytes()
        .enumerate()
        .filter(|&(_, b)| b == b'\n')
        .map(|(i, _)| i)
        .collect();
    // The two EMPTY-line `\n`s are the ones whose preceding byte is also `\n`.
    let empty_nls: Vec<usize> = nls
        .iter()
        .copied()
        .filter(|&p| p > 0 && text.as_bytes()[p - 1] == b'\n')
        .collect();
    assert_eq!(
        empty_nls.len(),
        2,
        "fixture: the double-empty seed must have exactly two empty-line `\\n`s; got \
         {empty_nls:?}"
    );

    let n = para.line_count();
    let ranges: Vec<(usize, core::ops::Range<usize>)> =
        (0..n).map(|i| (i, para.line_range(i))).collect();
    // Each empty `\n` at p must own the visual row p..p+1.
    for &p in &empty_nls {
        let row = ranges.iter().find(|(_, r)| *r == (p..p + 1));
        assert!(
            row.is_some(),
            "WITNESS 5: the empty line at byte {p} must own its own visual row \
             {p}..{}, but no row matches. Rows: {ranges:?}",
            p + 1
        );
    }
    // The two empty rows must sit at DISTINCT y (stacked, not coincident).
    let y0 = para
        .line_box_for_byte(BytePos(empty_nls[0]))
        .expect("empty row 0 box")
        .0;
    let y1 = para
        .line_box_for_byte(BytePos(empty_nls[1]))
        .expect("empty row 1 box")
        .0;
    eprintln!("double-empty tops: y0={y0:.1} y1={y1:.1}");
    assert!(
        y1 > y0,
        "WITNESS 5: the two empty rows must stack (second top {y1:.1} > first top \
         {y0:.1})."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// CONTROL — plain-ASCII empty lines never enter synthesis and stay byte-identical
// to today. These arms are GREEN at HEAD and must STAY green (no regression).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn control_ascii_middle_empty_line_unchanged() {
    // "abc\n\ndef": a middle empty line (byte 4). Plain ASCII -> no synthesis.
    let text = "abc\n\ndef";
    let para = engine_layout(text, f32::INFINITY);
    if para.intrinsic_size().height <= 20.0 {
        eprintln!("skip: ascii did not shape on this host");
        return;
    }
    assert_eq!(
        para.line_count(),
        3,
        "CONTROL: 'abc\\n\\ndef' must have 3 visual rows"
    );
    // The empty middle line's byte span: its own newline, `4..5` — one row
    // partition for every paragraph (card w5-152: an empty line is the row of
    // its newline, as the multi-script SEED's empty line 302..303 is).
    assert_eq!(
        para.line_range(1),
        4..5,
        "CONTROL: the ASCII middle empty line is the row of its own newline, 4..5 \
         (w5-152: the same partition as the multi-script empty line)"
    );
    // A click in the middle row resolves to byte 4 (the empty line).
    let mid_box = glyph_box(&para, text, 0).expect("row 0 glyph");
    let def_box = glyph_box(&para, text, 5).expect("row 2 glyph");
    let y = (mid_box.3 + def_box.1) * 0.5;
    let byte = hit_test_paragraph(
        &para,
        openapp_geo::space::Point::<openapp_geo::space::Local>::new(1.0, y),
    );
    assert_eq!(
        byte, 4,
        "CONTROL: a click in the ASCII middle empty row must resolve to byte 4, got {byte}"
    );
}

#[test]
fn control_ascii_trailing_empty_line_unchanged() {
    // "abc\n": a trailing empty line. Plain ASCII -> no synthesis.
    let text = "abc\n";
    let para = engine_layout(text, f32::INFINITY);
    if para.intrinsic_size().height <= 20.0 {
        eprintln!("skip: ascii did not shape on this host");
        return;
    }
    // Skia reports 2 rows for a trailing newline ("abc" + the empty trailer),
    // BYTE-IDENTICAL TO TODAY (the ASCII path never enters synthesis).
    let n = para.line_count();
    assert_eq!(
        n, 2,
        "CONTROL: 'abc\\n' must keep Skia's 2 visual rows (got {n})"
    );
    // The doc-end byte 4 must caret at/after the trailing newline without panic.
    let cr = para.caret_rect(BytePos(4));
    assert!(
        cr.origin.y.is_finite() && cr.size.height >= 0.0,
        "CONTROL: caret_rect at doc end (byte 4) must be finite; got {cr:?}"
    );
}
