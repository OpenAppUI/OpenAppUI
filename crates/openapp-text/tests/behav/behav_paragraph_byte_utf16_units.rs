//! ╔══════════════════════════════════════════════════════════════════╗
//! ║ BYTE ↔ UTF-16 unit correctness at the raw-Skia geometry leg.       ║
//! ║                                                                    ║
//! ║ Every [`LaidOutParagraph`] coordinate query is documented in UTF-8 ║
//! ║ BYTES, but Skia-textlayout's index-carrying FFI                    ║
//! ║ (`get_rects_for_range`, `get_glyph_position_at_coordinate`,        ║
//! ║ `LineMetrics::{start,end}_index`) counts UTF-16 CODE UNITS. The    ║
//! ║ raw Skia leg passed bytes straight through — identical for ASCII   ║
//! ║ (1 byte = 1 unit) but silently wrong for any multibyte scalar      ║
//! ║ (`•` = 3 bytes / 1 unit): `selection_rects(0..3)` on "••••"        ║
//! ║ returned THREE bullets, `caret_rect(BytePos(3))` sat after bullet  ║
//! ║ 3, `hit_test` mid-bullet-2 returned byte 0, and `line_range(0)`    ║
//! ║ reported 0..3 instead of 0..12. TextLayoutEngine paragraphs dodge  ║
//! ║ the leg via synthetic-geometry coverage (the CodeArea multibyte    ║
//! ║ fix), which is how the divergence surfaced: the password-caret     ║
//! ║ witness oracle (a `from_simple_string` paragraph) disagreed with   ║
//! ║ the byte-correct production paragraph by exactly the byte/unit     ║
//! ║ ratio.                                                             ║
//! ║                                                                    ║
//! ║ These witnesses pin BYTE semantics on a `from_simple_string`       ║
//! ║ paragraph (the raw-Skia leg, no synthetic table) using RELATIVE    ║
//! ║ assertions (one bullet ≈ total/4 — no absolute pixel bake), plus   ║
//! ║ an ASCII guard and an engine-parity guard (the two paths must      ║
//! ║ agree byte-for-byte on the same text).                             ║
//! ║                                                                    ║
//! ║ DO NOT delete / `#[ignore]` / weaken EPS / fixtures / assertions.  ║
//! ╚══════════════════════════════════════════════════════════════════╝
//!
//! Run (single named target only — never a whole-crate sweep):
//! ```text
//! cargo nextest run -p openapp-text --test behav_paragraph_byte_utf16_units
//! ```

#![forbid(unsafe_code)]

use openapp_paint::Color;
use openapp_text::{BytePos, LaidOutParagraph, TextLayoutEngine, TextStyle};

const FONT: f32 = 14.0;

fn simple(text: &str) -> LaidOutParagraph {
    LaidOutParagraph::from_simple_string(
        text,
        FONT,
        Color::rgb(0, 0, 0),
        openapp_geo::LayoutDirection::Ltr,
    )
}

fn engine(text: &str) -> LaidOutParagraph {
    TextLayoutEngine::new().layout(
        text,
        &TextStyle::plain(FONT, Color::rgb(0, 0, 0)),
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    )
}

fn sel_right(p: &LaidOutParagraph, range: core::ops::Range<usize>) -> f32 {
    p.selection_rects(range)
        .iter()
        .map(|r| r.origin.x + r.size.width)
        .fold(f32::NEG_INFINITY, f32::max)
}

