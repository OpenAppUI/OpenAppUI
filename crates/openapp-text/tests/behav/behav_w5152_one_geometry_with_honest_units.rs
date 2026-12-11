//! **One geometry, honest units** (card `w5-152`).
//!
//! `build_synthetic_tail` probed Skia's `get_rects_for_range` — a UTF-16 API —
//! with BYTE offsets, so every paragraph with a multibyte character took the
//! synthetic (paint-path) geometry, and only ASCII paragraphs kept Skia's. The
//! probe (2026-10-01) found the tail's reason gone: with UTF-16 offsets every
//! character has a rect, on the row it is painted on. What the synthetic path
//! carried were five defects of the QUERY layer over Skia's rects, met by
//! every paragraph that reaches it (ASCII today, every paragraph after the
//! card). The card keeps ONE geometry — Skia's per-character rects, asked in
//! UTF-16 units — and fixes the five in the query layer:
//!
//! - D1 a hit lands in the row it is in, on the character (cluster) under it —
//!   a ligature's box-less components belong to the cluster that has the box
//!   (Skia gives the lam-alef "لآ" box to "ل" and none to "آ");
//! - D2 an empty line owns its row and band, and a hit in that band answers it;
//! - D3 the rows' byte ranges abut and cover the text; a soft-wrapped row
//!   begins at its first character with ink, not at its break space;
//! - D4 a row's box is one band: every byte of the row reports the same top,
//!   and the tops descend row by row;
//! - D5 a hit at a row's ink edges (both directions) answers an offset of that
//!   row, never `None`.
//!
//! Read over a battery of paragraphs (ASCII, mixed Latin / CJK, the q3 SEED,
//! an empty line, Arabic and Hebrew, wrapped and not) through the public query
//! surface. The source arm: no byte offset reaches `get_rects_for_range`.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::space::{Local, Point as SpacePoint};
type Point = SpacePoint<Local>;
use openapp_geo::LayoutDirection;
use openapp_paint::{Color, Paragraph as _};
use openapp_text::{BytePos, LaidOutParagraph, TextLayoutEngine, TextStyle};

const SEED: &str = "English: The quick brown fox jumps over the lazy dog.\n中文 (Simplified Chinese): 敏捷的棕色狐狸跳过了那只懒狗。\n日本語 (Japanese): 素早い茶色のキツネが怠け者の犬を飛び越えます。\n한국어 (Korean): 빠른 갈색 여우가 게으른 개를 뛰어넘습니다.\nEmoji: 🦊 🐕 ✨";
const ARABIC: &str = "\u{062D}\u{0641}\u{0638} \u{0627}\u{0644}\u{062A}\u{063A}\u{064A}\u{064A}\u{0631}\u{0627}\u{062A} \u{0627}\u{0644}\u{0622}\u{0646}";

fn battery() -> Vec<(&'static str, String, f32)> {
    vec![
        ("ascii, two lines", "alpha beta\ngamma delta".to_owned(), f32::INFINITY),
        ("ascii, an empty line", "alpha\n\ngamma".to_owned(), f32::INFINITY),
        ("ascii, wrapped", "The quick brown fox jumps over the lazy dog".to_owned(), 120.0),
        ("Latin + CJK", "AB\u{4E2D} cd \u{4E2D}\u{6587} ef".to_owned(), f32::INFINITY),
        ("Latin + CJK, wrapped", "AB\u{4E2D} cd \u{4E2D}\u{6587} ef gh \u{4E2D}\u{6587}\u{5B57} ij".to_owned(), 70.0),
        ("the q3 SEED at 409", SEED.to_owned(), 409.0),
        ("the q3 SEED with an empty line", SEED.replace("\nEmoji", "\n\nEmoji"), 409.0),
        ("Arabic", ARABIC.to_owned(), f32::INFINITY),
        ("Arabic, wrapped", ARABIC.to_owned(), 80.0),
        ("Arabic, two lines", "\u{062D}\u{0641}\u{0638}\n\u{0627}\u{0644}\u{062A}\u{063A}\u{064A}\u{064A}\u{0631}\u{0627}\u{062A}".to_owned(), f32::INFINITY),
        ("Hebrew", "\u{05E9}\u{05DC}\u{05D5}\u{05DD} \u{05E2}\u{05D5}\u{05DC}\u{05DD}".to_owned(), f32::INFINITY),
        ("1 \u{2013} 2", "1 \u{2013} 2".to_owned(), f32::INFINITY),
    ]
}

fn laid(text: &str, width: f32) -> LaidOutParagraph {
    TextLayoutEngine::new().layout(
        text,
        &TextStyle::plain(14.0, Color::rgb(0, 0, 0)),
        width,
        LayoutDirection::Ltr,
    )
}

fn shaped(p: &LaidOutParagraph) -> bool {
    p.intrinsic_size().width > 0.0
}

