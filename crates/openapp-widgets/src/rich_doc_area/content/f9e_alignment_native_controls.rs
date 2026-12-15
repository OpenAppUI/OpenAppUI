//! Immutable real native alignment windows after every source owner retires.
use super::*;
#[test]
fn frozen_bottom_neighbor_ink_belongs_only_to_its_later_original_window_after_source_retirement() {
    openapp_widgets_testkit::on_main(|| {
        let (snapshot, expected, count) = {
            let mut model = colored_model();
            assert!(model.set_table_cell_props(
                0,
                openapp_model::CellAddr::new(0, 1),
                openapp_text::DocCellProps::default()
                    .with_vertical_align(openapp_text::DocCellVerticalAlign::Bottom)
            ));
            let (index, pages) = prepare(&model, None);
            let count = pages.pages().len();
            assert!(count > 3);
            let destinations: Vec<_> = pages
                .pages()
                .iter()
                .enumerate()
                .filter_map(|(page, value)| {
                    value
                        .slices
                        .iter()
                        .flat_map(|slice| slice.table_pieces.as_ref().into_iter().flatten())
                        .flat_map(|row| &row.cells)
                        .any(|cell| cell.cell.col == 1 && !cell.paragraphs.is_empty())
                        .then_some(page)
                })
                .collect();
            assert_eq!(destinations.len(), 1);
            assert!(
                destinations[0] > 0,
                "short Bottom original waits through actual earlier row fragments"
            );
            let snapshot = freeze(&model, &index, &pages, 0..count, None);
            // Later source changes cannot move an already captured native cell.
            assert!(model.set_table_cell_props(
                0,
                openapp_model::CellAddr::new(0, 1),
                openapp_text::DocCellProps::default()
            ));
            (Rc::new(snapshot), destinations[0], count)
        };
        let mut expected_frame = None;
        for page in 0..count {
            let pixels = raster(
                snapshot.clone(),
                page,
                &format!("f9e-frozen-bottom-window-{page}"),
            );
            if page == expected {
                assert!(ink(&pixels, [190, 33, 155]) > 15);
                expected_frame = Some(pixels);
            } else {
                assert_eq!(
                    ink(&pixels, [190, 33, 155]),
                    0,
                    "original short neighbor cannot recenter or replay on page {page}"
                );
            }
        }
        assert_eq!(
            expected_frame.unwrap(),
            raster(snapshot, expected, "f9e-frozen-bottom-retired-replay")
        );
    });
}
