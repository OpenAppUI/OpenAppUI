//! Real native preparation followed by invalid derived input and valid recovery.
use super::DocLayoutIndex;
use crate::{
    BlockLayoutKind, DocPageLayout, PageRegionLayoutError, PageSetup, RichDocModel, RichStyle,
    TextStyle,
};

#[test]
fn invalid_derived_progress_clears_every_published_page_and_recovers_without_model_edits() {
    let mut model = RichDocModel::new();
    model.push_paragraph(
        &"prefix words with native wrapping ".repeat(150),
        RichStyle::plain(),
    );
    let table = model.push_table(1, 1);
    assert!(model.resize_row(1, 0, 550.0));
    model.push_paragraph("reachable tail", RichStyle::plain());
    let version = model.version();
    let setup = (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(360.0)
        .with_page_height(100.0)
        .with_margin_top(0.0)
        .with_margin_bottom(0.0)
        .with_margin_left(0.0)
        .with_margin_right(0.0)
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
    pages.try_paginate(&index, setup.clone()).unwrap();
    assert!(
        pages.pages().len() > 5,
        "native prefix plus continued minimum really spans pages"
    );
    let accepted: Vec<_> = pages
        .pages()
        .iter()
        .flat_map(|page| {
            page.slices.iter().map(|slice| {
                (
                    slice.block,
                    slice.column,
                    slice.height.to_bits(),
                    slice.table_rows.clone(),
                    slice.table_pieces.clone(),
                )
            })
        })
        .collect();
    let accepted_generation = pages.prepared_generation();
    // This is malformed DERIVED input, not an authored model mutation. Keep
    // real native glyphs, original IDs, model revision and prior pages present.
    let BlockLayoutKind::Table(rows) = &mut index.entries[1].kind else {
        panic!("native table")
    };
    rows[0].minimum_height = f32::NAN;
    let error = PageRegionLayoutError::InvalidTableProgress {
        block: table,
        row: 0,
    };
    assert_eq!(pages.try_paginate(&index, setup.clone()), Err(error));
    assert_eq!(
        pages.preparation_error(),
        Some(&crate::DocPreparationError::Layout(error))
    );
    assert!(pages.pages().is_empty());
    assert!(pages.prepared_generation() > accepted_generation);
    assert_eq!(model.version(), version);
    assert_eq!(model.block(1).as_table().unwrap().row_min_height(0), 550.0);
    let BlockLayoutKind::Table(rows) = &mut index.entries[1].kind else {
        panic!("same native table")
    };
    rows[0].minimum_height = 550.0;
    pages.try_paginate(&index, setup).unwrap();
    assert!(pages.preparation_error().is_none());
    let recovered: Vec<_> = pages
        .pages()
        .iter()
        .flat_map(|page| {
            page.slices.iter().map(|slice| {
                (
                    slice.block,
                    slice.column,
                    slice.height.to_bits(),
                    slice.table_rows.clone(),
                    slice.table_pieces.clone(),
                )
            })
        })
        .collect();
    assert_eq!(
        recovered, accepted,
        "a valid successor must recover the complete accepted native assignment"
    );
    assert_eq!(model.version(), version);
    assert_eq!(model.block_flat_text(2), "reachable tail");
}
