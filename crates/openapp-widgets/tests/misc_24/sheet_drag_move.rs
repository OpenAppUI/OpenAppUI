//! Pointer-driven selection-border movement delegates one prepared host action.
use crate::sheet_policy;
use openapp_a11y::AxRole;
use openapp_geo::{Point, Size};
use openapp_grid::engine::{AxisMetrics, Selection2D};
use openapp_model::CellAddr as Cell;
use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
use openapp_platform::{headless::HeadlessHarness, query::Query, Key};
use openapp_signals::Signal;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::SheetView;
use openapp_widgets_testkit::on_main;
use std::{cell::RefCell, rc::Rc};
fn cell(h: &mut HeadlessHarness<WidgetApp>, r: usize, c: usize) -> openapp_geo::Rect {
    h.find(Query::role(AxRole::Cell, None))
        .into_ax()
        .into_iter()
        .find(|n| n.node.state.row_index == Some(r) && n.node.state.col_index == Some(c))
        .unwrap()
        .bounds
        .unwrap()
}
#[test]
fn border_drag_preserves_grab_offset_commits_once_and_escape_or_stale_source_cancels() {
    on_main(|| {
        let data = Rc::new(SparseGridModel::new());
        data.set_cell(
            CellAddr::new(1, 1),
            CellContent::Value(CellValue::Text("kept".into())),
        );
        let model = data.clone();
        let calls = Rc::new(RefCell::new(Vec::new()));
        let called = calls.clone();
        let mut s = Selection2D::default();
        s.click(Cell { row: 1, col: 1 });
        s.extend_to(Cell { row: 2, col: 2 });
        let selected = Signal::new(s);
        let selection = selected.clone();
        let app = WidgetApp::new(move || {
            let called = called.clone();
            WidgetApp::root(
                SheetView::from_shared_model(model.clone())
                    .row_axis(AxisMetrics::new(100, 30.))
                    .col_axis(AxisMetrics::new(100, 80.))
                    .selection(selection.clone())
                    .interaction_policy(std::rc::Rc::new(sheet_policy::Policy::movement(
                        move |source| {
                            let called = called.clone();
                            Some(Box::new(move |anchor| {
                                called.borrow_mut().push((source, anchor))
                            }))
                        },
                    )))
                    .drag_move(true)
                    .width(500.)
                    .height(300.),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 500.,
            height: 300.,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        let b = cell(&mut h, 1, 2);
        let start = Point::new(b.origin.x + b.size.width - 2., b.origin.y + 12.);
        let end = Point::new(start.x + 80., start.y + 60.);
        let original = selected.peek();
        h.drag(start, end, 5);
        h.tick_until_idle();
        assert_eq!(calls.borrow().len(), 1);
        assert_eq!(calls.borrow()[0].1, CellAddr::new(3, 2));
        assert_eq!(selected.peek(), original);
        assert_eq!(data.occupied_cell_count(), 1);
        h.mouse_down(start);
        h.mouse_move(end);
        h.tick_until_idle();
        h.press_key(Key::Escape);
        h.mouse_up(end);
        h.tick_until_idle();
        assert_eq!(calls.borrow().len(), 1);
        h.mouse_down(start);
        h.mouse_move(end);
        h.tick_until_idle();
        data.set_cell(CellAddr::new(8, 8), CellContent::Empty);
        h.tick_until_idle();
        h.mouse_up(end);
        h.tick_until_idle();
        assert_eq!(calls.borrow().len(), 1);
        h.drag(start, Point::new(start.x + 2., start.y + 1.), 2);
        h.tick_until_idle();
        assert_eq!(calls.borrow().len(), 1, "jitter cannot commit");
    });
}

#[test]
fn move_border_geometry_follows_rtl_frozen_scrolled_hidden_axes_without_fake_seam_edges() {
    on_main(|| {
        for rtl in [false, true] {
            let model = Rc::new(SparseGridModel::<CellContent>::new());
            let scroll = openapp_widgets::ScrollController::new();
            let scrolling = scroll.clone();
            let calls = Rc::new(RefCell::new(Vec::new()));
            let called = calls.clone();
            let mut selection = Selection2D::default();
            selection.click(Cell { row: 2, col: 2 });
            selection.extend_to(Cell { row: 3, col: 3 });
            let selected = Signal::new(selection);
            let bound = selected.clone();
            let app = WidgetApp::new(move || {
                let mut rows = AxisMetrics::new(1_048_576, 30.);
                rows.set_hidden_ranges(std::iter::once(1..2));
                let mut cols = AxisMetrics::new(16_384, 80.);
                cols.set_hidden_ranges(std::iter::once(1..2));
                let called = called.clone();
                WidgetApp::root(
                    SheetView::from_shared_model(model.clone())
                        .row_axis(rows)
                        .col_axis(cols)
                        .frozen(openapp_grid::engine::Frozen::new(1, 1))
                        .scroll(scrolling.clone())
                        .selection(bound.clone())
                        .interaction_policy(std::rc::Rc::new(sheet_policy::Policy::movement(
                            move |source| {
                                let called = called.clone();
                                Some(Box::new(move |anchor| {
                                    called.borrow_mut().push((source, anchor))
                                }))
                            },
                        )))
                        .drag_move(true)
                        .width(600.)
                        .height(350.),
                )
            });
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 600.,
                height: 350.,
            })
            .unpainted()
            .install(app);
            h.tick_until_idle();
            if rtl {
                h.app_mut().set_layout_direction(
                    openapp_platform::WindowId::MAIN,
                    openapp_geo::LayoutDirection::Rtl,
                );
                h.tick_until_idle();
            }
            scroll
                .scroll_to(openapp_geo::space::Point::<openapp_geo::space::Content>::new(30., 10.));
            h.tick_until_idle();
            let b = cell(&mut h, 2, 3);
            let x = if rtl {
                b.origin.x + 2.
            } else {
                b.origin.x + b.size.width - 2.
            };
            let start = Point::new(x, b.origin.y + 12.);
            h.drag(
                start,
                Point::new(start.x + if rtl { -80. } else { 80. }, start.y + 30.),
                5,
            );
            h.tick_until_idle();
            assert_eq!(
                calls.borrow().len(),
                1,
                "border must remain hittable, rtl={rtl}"
            );
            assert_eq!(calls.borrow()[0].1, CellAddr::new(3, 3));
            // Scrolling clips the source's real leading edges; the pane seam is not a new perimeter.
            scroll.scroll_to(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(110., 40.),
            );
            h.tick_until_idle();
            let b = cell(&mut h, 3, 3);
            let start = Point::new(
                if rtl {
                    b.origin.x + b.size.width - 10.
                } else {
                    b.origin.x + 10.
                },
                b.origin.y + 10.,
            );
            h.drag(
                start,
                Point::new(start.x + if rtl { -40. } else { 40. }, start.y + 20.),
                4,
            );
            h.tick_until_idle();
            assert_eq!(calls.borrow().len(), 1, "interior/seam cannot begin a move");
        }
    });
}
#[test]
fn whole_column_drag_uses_physical_geometry_and_edge_scroll_updates_preview_without_writes() {
    on_main(|| {
        let calls = Rc::new(RefCell::new(Vec::new()));
        let called = calls.clone();
        let scroll = openapp_widgets::ScrollController::new();
        let scrolling = scroll.clone();
        let mut s = Selection2D::default();
        s.select_col(1);
        let selected = Signal::new(s);
        let selection = selected.clone();
        let app = WidgetApp::new(move || {
            let called = called.clone();
            WidgetApp::root(
                SheetView::new(SparseGridModel::<CellContent>::new())
                    .row_axis(AxisMetrics::new(1_048_576, 30.))
                    .col_axis(AxisMetrics::new(16_384, 80.))
                    .selection(selection.clone())
                    .scroll(scrolling.clone())
                    .interaction_policy(std::rc::Rc::new(sheet_policy::Policy::movement(
                        move |source| {
                            let called = called.clone();
                            Some(Box::new(move |anchor| {
                                called.borrow_mut().push((source, anchor))
                            }))
                        },
                    )))
                    .drag_move(true)
                    .width(400.)
                    .height(260.),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 400.,
            height: 260.,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        let b = cell(&mut h, 0, 1);
        let start = Point::new(b.origin.x + b.size.width - 2., b.origin.y + 12.);
        h.mouse_down(start);
        h.mouse_move(Point::new(430., start.y));
        h.tick_until_idle();
        let before = scroll.offset_signal().peek().x;
        h.advance(std::time::Duration::from_millis(100));
        h.tick_until_idle();
        assert!(
            scroll.offset_signal().peek().x > before,
            "stationary overshoot must scroll"
        );
        assert!(calls.borrow().is_empty());
        h.mouse_up(Point::new(430., start.y));
        h.tick_until_idle();
        assert_eq!(calls.borrow().len(), 1);
        assert_eq!(calls.borrow()[0].0.r1, None);
        assert_eq!(calls.borrow()[0].1.row, 0);
        assert!(calls.borrow()[0].1.col > 1);
    });
}

#[test]
fn merged_selection_drag_uses_complete_block_and_physical_grab_offset() {
    on_main(|| {
        let model = Rc::new(SparseGridModel::<CellContent>::new());
        model
            .merge(openapp_model::CellRect::new(0, 0, 1, 1))
            .unwrap();
        let calls = Rc::new(RefCell::new(Vec::new()));
        let called = calls.clone();
        let app = WidgetApp::new(move || {
            let called = called.clone();
            let mut selected = Selection2D::default();
            selected.click(Cell { row: 0, col: 0 });
            WidgetApp::root(
                SheetView::from_shared_model(model.clone())
                    .selection(Signal::new(selected))
                    .row_axis(AxisMetrics::new(100, 30.))
                    .col_axis(AxisMetrics::new(100, 80.))
                    .interaction_policy(std::rc::Rc::new(sheet_policy::Policy::movement(
                        move |source| {
                            let called = called.clone();
                            Some(Box::new(move |anchor| {
                                called.borrow_mut().push((source, anchor))
                            }))
                        },
                    )))
                    .drag_move(true)
                    .width(500.)
                    .height(300.),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 500.,
            height: 300.,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        let b = cell(&mut h, 0, 0);
        assert_eq!(b.size.width, 160.);
        let from = Point::new(b.origin.x + b.size.width - 2., b.origin.y + 12.);
        h.drag(from, Point::new(from.x + 160., from.y + 60.), 5);
        h.tick_until_idle();
        assert_eq!(calls.borrow().len(), 1);
        assert_eq!(
            calls.borrow()[0],
            (
                openapp_model::CellRect::new(0, 0, 1, 1),
                CellAddr::new(2, 2)
            )
        );
    });
}

#[test]
fn fill_grip_keeps_precedence_over_move_border() {
    on_main(|| {
        let model = Rc::new(SparseGridModel::new());
        model.set_cell(
            CellAddr::new(0, 0),
            CellContent::Value(CellValue::Text("fill".into())),
        );
        let data = model.clone();
        let called = Rc::new(std::cell::Cell::new(false));
        let calls = called.clone();
        let app = WidgetApp::new(move || {
            let mut selected = Selection2D::default();
            selected.click(Cell { row: 0, col: 0 });
            let calls = calls.clone();
            WidgetApp::root(
                SheetView::from_shared_model(data.clone())
                    .row_axis(AxisMetrics::new(20, 30.))
                    .col_axis(AxisMetrics::new(20, 80.))
                    .selection(Signal::new(selected))
                    .with_fill_handle(true)
                    .interaction_policy(std::rc::Rc::new(sheet_policy::Policy::movement(
                        move |_| {
                            calls.set(true);
                            Some(Box::new(|_| {}))
                        },
                    )))
                    .drag_move(true)
                    .width(400.)
                    .height(260.),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 400.,
            height: 260.,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        let b = cell(&mut h, 0, 0);
        let start = Point::new(b.origin.x + b.size.width, b.origin.y + b.size.height);
        h.drag(start, Point::new(start.x, start.y + 60.), 5);
        h.tick_until_idle();
        assert!(!called.get());
        assert_eq!(
            model.cell(CellAddr::new(2, 0)),
            Some(CellContent::Value(CellValue::Text("fill".into())))
        );
    });
}
