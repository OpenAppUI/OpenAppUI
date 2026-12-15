//! Direct mode-policy witnesses independent of page placement and painting.
// Keep detached witnesses inside an explicit test module for source audits.
#[cfg(test)]
mod tests {
    use super::super::*;

    fn model() -> openapp_text::SharedRichDocModel {
        let mut model = RichDocModel::new();
        assert!(model.set_page_setup(
            (PageSetup::default())
                .with_column_rule(None)
                .with_columns(Default::default())
                .with_page_width(400.0)
                .with_page_height(260.0)
                .with_margin_top(20.0)
                .with_margin_right(20.0)
                .with_margin_bottom(20.0)
                .with_margin_left(20.0)
                .with_column_count(2)
                .with_column_gap(24.0)
        ));
        openapp_text::SharedRichDocModel::new(model)
    }

    #[test]
    fn canonical_wrap_uses_authored_columns_before_layout_and_ignores_view_zoom() {
        openapp_widgets_testkit::on_main(|| {
            let paged = crate::rich_doc_area_shared(model())
                .paged(true)
                .page_zoom(1.75);
            let continuous = crate::rich_doc_area_shared(model()).page_zoom(1.75);
            // Authored 400px page minus 40px margins and 24px gutter, split in two.
            // No page placement, snapshot or painter participates in these queries.
            assert_eq!(paged.query_core().wrap_width(800.0), 168.0);
            assert_eq!(paged.query_core().wrap_width(300.0), 168.0);
            assert_eq!(continuous.query_core().wrap_width(800.0), 768.0);
            assert_eq!(continuous.query_core().wrap_width(300.0), 268.0);
        });
    }

    #[test]
    fn applied_zoom_is_mode_gated_before_any_page_geometry_exists() {
        openapp_widgets_testkit::on_main(|| {
            let paged = crate::rich_doc_area_shared(model())
                .paged(true)
                .page_zoom(1.75);
            let continuous = crate::rich_doc_area_shared(model()).page_zoom(1.75);
            assert_eq!(paged.query_core().applied_zoom(false), 1.75);
            assert_eq!(paged.query_core().applied_zoom(true), 1.75);
            assert_eq!(continuous.query_core().applied_zoom(false), 1.0);
            assert_eq!(continuous.query_core().applied_zoom(true), 1.0);
        });
    }

    #[test]
    fn forward_text_rectangles_enumerate_owned_fragments_without_wrap_or_pagination() {
        openapp_widgets_testkit::on_main(|| {
            let mut model = RichDocModel::new();
            model.push_paragraph(&"word ".repeat(50), openapp_text::RichStyle::plain());
            let mut index = DocLayoutIndex::new();
            index.relayout(&model, &TextStyle::plain(16.0, Color::rgb(0, 0, 0)), 120.0);
            let entry = &index.entries()[0];
            let shaped = entry.shaped().unwrap();
            let rows = shaped.selection_rects(0..shaped.text_byte_len());
            assert!(
                rows.len() > 2,
                "real shaping supplies multiple nonempty rows"
            );
            // A known containing fragment isolates enumeration from wrap policy,
            // engine placement, card-gap/extent arithmetic and live widget state.
            let setup = (PageSetup::default())
                .with_column_rule(None)
                .with_columns(Default::default())
                .with_page_width(400.0)
                .with_page_height(2000.0)
                .with_margin_top(20.0)
                .with_margin_right(20.0)
                .with_margin_bottom(20.0)
                .with_margin_left(20.0)
                .with_column_count(1)
                .with_column_gap(0.0);
            let slice = PagedSlice {
                block_index: 0,
                prepared: None,
                source_start: 0,
                column_rect: setup.column_rect(0).unwrap(),
                native_setup: setup.clone(),
                page: 0,
                column: 0,
                col_top: 0.0,
                height: 1800.0,
                first_line: 0,
                line_count: rows.len(),
                table_rows: None,
                repeated_table_rows: None,
                table_pieces: None,
            };
            let geometry = PagedGeometry {
                prepared_generation: 0,
                bounds: Rect::<Committed>::new(0.0, 0.0, 400.0, 2000.0),
                scroll_x: 0.0,
                scroll_y: 0.0,
                zoom: 1.0,
                pages: vec![PagedPage {
                    setup: setup.clone(),
                    provisional_region: false,
                    card_content_top: 0.0,
                    card_left: 0.0,
                    slices: vec![slice.clone()],
                    body_rect: setup.content_rect(),
                    columns: vec![setup.column_rect(0).unwrap()],
                }],
                primary: [(entry.id, slice)].into_iter().collect(),
                stack: PagedStack::new(2000.0, 0.0, 0.0, 1),
            };
            let view = DocViewTransform::Paged(PagedView {
                geometry: Rc::new(geometry),
                occurrence: None,
            });
            assert_eq!(
                view.text_rects_to_view(0, entry, shaped, &rows).len(),
                rows.len(),
                "each actual row must reach the containing placed fragment"
            );
            assert_eq!(
                view.text_rects_to_local(0, entry, shaped, &rows).len(),
                rows.len()
            );
            assert!(
                view.text_rects_to_view(1, entry, shaped, &rows).is_empty(),
                "an unplaced block has no forward fragments"
            );
        });
    }

