//! Paragraph controls through actual merged original cell windows.
use super::*;
use crate::{
    CellParagraph, ParagraphPagination, RichDocModel, RichStyle, StyledParagraphCell, StyledString,
    TextStyle,
};
use openapp_model::{CellAddr, CellRect};

fn merged_break_case(page_break: bool, second_column: bool) {
    crate::install_default_text_model_registry_factory();
    let mut model = RichDocModel::new();
    model.push_paragraph("Predecessor", RichStyle::plain());
    if second_column {
        model.push_column_break();
        model.push_paragraph("Second column predecessor", RichStyle::plain());
    }
    let table_index = model.block_count();
    let table = model.push_table(2, 2);
    let paragraph = |text: &str, forced: bool| CellParagraph {
        text: StyledString::with_text(text, RichStyle::plain()),
        props: (crate::ParagraphProps::default()).with_pagination(ParagraphPagination {
            page_break_before: forced,
            ..Default::default()
        }),
        formatting: Default::default(),
    };
    assert!(model.set_table_cell(
        table_index,
        CellAddr::new(0, 0),
        StyledParagraphCell {
            paras: vec![
                paragraph("Before forced page", false),
                paragraph("After forced page", page_break)
            ],
            ..Default::default()
        }
    ));
    assert!(model.merge_table_cells(table_index, CellRect::new(0, 0, 1, 0)));
    let setup = (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(360.0)
        .with_page_height(220.0)
        .with_margin_top(20.0)
        .with_margin_bottom(20.0)
        .with_margin_left(20.0)
        .with_margin_right(20.0)
        .with_column_count(2)
        .with_column_gap(20.0);
    let mut index = DocLayoutIndex::new();
    index.set_block_gap(0.0);
    index.relayout(
        &model,
        &TextStyle::plain(14.0, openapp_paint::Color::rgb(0, 0, 0)),
        setup.column_width(),
    );
    let BlockLayoutKind::Table(rows) = &index.entries()[table_index].kind else {
        panic!("original table layout")
    };
    let native_lines = rows[0].cells[0].paras[1].shaped.line_count();
    assert!(native_lines > 0);
    let mut pages = DocPageLayout::new();
    pages.try_paginate(&index, setup).unwrap();
    assert!(pages.pages().len() < 6, "finite native merged progress");
    let target: Vec<_> = pages
        .pages()
        .iter()
        .enumerate()
        .flat_map(|(page, assignment)| {
            assignment
                .slices
                .iter()
                .filter(move |slice| slice.block == table)
                .flat_map(move |slice| {
                    slice.table_pieces.iter().flatten().flat_map(move |row| {
                        row.cells
                            .iter()
                            .filter(|cell| cell.cell == CellAddr::new(0, 0))
                            .flat_map(move |cell| {
                                cell.paragraphs
                                    .iter()
                                    .filter(|paragraph| {
                                        paragraph.paragraph == 1 && paragraph.first_line == 0
                                    })
                                    .map(move |paragraph| {
                                        (page, slice.column, paragraph.line_count)
                                    })
                            })
                    })
                })
        })
        .collect();
    assert_eq!(target,vec![(usize::from(page_break),if page_break {0}else{u32::from(second_column)},native_lines)],
        "the original merged-cell paragraph starts once on its forced physical page, never just the next column");
}
#[test]
fn merged_unforced_native_control() {
    merged_break_case(false, false);
}
#[test]
fn merged_paragraph_page_break_before_reaches_new_physical_page() {
    merged_break_case(true, false);
}
#[test]
fn merged_paragraph_page_break_before_from_second_column_reaches_new_page() {
    merged_break_case(true, true);
}
