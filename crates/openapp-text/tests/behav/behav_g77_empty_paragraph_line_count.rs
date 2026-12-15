//! G77 — the K1 completion: an empty-but-SHAPED paragraph reports its one
//! line box through the LINE accessors, not just through `height()`.
//!
//! K1 (`6144a67f4` lineage) restored `height()` for the styled-empty
//! paragraph, but `line_count()` still echoed Skia's `line_number()` — `0`
//! for an empty `add_text` — so every consumer that sizes off LINE BOXES
//! (the paged carve above all: `doc_page_layout.rs` builds cumulative
//! per-line bottoms) still measured the empty paragraph at `0.0` and
//! stacked its successor at the SAME y. Consumer-measured on
//! `["Alpha", "", "Bravo"]`: index entry (h 18) correct, paragraph
//! `(line_count 0, height 18)` inconsistent, paged `block_rects` empty-para
//! h 0.0 with Bravo at the identical y — the owner's double-Enter symptom,
//! one tier below the K1 fix.
//!
//! Contract pinned here (mirrors `height()`'s documented empty-but-shaped
//! clause, paragraph.rs): a SHAPED paragraph always occupies one line box —
//! `line_count() == 1`, `line_box(0) == (0.0, height())`, `line_range(0)`
//! is the empty byte span `0..0` (no debug-assert). Only the UNSHAPED
//! `new_empty` placeholder keeps `line_count() == 0`.

use openapp_paint::Color;
use openapp_text::{
    DocLayoutIndex, DocPageLayout, LaidOutParagraph, PageSetup, RichDocModel, RichStyle,
    TextLayoutEngine, TextStyle,
};

const EPS: f32 = 0.05;

fn base() -> TextStyle {
    TextStyle::plain(14.0, Color::rgb(0, 0, 0))
}

fn page(content_h: f32, content_w: f32) -> PageSetup {
    (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(content_w)
        .with_page_height(content_h)
        .with_margin_top(0.0)
        .with_margin_right(0.0)
        .with_margin_bottom(0.0)
        .with_margin_left(0.0)
        .with_column_count(1)
        .with_column_gap(0.0)
}

/// Arm 1 — the accessor triple on an engine-shaped empty paragraph: one
/// line box, framed exactly like the height contract, empty byte span.
#[test]
fn empty_shaped_paragraph_reports_one_line_box() {
    let p = TextLayoutEngine::new().layout("", &base(), 400.0, openapp_geo::LayoutDirection::Ltr);
    assert!(
        p.height() > 0.0,
        "K1 precondition: empty-but-shaped height() must be one line box, got {}",
        p.height()
    );
    assert_eq!(
        p.line_count(),
        1,
        "an empty-but-shaped paragraph occupies ONE line box (height contract parity)"
    );
    let (top, h) = p.line_box(0);
    assert!(
        top.abs() < EPS,
        "the empty line box starts at y 0, got {top}"
    );
    assert!(
        (h - p.height()).abs() < EPS,
        "line_box(0) height {} must equal height() {}",
        h,
        p.height()
    );
    assert_eq!(
        p.line_range(0),
        0..0,
        "the one empty line spans the empty byte range"
    );
}

/// Arm 2 — the same triple on the DOC path: the empty paragraph a
/// `RichDocModel` mints, shaped through `DocLayoutIndex` (the shipping
/// route into the paged carve).
#[test]
fn doc_shaped_empty_paragraph_reports_one_line_box() {
    let mut m = RichDocModel::new();
    let _a = m.push_paragraph("Alpha", RichStyle::plain());
    let e = m.push_paragraph("", RichStyle::plain());
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base(), 400.0);
    let entry = idx.entries().iter().find(|x| x.id == e).expect("present");
    let p = entry.shaped().expect("empty paragraph is shaped");
    assert_eq!(p.line_count(), 1, "doc-path empty paragraph: one line box");
    let (top, h) = p.line_box(0);
    assert!(top.abs() < EPS);
    assert!((h - p.height()).abs() < EPS);
    assert!(p.height() > 0.0);
}

