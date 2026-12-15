//! F9a existing-API witnesses, written before any table-fragment production.
#![forbid(unsafe_code)]
use openapp_paint::Color;
use openapp_text::{
    BlockId, BlockLayoutKind, DocLayoutIndex, DocPageLayout, PageSetup, RichDocModel, TextStyle,
};

/// The stock table grid-line width: the doc layout index's input default
/// (hunt U5-19 — no public `TABLE_BORDER` constant).
fn table_rule() -> f32 {
    openapp_text::DocLayoutIndex::new().table_rule_width()
}

fn fixture(
    heights: &[f32],
    columns: u32,
    content_height: f32,
) -> (RichDocModel, DocLayoutIndex, PageSetup, BlockId) {
    let mut model = RichDocModel::new();
    let table = model.push_table(heights.len() as u32, 2);
    assert_eq!(
        model.block(0).id(),
        table,
        "the original table leads, seed text follows"
    );
    for (row, &height) in heights.iter().enumerate() {
        assert!(model.resize_row(0, row as u32, height));
        assert!(model.set_table_row_can_split(0, row as u32, false));
    }
    let setup = (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(360.0)
        .with_page_height(content_height)
        .with_margin_top(0.0)
        .with_margin_bottom(0.0)
        .with_margin_left(0.0)
        .with_margin_right(0.0)
        .with_column_count(columns)
        .with_column_gap(12.0);
    assert!(model.set_page_setup(setup.clone()));
    let mut index = DocLayoutIndex::new();
    index.set_block_gap(0.0);
    index.relayout(
        &model,
        &TextStyle::plain(14.0, Color::rgb(0, 0, 0)),
        setup.column_width(),
    );
    let BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
        panic!("actual prepared table");
    };
    assert_eq!(rows.len(), heights.len());
    for (row, &minimum) in rows.iter().zip(heights) {
        assert_eq!(
            row.height, minimum,
            "fixture has real fixed-height rows larger than its text"
        );
    }
    (model, index, setup, table)
}

#[test]
fn one_original_table_continues_between_rows_across_pages_and_columns() {
    let row = 40.0;
    let two_rows = table_rule() + 2.0 * (row + table_rule());
    let mut failures = Vec::new();
    for columns in [1, 2] {
        let (model, index, setup, table) = fixture(&[row; 4], columns, two_rows);
        let version = model.version();
        let original = model.block(0).as_table().unwrap();
        let row_ids: Vec<_> = (0..4).map(|r| original.row_id(r).unwrap()).collect();
        let col_ids: Vec<_> = (0..2).map(|c| original.col_id(c).unwrap()).collect();
        let mut pages = DocPageLayout::new();
        pages.paginate(&index, setup.clone());
        let placed: Vec<_> = pages
            .pages()
            .iter()
            .enumerate()
            .flat_map(|(page, p)| {
                p.slices
                    .iter()
                    .filter(move |s| s.block == table)
                    .map(move |s| (page, s))
            })
            .collect();
        if placed.len() != 2 {
            failures.push(format!(
                "columns={columns}: one table must have two whole-row fragments, actual {}",
                placed.len()
            ));
        } else {
            assert_eq!(
                placed
                    .iter()
                    .map(|(p, s)| (*p, s.column))
                    .collect::<Vec<_>>(),
                if columns == 1 {
                    vec![(0, 0), (1, 0)]
                } else {
                    vec![(0, 0), (0, 1)]
                }
            );
            for (_, slice) in placed {
                assert_eq!(
                    slice.height, two_rows,
                    "each fragment charges its actual row strides and two outer borders"
                );
            }
        }
        assert_eq!(
            model.version(),
            version,
            "pagination cannot rewrite the table or add history"
        );
        let original = model.block(0).as_table().unwrap();
        assert_eq!(
            (0..4)
                .map(|r| original.row_id(r).unwrap())
                .collect::<Vec<_>>(),
            row_ids
        );
        assert_eq!(
            (0..2)
                .map(|c| original.col_id(c).unwrap())
                .collect::<Vec<_>>(),
            col_ids
        );
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn an_oversized_kept_row_continues_and_following_rows_remain_ordered() {
    let (model, index, setup, table) = fixture(&[200.0, 40.0], 1, 90.0);
    let version = model.version();
    let mut pages = DocPageLayout::new();
    pages.paginate(&index, setup.clone());
    let pieces: Vec<_> = pages
        .pages()
        .iter()
        .enumerate()
        .flat_map(|(p, page)| {
            page.slices
                .iter()
                .filter(move |s| s.block == table)
                .map(move |s| (p, s.height))
        })
        .collect();
    assert!(
        pieces.len() > 2,
        "owner G146: intrinsically oversized kept rows publish bounded continuations"
    );
    assert!(
        pieces.iter().all(|(_, height)| *height <= 90.0 + 0.01),
        "every physical table piece fits paper"
    );
    let windows: Vec<_> = pages
        .pages()
        .iter()
        .flat_map(|page| &page.slices)
        .filter(|slice| slice.block == table)
        .flat_map(|slice| slice.table_pieces.iter().flatten())
        .collect();
    assert!(windows.iter().filter(|piece| piece.row == 0).count() > 1);
    assert_eq!(
        windows
            .iter()
            .filter(|piece| piece.row == 0 && piece.first)
            .count(),
        1
    );
    assert_eq!(
        windows
            .iter()
            .filter(|piece| piece.row == 0 && piece.last)
            .count(),
        1
    );
    let last = pages.slices_for_block(table).last().unwrap().1;
    assert_eq!(
        last.table_rows.as_ref().unwrap().end,
        2,
        "the later fitting original row must finish last"
    );
    assert!(
        last.table_pieces.as_ref().map_or_else(
            || last.table_rows == Some(1..2),
            |pieces| pieces
                .last()
                .is_some_and(|piece| piece.row == 1 && piece.last)
        ),
        "whole-row and continuation receipts both retain row1's terminal placement"
    );
    assert_eq!(model.version(), version);
    assert!(
        pages.pages().len() <= 6,
        "finite native minimum progress includes the trailing seed paragraph"
    );
}

#[test]
fn a_fitting_single_row_keeps_the_original_height_and_identity() {
    let height = 40.0 + 2.0 * table_rule();
    let (model, index, setup, table) = fixture(&[40.0], 2, height);
    let mut pages = DocPageLayout::new();
    pages.paginate(&index, setup.clone());
    let pieces: Vec<_> = pages
        .pages()
        .iter()
        .flat_map(|p| p.slices.iter())
        .filter(|s| s.block == table)
        .collect();
    assert_eq!(pieces.len(), 1);
    assert_eq!(pieces[0].height, height);
    assert!(!pieces[0].is_continuation());
    assert_eq!(model.block(0).id(), table);
}

#[path = "f9a_ranges.rs"]
mod ranges;

#[path = "cowriter_kept_rows.rs"]
mod cowriter_kept_rows;
