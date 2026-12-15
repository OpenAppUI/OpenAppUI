//! Heat 3 lane C — hunt U5-20 (RED-first, compile-gated until the mode lands).
//!
//! A document table has a typed sizing mode (`TableSizing`, fill / fixed px /
//! fit content), a width door (`RichDocModel::set_table_sizing`), and a
//! document-wide default for new tables (`RichDocModel::set_table_defaults`).
//! Geometry is read off `DocLayoutIndex::relayout` (the path the widget paints
//! and hit-tests from). Ruling (heat 3): a fixed table wider than the wrap is
//! CLAMPED to the wrap, its columns scaled down proportionally.
//!
//! RED at base: there is no `TableSizing` (G86's `width: Option<f32>` is an
//! implicit two-way mode), no width door, no document default — this module
//! does not compile until the U5-20 commit registers it.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_model::CellAddr;

use openapp_paint::Color;
use openapp_text::{
    BlockLayoutKind, BytePos, DocCaret, DocLayoutIndex, DocTableDefaults, RichDocModel, RichStyle,
    StyledParagraphCell, TableSizing, TextStyle,
};

fn base() -> TextStyle {
    TextStyle::plain(14.0, Color::rgb(0, 0, 0))
}

/// A fresh one-row table of `cols` columns at block 1.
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

/// `(x, width)` of each cell of the table's row 0 at wrap `width`.
fn cells(doc: &RichDocModel, wrap: f32) -> Vec<(f32, f32)> {
    let mut idx = DocLayoutIndex::new();
    idx.relayout(doc, &base(), wrap);
    match &idx.entries()[1].kind {
        BlockLayoutKind::Table(rows) => rows[0].cells.iter().map(|c| (c.x, c.width)).collect(),
        _ => panic!("block 1 is not a table"),
    }
}

fn total(cells: &[(f32, f32)]) -> f32 {
    cells.iter().map(|c| c.1).sum()
}

#[test]
fn a_fixed_two_column_table_at_96_px_is_192_wide_at_any_wrap() {
    let mut doc = doc_with_table(2);
    assert!(doc.set_table_sizing(1, TableSizing::Fixed, &[96.0, 96.0]));
    assert_eq!(
        doc.block(1).as_table().unwrap().sizing(),
        TableSizing::Fixed
    );
    for wrap in [600.0, 400.0, 250.0] {
        let c = cells(&doc, wrap);
        assert_eq!(
            c.iter().map(|c| c.1).collect::<Vec<_>>(),
            [96.0, 96.0],
            "fixed px at wrap {wrap}"
        );
        assert_eq!(c[1].0 - c[0].0, 96.0, "columns abut at wrap {wrap}");
    }
}

#[test]
fn a_fixed_table_wider_than_the_wrap_is_clamped_proportionally() {
    let mut doc = doc_with_table(2);
    assert!(doc.set_table_sizing(1, TableSizing::Fixed, &[300.0, 100.0]));
    let c = cells(&doc, 200.0);
    assert_eq!(
        total(&c),
        200.0,
        "clamped to the wrap (the heat-3 ruling), not overflowing"
    );
    assert_eq!(c[0].1, 150.0, "scaled down proportionally (3:1)");
    assert_eq!(c[1].1, 50.0);
}

#[test]
fn a_fill_table_with_weights_2_to_1_splits_the_wrap() {
    let mut doc = doc_with_table(2);
    assert!(doc.set_table_sizing(1, TableSizing::Fill, &[2.0, 1.0]));
    let c = cells(&doc, 600.0);
    assert_eq!(c.iter().map(|c| c.1).collect::<Vec<_>>(), [400.0, 200.0]);
}