/// Arm 3 — THE consumer symptom: the paged carve gives the empty paragraph
/// a real slice height and stacks its successor BELOW it, not at the same y.
#[test]
fn paged_carve_gives_the_empty_paragraph_its_row() {
    let mut m = RichDocModel::new();
    let a = m.push_paragraph("Alpha", RichStyle::plain());
    let e = m.push_paragraph("", RichStyle::plain());
    let b = m.push_paragraph("Bravo", RichStyle::plain());
    let mut idx = DocLayoutIndex::new();
    idx.relayout(&m, &base(), 400.0);

    // The index already reports the correct row height — the reference the
    // carve must agree with.
    let index_h = idx
        .entries()
        .iter()
        .find(|x| x.id == e)
        .and_then(|x| x.shaped())
        .map(|p| p.height())
        .expect("empty para shaped");
    assert!(index_h > 0.0);

    let mut pl = DocPageLayout::new();
    idx.set_block_gap(0.0);
    pl.paginate(&idx, page(1000.0, 400.0));
    assert_eq!(pl.pages().len(), 1, "everything fits on one page");
    let pg = &pl.pages()[0];

    let (_, slice) = pl.slices_for_block(e).pop().expect("empty para is placed");
    assert!(
        (slice.height - index_h).abs() < EPS,
        "the empty paragraph's slice must consume its line box ({index_h}), got {}",
        slice.height
    );

    let ya = pg.y_offset_for_block(a).expect("alpha placed");
    let ye = pg.y_offset_for_block(e).expect("empty placed");
    let yb = pg.y_offset_for_block(b).expect("bravo placed");
    assert!(
        ye > ya + EPS,
        "empty paragraph sits below Alpha (ya {ya}, ye {ye})"
    );
    assert!(
        yb > ye + EPS,
        "Bravo sits BELOW the empty paragraph — the double-Enter row exists (ye {ye}, yb {yb})"
    );
    assert!(
        (yb - ye - index_h).abs() < EPS,
        "Bravo is exactly one empty-line box below (ye {ye}, yb {yb}, line {index_h})"
    );
}

/// Arm 4 — the contract DISTINCTION: the unshaped `new_empty` placeholder
/// (no Skia paragraph at all) still reports zero lines.
#[test]
fn unshaped_new_empty_still_reports_zero_lines() {
    let p = LaidOutParagraph::new_empty();
    assert_eq!(p.line_count(), 0, "unshaped placeholder: no line boxes");
    assert_eq!(p.line_box(0), (0.0, 0.0), "graceful fallback unchanged");
    assert!(p.height() <= 0.0 + EPS, "new_empty height stays 0.0");
}

/// Arm 5 — regression guard: non-empty counts are untouched (no +1 drift),
/// including a soft-wrapped multi-line paragraph.
#[test]
fn non_empty_line_counts_are_unchanged() {
    let one =
        TextLayoutEngine::new().layout("Alpha", &base(), 400.0, openapp_geo::LayoutDirection::Ltr);
    assert_eq!(one.line_count(), 1);
    let wrapped = TextLayoutEngine::new().layout(
        "lorem ipsum dolor sit amet consectetur adipiscing elit sed do eiusmod",
        &base(),
        120.0,
        openapp_geo::LayoutDirection::Ltr,
    );
    assert!(
        wrapped.line_count() >= 2,
        "narrow width wraps: got {}",
        wrapped.line_count()
    );
    // Cumulative line boxes still sum to the paragraph height (the carve's
    // arithmetic identity).
    let cum: f32 = {
        let n = wrapped.line_count();
        let (top, h) = wrapped.line_box(n - 1);
        top + h
    };
    assert!((cum - wrapped.height()).abs() < 0.6);
}
