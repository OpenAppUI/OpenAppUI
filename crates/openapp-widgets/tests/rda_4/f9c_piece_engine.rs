//! Native row-progress controls over published shapes and public page receipts.
use openapp_model::CellAddr;
use openapp_paint::Color;
use openapp_text::{
    BlockId, BlockLayoutKind, BytePos, CellParagraph, DocCaret, DocLayoutIndex, DocPageLayout,
    PageSetup, RichDocModel, RichStyle, StyledParagraphCell, StyledString, TextStyle,
};
use std::collections::BTreeMap;

/// The stock table grid-line width: the doc layout index's input default
/// (hunt U5-19 — no public `TABLE_BORDER` constant).
fn table_rule() -> f32 {
    openapp_text::DocLayoutIndex::new().table_rule_width()
}

fn setup(columns: u32) -> PageSetup {
    (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(360.0)
        .with_page_height(100.0)
        .with_margin_top(0.0)
        .with_margin_bottom(0.0)
        .with_margin_left(0.0)
        .with_margin_right(0.0)
        .with_column_count(columns)
        .with_column_gap(12.0)
}
fn cell(count: usize, size: f32) -> StyledParagraphCell {
    StyledParagraphCell::default()
        .with_props(Default::default())
        .with_paras(
            (0..count)
                .map(|i| {
                    CellParagraph::default()
                        .with_props(
                            openapp_text::ParagraphProps::default().with_font_size(Some(size)),
                        )
                        .with_text(StyledString::with_text(
                            format!("original {i} words wrap across native lines"),
                            RichStyle::plain(),
                        ))
                        .unwrap()
                })
                .collect(),
        )
}
fn index(model: &RichDocModel, setup: PageSetup) -> DocLayoutIndex {
    let mut index = DocLayoutIndex::new();
    index.set_block_gap(0.0);
    index.relayout(
        model,
        &TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
        setup.column_width(),
    );
    index
}
#[derive(Debug, PartialEq)]
struct Assignment {
    page: usize,
    column: u32,
    block: BlockId,
    rows: Option<std::ops::Range<usize>>,
    prefix: Option<std::ops::Range<usize>>,
    height: u32,
    leading: u32,
    trailing: u32,
    pieces: Option<Vec<openapp_text::doc_page_layout::TableRowPiece>>,
}
fn assignment(pages: &DocPageLayout) -> Vec<Assignment> {
    pages
        .pages()
        .iter()
        .enumerate()
        .flat_map(|(page, assignment)| {
            assignment.slices.iter().map(move |slice| Assignment {
                page,
                column: slice.column,
                block: slice.block,
                rows: slice.table_rows.clone(),
                prefix: slice.repeated_table_rows.clone(),
                height: slice.height.to_bits(),
                leading: slice.leading.to_bits(),
                trailing: slice.trailing.to_bits(),
                pieces: slice.table_pieces.clone(),
            })
        })
        .collect()
}

#[test]
fn split_cells_assign_every_published_native_line_once_and_finish_the_short_neighbor() {
    for columns in [1, 2] {
        let mut model = RichDocModel::new();
        let table = model.push_table(1, 2);
        assert!(model.set_table_cell(0, CellAddr::new(0, 0), cell(15, 16.0)));
        assert!(model.set_table_cell(
            0,
            CellAddr::new(0, 1),
            StyledParagraphCell::with_text("short", RichStyle::plain())
        ));
        model.push_paragraph("parked body", RichStyle::plain());
        let row_id = model.block(0).as_table().unwrap().row_id(0);
        let col_id = model.block(0).as_table().unwrap().col_id(1);
        let version = model.version();
        let index = index(&model, setup(columns));
        let BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
            panic!("native table")
        };
        assert!(rows[0].cells[0]
            .paras
            .iter()
            .any(|para| para.shaped.line_count() > 1));
        let mut expected = BTreeMap::new();
        for (column, cell) in rows[0].cells.iter().enumerate() {
            for (paragraph, para) in cell.paras.iter().enumerate() {
                for line in 0..para.shaped.line_count() {
                    expected.insert((column, paragraph, line), 1);
                }
            }
        }
        let mut pages = DocPageLayout::new();
        pages.try_paginate(&index, setup(columns)).unwrap();
        let slices: Vec<_> = pages
            .pages()
            .iter()
            .flat_map(|page| &page.slices)
            .filter(|slice| slice.block == table)
            .collect();
        assert!(slices.len() > 2);
        let mut actual = BTreeMap::new();
        for slice in &slices {
            assert!(slice.height > 0.0 && slice.height <= 100.5);
            for piece in slice.table_pieces.as_ref().expect("within-row receipts") {
                assert_eq!(piece.row, 0);
                assert!(piece.top >= table_rule());
                for cell in &piece.cells {
                    assert_eq!(cell.cell.row, 0);
                    for para in &cell.paragraphs {
                        let column = cell.cell.col as usize;
                        let native = &rows[0].cells[column].paras[para.paragraph].shaped;
                        assert!(
                            para.line_count > 0
                                && para.first_line + para.line_count <= native.line_count()
                        );
                        for line in para.first_line..para.first_line + para.line_count {
                            *actual.entry((column, para.paragraph, line)).or_insert(0) += 1;
                        }
                    }
                }
            }
        }
        assert_eq!(
            actual, expected,
            "source-disjoint native windows include no duplicated finished neighbor"
        );
        assert_eq!(model.version(), version);
        assert_eq!(model.block(0).id(), table);
        assert_eq!(model.block(0).as_table().unwrap().row_id(0), row_id);
        assert_eq!(model.block(0).as_table().unwrap().col_id(1), col_id);
        assert_eq!(model.block_flat_text(1), "parked body");
    }
}

