//! Owner G146 option 2: impossible keeps use original native line cursors.
use super::fixture;
use openapp_model::{CellAddr, CellRect};
use openapp_paint::Color;
use openapp_text::{
    BlockLayoutKind, DocLayoutIndex, DocPageLayout, RichStyle, StyledParagraphCell, TextStyle,
};

#[test]
fn kept_ordinary_and_merged_originals_cover_each_native_line_once() {
    for merged in [false, true] {
        for columns in [1, 2] {
            let (mut model, _, setup, table) = fixture(&[40.0, 40.0, 40.0], columns, 120.0);
            let text = (0..80)
                .map(|i| format!("native line {i:02}"))
                .collect::<Vec<_>>()
                .join("\n");
            // Soft native line breaks in one original story; no source row copying.
            assert!(model.set_table_cell(
                0,
                CellAddr::new(0, 0),
                StyledParagraphCell::with_text_and_breaks(
                    &text,
                    RichStyle::plain(),
                    openapp_text::DocStoredParagraphBreaks::Preserve
                )
            ));
            if merged {
                assert!(model.merge_table_cells(0, CellRect::new(0, 0, 1, 0)));
            }
            let version = model.version();
            let mut index = DocLayoutIndex::new();
            index.set_block_gap(0.0);
            index.relayout(
                &model,
                &TextStyle::plain(14.0, Color::rgb(0, 0, 0)),
                setup.column_width(),
            );
            let BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
                panic!("native table")
            };
            let expected: Vec<_> = rows[0].cells[0]
                .paras
                .iter()
                .enumerate()
                .flat_map(|(p, para)| (0..para.shaped.line_count()).map(move |line| (p, line)))
                .collect();
            assert!(expected.len() >= 80);
            let mut pages = DocPageLayout::new();
            pages.paginate(&index, setup.clone());
            let mut actual = Vec::new();
            let mut first = 0;
            let mut last = 0;
            for page in pages.pages() {
                for slice in &page.slices {
                    if slice.block != table {
                        continue;
                    }
                    assert!(
                        slice.height <= setup.content_height() + 0.02,
                        "merged={merged}: {}",
                        slice.height
                    );
                    let Some(pieces) = slice.table_pieces.as_ref() else {
                        assert!(!slice.table_rows.as_ref().unwrap().contains(&0),"the intrinsically oversized original cannot take a whole-row fast path");
                        continue; // Fitting later originals legitimately use whole-row receipts.
                    };
                    for piece in pieces {
                        if piece.row == 0 {
                            first += usize::from(piece.first);
                            last += usize::from(piece.last);
                        }
                        for cell in &piece.cells {
                            if cell.cell != CellAddr::new(0, 0) {
                                continue;
                            }
                            for para in &cell.paragraphs {
                                actual.extend(
                                    (para.first_line..para.first_line + para.line_count)
                                        .map(|line| (para.paragraph, line)),
                                );
                            }
                        }
                    }
                }
            }
            assert_eq!(
                actual, expected,
                "merged={merged}, columns={columns}: ordered source-disjoint complete windows"
            );
            assert_eq!((first, last), (1, 1));
            assert_eq!(model.version(), version);
            assert!(pages.pages().len() > 2 && pages.pages().len() < 100);
            let mut scratch = DocPageLayout::new();
            scratch.paginate(&index, setup.clone());
            assert_eq!(
                format!("{:?}", pages.pages()),
                format!("{:?}", scratch.pages())
            );
        }
    }
}

#[test]
fn fitting_kept_row_moves_whole_after_a_predecessor() {
    let (model, index, setup, table) = fixture(&[40.0, 70.0], 1, 90.0);
    let mut pages = DocPageLayout::new();
    pages.paginate(&index, setup.clone());
    let slices = pages.slices_for_block(table);
    assert_eq!(slices.len(), 2);
    assert_eq!(slices[0].1.table_rows, Some(0..1));
    assert_eq!(slices[1].1.table_rows, Some(1..2));
    assert_eq!(model.block(0).id(), table);
}

