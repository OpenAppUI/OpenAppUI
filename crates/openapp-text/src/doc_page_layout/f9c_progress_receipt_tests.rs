//! Actual native fallback completion survives on the same page receipt.
use super::table_pieces::MinimumOverflowReason;
use super::*;

#[test]
fn native_minimum_fallback_reasons_remain_complete_and_participate_in_convergence() {
    for (minimum, height, reason) in [
        (f32::MAX, 100.0, MinimumOverflowReason::NondecrementingDebt),
        (
            2_000_000.0,
            100.0,
            MinimumOverflowReason::ProjectedPieceLimit,
        ),
        (550.0, 10.0, MinimumOverflowReason::NoInnerCapacity),
    ] {
        let mut model = crate::RichDocModel::new();
        let table = model.push_table(1, 1);
        assert!(model.resize_row(0, 0, minimum));
        model.push_paragraph("reachable", crate::RichStyle::plain());
        let version = model.version();
        let setup = (PageSetup::default())
            .with_column_rule(None)
            .with_columns(Default::default())
            .with_page_width(360.0)
            .with_page_height(height)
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
            &crate::TextStyle::plain(16.0, openapp_paint::Color::rgb(0, 0, 0)),
            setup.column_width(),
        );
        let mut pages = DocPageLayout::new();
        pages.try_paginate(&index, setup).unwrap();
        let records: Vec<_> = pages
            .pages()
            .iter()
            .flat_map(|page| &page.table_progress.minimum_fallbacks)
            .collect();
        assert_eq!(
            records.len(),
            1,
            "the original row completes exactly one bounded fallback event"
        );
        assert_eq!(records[0].0, table);
        assert_eq!(records[0].1.row(), 0);
        assert!(records[0].1.complete());
        assert_eq!(records[0].1.minimum_fallback_reason(), Some(reason));
        assert_eq!(model.version(), version);
        assert_eq!(
            model
                .block(0)
                .as_table()
                .unwrap()
                .row_min_height(0)
                .to_bits(),
            minimum.to_bits()
        );
        let actual = pages
            .pages()
            .iter()
            .find(|page| !page.table_progress.minimum_fallbacks.is_empty())
            .unwrap();
        let mut omitted = actual.clone();
        omitted.table_progress.minimum_fallbacks.clear();
        assert!(
            !pages_equal(actual, &omitted),
            "identical pixels/source ordinals cannot erase the actual completed fallback receipt"
        );
    }
}
