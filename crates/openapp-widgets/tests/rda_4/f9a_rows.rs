//! Existing-API F9a witnesses for original table rows and native gestures.
#![forbid(unsafe_code)]
use crate::common::on_main;
use openapp_geo::{LayoutDirection, Point, Size};
use openapp_model::CellAddr;
use openapp_platform::{headless::HeadlessHarness, Key, Modifiers, WindowId};
use openapp_text::{
    BlockId, PageSetup, RichDocModel, RichStyle, SharedRichDocModel, StyledParagraphCell,
};
use openapp_widget::{Styled as _, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, RichDocArea, RichDocAreaHandle};
use std::any::Any;

/// The stock table grid-line width: the doc layout index's input default
/// (hunt U5-19 — no public `TABLE_BORDER` constant).
fn table_rule() -> f32 {
    openapp_text::DocLayoutIndex::new().table_rule_width()
}
const ROW: f32 = 40.0;
fn setup(columns: u32) -> PageSetup {
    (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(300.0)
        .with_page_height(110.0)
        .with_margin_top(20.0)
        .with_margin_bottom(20.0)
        .with_margin_left(10.0)
        .with_margin_right(10.0)
        .with_column_count(columns)
        .with_column_gap(10.0)
}
fn fixture(
    columns: u32,
    zoom: f32,
    paged: bool,
    height: f32,
) -> (
    HeadlessHarness<WidgetApp>,
    SharedRichDocModel,
    RichDocAreaHandle,
    BlockId,
) {
    openapp_text::install_default_text_model_registry_factory();
    let mut model = RichDocModel::new();
    let table = model.push_table(4, 2);
    assert_eq!(model.block(0).id(), table);
    for row in 0..4 {
        assert!(model.resize_row(0, row, ROW));
        assert!(model.set_table_row_can_split(0, row, false));
        for col in 0..2 {
            assert!(model.set_table_cell(
                0,
                CellAddr::new(row, col),
                StyledParagraphCell::with_text(format!("r{row}c{col}"), RichStyle::plain())
            ));
        }
    }
    assert!(model.set_page_setup(setup(columns)));
    let model = SharedRichDocModel::new(model);
    let area = rich_doc_area_shared(model.clone())
        .font_size(16.0)
        .paged(paged)
        .page_zoom(zoom);
    let handle = area.handle();
    let h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 700.0,
        height,
    })
    .install(WidgetApp::new_once(move || WidgetApp::root(area)));
    (h, model, handle, table)
}
fn key(h: &mut HeadlessHarness<WidgetApp>, key: Key) {
    h.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key,
            modifiers: Modifiers::NONE,
            repeat: false,
        }
        .build(),
    );
    h.tick_until_idle();
}
fn cell(
    h: &HeadlessHarness<WidgetApp>,
    row: usize,
    col: usize,
) -> (accesskit::NodeId, accesskit::Rect) {
    let tree = h
        .app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .publish_full_ax_tree();
    let (id, node) = tree
        .nodes
        .iter()
        .find(|(_, n)| {
            n.role() == accesskit::Role::Cell
                && n.row_index() == Some(row)
                && n.column_index() == Some(col)
        })
        .expect("original published cell");
    (*id, node.bounds().expect("actual published cell bounds"))
}
fn pixel(h: &mut HeadlessHarness<WidgetApp>, p: Point) -> Vec<u8> {
    let frame = h.snapshot();
    let offset = (p.y as usize * frame.width() as usize + p.x as usize) * 4;
    frame.rgba()[offset..offset + 4].to_vec()
}
fn set_direction(h: &mut HeadlessHarness<WidgetApp>, rtl: bool) {
    h.app_mut().set_layout_direction(
        WindowId::MAIN,
        if rtl {
            LayoutDirection::Rtl
        } else {
            LayoutDirection::Ltr
        },
    );
    h.tick_until_idle();
}
fn page_window(
    h: &HeadlessHarness<WidgetApp>,
    page: usize,
) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    let rt = h.app().runtime(WindowId::MAIN).unwrap();
    let root = rt.root().unwrap();
    let arena = rt.arena();
    let area = (arena.get(root).unwrap() as &dyn Any)
        .downcast_ref::<RichDocArea>()
        .unwrap();
    area.paged_page_card_rect_for_test(page)
        .expect("canonical committed window card")
}
fn reveal_continuation(
    h: &mut HeadlessHarness<WidgetApp>,
    handle: &RichDocAreaHandle,
    columns: u32,
    zoom: f32,
    rtl: bool,
) -> (Point, f32, (f32, f32)) {
    let page_index = usize::from(columns == 1);
    let column_index = if columns == 1 { 0 } else { 1 };
    assert!(
        handle.page_count().unwrap() > page_index,
        "the target physical card exists on both the old atomic and new fragmented fixtures"
    );
    if page_index > 0 {
        let before = page_window(h, page_index).origin.y;
        handle.scroll_to_page(page_index);
        h.tick_until_idle();
        assert!(
            page_window(h, page_index).origin.y < before,
            "actual mounted viewport scrolls; Content page_rect is intentionally scroll-free"
        );
    }
    let page = page_window(h, page_index);
    let column = setup(columns).column_rect(column_index).unwrap();
    let left = page.origin.x + column.origin.x * zoom;
    let right = left + column.size.width * zoom;
    let x = if rtl {
        right - (table_rule() + 30.0) * zoom
    } else {
        left + (table_rule() + 30.0) * zoom
    };
    let top = page.origin.y + (column.origin.y + table_rule()) * zoom;
    let p = Point::new(x, top + ROW / 2.0 * zoom);
    assert!(
        p.x >= 0.0 && p.x < 700.0 && p.y >= 0.0 && p.y < 150.0 * zoom,
        "predicted continuation cell is genuinely visible"
    );
    (p, top, (left, right))
}
#[test]
fn table_fragments_reach_later_cards_and_columns_on_original_identity() {
    on_main(|| {
        let mut failures = Vec::new();
        for columns in [1, 2] {
            for zoom in [1.0, 2.0] {
                for rtl in [false, true] {
                    let (mut h, model, handle, table) = fixture(columns, zoom, true, 640.0);
                    set_direction(&mut h, rtl);
                    let version = model.borrow_untracked().version();
                    let rows: Vec<_> = (0..4)
                        .map(|r| {
                            model
                                .borrow_untracked()
                                .block(0)
                                .as_table()
                                .unwrap()
                                .row_id(r)
                                .unwrap()
                        })
                        .collect();
                    let pieces = handle.block_rects(table);
                    openapp_widgets_testkit::dump(
                        &mut h,
                        &format!("f9a-fragments-c{columns}-z{zoom}-rtl{rtl}"),
                    )
                    .expect("actual native table before fragment assertion");
                    if pieces.len() != 4 {
                        failures.push(format!("columns={columns},zoom={zoom},rtl={rtl}: expected4original-row table fragments, actual{}",pieces.len()));
                    } else {
                        assert_eq!(
                            pieces.iter().map(|s| s.page).collect::<Vec<_>>(),
                            if columns == 1 {
                                vec![Some(0), Some(1), Some(2), Some(3)]
                            } else {
                                vec![Some(0), Some(0), Some(1), Some(1)]
                            }
                        );
                        for piece in pieces {
                            assert_eq!(piece.rect.size.height, (ROW + 2.0 * table_rule()) * zoom);
                        }
                    }
                    assert_eq!(model.borrow_untracked().version(), version);
                    assert_eq!(
                        (0..4)
                            .map(|r| model
                                .borrow_untracked()
                                .block(0)
                                .as_table()
                                .unwrap()
                                .row_id(r)
                                .unwrap())
                            .collect::<Vec<_>>(),
                        rows
                    );
                    assert_eq!(
                        model
                            .borrow_untracked()
                            .blocks()
                            .filter(|b| b.as_table().is_some())
                            .count(),
                        1,
                        "fragments cannot copy model tables"
                    );
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    });
}
fn exercise_continuation(columns: u32) {
    for zoom in [1.0, 2.0] {
        for rtl in [false, true] {
            let (mut h, model, handle, table) = fixture(columns, zoom, true, 150.0 * zoom);
            set_direction(&mut h, rtl);
            let (point, top, _) = reveal_continuation(&mut h, &handle, columns, zoom, rtl);
            let wash = Point::new(point.x, top + (ROW - 3.0) * zoom);
            let old_pixel = pixel(&mut h, wash);
            let stable = model
                .borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .row_id(1)
                .unwrap();
            let before_ax = cell(&h, 1, 0).0;
            let version = model.borrow_untracked().version();
            h.click_at(point);
            h.tick_until_idle();
            openapp_widgets_testkit::dump(
                &mut h,
                &format!("f9a-continuation-press-c{columns}-z{zoom}-rtl{rtl}"),
            )
            .expect("actual continuation press frame");
            assert_eq!(
                handle.active_cell(),
                Some((handle.block_id_for_test(0), CellAddr::new(1, 0))),
                "press on the later page/column must enter original row1, not body or row0"
            );
            assert_eq!(model.borrow_untracked().version(), version);
            assert_ne!(
                pixel(&mut h, wash),
                old_pixel,
                "the actual addressed continuation cell paints its active wash"
            );
            let parked = handle.caret();
            key(&mut h, Key::End);
            h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: "Z".into() }.build(),
            );
            h.tick_until_idle();
            assert_eq!(
                model
                    .borrow_untracked()
                    .block(0)
                    .as_table()
                    .unwrap()
                    .cell_or_default(1, 0)
                    .flat_text(),
                "r1c0Z"
            );
            assert_eq!(handle.caret(), parked);
            assert!(handle.undo());
            h.tick_until_idle();
            assert_eq!(
                model
                    .borrow_untracked()
                    .block(0)
                    .as_table()
                    .unwrap()
                    .cell_or_default(1, 0)
                    .flat_text(),
                "r1c0"
            );
            assert_eq!(
                handle.active_cell(),
                Some((handle.block_id_for_test(0), CellAddr::new(1, 0)))
            );
            assert_eq!(cell(&h, 1, 0).0, before_ax);
            assert!(handle.insert_table_row(handle.block_id_for_test(0), 0));
            h.tick_until_idle();
            assert_eq!(
                model
                    .borrow_untracked()
                    .block(0)
                    .as_table()
                    .unwrap()
                    .row_id(2),
                Some(stable)
            );
            assert_eq!(
                handle.active_cell(),
                Some((handle.block_id_for_test(0), CellAddr::new(2, 0)))
            );
            assert_eq!(cell(&h, 2, 0).0, before_ax);
            assert!(handle.undo());
            h.tick_until_idle();
            assert_eq!(
                handle.active_cell(),
                Some((handle.block_id_for_test(0), CellAddr::new(1, 0)))
            );
            assert_eq!(model.borrow_untracked().block(0).id(), table);
            assert_eq!(handle.caret(), parked);
        }
    }
}
#[test]
fn continuation_page_cell_press_edits_and_undoes_the_original_stable_cell() {
    on_main(|| exercise_continuation(1));
}
#[test]
fn continuation_column_cell_press_edits_and_undoes_the_original_stable_cell() {
    on_main(|| exercise_continuation(2));
}
#[test]
fn continuation_cell_ax_bounds_match_its_actual_page_and_zoom() {
    on_main(|| {
        let mut failures = Vec::new();
        for columns in [1, 2] {
            for zoom in [1.0, 2.0] {
                for rtl in [false, true] {
                    let (mut h, _, handle, _) = fixture(columns, zoom, true, 150.0 * zoom);
                    set_direction(&mut h, rtl);
                    let (point, top, (left, right)) =
                        reveal_continuation(&mut h, &handle, columns, zoom, rtl);
                    let (_, bounds) = cell(&h, 1, 0);
                    openapp_widgets_testkit::dump(
                        &mut h,
                        &format!("f9a-continuation-ax-c{columns}-z{zoom}-rtl{rtl}"),
                    )
                    .expect("actual published continuation frame");
                    if (bounds.y0 - top as f64).abs() > 1.0 {
                        failures.push(format!("columns={columns},zoom={zoom},rtl={rtl}: original row1 AX top{} must agree with page1 physical top{top}",bounds.y0));
                    }
                    if bounds.x0 < f64::from(left) - 1.0
                        || bounds.x1 > f64::from(right) + 1.0
                        || f64::from(point.x) < bounds.x0
                        || f64::from(point.x) > bounds.x1
                    {
                        failures.push(format!("columns={columns},zoom={zoom},rtl={rtl}: cell bounds do not occupy their actual target column"));
                    }
                    assert!((bounds.height() - f64::from(ROW * zoom)).abs() <= 1.0);
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    });
}
#[test]
fn continuous_table_remains_one_band_with_native_original_row_coordinates() {
    on_main(|| {
        let (mut h, _, handle, table) = fixture(1, 1.0, false, 360.0);
        let pieces = handle.block_rects(table);
        assert_eq!(pieces.len(), 1);
        assert_eq!(pieces[0].page, None);
        let p = Point::new(
            pieces[0].rect.origin.x + table_rule() + 30.0,
            pieces[0].rect.origin.y + table_rule() + ROW + table_rule() + ROW / 2.0,
        );
        h.click_at(p);
        h.tick_until_idle();
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(0), CellAddr::new(1, 0)))
        );
        openapp_widgets_testkit::dump(&mut h, "f9a-continuous-control")
            .expect("unchanged native continuous table");
    });
}

#[test]
fn continuation_row_insert_affordance_addresses_the_original_boundary() {
    on_main(|| {
        for columns in [1, 2] {
            for zoom in [1.0, 2.0] {
                for rtl in [false, true] {
                    let (mut h, model, handle, _) = fixture(columns, zoom, true, 150.0 * zoom);
                    set_direction(&mut h, rtl);
                    let (_, top, (left, right)) =
                        reveal_continuation(&mut h, &handle, columns, zoom, rtl);
                    let point =
                        Point::new(if rtl { right + 8.0 } else { left - 8.0 }, top + ROW * zoom);
                    let original: Vec<_> = (0..4)
                        .map(|r| {
                            model
                                .borrow_untracked()
                                .block(0)
                                .as_table()
                                .unwrap()
                                .row_id(r)
                                .unwrap()
                        })
                        .collect();
                    h.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove::new(point).build(),
                    );
                    h.tick_until_idle();
                    openapp_widgets_testkit::dump(
                        &mut h,
                        &format!("f9a-row-plus-c{columns}-z{zoom}-rtl{rtl}"),
                    )
                    .unwrap();
                    h.click_at(point);
                    h.tick_until_idle();
                    assert_eq!(
                        model.borrow_untracked().block(0).as_table().unwrap().rows(),
                        5,
                        "the actual continuation-row plus must insert"
                    );
                    assert_eq!(
                        model
                            .borrow_untracked()
                            .block(0)
                            .as_table()
                            .unwrap()
                            .row_id(1),
                        Some(original[1])
                    );
                    assert_eq!(
                        model
                            .borrow_untracked()
                            .block(0)
                            .as_table()
                            .unwrap()
                            .row_id(3),
                        Some(original[2]),
                        "the boundary was AFTER original row1"
                    );
                    assert!(handle.undo());
                    h.tick_until_idle();
                    assert_eq!(
                        (0..4)
                            .map(|r| model
                                .borrow_untracked()
                                .block(0)
                                .as_table()
                                .unwrap()
                                .row_id(r)
                                .unwrap())
                            .collect::<Vec<_>>(),
                        original
                    );
                }
            }
        }
    });
}
fn resize_moves(h: &mut HeadlessHarness<WidgetApp>, point: Point, zoom: f32) {
    h.dispatch_event(&openapp_platform::input_recipe::MouseDown::new(point).build());
    h.tick_until_idle();
    for dy in [5.0, 10.0] {
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseMove::new(Point::new(
                point.x,
                point.y + dy * zoom,
            ))
            .build(),
        );
        h.tick_until_idle();
    }
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseUp::new(Point::new(point.x, point.y + 10.0 * zoom))
            .build(),
    );
    h.tick_until_idle();
}
#[test]
fn continuation_row_resize_changes_one_original_row_and_undoes_once() {
    on_main(|| {
        for columns in [1, 2] {
            for zoom in [1.0, 2.0] {
                for rtl in [false, true] {
                    let (mut h, model, handle, _) = fixture(columns, zoom, true, 150.0 * zoom);
                    set_direction(&mut h, rtl);
                    let (point, top, _) = reveal_continuation(&mut h, &handle, columns, zoom, rtl);
                    let point = Point::new(point.x, top + ROW * zoom);
                    let parked = handle.caret();
                    let physical_page = usize::from(columns == 1);
                    let before_card = page_window(&h, physical_page).origin.y;
                    resize_moves(&mut h, point, zoom);
                    openapp_widgets_testkit::dump(
                        &mut h,
                        &format!("f9a-row-resize-c{columns}-z{zoom}-rtl{rtl}"),
                    )
                    .unwrap();
                    assert_eq!(
                        model
                            .borrow_untracked()
                            .block(0)
                            .as_table()
                            .unwrap()
                            .row_min_height(1),
                        50.0,
                        "native continuation drag uses unzoomed distance and original row1"
                    );
                    assert_eq!(page_window(&h,physical_page).origin.y,before_card,"without wheel input, a resize cannot reveal the unrelated parked body caret");
                    for row in [0, 2, 3] {
                        assert_eq!(
                            model
                                .borrow_untracked()
                                .block(0)
                                .as_table()
                                .unwrap()
                                .row_min_height(row),
                            40.0
                        );
                    }
                    assert_eq!(handle.caret(), parked);
                    assert!(handle.undo());
                    h.tick_until_idle();
                    assert_eq!(
                        model
                            .borrow_untracked()
                            .block(0)
                            .as_table()
                            .unwrap()
                            .row_min_height(1),
                        40.0
                    );
                    assert!(!handle.undo());
                }
            }
        }
    });
}
#[test]
fn a_row_moving_to_another_page_during_resize_retains_its_grab_frame() {
    on_main(|| {
        for zoom in [1.0, 2.0] {
            for rtl in [false, true] {
                openapp_text::install_default_text_model_registry_factory();
                let mut model = RichDocModel::new();
                model.push_paragraph("lead", RichStyle::plain());
                let table = model.push_table(4, 2);
                for row in 0..4 {
                    assert!(model.resize_row(1, row, 40.0));
                    assert!(model.set_table_row_can_split(1, row, false));
                }
                assert!(model.set_page_setup(setup(1)));
                let model = SharedRichDocModel::new(model);
                let area = rich_doc_area_shared(model.clone())
                    .font_size(16.0)
                    .block_gap(8.0)
                    .paged(true)
                    .page_zoom(zoom);
                let handle = area.handle();
                let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                    width: 700.0,
                    height: 640.0 * zoom,
                })
                .install(WidgetApp::new_once(move || WidgetApp::root(area)));
                set_direction(&mut h, rtl);
                assert_eq!(
                    handle.block_rects(table)[0].page,
                    Some(0),
                    "real first row initially shares the leading paragraph's remaining column"
                );
                let (_, bounds) = cell(&h, 0, 0);
                let point = Point::new((bounds.x0 + 15.0) as f32, bounds.y1 as f32);
                h.dispatch_event(&openapp_platform::input_recipe::MouseDown::new(point).build());
                h.tick_until_idle();
                h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove::new(Point::new(
                        point.x,
                        point.y + 5.0 * zoom,
                    ))
                    .build(),
                );
                h.tick_until_idle();
                assert_eq!(
                    handle.block_rects(table)[0].page,
                    Some(1),
                    "growth really moved the table's first row to the next page"
                );
                h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove::new(Point::new(
                        point.x,
                        point.y + 10.0 * zoom,
                    ))
                    .build(),
                );
                h.tick_until_idle();
                h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp::new(Point::new(
                        point.x,
                        point.y + 10.0 * zoom,
                    ))
                    .build(),
                );
                h.tick_until_idle();
                openapp_widgets_testkit::dump(
                    &mut h,
                    &format!("f9a-resize-reflow-z{zoom}-rtl{rtl}"),
                )
                .unwrap();
                assert_eq!(
                    model
                        .borrow_untracked()
                        .block(1)
                        .as_table()
                        .unwrap()
                        .row_min_height(0),
                    50.0,
                    "later move cannot jump with the table's relocated origin"
                );
                assert!(handle.undo());
                h.tick_until_idle();
                assert_eq!(
                    model
                        .borrow_untracked()
                        .block(1)
                        .as_table()
                        .unwrap()
                        .row_min_height(0),
                    40.0
                );
                assert!(!handle.undo());
            }
        }
    });
}