#[test]
fn a_later_body_edit_restarts_inside_the_last_table_row_and_matches_a_fresh_carve() {
    let mut model = RichDocModel::new();
    let table = model.push_table(1, 2);
    assert!(model.set_table_cell(0, CellAddr::new(0, 0), cell(19, 16.0)));
    assert!(model.set_table_cell(0, CellAddr::new(0, 1), cell(7, 12.0)));
    model.push_paragraph("tail", RichStyle::plain());
    let setup = setup(1);
    let mut measured = index(&model, setup.clone());
    let mut incremental = DocPageLayout::new();
    incremental.try_paginate(&measured, setup.clone()).unwrap();
    let last_table_page = incremental
        .pages()
        .iter()
        .rposition(|page| page.slices.iter().any(|slice| slice.block == table))
        .unwrap();
    assert!(last_table_page > 2);
    let opening = incremental.pages()[last_table_page].slices.first().unwrap();
    assert_eq!(opening.block, table);
    assert!(!opening.table_pieces.as_ref().unwrap()[0].first);
    for text in [" more tail", "\nsecond native line", " and another tail"] {
        model.insert_text(
            DocCaret {
                block: 1,
                pos: BytePos(0),
            },
            text,
        );
        measured.relayout(
            &model,
            &TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
            setup.column_width(),
        );
        incremental.try_paginate(&measured, setup.clone()).unwrap();
        let mut fresh = DocPageLayout::new();
        fresh.try_paginate(&measured, setup.clone()).unwrap();
        assert_eq!(
            assignment(&incremental),
            assignment(&fresh),
            "midrow independent cell state must survive incremental restart"
        );
    }
}

