//! RDA-7a: view consumers receive actual engine offsets, including tails.
use openapp_paint::Color;
use openapp_text::{DocLayoutIndex, DocPageLayout, PageSetup, RichDocModel, RichStyle, TextStyle};
fn carve(columns: u32, gap: f32, height: f32) -> DocPageLayout {
    let mut model = RichDocModel::new();
    model.push_paragraph(
        &"A split paragraph has several fragment and column boundaries. ".repeat(12),
        RichStyle::plain(),
    );
    model.push_rule();
    model.push_paragraph("A following block pays the gap.", RichStyle::plain());
    let setup = (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(320.0)
        .with_page_height(height)
        .with_margin_top(0.0)
        .with_margin_right(0.0)
        .with_margin_bottom(0.0)
        .with_margin_left(0.0)
        .with_column_count(columns)
        .with_column_gap(12.0);
    let mut index = DocLayoutIndex::new();
    index.set_block_gap(gap);
    index.relayout(
        &model,
        &TextStyle::plain(14.0, Color::rgb(0, 0, 0)),
        setup.column_width(),
    );
    let mut pages = DocPageLayout::new();
    pages.paginate(&index, setup.clone());
    pages
}
#[test]
fn placements_roundtrip_engine_columns_and_fragment_inverse() {
    for columns in [1, 2, 3] {
        for gap in [0.0, 7.0, 33.0] {
            let layout = carve(columns, gap, 87.0);
            assert!(layout.pages().len() > 1);
            assert!(layout
                .pages()
                .iter()
                .flat_map(|p| &p.slices)
                .any(|s| s.first_line > 0));
            for page in layout.pages() {
                let placements: Vec<_> = page.placed_slices().collect();
                assert_eq!(placements.len(), page.slices.len());
                assert!(placements
                    .windows(2)
                    .all(|p| p[0].0.column <= p[1].0.column));
                let mut bottom = 0.0_f32;
                for (slice, top) in placements {
                    assert!(
                        page.slices
                            .iter()
                            .any(|original| std::ptr::eq(original, slice)),
                        "iterator borrows the actual carved slice"
                    );
                    if page.column_for_block(slice.block) == Some(slice.column) {
                        assert_eq!(page.y_offset_for_block(slice.block), Some(top));
                    }
                    let (index, inverse_top) = page
                        .slice_at_y(slice.column, top + slice.height * 0.5)
                        .unwrap();
                    assert!(std::ptr::eq(&page.slices[index], slice));
                    assert_eq!(inverse_top, top);
                    bottom = bottom.max(top + slice.height);
                }
                assert_eq!(page.total_height(), bottom);
            }
        }
    }
}
#[test]
fn zero_weight_slices_still_charge_the_following_gap() {
    let layout = carve(1, 7.0, 4000.0);
    let mut page = layout.pages()[0].clone();
    assert!(page.slices.len() >= 2);
    page.slices[0].height = 0.0;
    let placements: Vec<_> = page.placed_slices().collect();
    assert_eq!(placements[0].1, 0.0);
    assert_eq!(placements[1].1, 7.0);
    assert_eq!(page.y_offset_for_block(placements[1].0.block), Some(7.0));
}
#[test]
fn forced_empty_page_has_no_manufactured_placement() {
    let mut model = RichDocModel::new();
    model.push_page_break();
    let mut index = DocLayoutIndex::new();
    index.relayout(&model, &TextStyle::plain(14.0, Color::rgb(0, 0, 0)), 320.0);
    let mut layout = DocPageLayout::new();
    layout.paginate(&index, PageSetup::default());
    assert!(layout.pages()[0].slices.is_empty());
    assert_eq!(layout.pages()[0].placed_slices().count(), 0);
    assert!(layout
        .pages()
        .iter()
        .skip(1)
        .any(|p| p.placed_slices().next().is_some()));
}
