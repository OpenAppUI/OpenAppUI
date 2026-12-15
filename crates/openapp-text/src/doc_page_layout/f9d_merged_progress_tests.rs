//! Actual merged minimum overflow is recorded once at its consuming page.
use super::*;
use crate::{
    CellParagraph, DocLayoutIndex, RichDocModel, RichStyle, StyledParagraphCell, StyledString,
    TextStyle,
};
use openapp_model::{CellAddr, CellRect};
#[test]
fn a_completed_original_minimum_fallback_is_not_republished_on_later_merged_native_tails() {
    crate::install_default_text_model_registry_factory();
    let mut model = RichDocModel::new();
    let table = model.push_table(3, 2);
    let story = StyledParagraphCell {
        props: Default::default(),
        paras: (0..25)
            .map(|at| CellParagraph {
                text: StyledString::with_text(format!("T{at}"), RichStyle::plain()),
                props: Default::default(),
                formatting: Default::default(),
            })
            .collect(),
    };
    assert!(model.set_table_cell(0, CellAddr::new(1, 0), story));
    assert!(model.resize_row(0, 2, f32::MAX));
    assert!(model.merge_table_cells(0, CellRect::new(1, 0, 2, 0)));
    let setup = (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(300.0)
        .with_page_height(140.0)
        .with_margin_top(20.0)
        .with_margin_bottom(20.0)
        .with_margin_left(20.0)
        .with_margin_right(20.0)
        .with_column_count(1)
        .with_column_gap(0.0);
    let mut index = DocLayoutIndex::new();
    index.set_block_gap(0.0);
    index.relayout(
        &model,
        &TextStyle::plain(16.0, openapp_paint::Color::rgb(0, 0, 0)),
        setup.column_width(),
    );
    let mut pages = DocPageLayout::new();
    pages.try_paginate(&index, setup).unwrap();
    assert!(pages.pages().len() > 3);
    let events: Vec<_> = pages
        .pages()
        .iter()
        .enumerate()
        .flat_map(|(page, assignment)| {
            assignment
                .table_progress
                .minimum_fallbacks
                .iter()
                .filter(move |(block, state)| *block == table && state.row() == 2)
                .map(move |event| (page, event))
        })
        .collect();
    assert_eq!(events.len(),1,"completed minimum debt is an actual consumption event, never a fresh event on later native span tails");
    assert!(events[0].1 .1.minimum_fallback_completed());
    assert!(events[0].0 + 1 < pages.pages().len());
    let mut changed = pages.pages()[events[0].0].clone();
    changed.table_progress.minimum_fallbacks.clear();
    assert!(
        !pages_equal(&pages.pages()[events[0].0], &changed),
        "same page receipt keeps the real minimum decision even while its span continues"
    );
}
