//! **Synthetic-tail caret geometry contract (engine-level witnesses).**
//!
//! These tests encode the CORRECT CONTRACT — NOT current code behavior. They
//! pin the fix for two user-reported, live-reproduced RENDER-geometry bugs on
//! the empty logical line the multi-script text-playground seed grows when Enter
//! is pressed at the Korean line's end (and on that same line after typing).
//! Model-byte behavior on that line is already correct + council-blessed
//! (`witness_empty_line_synthetic_band.rs`); these witnesses pin the GEOMETRY.
//!
//! ## Bug 1 — tiny caret on the empty line + hit-test dead zone
//!
//! `build_synthetic_tail` (layout.rs) stacked N empty logical lines in the
//! vertical gap `[gap_top, row_top)` between two painted bands by dividing the
//! gap by `N + 1` (`let n = empty_nls.len() as f32 + 1.0`). For ONE empty line
//! `N + 1 = 2`, so the empty band got HALF the ~14px gap (a ~7px caret ≈ 20% the
//! neighbours' height) and the gap's lower half was owned by NO band — a
//! hit-test DEAD ZONE where a click fell through the empty line. The fix tiles
//! the whole gap (`n = empty_nls.len()`).
//!
//! ## Bug 2 — caret x drifts while typing on the (formerly empty) line
//!
//! Once the line has content, its synthetic band + glyph boxes are rebuilt from
//! the PAINT path (`Paragraph::visit`). The run's LAST glyph's advance edge was
//! filled from `cap_height` (a font vertical metric ≈ 10.04px at 14pt), NOT the
//! glyph's true horizontal advance (8.55px for 'Z'). So `caret_rect` for
//! "after the single typed glyph" sat at the cap-height edge (10.04), RIGHT of
//! where the next glyph actually begins (8.55) → the user saw a GAP after the
//! first char, then OVERLAP as more chars pushed the caret left of the ink. The
//! fix takes the run's true trailing advance (`advance_x - positions[last].x`),
//! bounded against Skia's whitespace/cumulative `advance_x` inflation.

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

/// The same seed with `typed` on the formerly-empty line instead of nothing
/// (`...습니다.\n{typed}\nEmoji...`). The typed line starts at the same byte
/// (302) the empty line's `\n` had. (The raw-string line-continuations strip
/// leading whitespace, so the empty line is the literal `\n\nEmoji`.)
fn seed_typed_after_korean(typed: &str) -> String {
    let s = seed_empty_after_korean().replace("\n\nEmoji", &format!("\n{typed}\nEmoji"));
    assert!(
        s.contains(&format!("\n{typed}\nEmoji")),
        "fixture: typed line insertion failed — seed shape changed"
    );
    s
}

fn engine_layout(text: &str, wrap: f32) -> LaidOutParagraph {
    let style = TextStyle::plain(FONT_SIZE, Color::rgb(0, 0, 0));
    TextLayoutEngine::new().layout(text, &style, wrap, openapp_geo::LayoutDirection::Ltr)
}

fn next_char_byte(s: &str, byte: usize) -> usize {
    let mut i = byte + 1;
    while i < s.len() && !s.is_char_boundary(i) {
        i += 1;
    }
    i.min(s.len())
}

fn glyph_box(para: &LaidOutParagraph, text: &str, byte: usize) -> Option<(f32, f32, f32, f32)> {
    let end = next_char_byte(text, byte);
    para.glyph_boxes_for_test(byte, end).into_iter().next()
}

/// The byte offset where the empty (or typed) line begins in the seed — the
/// Korean `\n` is at 301, so its next line starts at 302.
const LINE_START: usize = 302;

/// The Korean logical line's last content byte (before its terminating `\n` at
/// 301).
fn korean_last_byte(text: &str) -> usize {
    let mut b = 300;
    while b > 0 && !text.is_char_boundary(b) {
        b -= 1;
    }
    b
}