#[test]
fn typing_after_a_live_cell_row_resize_still_reveals_the_cell_caret() {
    on_main(|| {
        let (mut h, model, handle, _) = fixture(1, 1.0, false, 90.0);
        let controller = {
            let rt = h.app().runtime(WindowId::MAIN).unwrap();
            let root = rt.root().unwrap();
            let arena = rt.arena();
            (arena.get(root).unwrap() as &dyn Any)
                .downcast_ref::<RichDocArea>()
                .unwrap()
                .controller()
                .clone()
        };
        let (_, bounds) = cell(&h, 0, 0);
        let press = Point::new((bounds.x0 + 20.0) as f32, (bounds.y0 + 15.0) as f32);
        h.click_at(press);
        h.tick_until_idle();
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(0), CellAddr::new(0, 0)))
        );
        let parked = handle.caret();
        resize_moves(&mut h, Point::new(press.x, bounds.y1 as f32), 1.0);
        assert_eq!(
            model
                .borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .row_min_height(0),
            50.0
        );
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(0), CellAddr::new(0, 0)))
        );
        let before = controller.offset_signal().peek().y;
        key(&mut h, Key::End);
        let text = "\nnext line".repeat(18);
        h.dispatch_event(&openapp_platform::input_recipe::TextInput { text: text.clone() }.build());
        h.tick_until_idle();
        assert!(model
            .borrow_untracked()
            .block(0)
            .as_table()
            .unwrap()
            .cell_or_default(0, 0)
            .flat_text()
            .ends_with(&text));
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(0), CellAddr::new(0, 0)))
        );
        assert_eq!(handle.caret(), parked);
        let offset = controller.offset_signal().peek().y;
        assert!(
            offset > before,
            "typing after a resize must reveal the active cell story"
        );
        let caret = handle
            .caret_rect_signal()
            .peek()
            .expect("prepared active cell caret");
        assert!(
            caret.origin.y - offset >= -1.0 && caret.origin.y + caret.size.height - offset <= 91.0,
            "the actual cell caret must be visible after follow: {caret:?}, offset={offset}"
        );
        openapp_widgets_testkit::dump(&mut h, "f9a-continuous-resize-then-type-follow").unwrap();
    });
}
