//! **The caret follows its run's direction; a click answers the side of the
//! glyph it falls on** (card `w5-141`, the ruled convention).
//!
//! The byte model (no affinity, `w5-141b`), ruled 2026-09-30:
//! - C1: the caret at byte `b` stands on the LEADING edge of the character at
//!   `b`, in that character's own run direction (left edge in a left-to-right
//!   run, right edge in a right-to-left run);
//! - C2: a click on a glyph's LEADING half answers the glyph's byte, on its
//!   TRAILING half the next character's byte — so across a run boundary the
//!   click and the caret agree;
//! - C3: the end-of-text caret stands on the TRAILING edge of the last LOGICAL
//!   character, by that character's direction — "Save حفظ" ends at the LEFT end
//!   of "حفظ", "حفظ Save" at the right end of "Save".
//!
//! Beside the convention: a wrapped right-to-left row's first byte stands on
//! that row's right edge (the line-start branch), a click beside a
//! right-to-left line lands on the line's near end (left of it: the end, right
//! of it: the start), and a right-to-left run in a pure-ASCII paragraph (the
//! Skia geometry path, which a heavy-multibyte text does not take) stands on
//! its leading edge too.
//!
//! The direction oracle is `unicode_bidi` (UAX #9) over the text with the
//! paragraph's base — independent of the geometry under test.
//!
//! RED before the card: both geometry paths read every box left to right.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

type Point = openapp_geo::space::Point<openapp_geo::space::Local>;
use openapp_geo::LayoutDirection;
use openapp_paint::Color;
use openapp_text::{hit_test_paragraph, BytePos, LaidOutParagraph, TextLayoutEngine, TextStyle};
use unicode_bidi::{BidiInfo, Level};

fn laid(text: &str, direction: LayoutDirection, width: f32) -> LaidOutParagraph {
    let mut style = TextStyle::plain(14.0, Color::rgba(0, 0, 0, 255));
    style.direction = direction;
    TextLayoutEngine::new().layout(text, &style, width, openapp_geo::LayoutDirection::Ltr)
}

/// The byte range of the character at `b`.
fn char_at(text: &str, b: usize) -> core::ops::Range<usize> {
    b..b + text[b..].chars().next().map_or(0, char::len_utf8)
}

/// The glyph box (left, right) of the character at `b`.
fn glyph(p: &LaidOutParagraph, text: &str, b: usize) -> (f32, f32) {
    let r = char_at(text, b);
    p.glyph_boxes_for_test(r.start, r.end)
        .iter()
        .fold((f32::MAX, f32::MIN), |(l, rr), g| (l.min(g.0), rr.max(g.2)))
}

/// Whether the character at `b` is right-to-left (an odd UAX #9 level) under
/// the paragraph base `direction` (`Auto`: the first strong character).
fn rtl_at(text: &str, direction: LayoutDirection, b: usize) -> bool {
    let base = match direction {
        LayoutDirection::Ltr => Some(Level::ltr()),
        LayoutDirection::Rtl => Some(Level::rtl()),
        _ => None,
    };
    BidiInfo::new(text, base).levels[b].is_rtl()
}