fn shaped(para: &LaidOutParagraph) -> bool {
    para.intrinsic_size().height > 40.0
}

// ═════════════════════════════════════════════════════════════════════════
// BUG 1 — EMPTY-LINE BAND HEIGHT FILLS THE GAP (no half-gap, no dead zone).
// ═════════════════════════════════════════════════════════════════════════

// ─────────────────────────────────────────────────────────────────────────
// WITNESS 1a — the empty line's row box height is within ~30% of its
// neighbouring painted rows' heights (Korean above ≈16.8, Emoji below ≈23.0).
// RED at HEAD (`n = len + 1`): the empty band gets HALF the gap (~7px ≈ 20%
// the neighbours), far outside the 30% band.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn empty_line_band_height_within_30pct_of_neighbours() {
    let text = seed_empty_after_korean();
    let para = engine_layout(&text, WRAP_WIDTH);
    if !shaped(&para) {
        eprintln!("skip: seed did not shape on this host");
        return;
    }
    let (_empty_top, empty_h) = para
        .line_box_for_byte(BytePos(LINE_START))
        .expect("empty line row box");
    // Neighbour heights: the Korean row (above) and the Emoji row (below).
    let (_ko_top, ko_h) = para
        .line_box_for_byte(BytePos(korean_last_byte(&text)))
        .expect("Korean row box");
    let (_em_top, em_h) = para.line_box_for_byte(BytePos(303)).expect("Emoji row box");
    let min_neighbour = ko_h.min(em_h);
    eprintln!(
        "empty band h={empty_h:.2}; Korean h={ko_h:.2} Emoji h={em_h:.2} min={min_neighbour:.2}"
    );
    // Within 30% BELOW the smaller neighbour (the fix makes it the full ~14.3px
    // gap ≈ 85% of the 16.8 Korean row — comfortably inside; `n+1` gave ~7px ≈
    // 42%, outside).
    assert!(
        empty_h >= min_neighbour * 0.70,
        "WITNESS 1a: the empty line's row height {empty_h:.2} must be within 30% of \
         its smaller neighbour {min_neighbour:.2} (>= {:.2}); at HEAD the `n + 1` \
         tiling gives it HALF the gap (~7px ≈ 20% the neighbours).",
        min_neighbour * 0.70
    );
}

// ─────────────────────────────────────────────────────────────────────────
// WITNESS 1b — NO hit-test dead zone: a click ANYWHERE in the empty row's
// vertical band — including its LOWER half (the region the `n + 1` tiling left
// unowned) — resolves to the empty line's byte 302.
// RED at HEAD: the band only covers the gap's top half, so a click in the lower
// half falls through to the Emoji band -> 303/314.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn no_dead_zone_below_empty_line_band() {
    let text = seed_empty_after_korean();
    let para = engine_layout(&text, WRAP_WIDTH);
    if !shaped(&para) {
        eprintln!("skip: seed did not shape on this host");
        return;
    }
    let (top, h) = para
        .line_box_for_byte(BytePos(LINE_START))
        .expect("empty row box");
    // The Emoji row must sit directly below with no gap between (fully tiled).
    let (emoji_top, _emoji_h) = para.line_box_for_byte(BytePos(303)).expect("Emoji row box");
    eprintln!(
        "empty band top={top:.2} h={h:.2} bottom={:.2}; Emoji top={emoji_top:.2}",
        top + h
    );
    // Probe the WHOLE band top-to-bottom, especially the lower half that the old
    // `n + 1` tiling left as dead space.
    for frac in [0.1f32, 0.5, 0.75, 0.95] {
        let y = top + h * frac;
        for x in [1.0f32, 50.0] {
            let byte = hit_test_paragraph(
                &para,
                openapp_geo::space::Point::<openapp_geo::space::Local>::new(x, y),
            );
            assert_eq!(
                byte,
                LINE_START,
                "WITNESS 1b: a click at (x={x}, y={y:.2}, band frac {frac}) inside the \
                 empty line's band [{top:.2}, {:.2}) must resolve to byte {LINE_START}, \
                 got {byte} — at HEAD the band's lower half is a dead zone falling \
                 through to the Emoji band.",
                top + h
            );
        }
    }
    // And the band must abut the Emoji row (no un-owned vertical gap between).
    assert!(
        (top + h - emoji_top).abs() <= 1.0,
        "WITNESS 1b: the empty band's bottom {:.2} must abut the Emoji row top \
         {emoji_top:.2} (gap <= 1px) — at HEAD a ~7px dead gap sits between them.",
        top + h
    );
}