    #[test]
    fn f9a_original_row_projection_and_inverse_use_the_owning_physical_fragment() {
        openapp_widgets_testkit::on_main(|| {
            let mut model = RichDocModel::new();
            model.push_table(4, 2);
            for row in 0..4 {
                assert!(model.resize_row(0, row, 40.0));
            }
            let mut index = DocLayoutIndex::new();
            index.relayout(&model, &TextStyle::plain(16.0, Color::rgb(0, 0, 0)), 135.0);
            let entry = &index.entries()[0];
            let BlockLayoutKind::Table(rows) = &entry.kind else {
                unreachable!()
            };
            let setup = (PageSetup::default())
                .with_column_rule(None)
                .with_columns(Default::default())
                .with_page_width(600.0)
                .with_page_height(220.0)
                .with_margin_top(40.0)
                .with_margin_bottom(40.0)
                .with_margin_left(20.0)
                .with_margin_right(20.0)
                .with_column_count(2)
                .with_column_gap(20.0);
            let slices: Vec<_> = (0..4)
                .map(|row| PagedSlice {
                    block_index: 0,
                    prepared: None,
                    source_start: 0,
                    column_rect: setup.column_rect((row % 2) as u32).unwrap(),
                    native_setup: setup.clone(),
                    page: row / 2,
                    column: (row % 2) as u32,
                    col_top: 0.0,
                    height: 84.0,
                    first_line: 0,
                    line_count: 0,
                    table_rows: Some(row..row + 1),
                    repeated_table_rows: None,
                    table_pieces: None,
                })
                .collect();
            let geometry = PagedGeometry {
                prepared_generation: 0,
                bounds: Rect::<Committed>::new(13.0, 17.0, 700.0, 400.0),
                scroll_x: 0.0,
                scroll_y: 30.0,
                zoom: 2.0,
                pages: (0..2)
                    .map(|page| PagedPage {
                        setup: setup.clone(),
                        provisional_region: false,
                        card_content_top: 12.0 + page as f32 * 260.0,
                        card_left: 63.0,
                        slices: slices[page * 2..page * 2 + 2].to_vec(),
                        // This fixture setup already contains view-scaled page dimensions.
                        body_rect: setup.content_rect(),
                        columns: (0..2).map(|col| setup.column_rect(col).unwrap()).collect(),
                    })
                    .collect(),
                primary: [(entry.id, slices[0].clone())].into_iter().collect(),
                stack: PagedStack::new(220.0, 40.0, 12.0, 2),
            };
            let view = DocViewTransform::Paged(PagedView {
                geometry: Rc::new(geometry),
                occurrence: None,
            });
            for (row, source) in rows.iter().enumerate() {
                let cell = &source.cells[0];
                let local = Rect::new(cell.x, source.top, cell.width, 40.0);
                let actual = view.entry_rect_to_view(entry, local);
                let expected = Rect::new(
                    83.0 + (row % 2) as f32 * 290.0 + cell.x * 2.0,
                    17.0 + 12.0 + (row / 2) as f32 * 260.0 - 30.0 + 40.0 + 2.0,
                    cell.width * 2.0,
                    80.0,
                );
                assert_eq!(actual, expected, "original row{row} uses its actual page and column, not the primary table anchor");
                let point = Point::new(actual.origin.x + 6.0, actual.origin.y + 10.0);
                let inverse = view.entry_local_point(entry, point);
                assert_eq!(inverse, Point::<Local>::new(cell.x + 3.0, source.top + 5.0));
                assert_eq!(view.hit(&index, point), Some((0, inverse)));
                assert_eq!(view.block_at(&index, point), Some(0));
            }
            assert_eq!(view.block_at(&index, Point::new(100.0, 135.0)), None, "blank space after an intermediate row fragment must not target unpainted source rows");
            assert_eq!(
                view.block_at(&index, Point::new(363.0, 60.0)),
                None,
                "a column gutter is not an actual table fragment"
            );
        });
    }
}