const ARABIC: &str = "\u{062D}\u{0641}\u{0638} \u{0627}\u{0644}\u{062A}\u{063A}\u{064A}\u{064A}\u{0631}\u{0627}\u{062A}";
const SAVE_AR: &str = "Save \u{062D}\u{0641}\u{0638}";
const AR_SAVE: &str = "\u{062D}\u{0641}\u{0638} Save";
const HEBREW_MIX: &str = "abc \u{05D0}\u{05D1}\u{05D2}";

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=behavioural; mechanism=C3 — the end-of-text caret stands on the trailing edge of the last LOGICAL character by that character's direction: "Save حفظ" at the left end of "حفظ" (its last character ظ's left edge), "حفظ Save" at the right end of "Save" (e's right edge)
#[test]
fn the_end_caret_stands_after_the_last_logical_character_both_ways() {
    let mut failures = Vec::new();
    for text in [SAVE_AR, AR_SAVE] {
        let p = laid(text, LayoutDirection::Auto, 300.0);
        let last = text.char_indices().last().map(|(i, _)| i).unwrap();
        let (l, r) = glyph(&p, text, last);
        let rtl = rtl_at(text, LayoutDirection::Auto, last);
        let want = if rtl { l } else { r };
        let got = p.caret_rect(BytePos(text.len())).origin.x;
        if (got - want).abs() > 0.5 {
            failures.push(format!(
                "{text:?}: the end caret stands at x {got:.2}; the last character {:?} ({}) ends at {want:.2} (glyph {l:.2}..{r:.2})",
                &text[char_at(text, last)],
                if rtl { "right-to-left" } else { "left-to-right" }
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "[w5-141 C3 end caret]\n{}",
        failures.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=behavioural; mechanism=C2 — a click a quarter of a glyph in from its LEADING edge (by the character's direction) answers the character's byte, a quarter in from its TRAILING edge the next character's byte; on Arabic, on "Save حفظ", "حفظ Save" and "abc אבג" — the click and the caret agree across run boundaries
#[test]
fn a_click_on_a_glyphs_leading_half_answers_it_and_on_its_trailing_half_the_next_character() {
    let mut failures = Vec::new();
    for text in [ARABIC, SAVE_AR, AR_SAVE, HEBREW_MIX] {
        let p = laid(text, LayoutDirection::Auto, 300.0);
        let y = p.height() / 2.0;
        for (b, ch) in text.char_indices() {
            if ch == ' ' {
                // A space between two runs takes the paragraph's level; its
                // halves are asked through the characters beside it.
                continue;
            }
            let next = b + ch.len_utf8();
            let (l, r) = glyph(&p, text, b);
            let w = r - l;
            if w <= 1.0 {
                continue;
            }
            let rtl = rtl_at(text, LayoutDirection::Auto, b);
            let (lead_x, trail_x) = if rtl {
                (r - w / 4.0, l + w / 4.0)
            } else {
                (l + w / 4.0, r - w / 4.0)
            };
            let at_lead = hit_test_paragraph(&p, Point::new(lead_x, y));
            let at_trail = hit_test_paragraph(&p, Point::new(trail_x, y));
            if at_lead != b || at_trail != next {
                failures.push(format!(
                    "{text:?} {ch:?} at byte {b} ({}; glyph {l:.2}..{r:.2}): the leading half answers {at_lead} (want {b}), the trailing half {at_trail} (want {next})",
                    if rtl { "right-to-left" } else { "left-to-right" }
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "[w5-141 C2 glyph halves] {} glyphs\n{}",
        failures.len(),
        failures.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=behavioural; mechanism=the line-start branch — the first character of every soft-wrapped row of an Arabic paragraph stands on its RIGHT edge (the row's leading edge), on that row
#[test]
fn the_first_byte_of_a_wrapped_right_to_left_row_stands_on_that_rows_right_edge() {
    let text = [ARABIC; 4].join(" ");
    let p = laid(&text, LayoutDirection::Auto, 120.0);
    let rows = p.line_count();
    assert!(
        rows >= 3,
        "precondition: the paragraph wraps into at least 3 rows at 120 px (got {rows})"
    );
    let mut failures = Vec::new();
    for k in 1..rows {
        // The row's first CHARACTER with ink (a row may begin at the space
        // its wrap broke on, which has no glyph box of its own).
        let range = p.line_range(k);
        let Some(start) = text[range.clone()]
            .char_indices()
            .find(|(_, c)| !c.is_whitespace())
            .map(|(i, _)| range.start + i)
        else {
            continue;
        };
        let (l, r) = glyph(&p, &text, start);
        let caret = p.caret_rect(BytePos(start));
        let (row_top, _) = p.line_box_for_byte(BytePos(start)).expect("a row box");
        if (caret.origin.x - r).abs() > 0.5
            || (caret.origin.y - row_top).abs() > caret.size.height.max(1.0)
        {
            failures.push(format!(
                "row {k}: the caret at its first byte {start} ({:?}) stands at ({:.2}, {:.2}); the row's right edge is {r:.2} (glyph {l:.2}..{r:.2}), the row's top {row_top:.2}",
                &text[char_at(&text, start)],
                caret.origin.x,
                caret.origin.y
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "[w5-141 wrapped row start]\n{}",
        failures.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=behavioural; mechanism=hit_test_paragraph's clamps by the line's direction — a click LEFT of a right-to-left line answers its END, RIGHT of it its START; a left-to-right line the other way round (control)
#[test]
fn a_click_beside_a_line_lands_on_its_near_end_by_the_lines_direction() {
    let mut failures = Vec::new();
    // Right-to-left: the line hugs the right edge of a 200-px box.
    let p = laid(ARABIC, LayoutDirection::Auto, 200.0);
    let y = p.height() / 2.0;
    let left_of = hit_test_paragraph(&p, Point::new(1.0, y));
    let right_of = hit_test_paragraph(&p, Point::new(260.0, y));
    if left_of != ARABIC.len() || right_of != 0 {
        failures.push(format!(
            "right-to-left: left of the line answers {left_of} (want the end {}), right of it {right_of} (want 0)",
            ARABIC.len()
        ));
    }
    let latin = "Save it";
    let p = laid(latin, LayoutDirection::Auto, 200.0);
    let y = p.height() / 2.0;
    let left_of = hit_test_paragraph(&p, Point::new(-5.0, y));
    let right_of = hit_test_paragraph(&p, Point::new(190.0, y));
    if left_of != 0 || right_of != latin.len() {
        failures.push(format!(
            "left-to-right (control): left of the line answers {left_of} (want 0), right of it {right_of} (want {})",
            latin.len()
        ));
    }
    assert!(
        failures.is_empty(),
        "[w5-141 beside the line]\n{}",
        failures.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=behavioural; mechanism=the Skia geometry path (a pure-ASCII text, which the synthetic tail does not take) — "1 2" in a right-to-left paragraph: the space is a right-to-left run and its caret stands on its RIGHT edge; the digits' carets on their left edges; the end caret after the last logical character "2"
#[test]
fn a_right_to_left_run_in_an_ascii_paragraph_stands_on_its_leading_edge() {
    let text = "1 2";
    let p = laid(text, LayoutDirection::Rtl, 300.0);
    let mut failures = Vec::new();
    for b in 0..text.len() {
        let (l, r) = glyph(&p, text, b);
        let rtl = rtl_at(text, LayoutDirection::Rtl, b);
        let want = if rtl { r } else { l };
        let got = p.caret_rect(BytePos(b)).origin.x;
        if (got - want).abs() > 0.5 {
            failures.push(format!(
                "byte {b} ({:?}, {}): the caret at {got:.2}, its leading edge {want:.2} (glyph {l:.2}..{r:.2})",
                &text[b..b + 1],
                if rtl { "right-to-left" } else { "left-to-right" }
            ));
        }
    }
    let (_, r2) = glyph(&p, text, 2);
    let end = p.caret_rect(BytePos(text.len())).origin.x;
    if (end - r2).abs() > 0.5 {
        failures.push(format!(
            "the end caret at {end:.2}; after the last logical character \"2\" is {r2:.2}"
        ));
    }
    assert!(
        failures.is_empty(),
        "[w5-141 Skia path]\n{}",
        failures.join("\n")
    );
}