// ═════════════════════════════════════════════════════════════════════════
// BUG 2 — CARET X VS ORACLE: monotone advance-edge caret on the typed line.
// ═════════════════════════════════════════════════════════════════════════

/// The TRUE advance edge of glyph `i` (0-based) on the typed line, measured on
/// an ISOLATED single-line paragraph of `typed` (which never enters the
/// synthetic path — Skia lays a lone short line out correctly), so it is the
/// oracle for where the caret AFTER that glyph must sit.
fn oracle_advance_after(typed: &str, chars: usize) -> f32 {
    // Caret after `chars` code units on a plain isolated paragraph.
    let para = engine_layout(typed, 1000.0);
    para.caret_rect(BytePos(chars)).origin.x
}

// ─────────────────────────────────────────────────────────────────────────
// WITNESS 2 — for successive typed chars on the synthetic line, the caret x
// after each char (a) increases MONOTONICALLY, (b) equals the first glyph's
// LEFT edge when at the line start, and (c) matches the isolated-paragraph
// ORACLE advance edge within ~1.5px (never the cap-height over-shoot).
// RED at HEAD: after a SINGLE typed glyph the caret sits at cap_height (~10.04)
// while the oracle advance is 8.55 — a ~1.5px over-shoot that reads as a gap,
// and typing the next char pulls the caret LEFT of the previous position
// relative to the ink (the reported gap-then-overlap).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn caret_x_matches_oracle_advance_monotone() {
    for typed in ["Z", "Za", "Zab", "Zabc"] {
        let text = seed_typed_after_korean(typed);
        let para = engine_layout(&text, WRAP_WIDTH);
        if !shaped(&para) {
            eprintln!("skip: seed did not shape on this host");
            return;
        }
        // Caret at the line start = the first glyph's LEFT edge (0 offset).
        let first_box = glyph_box(&para, &text, LINE_START)
            .expect("first typed glyph must have a synthetic box");
        let caret_at_start = para.caret_rect(BytePos(LINE_START)).origin.x;
        assert!(
            (caret_at_start - first_box.0).abs() <= 0.5,
            "WITNESS 2 ({typed:?}): caret at the line start x={caret_at_start:.2} must \
             equal the first glyph's left edge {:.2}",
            first_box.0
        );

        let mut prev = caret_at_start;
        for k in 1..=typed.len() {
            let byte = LINE_START + k;
            let caret_x = para.caret_rect(BytePos(byte)).origin.x;
            // (a) monotone strictly increasing.
            assert!(
                caret_x > prev,
                "WITNESS 2 ({typed:?}): caret x after {k} chars ({caret_x:.2}) must \
                 exceed the previous caret x ({prev:.2}) — monotone advance."
            );
            // (c) matches the isolated-paragraph oracle advance edge (relative to
            // the line start) within 1.0px. The cap_height over-shoot for a
            // run's LAST glyph is ~1.49px (10.04 vs the true 8.55 'Z' advance) —
            // ABOVE this tolerance, so it fails at HEAD; the true advance matches
            // the oracle to sub-pixel. (A tolerance >= 1.5 would NOT discriminate:
            // at HEAD the synthetic ink box shares the same cap_height edge, so
            // caret-vs-ink is self-consistently wrong — only the ISOLATED-paragraph
            // oracle exposes the drift.)
            let oracle = caret_at_start + oracle_advance_after(typed, k);
            eprintln!("{typed:?} after {k}: caret_x={caret_x:.2} oracle={oracle:.2}");
            assert!(
                (caret_x - oracle).abs() <= 1.0,
                "WITNESS 2 ({typed:?}): caret x after {k} chars ({caret_x:.2}) must sit \
                 at the TRUE advance edge (oracle {oracle:.2}, tol 1.0px) — at HEAD the \
                 run's last glyph uses cap_height (~10.04px vs the true 8.55px 'Z' \
                 advance), over-shooting so the caret gaps then overlaps the ink."
            );
            prev = caret_x;
        }

        // The caret after the LAST glyph must never sit more than ~1.5px past the
        // last glyph's ink RIGHT edge, and never left of it minus epsilon.
        let last_start = LINE_START + typed.len() - 1;
        let last_box = glyph_box(&para, &text, last_start).expect("last glyph box");
        let caret_after_last = para.caret_rect(BytePos(LINE_START + typed.len())).origin.x;
        eprintln!(
            "{typed:?}: caret_after_last={caret_after_last:.2} last_ink_right={:.2}",
            last_box.2
        );
        assert!(
            caret_after_last >= last_box.2 - 0.5 && caret_after_last <= last_box.2 + 1.5,
            "WITNESS 2 ({typed:?}): the caret after the last glyph ({caret_after_last:.2}) \
             must sit within [-0.5, +1.5] of the last glyph's ink right {:.2}.",
            last_box.2
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────
// WITNESS 2-wide — the SAME advance-edge contract when the typed line ends in a
// WIDE glyph (CJK / emoji / kana) preceded by ASCII — the exact multi-script
// context surrounding this synthetic line in the seed. The caret AFTER the final
// wide glyph must match the isolated-paragraph oracle within ~1.5px and never
// drift past the glyph's ink right.
//
// RED at the round-1 HEAD: the last-glyph advance was `advance_x - positions[last].x`,
// which for a NON-FIRST single-glyph run (Skia splits 'A中' into an ASCII run
// then a lone-CJK run) folds the preceding run's cumulative line-origin advance
// into the wide glyph's width — inflating the after-caret by the ASCII prefix's
// width (e.g. 'A中' → 32.97 vs oracle 23.63, +9.34px; 'AB中' → +18.68px). The
// pure-ASCII arm above is BLIND to this (origin.x is 0 for a single run). The
// fix subtracts `origin.x` so the advance is run-local.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn caret_after_wide_glyph_last_matches_oracle() {
    // Each: an ASCII prefix then a final WIDE glyph (CJK / emoji / kana).
    for typed in ["A中", "AB中", "Za中", "A🦊", "Aこ"] {
        let text = seed_typed_after_korean(typed);
        let para = engine_layout(&text, WRAP_WIDTH);
        if !shaped(&para) {
            eprintln!("skip: seed did not shape on this host");
            return;
        }

        let caret_start = para.caret_rect(BytePos(LINE_START)).origin.x;

        // Walk CHAR boundaries (not bytes — the wide glyph is multibyte), assert
        // the caret AFTER each char matches the isolated-paragraph oracle for the
        // same char count, and is monotone.
        let mut prev = caret_start;
        let mut char_idx = 0usize;
        let mut byte = 0usize; // offset into `typed`
        while byte < typed.len() {
            let ch = typed[byte..].chars().next().unwrap();
            byte += ch.len_utf8();
            char_idx += 1;

            let caret_x = para.caret_rect(BytePos(LINE_START + byte)).origin.x;
            // Oracle: an isolated paragraph laid out with the same prefix — the
            // caret after `char_idx` chars = after `byte` code units.
            let iso = engine_layout(typed, 1000.0);
            let oracle = caret_start + iso.caret_rect(BytePos(byte)).origin.x;
            eprintln!(
                "{typed:?} after char {char_idx} (byte {byte}): caret_x={caret_x:.2} \
                 oracle={oracle:.2} drift={:+.2}",
                caret_x - oracle
            );
            assert!(
                caret_x > prev,
                "WITNESS 2-wide ({typed:?}): caret x after char {char_idx} ({caret_x:.2}) \
                 must exceed the previous caret x ({prev:.2}) — monotone advance."
            );
            assert!(
                (caret_x - oracle).abs() <= 1.5,
                "WITNESS 2-wide ({typed:?}): caret x after char {char_idx} \
                 ({caret_x:.2}) must sit at the TRUE advance edge (oracle {oracle:.2}, \
                 tol 1.5px) — at the round-1 HEAD a non-first single-glyph run's \
                 `advance_x - positions[last].x` folded the ASCII prefix's width into \
                 the wide glyph, drifting the after-caret right of the ink."
            );
            prev = caret_x;
        }

        // And the caret after the FINAL wide glyph must not sit right of its ink
        // right by more than ~1.5px (nor left of it minus epsilon).
        let last_char = typed.chars().last().unwrap();
        let last_start = LINE_START + typed.len() - last_char.len_utf8();
        let last_box = glyph_box(&para, &text, last_start).expect("last (wide) glyph box");
        let caret_after_last = para.caret_rect(BytePos(LINE_START + typed.len())).origin.x;
        eprintln!(
            "{typed:?}: caret_after_last={caret_after_last:.2} last_ink_right={:.2}",
            last_box.2
        );
        assert!(
            caret_after_last >= last_box.2 - 0.5 && caret_after_last <= last_box.2 + 1.5,
            "WITNESS 2-wide ({typed:?}): the caret after the final wide glyph \
             ({caret_after_last:.2}) must sit within [-0.5, +1.5] of its ink right {:.2} \
             — at the round-1 HEAD it drifted far right (the folded ASCII-prefix width).",
            last_box.2
        );
    }
}

// ═════════════════════════════════════════════════════════════════════════
// CONTROLS — plain-ASCII lines never enter synthesis; their caret geometry is
// byte-identical before/after the fix (GREEN at HEAD, must STAY green).
// ═════════════════════════════════════════════════════════════════════════

#[test]
fn control_ascii_caret_x_advances_monotone() {
    // A plain ASCII single line — served entirely by Skia (no synthesis).
    let text = "Zabc";
    let para = engine_layout(text, f32::INFINITY);
    if para.intrinsic_size().height <= 20.0 {
        eprintln!("skip: ascii did not shape on this host");
        return;
    }
    let mut prev = f32::NEG_INFINITY;
    for k in 0..=text.len() {
        let x = para.caret_rect(BytePos(k)).origin.x;
        assert!(
            x >= prev,
            "CONTROL: ASCII caret x must be non-decreasing across offsets (k={k} \
             x={x:.2} prev={prev:.2})"
        );
        prev = x;
    }
}

#[test]
fn control_ascii_multiline_band_heights_unchanged() {
    // Two ASCII lines: heights come straight from Skia, untouched by the fix.
    let text = "abc\ndef";
    let para = engine_layout(text, f32::INFINITY);
    if para.intrinsic_size().height <= 20.0 {
        eprintln!("skip: ascii did not shape on this host");
        return;
    }
    let (_t0, h0) = para.line_box_for_byte(BytePos(0)).expect("row 0 box");
    let (_t1, h1) = para.line_box_for_byte(BytePos(4)).expect("row 1 box");
    eprintln!("ascii row heights: {h0:.2} {h1:.2}");
    assert!(
        h0 > 0.0 && (h0 - h1).abs() <= 0.5,
        "CONTROL: the two ASCII rows must share a positive line-box height (Skia \
         path, untouched by the synthetic fix); got {h0:.2} / {h1:.2}"
    );
}