#[test]
fn representable_but_impractical_minimum_uses_one_finite_original_extent() {
    let mut model = RichDocModel::new();
    let table = model.push_table(1, 1);
    assert!(model.resize_row(0, 0, 2_000_000.0));
    model.push_paragraph("reachable", RichStyle::plain());
    assert_ne!(
        (2_000_000.0_f32 - 86.0).to_bits(),
        2_000_000.0_f32.to_bits(),
        "this exercises the practical bound, independently of MAX subtraction failure"
    );
    let measured = index(&model, setup(1));
    let mut pages = DocPageLayout::new();
    pages.try_paginate(&measured, setup(1)).unwrap();
    let slices: Vec<_> = pages
        .pages()
        .iter()
        .flat_map(|page| &page.slices)
        .filter(|slice| slice.block == table)
        .collect();
    assert_eq!(slices.len(), 1);
    assert_eq!(slices[0].height, 2_000_000.0 + 2.0 * table_rule());
    assert_eq!(
        slices[0].table_pieces.as_ref().unwrap()[0].height.to_bits(),
        2_000_000.0_f32.to_bits()
    );
    assert_eq!(
        model.block(0).as_table().unwrap().row_min_height(0),
        2_000_000.0
    );
    assert!(pages.pages().len() <= 2);
    assert!(pages
        .pages()
        .iter()
        .flat_map(|page| &page.slices)
        .any(|slice| slice.block == model.block(1).id()));
}

#[test]
fn oversized_native_lines_advance_once_per_source_without_reprinting_a_finished_cell() {
    let mut model = RichDocModel::new();
    let table = model.push_table(1, 2);
    let mut tall = StyledParagraphCell::with_text("X", RichStyle::plain());
    tall.paras[0].props.font_size = Some(200.0);
    tall.paras = vec![tall.paras[0].clone(); 3];
    assert!(model.set_table_cell(0, CellAddr::new(0, 0), tall));
    let measured = index(&model, setup(1));
    let BlockLayoutKind::Table(rows) = &measured.entries()[0].kind else {
        panic!("native table")
    };
    assert!(rows[0].cells[0]
        .paras
        .iter()
        .all(|para| para.shaped.line_count() == 1 && para.shaped.line_box(0).1 > 100.0));
    let mut pages = DocPageLayout::new();
    pages.try_paginate(&measured, setup(1)).unwrap();
    let slices: Vec<_> = pages
        .pages()
        .iter()
        .flat_map(|page| &page.slices)
        .filter(|slice| slice.block == table)
        .collect();
    assert_eq!(slices.len(), 3);
    let mut tall_sources = Vec::new();
    let mut short_lines = 0;
    for slice in slices {
        assert!(slice.height > 100.0);
        let pieces = slice.table_pieces.as_ref().unwrap();
        assert_eq!(pieces.len(), 1);
        for cell in &pieces[0].cells {
            for para in &cell.paragraphs {
                if cell.cell.col == 0 {
                    tall_sources.push((para.paragraph, para.first_line, para.line_count));
                } else {
                    short_lines += para.line_count;
                }
            }
        }
    }
    assert_eq!(tall_sources, vec![(0, 0, 1), (1, 0, 1), (2, 0, 1)]);
    assert_eq!(short_lines, 1);
}

#[test]
fn prefix_admission_requires_progress_in_each_unfinished_original_cell() {
    for (minimum, expect_repeat) in [(0.0, true), (60.0, false)] {
        let mut model = RichDocModel::new();
        let table = model.push_table(2, 2);
        assert!(model.set_table_header_rows(0, 1));
        assert!(model.set_table_row_can_split(0, 0, false));
        if minimum > 0.0 {
            assert!(model.resize_row(0, 0, minimum));
        }
        for (column, size) in [(0, 4.0), (1, 32.0)] {
            let mut content = StyledParagraphCell::with_text("T", RichStyle::plain());
            content.paras[0].props.font_size = Some(size);
            content.paras = vec![content.paras[0].clone(); 8];
            assert!(model.set_table_cell(0, CellAddr::new(1, column), content));
        }
        let measured = index(&model, setup(1));
        let BlockLayoutKind::Table(rows) = &measured.entries()[0].kind else {
            panic!("actual native rows")
        };
        let prefix = rows[0].height + table_rule();
        let small = rows[1].cells[0].paras[0].shaped.line_box(0).1;
        let large = rows[1].cells[1].paras[0].shaped.line_box(0).1;
        let overhead = 2.0 * openapp_text::TABLE_CELL_PADDING + 2.0 * table_rule();
        assert!(
            prefix + small + overhead <= 100.0,
            "the tiny neighbor alone cannot decide prefix admission"
        );
        assert_eq!(prefix + large + overhead <= 100.0, expect_repeat);
        let mut pages = DocPageLayout::new();
        pages.try_paginate(&measured, setup(1)).unwrap();
        let body: Vec<_> = pages
            .pages()
            .iter()
            .flat_map(|page| &page.slices)
            .filter(|slice| {
                slice.block == table
                    && slice
                        .table_rows
                        .as_ref()
                        .is_some_and(|rows| rows.contains(&1))
            })
            .collect();
        assert!(body.len() > 1);
        assert!(body.iter().all(|slice| slice.height <= 100.5));
        assert_eq!(
            body.iter()
                .skip(1)
                .any(|slice| slice.repeated_table_rows.is_some()),
            expect_repeat
        );
        if !expect_repeat {
            assert!(body.iter().all(|slice| slice.repeated_table_rows.is_none()));
        }
    }
}

