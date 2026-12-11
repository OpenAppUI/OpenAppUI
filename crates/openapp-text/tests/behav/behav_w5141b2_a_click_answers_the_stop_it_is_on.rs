//! **A click answers the caret stop it is on — at a direction change too**
//! (card `w5-141b2`, ruling R1).
//!
//! In `x = "حفظ";` the Arabic run is drawn right to left between the two
//! quotes: `x = "` `ظفح` `";`. Where the runs meet, one x holds two stops —
//! the opening quote's trailing edge is also `ظ`'s trailing (left) edge, the
//! closing quote's leading edge is also `ح`'s leading (right) edge. A click on
//! a glyph's half answers the stop on THAT glyph's edge, placed:
//!
//! - the right half of the opening `"` → offset 5, Upstream (the quote's
//!   trailing edge; offset 5 Downstream is `ح`'s far edge);
//! - the left half of `ظ` → offset 11, Upstream (`ظ`'s trailing edge);
//! - the right half of `ح` → offset 5, Downstream (`ح`'s leading edge);
//! - the left half of the closing `"` → offset 11, Downstream.
//!
//! Both geometries: Skia's (a plain line) and the synthetic table (a tabbed
//! line — a tab makes the paragraph's geometry the full-cover synthetic
//! table, `build_tabbed_geometry`). The oracle is each glyph's box
//! (`glyph_boxes_for_test`), not the caret code under test.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

type Point = openapp_geo::space::Point<openapp_geo::space::Local>;
use openapp_geo::LayoutDirection;
use openapp_paint::Color;
use openapp_text::{
    hit_test_paragraph, hit_test_paragraph_placed, Affinity, BytePos, LaidOutParagraph,
    ParagraphOptions, TextLayoutEngine, TextStyle,
};

const PLAIN: &str = "x = \"\u{062D}\u{0641}\u{0638}\";";
const TABBED: &str = "\tx = \"\u{062D}\u{0641}\u{0638}\";";
/// How far the answered caret may stand from the clicked glyph's edge.
const SLACK: f32 = 0.5;

fn style() -> TextStyle {
    let mut style = TextStyle::plain(14.0, Color::rgba(0, 0, 0, 255));
    style.direction = LayoutDirection::Ltr;
    style
}

fn plain() -> LaidOutParagraph {
    TextLayoutEngine::new().layout(PLAIN, &style(), 400.0, openapp_geo::LayoutDirection::Ltr)
}

fn tabbed() -> LaidOutParagraph {
    let opts = ParagraphOptions::default().with_tab_width(Some(40.0));
    TextLayoutEngine::new().layout_with_paragraph_options(
        TABBED,
        &style(),
        400.0,
        opts,
        openapp_geo::LayoutDirection::Ltr,
    )
}

/// The glyph box `(left, top, right, bottom)` of the character at `start`.
fn glyph(p: &LaidOutParagraph, text: &str, start: usize) -> Option<(f32, f32, f32, f32)> {
    let end = start + text[start..].chars().next()?.len_utf8();
    p.glyph_boxes_for_test(start, end)
        .into_iter()
        .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
}

/// One click: `(what, the clicked character's start, the clicked quarter:
/// left?, the answer, the edge it stands on: left?)`.
type Click = (&'static str, usize, bool, (usize, Affinity), bool);

/// The four clicks.
fn clicks(text: &str) -> [Click; 4] {
    let open = text.find('"').expect("opening quote");
    let close = text.rfind('"').expect("closing quote");
    let ha = text.find('\u{062D}').expect("ح");
    let za = text.find('\u{0638}').expect("ظ");
    [
        (
            "the right half of the opening quote",
            open,
            false,
            (open + 1, Affinity::Upstream),
            false,
        ),
        (
            "the left half of ظ",
            za,
            true,
            (za + 2, Affinity::Upstream),
            true,
        ),
        (
            "the right half of ح",
            ha,
            false,
            (ha, Affinity::Downstream),
            false,
        ),
        (
            "the left half of the closing quote",
            close,
            true,
            (close, Affinity::Downstream),
            true,
        ),
    ]
}

fn findings(label: &str, text: &str, p: &LaidOutParagraph) -> Vec<String> {
    let mut failures = Vec::new();
    for (what, start, left_quarter, want, on_left) in clicks(text) {
        let Some((l, t, r, b)) = glyph(p, text, start) else {
            failures.push(format!("{label}: {what}: the glyph has no box"));
            continue;
        };
        let x = if left_quarter {
            l + (r - l) * 0.25
        } else {
            l + (r - l) * 0.75
        };
        let at = Point::new(x, (t + b) * 0.5);
        let got = hit_test_paragraph_placed(p, at);
        if got != want {
            failures.push(format!(
                "{label}: {what} (x {x:.2}) answers {got:?}, want {want:?}"
            ));
        }
        let offset = hit_test_paragraph(p, at);
        if offset != want.0 {
            failures.push(format!(
                "{label}: {what} (x {x:.2}): hit_test_paragraph answers {offset}, want {}",
                want.0
            ));
        }
        let edge = if on_left { l } else { r };
        let caret = p.caret_rect_at(BytePos(got.0), got.1).origin.x;
        if (caret - edge).abs() > SLACK {
            failures.push(format!("{label}: {what}: the answered caret stands at x {caret:.2}, not at the clicked edge x {edge:.2}"));
        }
    }
    failures
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=behavioural; mechanism=on `x = "حفظ";` laid out by Skia AND by the tabbed synthetic table: a click on the right half of the opening quote / the left half of ظ / the right half of ح / the left half of the closing quote answers (5, Upstream) / (11, Upstream) / (5, Downstream) / (11, Downstream) through hit_test_paragraph_placed, the same offset through hit_test_paragraph, and the placed caret stands on the clicked glyph's edge (glyph boxes)
#[test]
fn a_click_at_a_direction_change_answers_the_stop_on_the_clicked_glyph() {
    let mut failures = findings("Skia", PLAIN, &plain());
    failures.extend(findings("synthetic (tabbed)", TABBED, &tabbed()));
    assert!(
        failures.is_empty(),
        "[w5-141b2 R1] {} findings\n{}",
        failures.len(),
        failures.join("\n")
    );
}
