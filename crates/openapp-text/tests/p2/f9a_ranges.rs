//! Post-carrier witnesses: covered by the single combined F9a AP.
use super::fixture;
use openapp_paint::Color;
use openapp_text::{
    BlockId, BytePos, DocCaret, DocLayoutIndex, DocPageLayout, PageSetup, RichStyle, TextStyle,
};
use std::ops::Range;

/// The stock table grid-line width: the doc layout index's input default
/// (hunt U5-19 — no public `TABLE_BORDER` constant).
fn table_rule() -> f32 {
    openapp_text::DocLayoutIndex::new().table_rule_width()
}
type Receipt = Vec<Vec<(BlockId, usize, usize, Option<Range<usize>>, u32, u32)>>;
fn receipt(pages: &DocPageLayout) -> Receipt {
    pages
        .pages()
        .iter()
        .map(|page| {
            page.slices
                .iter()
                .map(|slice| {
                    (
                        slice.block,
                        slice.first_line,
                        slice.line_count,
                        slice.table_rows.clone(),
                        slice.column,
                        slice.height.to_bits(),
                    )
                })
                .collect()
        })
        .collect()
}
fn relayout(model: &openapp_text::RichDocModel, index: &mut DocLayoutIndex, setup: PageSetup) {
    index.relayout(
        model,
        &TextStyle::plain(14.0, Color::rgb(0, 0, 0)),
        setup.column_width(),
    );
}
fn scratch_equal(live: &DocPageLayout, index: &DocLayoutIndex, setup: PageSetup) {
    let mut scratch = DocPageLayout::new();
    scratch.paginate(index, setup.clone());
    assert_eq!(
        receipt(live),
        receipt(&scratch),
        "incremental page/column/rowrange/height receipt must equal a fresh engine"
    );
}
#[test]
fn fragments_cover_original_rows_exactly_once_and_charge_each_boundary() {
    for columns in [1, 2] {
        let (model, index, setup, table) = fixture(&[40.0; 5], columns, 83.0);
        let mut pages = DocPageLayout::new();
        pages.paginate(&index, setup.clone());
        let pieces = pages.slices_for_block(table);
        assert_eq!(
            pieces
                .iter()
                .map(|(_, s)| s.table_rows.clone())
                .collect::<Vec<_>>(),
            vec![Some(0..2), Some(2..4), Some(4..5)]
        );
        assert_eq!(
            pieces
                .iter()
                .map(|(_, s)| s.is_continuation())
                .collect::<Vec<_>>(),
            vec![false, true, true]
        );
        assert_eq!(
            pieces.iter().map(|(_, s)| s.height).collect::<Vec<_>>(),
            vec![83.0, 83.0, 42.0]
        );
        assert!(pieces
            .iter()
            .all(|(_, s)| s.first_line == 0 && s.line_count == 0));
        let coverage: Vec<_> = pieces
            .iter()
            .flat_map(|(_, s)| s.table_rows.clone().unwrap())
            .collect();
        assert_eq!(coverage, (0..5).collect::<Vec<_>>());
        let total: f32 = pieces.iter().map(|(_, s)| s.height).sum();
        assert_eq!(
            total,
            index.entries()[0].height + (pieces.len() - 1) as f32 * table_rule()
        );
        assert_eq!(model.block_count(), 2);
    }
}
#[test]
fn restart_on_a_table_tail_resumes_its_original_row_before_changed_text() {
    for columns in [1, 2] {
        let (mut model, mut index, setup, table) = fixture(&[40.0; 8], columns, 83.0);
        let mut live = DocPageLayout::new();
        live.paginate(&index, setup.clone());
        // The changed seed paragraph follows a multi-page table. The restart
        // rule therefore opens at the LAST table page, not at original row0.
        for text in ["after", " much longer trailing text ", "\nnext line"] {
            model.insert_text(
                DocCaret {
                    block: 1,
                    pos: BytePos(0),
                },
                text,
            );
            relayout(&model, &mut index, setup.clone());
            live.paginate(&index, setup.clone());
            scratch_equal(&live, &index, setup.clone());
            assert_eq!(
                live.slices_for_block(table)
                    .iter()
                    .flat_map(|(_, s)| s.table_rows.clone().unwrap())
                    .collect::<Vec<_>>(),
                (0..8).collect::<Vec<_>>()
            );
        }
    }
}
#[test]
fn row_reflow_and_structural_edits_keep_incremental_equal_to_scratch() {
    for columns in [1, 2] {
        let (mut model, mut index, setup, _) = fixture(&[40.0; 8], columns, 83.0);
        model.push_table(7, 2);
        model.push_paragraph("unchanged tail", RichStyle::plain());
        relayout(&model, &mut index, setup.clone());
        let mut live = DocPageLayout::new();
        live.paginate(&index, setup.clone());
        for step in 0..24 {
            let row = (step % 8) as u32;
            assert!(model.resize_row(0, row, if step % 2 == 0 { 60.0 } else { 40.0 }));
            if step % 3 == 0 {
                assert!(model.insert_row(0, 0));
                assert!(model.delete_row(0, 0));
            }
            relayout(&model, &mut index, setup.clone());
            live.paginate(&index, setup.clone());
            scratch_equal(&live, &index, setup.clone());
        }
    }
}
#[test]
fn a_table_uses_remaining_space_then_continues_without_an_inter_fragment_gap() {
    let mut model = openapp_text::RichDocModel::new();
    let rule = model.push_rule();
    model.insert_table_after_block(0, 3, 2);
    let table = model.block(1).id();
    let table_index = model.blocks().position(|b| b.id() == table).unwrap();
    assert_eq!(table_index, 1);
    for row in 0..3 {
        assert!(model.resize_row(table_index, row, 40.0));
    }
    let mut index = DocLayoutIndex::new();
    index.set_block_gap(8.0);
    let setup = (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(360.0)
        .with_page_height(83.0)
        .with_margin_top(0.0)
        .with_margin_bottom(0.0)
        .with_margin_left(0.0)
        .with_margin_right(0.0)
        .with_column_count(1)
        .with_column_gap(0.0);
    relayout(&model, &mut index, setup.clone());
    let mut pages = DocPageLayout::new();
    pages.paginate(&index, setup.clone());
    let pieces = pages.slices_for_block(table);
    assert_eq!(
        pieces
            .iter()
            .map(|(_, s)| s.table_rows.clone())
            .collect::<Vec<_>>(),
        vec![Some(0..1), Some(1..3)]
    );
    let first = pieces[0].0;
    assert!(pages.pages()[first].contains_block(rule));
    assert_eq!(
        pages.pages()[first].y_offset_for_block(table),
        Some(index.entries()[0].height + 8.0)
    );
    assert_eq!(
        pages.pages()[pieces[1].0].y_offset_for_block(table),
        Some(0.0)
    );
    assert_eq!(pieces[1].1.height, 83.0);
}