#[test]
fn valid_zero_and_negative_inner_capacity_keep_native_and_minimum_overflow_once() {
    for body_height in [10.0, 14.0] {
        for minimum in [0.0, 550.0] {
            let mut model = RichDocModel::new();
            let table = model.push_table(1, 1);
            if minimum > 0.0 {
                assert!(model.resize_row(0, 0, minimum));
            }
            model.push_paragraph("reachable after native overflow", RichStyle::plain());
            let mut setup = setup(1);
            setup.page_height = body_height;
            let measured = index(&model, setup.clone());
            let BlockLayoutKind::Table(rows) = &measured.entries()[0].kind else {
                panic!("actual native table")
            };
            let native = &rows[0].cells[0].paras[0].shaped;
            assert_eq!(native.line_count(), 1);
            assert!(native.line_box(0).1 > 0.0);
            let inner = body_height - 2.0 * table_rule() - 2.0 * openapp_text::TABLE_CELL_PADDING;
            assert!(inner <= 0.0);
            let mut pages = DocPageLayout::new();
            pages.try_paginate(&measured, setup.clone()).unwrap();
            assert!(pages.preparation_error().is_none());
            let slices: Vec<_> = pages
                .pages()
                .iter()
                .flat_map(|page| &page.slices)
                .filter(|slice| slice.block == table)
                .collect();
            assert_eq!(slices.len(), 1);
            assert!(slices[0].height > body_height);
            assert_eq!(slices[0].height, rows[0].height + 2.0 * table_rule());
            assert_eq!(
                slices[0].table_pieces.as_ref().unwrap()[0].cells[0].paragraphs[0].line_count,
                1
            );
            assert!(pages
                .pages()
                .iter()
                .flat_map(|page| &page.slices)
                .any(|slice| slice.block == model.block(1).id()));
        }
    }
}