#[test]
fn a_fitting_keep_waits_for_larger_first_parity_geometry_without_splitting() {
    use openapp_text::*;
    for merged in [false, true] {
        let (mut model, _, setup, table) = fixture(&[100.0, 100.0], 1, 160.0);
        if merged {
            assert!(model.set_table_cell(
                0,
                CellAddr::new(0, 0),
                StyledParagraphCell::with_text_and_breaks(
                    (0..60)
                        .map(|n| format!("line {n}"))
                        .collect::<Vec<_>>()
                        .join("\n"),
                    RichStyle::plain(),
                    openapp_text::DocStoredParagraphBreaks::Preserve
                )
            ));
            assert!(model.merge_table_cells(0, CellRect::new(0, 0, 1, 0)));
        }
        let header = model
            .create_region(vec![RegionParagraphContent::default().with_text(
                StyledString::with_text("first\npage\nheader\nonly", RichStyle::plain()),
            )])
            .unwrap();
        model
            .set_page_region_override(
                PageRegionVariant::First,
                PageRegionRole::Header,
                PageRegionOverride::Bound(
                    PageRegionBinding::new(header).with_settings(
                        PageRegionSettings::default()
                            .with_edge_distance(0.0)
                            .with_body_gap(0.0),
                    ),
                ),
            )
            .unwrap();
        let mut index = DocLayoutIndex::new();
        index.set_block_gap(0.0);
        let mut pages = DocPageLayout::new();
        assert!(index
            .prepare_pages(
                &model,
                &TextStyle::plain(14.0, Color::rgb(0, 0, 0)),
                &mut pages,
                setup.clone(),
                None,
                None
            )
            .unwrap());
        let placed = pages.slices_for_block(table);
        assert!(
            placed[0].0 > 0,
            "first-page header leaves too little room; a later fresh destination fits"
        );
        if merged {
            let row: Vec<_> = placed
                .iter()
                .flat_map(|(_, s)| s.table_pieces.iter().flatten())
                .filter(|p| p.row == 0)
                .collect();
            assert_eq!(row.len(), 1);
            assert!(
                row[0].first && row[0].last,
                "the fitting original slot moves whole even inside an oversized span"
            );
        } else {
            assert_eq!(placed[0].1.table_rows, Some(0..1));
        }
        assert!(pages.pages().len() < 80);
    }
}

#[test]
fn repeated_prefix_cannot_cut_a_fitting_kept_original_inside_an_oversized_span() {
    let (mut model, _, setup, table) = fixture(&[40.0, 100.0, 40.0], 1, 130.0);
    assert!(model.set_table_header_rows(0, 1));
    assert!(model.set_table_cell(
        0,
        CellAddr::new(1, 0),
        StyledParagraphCell::with_text_and_breaks(
            (0..60)
                .map(|n| format!("line {n}"))
                .collect::<Vec<_>>()
                .join("\n"),
            RichStyle::plain(),
            openapp_text::DocStoredParagraphBreaks::Preserve
        )
    ));
    assert!(model.merge_table_cells(0, CellRect::new(1, 0, 2, 0)));
    let mut index = DocLayoutIndex::new();
    index.set_block_gap(0.0);
    index.relayout(
        &model,
        &TextStyle::plain(14.0, Color::rgb(0, 0, 0)),
        setup.column_width(),
    );
    let mut pages = DocPageLayout::new();
    pages.paginate(&index, setup.clone());
    let placed = pages.slices_for_block(table);
    let row: Vec<_> = placed
        .iter()
        .flat_map(|(_, s)| s.table_pieces.iter().flatten())
        .filter(|p| p.row == 1)
        .collect();
    assert_eq!(row.len(), 1);
    assert!(row[0].first && row[0].last);
    assert!(row[0].height >= 100.0);
    let start = placed
        .iter()
        .find(|(_, s)| s.table_rows.as_ref().is_some_and(|r| r.start == 1))
        .unwrap();
    assert_eq!(
        start.1.repeated_table_rows, None,
        "prefix is omitted rather than splitting a fitting kept row"
    );
    assert!(pages.pages().len() < 80);
}
