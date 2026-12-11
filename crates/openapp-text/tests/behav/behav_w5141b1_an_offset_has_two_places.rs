//! **An offset has two places at a direction boundary and at a soft wrap**
//! (card `w5-141b1`).
//!
//! `caret_rect_at(b, Upstream)` stands on the TRAILING edge of the character
//! before `b` (by that character's direction, on its row);
//! `caret_rect_at(b, Downstream)` is `caret_rect(b)` (w5-141's convention, the
//! default). `placed_affinity` keeps `Upstream` only where the two are
//! different places — exactly at a run boundary and at a soft wrap.
//! `hit_test_paragraph_placed` answers the nearer of an offset's two places,
//! and a click past a wrapped row's end stays on that row.
//!
//! The oracles are independent of the code under test: the characters' glyph
//! boxes (`glyph_boxes_for_test`), their rows (`line_box_for_byte`) and their
//! directions (`unicode_bidi`, UAX #9).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

type Point = openapp_geo::space::Point<openapp_geo::space::Local>;
use openapp_geo::LayoutDirection;
use openapp_paint::Color;
use openapp_text::{
    hit_test_paragraph_placed, Affinity, BytePos, LaidOutParagraph, TextLayoutEngine, TextStyle,
};
use unicode_bidi::BidiInfo;

const HEBREW_MIX: &str = "abc \u{05D0}\u{05D1}\u{05D2}";
const SAVE_AR: &str = "Save \u{062D}\u{0641}\u{0638}";
const LATIN: &str = "Save changes";
const WRAPPED: &str = "aaaa bbbb cccc dddd";
const NARROW: f32 = 60.0;
const SLACK: f32 = 0.5;

fn laid(text: &str, width: f32) -> LaidOutParagraph {
    let mut style = TextStyle::plain(14.0, Color::rgba(0, 0, 0, 255));
    style.direction = LayoutDirection::Ltr;
    TextLayoutEngine::new().layout(text, &style, width, openapp_geo::LayoutDirection::Ltr)
}

/// Whether the character at `b` is right-to-left under a left-to-right base.
fn rtl_at(text: &str, b: usize) -> bool {
    BidiInfo::new(text, Some(unicode_bidi::Level::ltr())).levels[b].is_rtl()
}

/// The character before `b`: its start byte.
fn before(text: &str, b: usize) -> usize {
    text[..b].char_indices().last().map_or(0, |(i, _)| i)
}

/// The trailing edge of the character starting at `start` (by its direction),
/// from its glyph box.
fn trailing_edge(p: &LaidOutParagraph, text: &str, start: usize) -> Option<f32> {
    let end = start + text[start..].chars().next()?.len_utf8();
    let boxes = p.glyph_boxes_for_test(start, end);
    let (l, r) = boxes
        .iter()
        .fold((f32::MAX, f32::MIN), |(l, r), g| (l.min(g.0), r.max(g.2)));
    (l <= r).then_some(if rtl_at(text, start) { l } else { r })
}

