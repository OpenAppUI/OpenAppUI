//! Native geometry originals for A's approved paragraph transition policy.
//! Source only until separately reviewed registration and exact execution.
use super::*;
use crate::{CellParagraph, DocPageLayout, PageSetup, ParagraphSpacing, RichStyle};
use openapp_paint::Color;

fn base() -> TextStyle {
    TextStyle::plain(14.0, Color::rgb(0, 0, 0))
}
fn props(before: f32, after: f32) -> ParagraphProps {
    ParagraphProps {
        spacing: ParagraphSpacing { before, after },
        ..Default::default()
    }
}
fn setup() -> PageSetup {
    PageSetup {
        page_width: 240.0,
        page_height: 100.0,
        margin_top: 10.0,
        margin_bottom: 10.0,
        margin_left: 10.0,
        margin_right: 10.0,
        ..Default::default()
    }
}
fn body() -> RichDocModel {
    let mut m = RichDocModel::new();
    m.push_paragraph("first", RichStyle::plain());
    m.push_paragraph("second", RichStyle::plain());
    m
}
#[test]
fn continuous_body_uses_start_max_adjacent_gap_and_terminal_after() {
    let mut m = body();
    m.set_paragraph_props(0, props(12.0, 18.0));
    m.set_paragraph_props(1, props(9.0, 7.0));
    let mut index = DocLayoutIndex::new();
    index.relayout(&m, &base(), 220.0);
    let e = index.entries();
    assert_eq!(e.len(), 2);
    for row in e {
        let p = row.shaped().expect("actual native paragraph");
        assert!(p.height() > 0.0);
        assert_eq!(p.line_count(), 1);
    }
    assert_eq!(
        e[0].y, 12.0,
        "actual continuous body starts with authored before spacing"
    );
    assert_eq!(
        e[1].y,
        e[0].y + e[0].height + 18.0 + index.block_gap(),
        "actual adjacent body spacing is max(after,before) plus existing gap"
    );
    assert_eq!(
        index.total_height(),
        e[1].y + e[1].height + 7.0,
        "terminal continuous after spacing contributes extent"
    );
}
#[test]
fn continuous_cell_uses_start_max_adjacent_gap_and_terminal_after() {
    let mut m = RichDocModel::new();
    m.push_table(1, 1);
    let mut cell = StyledParagraphCell::with_text("first", RichStyle::plain());
    cell.paras[0].props = props(12.0, 18.0);
    cell.paras.push(CellParagraph {
        formatting: Default::default(),
        text: crate::StyledString::with_text("second", RichStyle::plain()),
        props: props(9.0, 7.0),
    });
    assert!(m.set_table_cell(0, CellAddr::new(0, 0), cell));
    let mut index = DocLayoutIndex::new();
    index.relayout(&m, &base(), 220.0);
    let BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
        panic!("actual native cell table")
    };
    let p = &rows[0].cells[0].paras;
    assert_eq!(p.len(), 2);
    assert!(p
        .iter()
        .all(|p| p.shaped.height() > 0.0 && p.shaped.line_count() == 1));
    assert_eq!(
        p[0].y, 12.0,
        "actual continuous cell starts with authored before spacing"
    );
    assert_eq!(
        p[1].y,
        p[0].y + p[0].shaped.height() + 18.0,
        "cell adjacency uses max(after,before) with zero legacy gap"
    );
    assert_eq!(
        rows[0].height,
        p[1].y + p[1].shaped.height() + 7.0 + 2.0 * TABLE_CELL_PADDING,
        "terminal cell after contributes row extent independently of row minimum"
    );
}
#[test]
fn paged_document_start_caps_max_before_to_leave_actual_first_line() {
    let mut m = RichDocModel::new();
    let id = m.push_paragraph("first", RichStyle::plain());
    m.set_paragraph_props(0, props(f32::MAX, 0.0));
    let mut index = DocLayoutIndex::new();
    index.relayout(&m, &base(), setup().content_width());
    let p = index.entries()[0].shaped().unwrap();
    assert_eq!(p.line_count(), 1);
    let h = p.line_box(0).1;
    assert!(h > 0.0 && h < setup().content_height());
    let mut pages = DocPageLayout::new();
    pages.paginate(&index, setup());
    assert_eq!(
        pages.pages().len(),
        1,
        "an extreme gap must not manufacture empty pages"
    );
    let placed = pages.pages()[0]
        .y_offset_for_block(id)
        .expect("actual first native line slice");
    assert_eq!(
        placed,
        setup().content_height() - h,
        "actual hard start caps before to leave first native line"
    );
    assert_eq!(
        m.paragraph(0).props().spacing.before.to_bits(),
        f32::MAX.to_bits(),
        "effective cap preserves authored value"
    );
}
#[test]
fn explicit_page_break_retains_next_paragraph_before() {
    let mut m = RichDocModel::new();
    m.push_paragraph("first", RichStyle::plain());
    m.push_page_break();
    let id = m.push_paragraph("second", RichStyle::plain());
    m.set_paragraph_props(2, props(12.0, 0.0));
    let mut index = DocLayoutIndex::new();
    index.relayout(&m, &base(), setup().content_width());
    assert_eq!(index.entries()[2].shaped().unwrap().line_count(), 1);
    let mut pages = DocPageLayout::new();
    pages.paginate(&index, setup());
    assert_eq!(
        pages.page_for_block(id),
        Some(1),
        "actual authored break places second paragraph on next page"
    );
    assert_eq!(
        pages.pages()[1].y_offset_for_block(id),
        Some(12.0),
        "actual explicit page break retains following before spacing"
    );
}
#[test]
fn zero_and_invalid_import_keep_native_geometry_and_existing_body_gap() {
    let m = body();
    let mut a = DocLayoutIndex::new();
    a.relayout(&m, &base(), 220.0);
    let mut invalid = body();
    invalid.set_paragraph_props(0, props(f32::NAN, -3.0));
    invalid.set_paragraph_props(1, props(f32::INFINITY, -0.0));
    let mut b = DocLayoutIndex::new();
    b.relayout(&invalid, &base(), 220.0);
    assert_eq!(a.total_height(), b.total_height());
    assert_eq!(a.entries().len(), 2);
    for (x, y) in a.entries().iter().zip(b.entries()) {
        assert_eq!((x.y, x.height), (y.y, y.height));
        let p = x.shaped().unwrap();
        let q = y.shaped().unwrap();
        assert_eq!(p.line_count(), q.line_count());
        assert_eq!(p.line_box(0), q.line_box(0));
        assert_eq!(p.line_range(0), q.line_range(0));
    }
    assert_eq!(a.entries()[1].y, a.entries()[0].height + a.block_gap());
}
