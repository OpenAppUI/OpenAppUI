//! Actual alignment/native geometry across direction, zoom and live composition.
use super::*;
use openapp_geo::LayoutDirection;
#[test]
fn paged_bottom_current_caret_and_original_ax_share_one_native_origin_at_each_direction_and_zoom() {
    on_main(|| {
        for zoom in [1.0_f32, 1.5] {
            for rtl in [false, true] {
                openapp_text::install_default_text_model_registry_factory();
                let mut doc = RichDocModel::new();
                doc.push_table(1, 2);
                assert!(doc.resize_row(0, 0, 120.0));
                assert!(doc.set_table_cell(
                    0,
                    CellAddr::new(0, 0),
                    StyledParagraphCell::with_text("vertical", RichStyle::plain())
                ));
                assert!(doc.set_page_setup(
                    (openapp_text::PageSetup::default())
                        .with_column_rule(None)
                        .with_columns(Default::default())
                        .with_page_width(400.0)
                        .with_page_height(240.0)
                        .with_margin_top(20.0)
                        .with_margin_bottom(20.0)
                        .with_margin_left(20.0)
                        .with_margin_right(20.0)
                        .with_column_count(1)
                        .with_column_gap(0.0)
                ));
                doc.push_paragraph("parked", RichStyle::plain());
                let model = SharedRichDocModel::new(doc);
                let area = rich_doc_area_shared(model.clone())
                    .font_size(16.0)
                    .paged(true)
                    .page_zoom(zoom);
                let handle = area.handle();
                handle.set_spellcheck(false);
                let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                    width: 1000.0,
                    height: 600.0,
                })
                .install(WidgetApp::new_once(move || WidgetApp::root(area)));
                h.app_mut().set_layout_direction(
                    WindowId::MAIN,
                    if rtl {
                        LayoutDirection::Rtl
                    } else {
                        LayoutDirection::Ltr
                    },
                );
                h.tick_until_idle();
                enter(&mut h, &handle);
                let before = handle.caret_rect_signal().peek().unwrap();
                let bounds = cell_rect(&h, 0);
                let free = (bounds.y1 - bounds.y0) as f32
                    - 2.0 * TABLE_CELL_PADDING * zoom
                    - before.size.height;
                assert!(free > 50.0);
                let old_ax = active_ax_y(&h);
                assert!(handle
                    .set_table_cell_properties(
                        handle.version_signal().peek(),
                        handle.block_id_for_test(0),
                        &[(
                            CellAddr::new(0, 0),
                            DocCellProps::default()
                                .with_vertical_align(DocCellVerticalAlign::Bottom)
                        )]
                    )
                    .is_ok_and(|outcome| outcome.changed));
                h.tick_until_idle();
                let after = handle.caret_rect_signal().peek().unwrap();
                assert!(
                    (after.origin.y - before.origin.y - free).abs() < 0.5,
                    "original native bottom origin applies zoom once, rtl={rtl},zoom={zoom}"
                );
                assert!((active_ax_y(&h) - old_ax - free).abs() < 0.5);
                // Put the original caret inside the first native line so the
                // replacement has source on both sides of its marked newlines.
                let point = Point::new(after.origin.x, after.origin.y + after.size.height * 0.5);
                h.click_at(point);
                h.tick_until_idle();
                let version = model.revision();
                let pages = handle.page_count();
                h.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
                    preedit: "W\nW\nW".into(),
                    cursor: Some((5, 5)),
                });
                h.tick_until_idle();
                let current = handle.caret_rect_signal().peek().unwrap();
                assert!((current.origin.y+current.size.height-(bounds.y1 as f32-TABLE_CELL_PADDING*zoom)).abs()<0.5,
                "current final native line stays bottom aligned in the same original allocation: {current:?}");
                assert_eq!(model.revision(), version);
                assert_eq!(handle.page_count(), pages);
                assert_eq!(
                    model
                        .borrow_untracked()
                        .block(0)
                        .as_table()
                        .unwrap()
                        .cell_or_default(0, 0)
                        .flat_text(),
                    "vertical"
                );
                openapp_widgets_testkit::dump(
                    &mut h,
                    &format!("f9e-current-bottom-rtl{rtl}-zoom{zoom}"),
                )
                .unwrap();
                h.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
                    preedit: String::new(),
                    cursor: None,
                });
                h.tick_until_idle();
                let restored = handle.caret_rect_signal().peek().unwrap();
                assert!((restored.origin.y - after.origin.y).abs() < 0.5);
            }
        }
    });
}
