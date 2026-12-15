//! Metamorphic cache receipt: row geometry changes while table identity,
//! version and total height stay fixed, yet the actual page break changes.
use super::*;
#[test]
fn equal_total_table_height_does_not_hide_changed_original_row_breaks() {
    let mut model = crate::RichDocModel::new();
    let table = model.push_table(3, 1);
    for row in 0..3 {
        assert!(model.resize_row(0, row, 60.0));
        assert!(model.set_table_row_can_split(0, row, false));
    }
    let mut index = DocLayoutIndex::new();
    index.set_block_gap(0.0);
    index.relayout(
        &model,
        &crate::TextStyle::plain(14.0, openapp_paint::Color::rgb(0, 0, 0)),
        360.0,
    );
    let before = index.entries().to_vec();
    let mut after = before.clone();
    // A laid-out row distribution is an input to the page engine. Re-measure
    // can change that distribution independently of block identity/version.
    let BlockLayoutKind::Table(rows) = &mut after[0].kind else {
        panic!("actual prepared table")
    };
    let mut top = crate::doc_layout::DEFAULT_TABLE_RULE_WIDTH;
    for (row, height) in rows.iter_mut().zip([80.0, 60.0, 40.0]) {
        row.top = top;
        row.height = height;
        top += height + crate::doc_layout::DEFAULT_TABLE_RULE_WIDTH;
    }
    assert_eq!(before[0].height, top);
    assert_eq!(after[0].height, top);
    assert_eq!(before[0].para_version, after[0].para_version);
    let old_key: Vec<_> = before.iter().map(FingerprintEntry::of).collect();
    let new_key: Vec<_> = after.iter().map(FingerprintEntry::of).collect();
    assert_eq!(
        prefix_diff(&old_key, &new_key),
        0,
        "the cache must re-carve rather than retain the old row break"
    );
    let setup = (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(360.0)
        .with_page_height(123.0)
        .with_margin_top(0.0)
        .with_margin_bottom(0.0)
        .with_margin_left(0.0)
        .with_margin_right(0.0)
        .with_column_count(1)
        .with_column_gap(0.0);
    let old = DocPageLayout::carve(&before, &setup, setup.content_height(), 0.0, 0, 0, 0, false);
    let new = DocPageLayout::carve(&after, &setup, setup.content_height(), 0.0, 0, 0, 0, false);
    let rows_on_first = |pages: &[PageAssignment]| {
        pages[0]
            .slices
            .iter()
            .find(|slice| slice.block == table)
            .unwrap()
            .table_rows
            .clone()
    };
    assert_eq!(rows_on_first(&old), Some(0..2));
    assert_eq!(rows_on_first(&new), Some(0..1));
    assert!(
        !pages_equal(&old[0], &new[0]),
        "the physical first page really differs"
    );
}

fn header_prepared_entries() -> Vec<BlockLayout> {
    let mut model = crate::RichDocModel::new();
    model.push_table(6, 1);
    for row in 0..6 {
        assert!(model.resize_row(0, row, 40.0));
        assert!(model.set_table_row_can_split(0, row, false));
    }
    let mut index = DocLayoutIndex::new();
    index.set_block_gap(0.0);
    index.relayout(
        &model,
        &crate::TextStyle::plain(14.0, openapp_paint::Color::rgb(0, 0, 0)),
        360.0,
    );
    index.entries().to_vec()
}
fn header_setup() -> PageSetup {
    (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(360.0)
        .with_page_height(125.0)
        .with_margin_top(0.0)
        .with_margin_bottom(0.0)
        .with_margin_left(0.0)
        .with_margin_right(0.0)
        .with_column_count(1)
        .with_column_gap(0.0)
}
#[test]
fn prepared_header_count_invalidates_cache_even_with_identical_version_and_geometry() {
    let before = header_prepared_entries();
    let mut after = before.clone();
    after[0].table_header_rows = 1;
    assert_eq!(before[0].para_version, after[0].para_version);
    assert_eq!(before[0].height, after[0].height);
    assert_eq!(
        prefix_diff(
            &before.iter().map(FingerprintEntry::of).collect::<Vec<_>>(),
            &after.iter().map(FingerprintEntry::of).collect::<Vec<_>>()
        ),
        0
    );
    let old = DocPageLayout::carve(
        &before,
        &header_setup(),
        header_setup().content_height(),
        0.0,
        0,
        0,
        0,
        false,
    );
    let new = DocPageLayout::carve(
        &after,
        &header_setup(),
        header_setup().content_height(),
        0.0,
        0,
        0,
        0,
        false,
    );
    assert_eq!(old[1].slices[0].table_rows, Some(3..6));
    assert_eq!(new[1].slices[0].table_rows, Some(3..5));
    assert_eq!(new[1].slices[0].repeated_table_rows, Some(0..1));
}
#[test]
fn convergence_equality_includes_repeat_receipt_separately_from_original_range() {
    let mut entries = header_prepared_entries();
    entries[0].table_header_rows = 1;
    let pages = DocPageLayout::carve(
        &entries,
        &header_setup(),
        header_setup().content_height(),
        0.0,
        0,
        0,
        0,
        false,
    );
    let original = pages[1].clone();
    let mut changed = original.clone();
    assert_eq!(original.slices[0].table_rows, Some(3..5));
    assert_eq!(original.slices[0].repeated_table_rows, Some(0..1));
    changed.slices[0].repeated_table_rows = None;
    assert_eq!(original.slices[0].height, changed.slices[0].height);
    assert!(
        !pages_equal(&original, &changed),
        "a different prefix receipt cannot reuse an old physical page"
    );
}
