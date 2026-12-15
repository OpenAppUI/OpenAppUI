//! **w5-184 — a document table's grid mirrors under a right-to-left window
//! (the engine fact, below the widget).**
//!
//! `layout_table` tiled the columns left-to-right whatever the window
//! direction, so under Rtl the logical column 0 stayed at the LEFT, while every
//! other row host mirrors. The rule: under Rtl the logical column 0 sits at the
//! trailing (right) edge and columns run leftward. `x_offset` is measured from
//! the LEADING edge (right under Rtl; ruling R1), so a direction flip keeps the
//! table on its leading margin. The cell TEXT keeps its own paragraph
//! direction (not this file's concern).
//!
//! Real f32 geometry off `DocLayoutIndex::relayout`, the path the widget paints
//! and hit-tests from.
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken /
//! invert its assertions.

#![forbid(unsafe_code)]

use openapp_geo::LayoutDirection;
use openapp_paint::Color;
use openapp_text::{BlockLayoutKind, BytePos, DocCaret, DocLayoutIndex, RichDocModel, TextStyle};

fn base_style() -> TextStyle {
    TextStyle::plain(14.0, Color::rgb(0, 0, 0))
}

fn doc_with_table(cols: u32) -> RichDocModel {
    let mut doc = RichDocModel::new();
    doc.insert_table_block(
        DocCaret {
            block: 0,
            pos: BytePos(0),
        },
        1,
        cols,
    );
    doc
}

/// Row 0's cell boxes `(left, right)` of the table at block 1, laid out at
/// `wrap` under `direction`.
fn boxes(doc: &RichDocModel, wrap: f32, direction: LayoutDirection) -> Vec<(f32, f32)> {
    let mut idx = DocLayoutIndex::new();
    idx.set_window_direction(direction);
    idx.relayout(doc, &base_style(), wrap);
    match &idx.entries()[1].kind {
        BlockLayoutKind::Table(rows) => {
            rows[0].cells.iter().map(|c| (c.x, c.x + c.width)).collect()
        }
        _ => panic!("block 1 is not a laid-out table"),
    }
}

fn close(a: (f32, f32), b: (f32, f32)) -> bool {
    (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01
}

#[test]
fn an_auto_fill_table_runs_its_columns_right_to_left_under_rtl() {
    let doc = doc_with_table(2);
    let ltr = boxes(&doc, 400.0, LayoutDirection::Ltr);
    assert!(
        close(ltr[0], (0.0, 200.0)) && close(ltr[1], (200.0, 400.0)),
        "Ltr control: column 0 at the left, got {ltr:?}"
    );
    let rtl = boxes(&doc, 400.0, LayoutDirection::Rtl);
    assert!(
        close(rtl[0], (200.0, 400.0)),
        "Rtl: the logical column 0 sits at the RIGHT, got {rtl:?}"
    );
    assert!(
        close(rtl[1], (0.0, 200.0)),
        "Rtl: the last column sits at the LEFT, got {rtl:?}"
    );
}

#[test]
fn an_explicit_width_table_hugs_its_leading_margin_by_x_offset_under_rtl() {
    let mut doc = doc_with_table(3);
    assert!(doc.set_table_columns_px(1, &[80.0, 80.0, 80.0], 20.0));
    let ltr = boxes(&doc, 400.0, LayoutDirection::Ltr);
    assert!(
        close(ltr[0], (20.0, 100.0)),
        "Ltr control: x_offset from the left, got {ltr:?}"
    );
    let rtl = boxes(&doc, 400.0, LayoutDirection::Rtl);
    assert!(
        close(rtl[0], (300.0, 380.0)),
        "Rtl: column 0 starts x_offset from the RIGHT (leading) edge, got {rtl:?}"
    );
    assert!(
        close(rtl[1], (220.0, 300.0)),
        "Rtl: column 1 to its left, got {rtl:?}"
    );
    assert!(
        close(rtl[2], (140.0, 220.0)),
        "Rtl: column 2 leftmost, got {rtl:?}"
    );
}