/// Each character `(start, end, char)` of `text`.
fn chars(text: &str) -> Vec<(usize, usize, char)> {
    text.char_indices()
        .map(|(b, c)| (b, b + c.len_utf8(), c))
        .collect()
}

/// The ink box `(left, top, right, bottom)` of the character at `b..e`, if
/// it has one.
fn ink(p: &LaidOutParagraph, b: usize, e: usize) -> Option<(f32, f32, f32, f32)> {
    let boxes = p.glyph_boxes_for_test(b, e);
    let r = boxes
        .iter()
        .fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |a, g| {
            (a.0.min(g.0), a.1.min(g.1), a.2.max(g.2), a.3.max(g.3))
        });
    (r.2 > r.0 && r.3 > r.1).then_some(r)
}

/// The row whose range holds byte `b`.
fn row_of(p: &LaidOutParagraph, b: usize) -> Option<usize> {
    (0..p.line_count()).find(|&i| p.line_range(i).contains(&b))
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=source-arm; mechanism=the synthetic-tail probe asks Skia's UTF-16 get_rects_for_range in UTF-16 units: layout.rs converts every byte offset before it reaches the call, and keeps no "DELIBERATE byte-offset probe"
#[test]
fn no_byte_offset_reaches_the_utf16_rect_query() {
    let src = std::fs::read_to_string(format!("{}/src/layout.rs", env!("CARGO_MANIFEST_DIR")))
        .expect("layout.rs");
    let mut failures = Vec::new();
    if src.contains("DELIBERATE byte-offset probe") {
        failures.push("layout.rs still documents a DELIBERATE byte-offset probe into the UTF-16 get_rects_for_range".to_owned());
    }
    for (i, line) in src.lines().enumerate() {
        if line.contains(".get_rects_for_range(b..next") {
            failures.push(format!(
                "layout.rs:{}: get_rects_for_range is asked with the byte range `b..next`",
                i + 1
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "[w5-152 source]\n{}",
        failures.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=behavioural; mechanism=D3 — the rows' byte ranges abut and cover the text (row 0 starts at 0, each row starts where the last ended, the last ends at the text's end), a row holds a hard newline only as its last byte, and a soft-wrapped row begins at its first character with ink, not at its break space
#[test]
fn d3_the_rows_abut_cover_the_text_and_a_wrapped_row_begins_at_its_ink() {
    let mut failures = Vec::new();
    for (name, text, width) in battery() {
        let p = laid(&text, width);
        if !shaped(&p) {
            continue;
        }
        let mut expect = 0usize;
        for i in 0..p.line_count() {
            let r = p.line_range(i);
            if r.start != expect {
                failures.push(format!(
                    "{name}: row {i} starts at {} — the row before ended at {expect}",
                    r.start
                ));
            }
            if let Some(nl) = text[r.clone()].find('\n')
                && r.start + nl + 1 != r.end
            {
                failures.push(format!(
                    "{name}: row {i} {r:?} holds a newline at {} before its end",
                    r.start + nl
                ));
            }
            let soft = i > 0 && !text[..r.start].ends_with('\n');
            if soft && text[r.start..].starts_with(char::is_whitespace) {
                failures.push(format!(
                    "{name}: soft-wrapped row {i} {r:?} begins at its break space"
                ));
            }
            expect = r.end;
        }
        if expect != text.len() {
            failures.push(format!(
                "{name}: the rows end at {expect}, the text at {}",
                text.len()
            ));
        }
    }
    assert!(failures.is_empty(), "[w5-152 D3]\n{}", failures.join("\n"));
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=behavioural; mechanism=D4 — a row's box is one band: line_box_for_byte answers the row's line_box for every byte of the row, and the rows' tops strictly descend
#[test]
fn d4_every_byte_of_a_row_reports_the_rows_band() {
    let mut failures = Vec::new();
    for (name, text, width) in battery() {
        let p = laid(&text, width);
        if !shaped(&p) {
            continue;
        }
        let mut last_top = f32::MIN;
        for i in 0..p.line_count() {
            let (top, height) = p.line_box(i);
            if top <= last_top {
                failures.push(format!("{name}: row {i} top {top:.2} does not descend below the row before ({last_top:.2})"));
            }
            last_top = top;
            for b in p.line_range(i).filter(|b| text.is_char_boundary(*b)) {
                match p.line_box_for_byte(BytePos(b)) {
                    Some((t, h)) if (t - top).abs() < 0.01 && (h - height).abs() < 0.01 => {}
                    got => {
                        failures.push(format!("{name}: byte {b} of row {i} reports the box {got:?}, the row's is ({top:.2}, {height:.2})"));
                        break;
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "[w5-152 D4]\n{}", failures.join("\n"));
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=behavioural; mechanism=D2 — an empty logical line owns a row whose range is exactly its newline, and a hit in that row's band answers that newline's byte
#[test]
fn d2_an_empty_line_owns_its_row_and_its_band() {
    let mut failures = Vec::new();
    for (name, text, width) in battery() {
        let p = laid(&text, width);
        if !shaped(&p) {
            continue;
        }
        for (b, _) in text.match_indices("\n\n") {
            let empty = b + 1;
            match (0..p.line_count()).find(|&i| p.line_range(i) == (empty..empty + 1)) {
                None => failures.push(format!(
                    "{name}: the empty line at byte {empty} owns no row; rows {:?}",
                    (0..p.line_count())
                        .map(|i| p.line_range(i))
                        .collect::<Vec<_>>()
                )),
                Some(i) => {
                    let (top, height) = p.line_box(i);
                    let hit = p.hit_test(Point::new(1.0, top + height * 0.5));
                    if hit != Some(empty) {
                        failures.push(format!("{name}: a hit in the empty line's band (row {i}) answers {hit:?}, want Some({empty})"));
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "[w5-152 D2]\n{}", failures.join("\n"));
}

/// The end of the CLUSTER the character at `b..e` starts: a ligature's
/// glyph is the box of its first character, and the characters it joins in
/// have none (the Arabic lam-alef "لآ": "ل" holds the box, "آ" none).
fn cluster_end(p: &LaidOutParagraph, text: &str, e: usize) -> usize {
    let mut end = e;
    for c in text[e..].chars() {
        if c.is_whitespace() || ink(p, end, end + c.len_utf8()).is_some() {
            break;
        }
        end += c.len_utf8();
    }
    end
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=behavioural; mechanism=D1 — a hit at the middle of a character's ink box, at its row's band middle, lands on that character's cluster (its start, or its end — past a ligature's box-less components) in that row
#[test]
fn d1_a_hit_lands_on_the_character_under_it() {
    let mut failures = Vec::new();
    for (name, text, width) in battery() {
        let p = laid(&text, width);
        if !shaped(&p) {
            continue;
        }
        let mut wrong = 0;
        let mut first = None;
        for (b, e, c) in chars(&text) {
            if c.is_whitespace() {
                continue;
            }
            let (Some((l, _, r, _)), Some(row)) = (ink(&p, b, e), row_of(&p, b)) else {
                continue;
            };
            let (top, height) = p.line_box(row);
            let at = Point::new((l + r) * 0.5, top + height * 0.5);
            let hit = p.hit_test(at);
            let end = cluster_end(&p, &text, e);
            if !matches!(hit, Some(h) if h == b || (e..=end).contains(&h)) {
                wrong += 1;
                first.get_or_insert(format!(
                    "{c:?} at {b}..{e} (row {row}): a hit at {at:?} answers {hit:?}; boxes: this {:?}, before {:?}, after {:?}",
                    ink(&p, b, e),
                    text[..b].chars().next_back().and_then(|pc| ink(&p, b - pc.len_utf8(), b)),
                    text[e..].chars().next().and_then(|nc| ink(&p, e, e + nc.len_utf8()))
                ));
            }
        }
        if let Some(f) = first {
            failures.push(format!(
                "{name}: {wrong} character(s) not hit where they stand — first: {f}"
            ));
        }
    }
    assert!(failures.is_empty(), "[w5-152 D1]\n{}", failures.join("\n"));
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=behavioural; mechanism=D5 — a hit just inside a row's ink edges (left and right, Ltr and Rtl paragraphs) answers an offset of that row, never None
#[test]
fn d5_a_hit_at_a_rows_ink_edges_answers_that_row() {
    let mut failures = Vec::new();
    for (name, text, width) in battery() {
        let p = laid(&text, width);
        if !shaped(&p) {
            continue;
        }
        for i in 0..p.line_count() {
            let range = p.line_range(i);
            let boxes: Vec<_> = chars(&text)
                .into_iter()
                .filter(|(b, _, _)| range.contains(b))
                .filter_map(|(b, e, _)| ink(&p, b, e))
                .collect();
            let Some((l, r)) = boxes.iter().fold(None, |a: Option<(f32, f32)>, g| {
                Some(a.map_or((g.0, g.2), |(l, r)| (l.min(g.0), r.max(g.2))))
            }) else {
                continue;
            };
            let (top, height) = p.line_box(i);
            for (edge, x) in [("left", l + 0.25), ("right", r - 0.25)] {
                let hit = p.hit_test(Point::new(x, top + height * 0.5));
                let inside = matches!(hit, Some(h) if h >= range.start && h <= range.end);
                if !inside {
                    failures.push(format!("{name}: a hit at row {i}'s {edge} ink edge (x {x:.2}) answers {hit:?}; the row is {range:?}"));
                }
            }
        }
    }
    assert!(failures.is_empty(), "[w5-152 D5]\n{}", failures.join("\n"));
}