#[test]
fn a_row_without_a_fitting_native_line_moves_instead_of_emitting_a_padding_only_head() {
    let mut model = RichDocModel::new();
    let mut page = setup(2);
    assert!(model.set_page_setup(page.clone()));
    model.push_paragraph("before", RichStyle::plain().with_font_size(Some(32.0)));
    let table = model.push_table(1, 1);
    assert!(model.set_table_cell(
        1,
        CellAddr::new(0, 0),
        StyledParagraphCell::with_text("native", RichStyle::plain())
    ));
    assert!(model.block(1).as_table().unwrap().row_can_split(0));
    let base = TextStyle::plain(16.0, Color::rgb(0, 0, 0));
    let mut index = DocLayoutIndex::new();
    index.set_block_gap(0.0);
    index.relayout(&model, &base, page.column_width());
    let (before_height, line_height) = {
        let BlockLayoutKind::Table(rows) = &index.entries()[1].kind else {
            panic!("actual native table")
        };
        assert_eq!(rows[0].cells[0].paras[0].shaped.line_count(), 1);
        (
            index.entries()[0].height,
            rows[0].cells[0].paras[0].shaped.line_box(0).1,
        )
    };
    let padding_and_edges = 2.0 * openapp_text::TABLE_CELL_PADDING + 2.0 * table_rule();
    let minimum_only = openapp_text::TABLE_ROW_MIN_HEIGHT + 2.0 * table_rule();
    let real_first = line_height + padding_and_edges;
    assert!(before_height > 0.0 && line_height > 0.0 && real_first > minimum_only + 1.0);
    let remaining = (minimum_only + real_first) * 0.5;
    assert!(remaining > minimum_only && remaining < real_first);
    page.page_height = before_height + remaining;
    assert!(model.set_page_setup(page.clone()));
    index.relayout(&model, &base, page.column_width());
    let mut pages = DocPageLayout::new();
    pages.paginate(&index, page.clone());
    let first = pages
        .pages()
        .iter()
        .flat_map(|page| &page.slices)
        .find(|slice| slice.block == table)
        .expect("original row still placed");
    assert_eq!(first.column,1,"remaining space fits only padding/floor, so actual native content must begin in the next fresh column");
    assert_eq!(model.block(1).as_table().unwrap().row_min_height(0), 0.0);
    assert_eq!(model.block_flat_text(0), "before");
}

#[test]
fn an_initial_row_fragment_keeps_unequal_native_first_lines_on_the_same_fresh_column() {
    let mut model = RichDocModel::new();
    let mut page = setup(2);
    assert!(model.set_page_setup(page.clone()));
    model.push_paragraph("before", RichStyle::plain());
    let table = model.push_table(1, 2);
    for (column, size) in [(0, 4.0), (1, 32.0)] {
        let mut cell = StyledParagraphCell::with_text("T", RichStyle::plain());
        cell.paras[0].props.font_size = Some(size);
        cell.paras = vec![cell.paras[0].clone(); 8];
        assert!(model.set_table_cell(1, CellAddr::new(0, column), cell));
    }
    let base = TextStyle::plain(16.0, Color::rgb(0, 0, 0));
    let mut index = DocLayoutIndex::new();
    index.set_block_gap(0.0);
    index.relayout(&model, &base, page.column_width());
    let (before_height, small, big) = {
        let BlockLayoutKind::Table(rows) = &index.entries()[1].kind else {
            panic!("actual native table")
        };
        let cells = &rows[0].cells;
        assert!(cells
            .iter()
            .all(|cell| cell.paras[0].shaped.line_count() == 1));
        (
            index.entries()[0].height,
            cells[0].paras[0].shaped.line_box(0).1,
            cells[1].paras[0].shaped.line_box(0).1,
        )
    };
    let edges_and_padding = 2.0 * openapp_text::TABLE_CELL_PADDING + 2.0 * table_rule();
    let smaller =
        (small + edges_and_padding).max(openapp_text::TABLE_ROW_MIN_HEIGHT + 2.0 * table_rule());
    let larger = big + edges_and_padding;
    assert!(small > 0.0 && big > small && larger > smaller + 1.0);
    let remaining = (smaller + larger) * 0.5;
    page.page_height = before_height + remaining;
    assert!(remaining >= smaller && remaining < larger && page.page_height >= larger);
    assert!(model.set_page_setup(page.clone()));
    index.relayout(&model, &base, page.column_width());
    assert!(index.entries()[1].height>page.page_height,"actual row exceeds a fresh column, so a whole-fit preference cannot hide the fragment policy");
    let mut pages = DocPageLayout::new();
    pages.paginate(&index, page.clone());
    let first = pages
        .pages()
        .iter()
        .flat_map(|page| &page.slices)
        .find(|slice| slice.block == table)
        .unwrap();
    assert_eq!(first.column,1,"one tiny cell must not start a source row on the previous column while its neighbor's first native line cannot fit");
    assert_eq!(model.block(1).as_table().unwrap().rows(), 1);
}