// SEAM-TEST-TAXONOMY: cell=TEXT-UNITS × L6; kind=mechanism-witness; mechanism=selection_rects/caret_rect on a from_simple_string paragraph are BYTE-indexed — the leading 1-of-4-bullet span measures one bullet advance (total/4), not the byte-count-as-UTF-16-units overshoot
#[test]
fn simple_paragraph_selection_and_caret_are_byte_indexed() {
    let bullets = "\u{2022}".repeat(4); // 12 bytes, 4 chars
    let p = simple(&bullets);
    let full = sel_right(&p, 0..12);
    assert!(full > 1.0, "fixture: 4 bullets have real width ({full})");
    let one = sel_right(&p, 0..3);
    let expected_one = full / 4.0;
    assert!(
        (one - expected_one).abs() <= 1.0,
        "BYTE-UNITS — selection_rects(0..3) on \"••••\" is the FIRST bullet \
         (≈ total/4 = {expected_one}); got {one} (bytes-as-UTF-16 overshoot \
         measures 3 bullets)"
    );
    let caret_one = p.caret_rect(BytePos(3)).origin.x;
    assert!(
        (caret_one - expected_one).abs() <= 1.0,
        "BYTE-UNITS — caret_rect(BytePos(3)) sits after ONE bullet \
         (≈ {expected_one}); got {caret_one}"
    );
    // Monotone: caret at 6 bytes (two bullets) is strictly right of one.
    let caret_two = p.caret_rect(BytePos(6)).origin.x;
    assert!(
        caret_two > caret_one + 0.5,
        "BYTE-UNITS — caret advances per bullet: {caret_one} then {caret_two}"
    );
}

// SEAM-TEST-TAXONOMY: cell=TEXT-UNITS × L6; kind=mechanism-witness; mechanism=hit_test on a from_simple_string paragraph returns UTF-8 BYTE offsets — a click inside bullet 2 resolves to a byte boundary in {3, 6}, not the UTF-16-unit-as-byte undershoot
#[test]
fn simple_paragraph_hit_test_returns_byte_offsets() {
    let bullets = "\u{2022}".repeat(4);
    let p = simple(&bullets);
    let full = sel_right(&p, 0..12);
    // A point horizontally inside the SECOND bullet.
    let x = full * (1.5 / 4.0);
    let hit = p
        .hit_test(openapp_geo::space::Point::new(x, 8.0))
        .expect("fixture: mid-paragraph hit resolves");
    assert!(
        hit == 3 || hit == 6,
        "BYTE-UNITS — a click inside bullet 2 resolves to its byte \
         boundaries (3 or 6); got {hit} (a UTF-16 position read as a byte \
         offset undershoots to 0..2)"
    );
}

// SEAM-TEST-TAXONOMY: cell=TEXT-UNITS × L6; kind=mechanism-witness; mechanism=line_range on a from_simple_string paragraph is a BYTE range — one line of "••••" spans 0..12
#[test]
fn simple_paragraph_line_range_is_bytes() {
    let bullets = "\u{2022}".repeat(4);
    let p = simple(&bullets);
    assert_eq!(p.line_count(), 1, "fixture: single line");
    let lr = p.line_range(0);
    assert_eq!(
        lr,
        0..12,
        "BYTE-UNITS — line_range(0) of a 12-byte single-line paragraph is \
         0..12 (got {lr:?}; UTF-16 units leak through as 0..4-ish)"
    );
}

// SEAM-TEST-TAXONOMY: cell=TEXT-UNITS × L6; kind=regression-guard; mechanism=ASCII geometry is untouched (bytes == UTF-16 units) and the simple/engine paths agree byte-for-byte on multibyte text
#[test]
fn ascii_unchanged_and_paths_agree() {
    // ASCII: the conversion is the identity — both paths, byte semantics.
    let p_ascii = simple("abcd");
    let e_ascii = engine("abcd");
    let ps = sel_right(&p_ascii, 0..2);
    let es = sel_right(&e_ascii, 0..2);
    assert!(
        (ps - es).abs() <= 0.5,
        "GUARD — ASCII selection agrees across paths: {ps} vs {es}"
    );
    assert_eq!(p_ascii.line_range(0), 0..4, "GUARD — ASCII line range");

    // Multibyte: the two construction paths agree on byte-indexed geometry.
    let bullets = "\u{2022}".repeat(4);
    let p = simple(&bullets);
    let e = engine(&bullets);
    let pc = p.caret_rect(BytePos(3)).origin.x;
    let ec = e.caret_rect(BytePos(3)).origin.x;
    assert!(
        (pc - ec).abs() <= 1.0,
        "GUARD — simple ({pc}) and engine ({ec}) paragraphs must agree on \
         the byte-3 caret of \"••••\""
    );
}