#[test]
fn a_document_default_of_fixed_120_px_makes_a_new_table_3_x_120_wide() {
    let mut doc = RichDocModel::new();
    assert!(doc.set_table_defaults(
        DocTableDefaults::default()
            .with_sizing(TableSizing::Fixed)
            .with_col_width(120.0)
    ));
    doc.insert_table_block(
        DocCaret {
            block: 0,
            pos: BytePos(0),
        },
        1,
        3,
    );
    assert_eq!(
        doc.block(1).as_table().unwrap().sizing(),
        TableSizing::Fixed
    );
    let c = cells(&doc, 700.0);
    assert_eq!(total(&c), 360.0, "3 × 120 px");
    assert_eq!(
        RichDocModel::new().table_defaults().sizing,
        TableSizing::Fill,
        "the stock default still fills the wrap (pre-U5-20 layout)"
    );
}

#[test]
fn a_fit_content_table_sizes_its_columns_from_their_cells_and_still_clamps() {
    let mut doc = doc_with_table(2);
    assert!(doc.set_table_cell(
        1,
        CellAddr::new(0, 0),
        StyledParagraphCell::with_text("a", RichStyle::default())
    ));
    assert!(doc.set_table_cell(
        1,
        CellAddr::new(0, 1),
        StyledParagraphCell::with_text("a much longer cell text", RichStyle::default())
    ));
    assert!(doc.set_table_sizing(1, TableSizing::FitContent, &[96.0, 96.0]));
    let c = cells(&doc, 800.0);
    assert!(c[1].1 > c[0].1, "the longer cell's column is wider: {c:?}");
    assert!(
        total(&c) < 800.0,
        "a fit-content table does not fill a wide wrap: {c:?}"
    );
    let narrow = cells(&doc, 60.0);
    assert!(
        total(&narrow) <= 60.0 + 0.01,
        "clamped to a narrow wrap: {narrow:?}"
    );
}

#[test]
fn the_sizing_mode_round_trips_through_the_clipboard_slice() {
    let mut doc = doc_with_table(2);
    assert!(doc.set_table_sizing(1, TableSizing::Fixed, &[80.0, 140.0]));
    // The whole story: block 0's start .. the trailing paragraph after the table.
    let address = |doc: &RichDocModel, block: usize| openapp_text::DocAddress::Document {
        block: doc.block(block).id(),
        pos: BytePos(0),
        affinity: openapp_text::Affinity::Downstream,
    };
    let last = doc.block_count() - 1;
    let all =
        openapp_text::DocSelection::new(address(&doc, last)).with_anchor(Some(address(&doc, 0)));
    let slice = doc.slice_selection(all).expect("a slice of the document");
    let mut pasted = RichDocModel::new();
    let at = openapp_text::DocSelection::new(address(&pasted, 0));
    pasted
        .paste_selection(at, &slice)
        .expect("the slice pastes");
    let table = (0..pasted.block_count())
        .find_map(|b| pasted.block(b).as_table())
        .expect("the table pasted");
    assert_eq!(table.sizing(), TableSizing::Fixed, "the mode round-trips");
    assert_eq!(
        (table.col_width(0), table.col_width(1)),
        (80.0, 140.0),
        "the px widths round-trip"
    );
}

#[test]
fn an_interior_drag_keeps_a_fixed_tables_width() {
    let mut doc = doc_with_table(3);
    assert!(doc.set_table_sizing(1, TableSizing::Fixed, &[100.0, 100.0, 100.0]));
    assert!(doc.resize_col(1, 1, 160.0));
    let t = doc.block(1).as_table().unwrap();
    assert_eq!(
        (t.col_width(0), t.col_width(1), t.col_width(2)),
        (100.0, 160.0, 40.0),
        "the drag trades with the neighbour"
    );
    assert_eq!(t.sizing(), TableSizing::Fixed, "the mode survives the drag");
    assert_eq!(
        total(&cells(&doc, 700.0)),
        300.0,
        "the fixed table keeps its width"
    );
}

#[test]
fn a_fit_content_table_has_no_stored_width_to_drag() {
    let mut doc = doc_with_table(2);
    assert!(doc.set_table_sizing(1, TableSizing::FitContent, &[96.0, 96.0]));
    let version = doc.block(1).version();
    assert!(
        !doc.resize_col(1, 0, 150.0),
        "content-sized columns reject a drag"
    );
    assert_eq!(
        doc.block(1).version(),
        version,
        "and the table is untouched"
    );
}
