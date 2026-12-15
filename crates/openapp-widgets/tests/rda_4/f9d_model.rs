//! Canonical span mutations preserve original source, axes and managed revision.
use openapp_model::{CellAddr, CellRect};
use openapp_text::{
    BytePos, DocCellProps, DocCellVerticalAlign, RichDocModel, RichStyle, StyledParagraphCell,
};
fn model() -> RichDocModel {
    openapp_text::install_default_text_model_registry_factory();
    let mut m = RichDocModel::new();
    m.push_table(3, 3);
    for row in 0..3 {
        for col in 0..3 {
            let mut cell =
                StyledParagraphCell::with_text(format!("original {row},{col}"), RichStyle::plain());
            if (row, col) == (1, 1) {
                cell.props = DocCellProps::default()
                    .with_vertical_align(DocCellVerticalAlign::Bottom)
                    .with_fill(Some(openapp_paint::Color::rgb(31, 99, 171)));
            }
            assert!(m.set_table_cell(0, CellAddr::new(row, col), cell));
        }
    }
    m.push_paragraph("parked", RichStyle::plain());
    m
}
#[test]
fn merge_and_unmerge_keep_original_hidden_stories_axis_ids_and_durable_addresses() {
    let mut m = model();
    let table = m.block(0).id();
    let source = m.block(0).as_table().unwrap();
    let rows: Vec<_> = (0..3).map(|row| source.row_id(row)).collect();
    let cols: Vec<_> = (0..3).map(|col| source.col_id(col)).collect();
    let hidden = source.cell_or_default(1, 1);
    let addressed = m
        .address_of(openapp_text::ResolvedDocAddress::Cell {
            caret: openapp_text::CellCaret::new(0, 1, 1, BytePos(3)),
            affinity: openapp_text::Affinity::Downstream,
        })
        .unwrap();
    let revision = m.version();
    assert!(m.merge_table_cells(0, CellRect::new(0, 0, 1, 1)));
    assert_eq!(m.version(), revision + 1);
    let t = m.block(0).as_table().unwrap();
    let span = t.span_at(CellAddr::new(1, 1)).unwrap();
    assert_eq!(span.anchor, CellAddr::new(0, 0));
    assert_eq!((span.rows, span.cols), (2, 2));
    assert_eq!(t.cell_or_default(1, 1).flat_text(), hidden.flat_text());
    assert_eq!(t.cell_or_default(1, 1).props, hidden.props);
    assert!(
        matches!(m.resolve_address(addressed),Some(openapp_text::ResolvedDocAddress::Cell {caret,..})if caret.row==1&&caret.col==1&&caret.pos==BytePos(3)),
        "durable original source identity is independent of displayed merged anchor"
    );
    assert!(m.unmerge_table_cell(0, CellAddr::new(1, 1)));
    let t = m.block(0).as_table().unwrap();
    assert!(t.span_at(CellAddr::new(0, 0)).is_none());
    assert_eq!(m.block(0).id(), table);
    assert_eq!((0..3).map(|row| t.row_id(row)).collect::<Vec<_>>(), rows);
    assert_eq!((0..3).map(|col| t.col_id(col)).collect::<Vec<_>>(), cols);
    assert_eq!(t.cell_or_default(1, 1).flat_text(), hidden.flat_text());
    assert_eq!(t.cell_or_default(1, 1).props, hidden.props);
    assert_eq!(m.block_flat_text(1), "parked");
}
#[test]
fn invalid_overlapping_open_and_header_crossing_merges_leave_every_revision_unchanged() {
    let mut m = model();
    assert!(m.set_table_header_rows(0, 1));
    let version = m.version();
    for rect in [
        CellRect::new(0, 0, 1, 1),
        CellRect::new(1, 1, 1, 1),
        CellRect::new(1, 1, 3, 2),
        CellRect {
            r0: 2,
            c0: 0,
            r1: Some(1),
            c1: Some(1),
        },
        CellRect {
            r0: 1,
            c0: 0,
            r1: None,
            c1: Some(1),
        },
    ] {
        assert!(!m.merge_table_cells(0, rect));
        assert_eq!(m.version(), version);
    }
    assert!(!m.merge_table_cells(1, CellRect::new(0, 0, 1, 1)));
    assert!(!m.merge_table_cells(usize::MAX, CellRect::new(0, 0, 1, 1)));
    assert!(m.merge_table_cells(0, CellRect::new(1, 0, 2, 1)));
    let merged = m.version();
    assert!(!m.merge_table_cells(0, CellRect::new(2, 1, 2, 2)));
    assert_eq!(m.version(), merged);
    assert!(!m.set_table_header_rows(0, 2));
    assert_eq!(m.version(), merged);
    assert_eq!(m.block(0).as_table().unwrap().header_rows(), 1);
    assert!(m.unmerge_table_cell(0, CellAddr::new(0, 2)));
    assert_eq!(m.version(), merged);
    assert!(!m.unmerge_table_cell(0, CellAddr::new(u32::MAX, 0)));
    assert_eq!(m.version(), merged);
}
#[test]
fn detached_snapshots_keep_independent_span_maps_and_structure_ops_keep_source_axes() {
    let mut m = model();
    assert!(m.merge_table_cells(0, CellRect::new(0, 0, 1, 1)));
    let captured = m.clone();
    let original = m.block(0).as_table().unwrap().row_id(1);
    assert!(m.insert_row(0, 1));
    let span = m
        .block(0)
        .as_table()
        .unwrap()
        .span_at(CellAddr::new(2, 1))
        .unwrap();
    assert_eq!(span.rows, 3);
    assert_eq!(m.block(0).as_table().unwrap().row_id(2), original);
    assert_eq!(
        captured
            .block(0)
            .as_table()
            .unwrap()
            .span_at(CellAddr::new(1, 1))
            .unwrap()
            .rows,
        2
    );
    assert!(m.delete_row(0, 1));
    assert_eq!(m.block(0).as_table().unwrap().row_id(1), original);
    assert!(m.unmerge_table_cell(0, CellAddr::new(1, 1)));
    assert_eq!(
        m.block(0)
            .as_table()
            .unwrap()
            .cell_or_default(1, 1)
            .flat_text(),
        "original 1,1"
    );
    assert!(captured
        .block(0)
        .as_table()
        .unwrap()
        .span_at(CellAddr::new(1, 1))
        .is_some());
}
