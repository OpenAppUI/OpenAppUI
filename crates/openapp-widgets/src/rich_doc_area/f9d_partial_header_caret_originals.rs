//! Real selected header copies when the body owns native row-piece receipts.
use super::*;
fn check_header_copy(rtl: bool) {
    openapp_widgets_testkit::on_main(move || {
        for zoom in [1.0, 2.0] {
            let (mut h, model, handle, _, _, _, _) = fixture(rtl, zoom);
            let version = model.revision();
            let parked = handle.caret();
            let (point, expected) = read(&h, |area| {
                let bounds = area.layout_bounds.get().unwrap();
                let tx = area.view_tx(bounds);
                let DocViewTransform::Paged(geometry) = &tx else {
                    panic!("actual paged source")
                };
                let index = area.index.borrow();
                let entry = &index.entries()[0];
                let BlockLayoutKind::Table(rows) = &entry.kind else {
                    panic!("actual original table")
                };
                let cell = &rows[0].cells[0];
                let paragraph = &cell.paras[0];
                let affinity = openapp_text::Affinity::Downstream;
                let native = paragraph.shaped.caret_rect_at(BytePos(0), affinity);
                let (top, height) = paragraph
                    .shaped
                    .line_box_for_byte_at(BytePos(0), affinity)
                    .unwrap();
                let slice = geometry
                    .pages
                    .iter()
                    .flat_map(|page| &page.slices)
                    .find(|slice| {
                        slice.block_index == 0
                            && slice
                                .repeated_table_rows
                                .as_ref()
                                .is_some_and(|rows| rows.contains(&0))
                            && slice.table_pieces.is_some()
                    })
                    .unwrap();
                let column = geometry
                    .column_window_origin(slice.page, slice.column)
                    .unwrap();
                let x = column.x
                    + (entry.indent
                        + cell.display_x()
                        + TABLE_CELL_PADDING
                        + paragraph.indent
                        + native.origin.x)
                        * geometry.zoom;
                let y = column.y
                    + slice.col_top
                    + (rows[0].top + TABLE_CELL_PADDING + cell.content_origin + paragraph.y + top)
                        * geometry.zoom;
                (
                    Point::<openapp_geo::space::Window>::new(
                        x + 0.1,
                        y + height * geometry.zoom * 0.5,
                    ),
                    (
                        x - bounds.origin.x,
                        y - bounds.origin.y + area.query_core().scroll_offset_y(),
                    ),
                )
            });
            h.click_at(point);
            h.tick_until_idle();
            assert_eq!(
                handle.active_cell(),
                Some((handle.block_id_for_test(0), CellAddr::new(0, 0)))
            );
            assert!(
                matches!(handle.edit_state().selection.caret,openapp_text::DocAddress::Cell {pos,..}if pos.0==0)
            );
            openapp_widgets_testkit::dump(
                &mut h,
                &format!("f9d-partial-body-selected-header-rtl{rtl}-zoom{zoom}"),
            )
            .unwrap();
            let check = || {
                let actual = handle.caret_rect_signal().peek().unwrap();
                assert!((actual.origin.x-expected.0).abs()<0.02&&(actual.origin.y-expected.1).abs()<0.02,
                    "committed repeated header caret must occupy its actual partial-body copy; rtl={rtl},zoom={zoom},actual={actual:?},expected={expected:?}");
            };
            check();
            h.dispatch_event(&UiEvent::ImeComposition {
                preedit: "Q".into(),
                cursor: Some((1, 1)),
            });
            h.tick_until_idle();
            assert_eq!(model.revision(), version);
            assert_eq!(handle.caret(), parked);
            h.dispatch_event(&UiEvent::ImeComposition {
                preedit: String::new(),
                cursor: None,
            });
            h.tick_until_idle();
            check();
            assert_eq!(model.revision(), version);
            assert_eq!(handle.caret(), parked);
        }
    });
}
#[test]
fn ltr_selected_repeated_header_caret_stays_on_its_partial_body_copy_before_and_after_native_cancel(
) {
    check_header_copy(false);
}
#[test]
fn rtl_selected_repeated_header_caret_stays_on_its_partial_body_copy_before_and_after_native_cancel(
) {
    check_header_copy(true);
}
