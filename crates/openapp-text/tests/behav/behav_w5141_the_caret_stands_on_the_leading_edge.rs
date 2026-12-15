//! **The caret stands on the leading edge of a character, and the hit test at
//! the caret answers the caret's offset** (card `w5-141`; the witness lands
//! with `w5-105a`, which measured the defect).
//!
//! A caret at byte offset `b` stands on the LEADING edge of the character at
//! `b`: its left edge in a left-to-right run, its RIGHT edge in a right-to-left
//! run. `LaidOutParagraph::caret_rect` returns the glyph box's LEFT edge in
//! every branch, whatever the run's direction, and the end-of-text caret the
//! last character's right edge. `hit_test` follows the same left-to-right
//! reading. So in a right-to-left run the caret stands one character off, the
//! end caret stands inside the text, and a click at the caret answers another
//! offset (measured on "حفظ التغييرات" at 14 px: the caret at byte 0 stands at
//! 291.40, the left edge of `ح`, whose right edge is the paragraph's right edge
//! 300.0; the hit test at 291.40 answers byte 4).
//!
//! The legs:
//! - LEADING EDGE: the caret at the first byte of every run stands on that
//!   run's leading edge — on a pure right-to-left paragraph (one run) and on
//!   a neutral text in a right-to-left paragraph ("1 – 2": the digits are
//!   left-to-right runs, the space and the dash a right-to-left run), and the
//!   end-of-text caret of the pure right-to-left paragraph at the text's LEFT
//!   end (in the mixed paragraph the last run's trailing edge and the
//!   paragraph's end are two places; which one is a convention, not asked);
//! - COHERENCE: on the pure right-to-left paragraph, for every offset, the
//!   hit test at the caret's x answers that offset. (A paragraph that mixes
//!   directions has offsets that share one x — the two sides of a run
//!   boundary — so coherence is asked where each x is one offset.)
//! - CONTROL: a left-to-right paragraph passes both (green today).
//!
//! RED today (registered in `scripts/known_red_tests.txt`, closer `w5-141`).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

type Point = openapp_geo::space::Point<openapp_geo::space::Local>;
use openapp_geo::LayoutDirection;
use openapp_paint::Color;
use openapp_text::{BytePos, LaidOutParagraph, TextLayoutEngine, TextStyle};

const WIDTH: f32 = 300.0;

fn laid(text: &str, direction: LayoutDirection) -> LaidOutParagraph {
    let mut style = TextStyle::plain(14.0, Color::rgba(0, 0, 0, 255));
    style.direction = direction;
    TextLayoutEngine::new().layout(text, &style, WIDTH, openapp_geo::LayoutDirection::Ltr)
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

/// The leading-edge leg: `runs` are (first byte, right-to-left?) of each run;
/// `end` is where the end-of-text caret belongs (`None`: not asked).
fn leading_edges(
    failures: &mut Vec<String>,
    name: &str,
    text: &str,
    direction: LayoutDirection,
    runs: &[(usize, bool)],
    end: Option<fn(&LaidOutParagraph, &str) -> f32>,
) {
    let p = laid(text, direction);
    for &(b, rtl) in runs {
        let (l, r) = glyph(&p, text, b);
        let want = if rtl { r } else { l };
        let got = p.caret_rect(BytePos(b)).origin.x;
        if (got - want).abs() > 0.5 {
            failures.push(format!(
                "{name}: the caret at byte {b} ({:?}, a {} run) stands at x {got:.2}; its leading edge is {want:.2} (glyph {l:.2}..{r:.2})",
                &text[char_at(text, b)],
                if rtl { "right-to-left" } else { "left-to-right" }
            ));
        }
    }
    if let Some(end) = end {
        let want = end(&p, text);
        let got = p.caret_rect(BytePos(text.len())).origin.x;
        if (got - want).abs() > 0.5 {
            failures.push(format!(
                "{name}: the end-of-text caret stands at x {got:.2}; the text ends at {want:.2}"
            ));
        }
    }
}

/// The coherence leg: for every character boundary, the hit test at the
/// caret's x (mid-line) answers that boundary.
fn coherence(failures: &mut Vec<String>, name: &str, text: &str, direction: LayoutDirection) {
    let p = laid(text, direction);
    let y = p.height() / 2.0;
    let mut wrong = Vec::new();
    for b in text.char_indices().map(|(i, _)| i).chain([text.len()]) {
        let x = p.caret_rect(BytePos(b)).origin.x;
        let hit = p.hit_test(Point::new(x, y));
        if hit != Some(b) {
            wrong.push(format!("byte {b}: caret x {x:.2}, hit {hit:?}"));
        }
    }
    if !wrong.is_empty() {
        failures.push(format!(
            "{name}: the hit test at the caret answers another offset at {} of {} offsets — {}",
            wrong.len(),
            text.chars().count() + 1,
            wrong.join("; ")
        ));
    }
}

/// The left end of the paragraph's ink.
fn ink_left(p: &LaidOutParagraph, text: &str) -> f32 {
    text.char_indices()
        .map(|(i, _)| glyph(p, text, i).0)
        .fold(f32::MAX, f32::min)
}

/// The right end of the paragraph's ink.
fn ink_right(p: &LaidOutParagraph, text: &str) -> f32 {
    text.char_indices()
        .map(|(i, _)| glyph(p, text, i).1)
        .fold(f32::MIN, f32::max)
}

const ARABIC: &str = "حفظ التغييرات";
const NEUTRAL: &str = "1 \u{2013} 2";

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=behavioural; mechanism=in a right-to-left run the caret at a run's first byte stands on the run's leading (right) edge, the end-of-text caret at the text's left end, and the hit test at every caret answers the caret's offset — on "حفظ التغييرات" and on "1 – 2" in a right-to-left paragraph
#[test]
fn the_caret_and_the_hit_test_agree_in_a_right_to_left_run() {
    let mut failures = Vec::new();
    leading_edges(
        &mut failures,
        "Arabic",
        ARABIC,
        LayoutDirection::Auto,
        &[(0, true)],
        Some(ink_left),
    );
    leading_edges(
        &mut failures,
        "neutral in a right-to-left paragraph",
        NEUTRAL,
        LayoutDirection::Rtl,
        &[(0, false), (1, true), (NEUTRAL.len() - 1, false)],
        None,
    );
    coherence(&mut failures, "Arabic", ARABIC, LayoutDirection::Auto);
    assert!(
        failures.is_empty(),
        "[w5-141] the caret stands off the leading edge of a right-to-left run, and the hit test at the caret answers another offset ({} legs)\n{}",
        failures.len(),
        failures.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=behavioural; mechanism=CONTROL — in a left-to-right paragraph the caret at byte 0 stands on the left edge, the end-of-text caret at the text's right end, and the hit test at every caret answers the caret's offset
#[test]
fn the_caret_and_the_hit_test_agree_in_a_left_to_right_run() {
    let latin = "Save it";
    let mut failures = Vec::new();
    leading_edges(
        &mut failures,
        "Latin",
        latin,
        LayoutDirection::Auto,
        &[(0, false)],
        Some(ink_right),
    );
    coherence(&mut failures, "Latin", latin, LayoutDirection::Auto);
    assert!(
        failures.is_empty(),
        "[w5-141 control]\n{}",
        failures.join("\n")
    );
}
