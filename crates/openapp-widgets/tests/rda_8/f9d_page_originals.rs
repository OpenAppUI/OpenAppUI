//! Existing managed source/native page originals before span preparation.
use openapp_model::{CellAddr, CellRect};
use openapp_paint::Color;
use openapp_text::{
    BlockId, CellParagraph, DocLayoutIndex, DocPageLayout, PageSetup, RichDocModel, RichStyle,
    StyledParagraphCell, StyledString, TextStyle,
};
fn setup(columns: u32) -> PageSetup {
    (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(540.0)
        .with_page_height(160.0)
        .with_margin_top(20.0)
        .with_margin_bottom(20.0)
        .with_margin_left(20.0)
        .with_margin_right(20.0)
        .with_column_count(columns)
        .with_column_gap(20.0)
}
fn source() -> (RichDocModel, BlockId) {
    openapp_text::install_default_text_model_registry_factory();
    let mut m = RichDocModel::new();
    let id = m.push_table(3, 2);
    assert!(m.set_table_header_rows(0, 1));
    assert!(m.set_table_cell(
        0,
        CellAddr::new(0, 0),
        StyledParagraphCell::with_text("header", RichStyle::plain())
    ));
    let anchor = StyledParagraphCell::default()
        .with_props(Default::default())
        .with_paras(
            (0..30)
                .map(|n| {
                    CellParagraph::default()
                        .with_text(StyledString::with_text(
                            format!("N{n:02}"),
                            RichStyle::plain(),
                        ))
                        .unwrap()
                })
                .collect(),
        );
    assert!(m.set_table_cell(0, CellAddr::new(1, 0), anchor));
    assert!(m.set_table_cell(
        0,
        CellAddr::new(2, 0),
        StyledParagraphCell::with_text("hidden original", RichStyle::plain())
    ));
    for row in 1..3 {
        assert!(m.resize_row(0, row, 60.0));
        assert!(m.set_table_cell(
            0,
            CellAddr::new(row, 1),
            StyledParagraphCell::with_text(format!("neighbor {row}"), RichStyle::plain())
        ));
    }
    assert!(m.merge_table_cells(0, CellRect::new(1, 0, 2, 0)));
    m.push_paragraph("parked body", RichStyle::plain());
    (m, id)
}
fn pages(m: &RichDocModel, setup: PageSetup) -> DocPageLayout {
    let mut index = DocLayoutIndex::new();
    index.set_block_gap(0.0);
    index.relayout(
        m,
        &TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
        setup.column_width(),
    );
    let mut pages = DocPageLayout::new();
    pages.try_paginate(&index, setup.clone()).unwrap();
    pages
}
#[test]
fn a_merged_original_row_span_continues_its_native_source_through_later_original_row_bands() {
    for columns in [1, 2] {
        let (m, id) = source();
        let version = m.version();
        let rows = m.block(0).as_table().unwrap().row_id(2);
        let p = pages(&m, setup(columns));
        let mut by_source = Vec::new();
        let mut seen_later_band = false;
        for page in p.pages() {
            for slice in page.slices.iter().filter(|slice| slice.block == id) {
                for row in slice.table_pieces.as_ref().into_iter().flatten() {
                    for cell in row
                        .cells
                        .iter()
                        .filter(|cell| cell.cell == CellAddr::new(1, 0))
                    {
                        for window in &cell.paragraphs {
                            by_source.push(window.paragraph);
                            seen_later_band |= row.row == 2;
                        }
                    }
                }
            }
        }
        assert_eq!(
            by_source,
            (0..30).collect::<Vec<_>>(),
            "each original native paragraph must occur once across the physical span"
        );
        assert!(seen_later_band,"a merged source must continue through its covered later original row's actual bands, not finish before that row begins");
        assert_eq!(m.version(), version);
        assert_eq!(m.block(0).as_table().unwrap().row_id(2), rows);
        assert_eq!(
            m.block(0)
                .as_table()
                .unwrap()
                .cell_or_default(2, 0)
                .flat_text(),
            "hidden original"
        );
    }
}
#[test]
fn an_intrinsically_oversized_kept_span_continues_without_replaying_original_sources() {
    let (mut m, id) = source();
    assert!(m.set_table_row_can_split(0, 2, false));
    let version = m.version();
    let row_ids = (0..3)
        .map(|row| m.block(0).as_table().unwrap().row_id(row))
        .collect::<Vec<_>>();
    let p = pages(&m, setup(2));
    let slices: Vec<_> = p
        .pages()
        .iter()
        .flat_map(|page| &page.slices)
        .filter(|slice| {
            slice.block == id
                && slice
                    .table_rows
                    .as_ref()
                    .is_some_and(|rows| rows.contains(&1) || rows.contains(&2))
        })
        .collect();
    assert!(
        slices.len() > 1 && slices.len() < 30,
        "an intrinsically oversized keep uses bounded native span continuation"
    );
    assert!(slices
        .iter()
        .all(|slice| slice.height > 0.0 && slice.height <= 120.01));
    assert_eq!(
        windows(&p, CellAddr::new(1, 0)),
        (0..30).collect::<Vec<_>>()
    );
    for row in 1..3 {
        assert_eq!(windows(&p, CellAddr::new(row, 1)), vec![0]);
    }
    assert!(
        windows(&p, CellAddr::new(2, 0)).is_empty(),
        "covered original storage must not be painted as another story"
    );
    let pieces: Vec<_> = slices
        .iter()
        .flat_map(|slice| slice.table_pieces.as_ref().into_iter().flatten())
        .collect();
    for row in 1..3 {
        let native: Vec<_> = pieces.iter().filter(|piece| piece.row == row).collect();
        assert!(!native.is_empty());
        assert_eq!(native.iter().filter(|piece| piece.first).count(), 1);
        assert_eq!(native.iter().filter(|piece| piece.last).count(), 1);
        assert!(native.first().unwrap().first && native.last().unwrap().last);
    }
    let t = m.block(0).as_table().unwrap();
    assert!(t.row_can_split(1));
    assert!(!t.row_can_split(2));
    assert_eq!(t.cell_or_default(2, 0).flat_text(), "hidden original");
    assert_eq!((0..3).map(|row| t.row_id(row)).collect::<Vec<_>>(), row_ids);
    assert_eq!(m.version(), version);
}

fn story(count: usize, prefix: &str, font: Option<f32>) -> StyledParagraphCell {
    StyledParagraphCell::default()
        .with_props(Default::default())
        .with_paras(
            (0..count)
                .map(|n| {
                    CellParagraph::default()
                        .with_text(StyledString::with_text(
                            format!("{prefix}{n}"),
                            RichStyle::plain(),
                        ))
                        .unwrap()
                        .with_props(openapp_text::ParagraphProps::default().with_font_size(font))
                })
                .collect(),
        )
}
fn windows(pages: &DocPageLayout, addr: CellAddr) -> Vec<usize> {
    pages
        .pages()
        .iter()
        .flat_map(|page| &page.slices)
        .flat_map(|slice| slice.table_pieces.as_ref().into_iter().flatten())
        .flat_map(|row| &row.cells)
        .filter(|cell| cell.cell == addr)
        .flat_map(|cell| &cell.paragraphs)
        .map(|window| window.paragraph)
        .collect()
}
#[test]
fn serial_neighbor_stories_finish_in_original_row_order_while_the_merged_source_is_not_replayed() {
    let (mut model, _) = source();
    assert!(model.set_table_cell(0, CellAddr::new(1, 0), story(1, "S", None)));
    assert!(model.set_table_cell(0, CellAddr::new(1, 1), story(24, "A", None)));
    assert!(model.set_table_cell(0, CellAddr::new(2, 1), story(11, "B", None)));
    let version = model.version();
    let p = pages(&model, setup(2));
    assert_eq!(windows(&p, CellAddr::new(1, 0)), vec![0]);
    assert_eq!(
        windows(&p, CellAddr::new(1, 1)),
        (0..24).collect::<Vec<_>>()
    );
    assert_eq!(
        windows(&p, CellAddr::new(2, 1)),
        (0..11).collect::<Vec<_>>()
    );
    let sequence: Vec<_> = p
        .pages()
        .iter()
        .flat_map(|page| &page.slices)
        .flat_map(|slice| slice.table_pieces.as_ref().into_iter().flatten())
        .flat_map(|row| &row.cells)
        .filter(|cell| cell.cell.col == 1 && cell.cell.row > 0 && !cell.paragraphs.is_empty())
        .map(|cell| cell.cell.row)
        .collect();
    assert!(
        sequence.windows(2).all(|pair| pair[0] <= pair[1]),
        "the later original normal story cannot start behind its unfinished predecessor"
    );
    assert_eq!(model.version(), version);
}
#[test]
fn connected_disjoint_spans_keep_independent_native_cursors_and_allow_a_line_across_an_internal_row_boundary(
) {
    openapp_text::install_default_text_model_registry_factory();
    let mut model = RichDocModel::new();
    model.push_table(5, 3);
    assert!(model.set_table_header_rows(0, 1));
    assert!(model.set_table_cell(
        0,
        CellAddr::new(0, 0),
        StyledParagraphCell::with_text("H", RichStyle::plain())
    ));
    let mut first = story(20, "", Some(38.0));
    for paragraph in &mut first.paras {
        paragraph.text = StyledString::with_text("X", RichStyle::plain());
    }
    let mut second = story(17, "", Some(26.0));
    for paragraph in &mut second.paras {
        paragraph.text = StyledString::with_text("Y", RichStyle::plain());
    }
    assert!(model.set_table_cell(0, CellAddr::new(1, 0), first));
    assert!(model.set_table_cell(0, CellAddr::new(2, 1), second));
    for row in 1..5 {
        assert!(model.set_table_cell(
            0,
            CellAddr::new(row, 2),
            StyledParagraphCell::with_text("n", RichStyle::plain())
        ));
    }
    assert!(model.merge_table_cells(0, CellRect::new(1, 0, 3, 0)));
    assert!(model.merge_table_cells(0, CellRect::new(2, 1, 4, 1)));
    let setup = (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(300.0)
        .with_page_height(150.0)
        .with_margin_top(20.0)
        .with_margin_bottom(20.0)
        .with_margin_left(20.0)
        .with_margin_right(20.0)
        .with_column_count(2)
        .with_column_gap(10.0);
    let mut index = DocLayoutIndex::new();
    index.set_block_gap(0.0);
    index.relayout(
        &model,
        &TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
        setup.column_width(),
    );
    let mut p = DocPageLayout::new();
    p.try_paginate(&index, setup.clone()).unwrap();
    assert_eq!(
        windows(&p, CellAddr::new(1, 0)),
        (0..20).collect::<Vec<_>>()
    );
    assert_eq!(
        windows(&p, CellAddr::new(2, 1)),
        (0..17).collect::<Vec<_>>()
    );
    let openapp_text::BlockLayoutKind::Table(source) = &index.entries()[0].kind else {
        panic!("real native span table")
    };
    let mut crossing = false;
    for page in p.pages() {
        for slice in &page.slices {
            let Some(rows) = &slice.table_pieces else {
                continue;
            };
            let mut anchors = std::collections::HashSet::new();
            for row in rows {
                for cell in &row.cells {
                    assert!(
                        anchors.insert(cell.cell),
                        "one physical anchor receipt per column"
                    );
                    if let Some(band) = cell.band {
                        assert!(band.top.is_finite() && band.height.is_finite());
                        let span = source[cell.cell.row as usize].cells[cell.cell.col as usize]
                            .span
                            .unwrap();
                        assert!(
                            row.row >= span.anchor.row as usize
                                && row.row < (span.anchor.row + span.rows) as usize
                        );
                        for window in &cell.paragraphs {
                            let native = &source[cell.cell.row as usize].cells
                                [cell.cell.col as usize]
                                .paras[window.paragraph]
                                .shaped;
                            let top = row.top
                                + band.top
                                + openapp_text::TABLE_CELL_PADDING
                                + window.destination_y;
                            let first = native.line_box(window.first_line).0;
                            let (last, height) =
                                native.line_box(window.first_line + window.line_count - 1);
                            let bottom = top + last + height - first;
                            crossing |= rows.iter().any(|other| {
                                other.row > row.row && other.top > top && other.top < bottom
                            });
                        }
                    }
                }
            }
        }
    }
    assert!(crossing,"one actual native line may cross the internal original-row border within the same physical column");
}
#[test]
fn max_original_minimum_does_not_spend_a_peer_merged_story_offpaper_or_replay_completed_neighbors()
{
    let (mut model, _) = source();
    assert!(model.set_table_cell(0, CellAddr::new(1, 0), story(20, "T", None)));
    assert!(model.resize_row(0, 1, 20.0));
    assert!(model.resize_row(0, 2, f32::MAX));
    let version = model.version();
    let p = pages(&model, setup(2));
    assert!(p.pages().len() < 30);
    assert_eq!(
        windows(&p, CellAddr::new(1, 0)),
        (0..20).collect::<Vec<_>>()
    );
    let rows: Vec<_> = p
        .pages()
        .iter()
        .flat_map(|page| &page.slices)
        .flat_map(|slice| slice.table_pieces.as_ref().into_iter().flatten())
        .collect();
    assert_eq!(
        rows.iter()
            .filter(|row| row.row == 2 && row.height == f32::MAX)
            .count(),
        1,
        "one actual minimum-overflow allocation"
    );
    assert!(
        rows.iter().filter(|row| row.row == 2).count() > 1,
        "a peer story keeps using later real paper after the MAX allocation"
    );
    for row in rows.iter().filter(|row| row.row == 2) {
        assert!(row.top.is_finite() && row.height.is_finite());
        assert!(
            row.cells
                .iter()
                .any(|cell| cell.cell == CellAddr::new(2, 1)),
            "finished normal neighbors retain their original physical slot"
        );
    }
    assert_eq!(model.version(), version);
    assert_eq!(
        model.block(0).as_table().unwrap().row_min_height(2),
        f32::MAX
    );
}