/// The oracle's answer: does `b` have a second place? A direction change
/// between the character before and the character at `b`, or the two on
/// different rows (a soft wrap).
fn has_two_places(p: &LaidOutParagraph, text: &str, b: usize) -> bool {
    let prev = before(text, b);
    let row = |x: usize| p.line_box_for_byte(BytePos(x)).map(|(top, _)| top);
    rtl_at(text, prev) != rtl_at(text, b)
        || (row(prev)
            .zip(row(b))
            .is_some_and(|(a, c)| (a - c).abs() > 1.0))
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=behavioural; mechanism=for every inner char boundary of "abc אבג", "Save حفظ", a Latin line and a narrow wrapped paragraph: caret_rect_at(b, Upstream) stands on the trailing edge (glyph box, UAX #9 direction) of the character before b, on that character's row; Downstream is caret_rect(b); placed_affinity keeps Upstream exactly where the oracle finds a direction change or a row change
#[test]
fn upstream_stands_after_the_character_before_and_is_kept_only_where_it_is_another_place() {
    let mut failures = Vec::new();
    for (text, width) in [
        (HEBREW_MIX, 300.0),
        (SAVE_AR, 300.0),
        (LATIN, 300.0),
        (WRAPPED, NARROW),
    ] {
        let p = laid(text, width);
        for b in text.char_indices().map(|(i, _)| i).filter(|&i| i > 0) {
            let prev = before(text, b);
            let up = p.caret_rect_at(BytePos(b), Affinity::Upstream);
            let down = p.caret_rect_at(BytePos(b), Affinity::Downstream);
            if down != p.caret_rect(BytePos(b)) {
                failures.push(format!("{text:?} byte {b}: Downstream is not caret_rect"));
            }
            if let Some(edge) = trailing_edge(&p, text, prev) {
                if (up.origin.x - edge).abs() > SLACK {
                    failures.push(format!("{text:?} byte {b}: Upstream x {:.2}, the character before ends at {edge:.2}", up.origin.x));
                }
            }
            if let Some((top, height)) = p.line_box_for_byte(BytePos(prev)) {
                let mid = up.origin.y + up.size.height / 2.0;
                if mid < top || mid > top + height {
                    failures.push(format!("{text:?} byte {b}: Upstream y {:.2} is off the row of the character before ({top:.2}..{:.2})", up.origin.y, top + height));
                }
            }
            let kept = p.placed_affinity(BytePos(b), Affinity::Upstream) == Affinity::Upstream;
            if kept != has_two_places(&p, text, b) {
                failures.push(format!(
                    "{text:?} byte {b}: placed_affinity keeps Upstream = {kept}, the oracle's second place = {}",
                    has_two_places(&p, text, b)
                ));
            }
            if p.placed_affinity(BytePos(b), Affinity::Downstream) != Affinity::Downstream {
                failures.push(format!(
                    "{text:?} byte {b}: Downstream normalises to Upstream"
                ));
            }
        }
        // The start and the end have one place each.
        for b in [0, text.len()] {
            if p.placed_affinity(BytePos(b), Affinity::Upstream) != Affinity::Downstream {
                failures.push(format!(
                    "{text:?} byte {b}: Upstream kept at an end of the text"
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "[w5-141b1] two places: {} findings\n{}",
        failures.len(),
        failures.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=behavioural; mechanism=in a narrow wrapped paragraph, a click past each wrapped row's end answers (row end, Upstream) whose caret stands on that row; a click at the next row's left answers its start Downstream on the next row; the HEBREW_MIX boundary click on the space's trailing half answers (4, Upstream) at the space's right edge
#[test]
fn the_placed_hit_stands_where_the_click_lands() {
    let mut failures = Vec::new();
    let p = laid(WRAPPED, NARROW);
    let starts: Vec<usize> = WRAPPED
        .char_indices()
        .map(|(i, _)| i)
        .filter(|&b| b > 0 && has_two_places(&p, WRAPPED, b))
        .collect();
    if starts.is_empty() {
        failures.push(format!("{WRAPPED:?} does not wrap at {NARROW}"));
    }
    for w in starts {
        let (top, height) = p
            .line_box_for_byte(BytePos(before(WRAPPED, w)))
            .expect("the row above");
        let (placed, affinity) =
            hit_test_paragraph_placed(&p, Point::new(NARROW + 20.0, top + height / 2.0));
        let r = p.caret_rect_at(BytePos(placed), affinity);
        let mid = r.origin.y + r.size.height / 2.0;
        if placed != w || affinity != Affinity::Upstream || mid < top || mid > top + height {
            failures.push(format!("{WRAPPED:?}: a click past the row ending at {w} answers ({placed}, {affinity:?}) at y {:.2}", r.origin.y));
        }
        let (next_top, next_h) = p.line_box_for_byte(BytePos(w)).expect("the row below");
        let (placed, affinity) =
            hit_test_paragraph_placed(&p, Point::new(-5.0, next_top + next_h / 2.0));
        if placed != w || affinity != Affinity::Downstream {
            failures.push(format!("{WRAPPED:?}: a click left of the row starting at {w} answers ({placed}, {affinity:?})"));
        }
    }
    let p = laid(HEBREW_MIX, 300.0);
    let space_end = trailing_edge(&p, HEBREW_MIX, 3).expect("the space's box");
    let (top, height) = p.line_box_for_byte(BytePos(0)).expect("the row");
    let (placed, affinity) =
        hit_test_paragraph_placed(&p, Point::new(space_end - 0.5, top + height / 2.0));
    let x = p.caret_rect_at(BytePos(placed), affinity).origin.x;
    if (x - space_end).abs() > SLACK {
        failures.push(format!("{HEBREW_MIX:?}: a click just before the space's end answers ({placed}, {affinity:?}) at x {x:.2}, not at {space_end:.2}"));
    }
    assert!(
        failures.is_empty(),
        "[w5-141b1] the placed hit: {} findings\n{}",
        failures.len(),
        failures.join("\n")
    );
}
