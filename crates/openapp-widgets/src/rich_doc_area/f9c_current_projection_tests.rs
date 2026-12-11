//! Source-affinity controls against actual native paragraph rows.
use super::cell_piece_projection::CellParagraphProjection;
use super::*;
use openapp_text::{doc_page_layout::TableParagraphPiece, Affinity, StyledString, StyledTextModel};

fn source(text: StyledString, font: f32) -> TableCellLayout {
    let mut model = RichDocModel::new();
    model.push_table(1, 1);
    let mut original = openapp_text::StyledParagraphCell::default();
    original.paras[0].text = text;
    assert!(model.set_table_cell(0, CellAddr::new(0, 0), original));
    let mut index = DocLayoutIndex::new();
    index.relayout(&model, &TextStyle::plain(font, Color::rgb(0, 0, 0)), 132.0);
    let BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
        panic!("real native original cell")
    };
    rows[0].cells[0].clone()
}
fn verify_native_source_affinity(cell: &TableCellLayout, text: &str) -> usize {
    let native = &cell.paras[0].shaped;
    assert!(native.line_count() > 1);
    let projections: Vec<_> = (0..native.line_count())
        .map(|line| {
            CellParagraphProjection::piece(
                cell,
                15.0 + line as f32 * 90.0,
                2.0 * TABLE_CELL_PADDING + native.line_box(line).1.max(4.0),
                &TableParagraphPiece::new(0, line, 1, 0.0),
            )
            .unwrap()
        })
        .collect();
    let mut upstream_places = 0;
    for byte in (0..=text.len()).filter(|byte| text.is_char_boundary(*byte)) {
        for affinity in [Affinity::Downstream, Affinity::Upstream] {
            let normalized = native.placed_affinity(BytePos(byte), affinity);
            let owners: Vec<_> = projections
                .iter()
                .filter(|projection| projection.owns_caret(byte, affinity))
                .collect();
            assert_eq!(owners.len(),1,"one native source/affinity has exactly one fixed destination: byte={byte},affinity={affinity:?}");
            let owner = owners[0];
            let native_line = native.line_box(owner.lines.start);
            assert_eq!(
                native.line_box_for_byte_at(BytePos(byte), normalized),
                Some(native_line),
                "published native caret affinity must agree with the selected source window"
            );
            let caret = native.caret_rect_at(BytePos(byte), normalized);
            let actual = owner.to_view(Point::<Local>::new(11.0, 23.0), 7.0, 3.0, caret, 1.5);
            let native_expected = 23.0
                + 7.0
                + (15.0 + owner.lines.start as f32 * 90.0 + TABLE_CELL_PADDING + caret.origin.y
                    - native_line.0)
                    * 1.5;
            assert!((actual.origin.y - native_expected).abs() < 0.001);
            if normalized == Affinity::Upstream {
                upstream_places += 1;
            }
        }
    }
    upstream_places
}
#[test]
fn native_soft_wrap_and_bidi_affinities_own_one_source_window_each() {
    let text = "alpha beta مرحبا بالعالم שלום עוד מילים gamma delta epsilon zeta eta theta";
    let cell = source(StyledString::with_text(text, RichStyle::plain()), 16.0);
    assert!(
        verify_native_source_affinity(&cell, text) > 0,
        "real native wrapping/bidi publishes distinct upstream places"
    );
}
#[test]
fn native_mixed_line_heights_select_actual_source_rows_without_mean_height() {
    let text = "small\nBIG\nsmall again";
    let mut styled = StyledString::with_text(text, RichStyle::plain());
    styled.set_style(
        BytePos(6)..BytePos(9),
        RichStyle::plain().with_font_size(Some(48.0)),
    );
    let cell = source(styled, 16.0);
    let native = &cell.paras[0].shaped;
    let heights: std::collections::HashSet<_> = (0..native.line_count())
        .map(|line| native.line_box(line).1.to_bits())
        .collect();
    assert!(
        heights.len() > 1,
        "actual native mixed font rows have distinct heights"
    );
    verify_native_source_affinity(&cell, text);
}
#[test]
fn native_zero_height_lines_keep_source_caret_ownership_and_separate_row_clip() {
    let text = "one\ntwo";
    let cell = source(StyledString::with_text(text, RichStyle::plain()), 0.0);
    let native = &cell.paras[0].shaped;
    assert!(native.line_count() > 1);
    eprintln!(
        "F9C_REAL_NATIVE_ZERO_HEIGHT rows={:?}",
        (0..native.line_count())
            .map(|line| (native.line_range(line), native.line_box(line)))
            .collect::<Vec<_>>()
    );
    assert!(
        (0..native.line_count()).all(|line| native.line_box(line).1 == 0.0),
        "fixture uses actual zero-height native rows"
    );
    verify_native_source_affinity(&cell, text);
    for line in 0..native.line_count() {
        let projection = CellParagraphProjection::piece(
            &cell,
            15.0,
            2.0 * TABLE_CELL_PADDING + 4.0,
            &TableParagraphPiece::new(0, line, 1, 0.0),
        )
        .unwrap();
        let parent = Rect::<Local>::new(0.0, 0.0, 300.0, 300.0);
        assert!(projection
            .physical_clip(parent, Point::new(0.0, 0.0), 1.0)
            .is_none());
        assert_eq!(
            projection
                .physical_row_clip(parent, Point::new(0.0, 0.0), 1.0)
                .unwrap()
                .size
                .height,
            4.0
        );
    }
}
