//! Real pixels and measurements for merged physical perimeter projection.
use crate::common::on_main;
use openapp_a11y::AxRole;
use openapp_geo::{Insets, Size};
use openapp_grid::engine::{AxisMetrics, Selection2D};
use openapp_model::CellAddr as Cell;
use openapp_model::{CellAddr, CellContent, Span, SparseGridModel};
use openapp_paint::Color;
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{
    ScrollController, SheetCellBorder, SheetCellBorderPattern as Pattern, SheetCellBorders,
    SheetCellPresentation, SheetEditSession, SheetView,
};
use std::{
    cell::{Cell as Count, RefCell},
    rc::Rc,
    sync::Arc,
};
fn edge(width: f32, rgb: (u8, u8, u8), pattern: Pattern) -> SheetCellBorder {
    SheetCellBorder::new(
        width,
        Some(Color::rgb(rgb.0, rgb.1, rgb.2).into()),
        pattern,
        None,
    )
}
fn projection(addr: CellAddr) -> SheetCellBorders {
    let red = edge(3.0, (204, 17, 34), Pattern::Solid);
    let green = edge(8.0, (17, 170, 68), Pattern::Solid);
    let blue = edge(6.0, (17, 68, 204), Pattern::Double);
    match (addr.row, addr.col) {
        (0, 0) => {
            let mut sync_fixture = SheetCellBorders::default();
            sync_fixture.top = Some(red.clone());
            sync_fixture.left = Some(red);
            sync_fixture.right = Some(edge(12.0, (170, 17, 204), Pattern::Solid));
            sync_fixture
        }
        (0, 1) => {
            let mut sync_fixture = SheetCellBorders::default();
            sync_fixture.top = Some(green.clone());
            sync_fixture.bottom = Some(blue);
            sync_fixture
        }
        (0, 2) => {
            let mut sync_fixture = SheetCellBorders::default();
            sync_fixture.right = Some(edge(4.0, (17, 170, 68), Pattern::Solid));
            sync_fixture
        }
        (1, 2) => {
            let mut sync_fixture = SheetCellBorders::default();
            sync_fixture.left = Some(edge(12.0, (170, 17, 204), Pattern::Solid));
            sync_fixture.right = Some(edge(6.0, (204, 170, 17), Pattern::Solid));
            sync_fixture
        }
        (2, 1) => {
            let mut sync_fixture = SheetCellBorders::default();
            sync_fixture.bottom = Some(blue);
            sync_fixture
        }
        (2, 2) => {
            let mut sync_fixture = SheetCellBorders::default();
            sync_fixture.right = Some(edge(4.0, (17, 170, 68), Pattern::Dashed));
            sync_fixture
        }
        (1, 3) => {
            let mut sync_fixture = SheetCellBorders::default();
            sync_fixture.left = Some(edge(10.0, (204, 17, 34), Pattern::Solid));
            sync_fixture
        }
        (2, 3) => {
            let mut sync_fixture = SheetCellBorders::default();
            sync_fixture.left = Some(edge(4.0, (204, 17, 34), Pattern::Solid));
            sync_fixture
        }
        _ => Default::default(),
    }
}
fn dump(h: &mut HeadlessHarness<WidgetApp>, name: &str) {
    let out = openapp_env::dump_dir("openapp-merged-borders");
    std::fs::create_dir_all(&out).unwrap();
    h.snapshot().write_png(&out.join(format!("{name}.png")));
}
fn color(h: &mut HeadlessHarness<WidgetApp>, x: f32, y: f32, expected: [u8; 3]) {
    let p = h.pixel_at_logical(x, y);
    assert!(
        p[..3]
            .iter()
            .zip(expected)
            .all(|(&a, b)| a.abs_diff(b) <= 3),
        "{x},{y}: {p:?} != {expected:?}"
    );
}
#[test]
fn merged_perimeter_uses_physical_segments_neighbor_priority_and_retains_internal_edges_on_unmerge()
{
    on_main(|| {
        let model = Rc::new(SparseGridModel::<CellContent>::new());
        model
            .replace_spans(&[Span::new(CellAddr::new(0, 0), 3, 3)])
            .unwrap();
        let grid = model.clone();
        let enabled = Signal::new(true);
        let state = enabled.clone();
        let mut chosen = Selection2D::default();
        chosen.click(Cell { row: 0, col: 4 });
        let selected = Signal::new(chosen);
        let scroll = ScrollController::new();
        let controller = scroll.clone();
        let session: Rc<RefCell<Option<SheetEditSession>>> = Rc::new(RefCell::new(None));
        let bind = session.clone();
        let app = WidgetApp::new(move || {
            let enabled = state.clone();
            let sheet = SheetView::from_shared_model(grid.clone())
                .row_axis(AxisMetrics::new(20, 40.0))
                .col_axis(AxisMetrics::new(20, 80.0))
                .selection(selected.clone())
                .scroll(controller.clone())
                .cell_presentation(move |cell| {
                    let borders = projection(cell.addr());
                    let has = borders.top.is_some()
                        || borders.bottom.is_some()
                        || borders.left.is_some()
                        || borders.right.is_some();
                    {
                        let mut sync_fixture = SheetCellPresentation::default();
                        sync_fixture.borders = (enabled.get() && has).then(|| Arc::new(borders));
                        sync_fixture.border_padding = (enabled.get()
                            && cell.addr() == CellAddr::new(0, 0))
                        .then_some(Insets {
                            top: 9.0,
                            right: 11.0,
                            bottom: 7.0,
                            left: 4.0,
                        });
                        sync_fixture.font_size = Some(12.0);
                        sync_fixture.wrap = true;
                        sync_fixture
                    }
                });
            *bind.borrow_mut() = Some(sheet.edit_session());
            WidgetApp::root(sheet.width(500.0).height(260.0))
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 540.0,
            height: 300.0,
        })
        .unpainted()
        .install(app);
        {
            for _ in 0..4 {
                h.tick();
            }
        };
        let cell = h
            .find(openapp_platform::query::Query::role(AxRole::Cell, None))
            .into_ax()
            .into_iter()
            .find(|c| c.node.state.row_index == Some(0) && c.node.state.col_index == Some(0))
            .unwrap();
        let b = cell.bounds.unwrap();
        let (x, y) = (b.origin.x, b.origin.y);
        color(&mut h, x + 110.0, y + 3.0, [17, 170, 68]);
        color(&mut h, x + 238.0, y + 20.0, [17, 170, 68]);
        color(&mut h, x + 235.0, y + 60.0, [204, 17, 34]);
        color(&mut h, x + 238.0, y + 100.0, [204, 17, 34]);
        color(&mut h, x + 110.0, y + 119.0, [17, 68, 204]);
        let gap = h.pixel_at_logical(x + 110.0, y + 116.0);
        assert_ne!(gap[..3], [17, 68, 204]);
        let inside = h.pixel_at_logical(x + 150.0, y + 60.0);
        assert_eq!(inside, h.pixel_at_logical(x + 140.0, y + 60.0));
        assert_eq!(
            h.pixel_at_logical(x + 110.0, y + 40.0),
            h.pixel_at_logical(x + 110.0, y + 42.0)
        );
        dump(&mut h, "merged-perimeter-segments");
        let measure = session.borrow().clone().unwrap();
        let text = "The merged paragraph keeps stable perimeter padding while scrolling.";
        let before = measure.measure_cell_text(CellAddr::new(0, 0), text);
        scroll.scroll_to(openapp_geo::space::Point::new(80.0, 40.0));
        {
            for _ in 0..4 {
                h.tick();
            }
        };
        assert_eq!(before, measure.measure_cell_text(CellAddr::new(2, 2), text));
        dump(&mut h, "merged-perimeter-scrolled");
        scroll.scroll_to_top();
        {
            for _ in 0..3 {
                h.tick();
            }
        };
        model.replace_spans(&[]).unwrap();
        {
            for _ in 0..4 {
                h.tick();
            }
        };
        color(&mut h, x + 150.0, y + 60.0, [170, 17, 204]);
        dump(&mut h, "unmerged-retained-edges");
    });
}
#[test]
fn hidden_anchor_and_hidden_tracks_project_only_the_remaining_visible_perimeter() {
    on_main(|| {
        let model = Rc::new(SparseGridModel::<CellContent>::new());
        model
            .replace_spans(&[Span::new(CellAddr::new(0, 0), 3, 3)])
            .unwrap();
        let mut rows = AxisMetrics::new(20, 40.0);
        rows.set_hidden_ranges(std::iter::once(0..1));
        let mut cols = AxisMetrics::new(20, 80.0);
        cols.set_hidden_ranges(std::iter::once(0..1));
        let mut chosen = Selection2D::default();
        chosen.click(Cell { row: 4, col: 4 });
        let selection = Signal::new(chosen);
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                SheetView::from_shared_model(model.clone())
                    .row_axis(rows.clone())
                    .col_axis(cols.clone())
                    .selection(selection.clone())
                    .cell_presentation(move |cell| {
                        let mut sync_fixture = SheetCellPresentation::default();
                        sync_fixture.borders = Some(Arc::new(projection(cell.addr())));
                        sync_fixture
                    })
                    .width(500.0)
                    .height(260.0),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 540.0,
            height: 300.0,
        })
        .unpainted()
        .install(app);
        {
            for _ in 0..4 {
                h.tick();
            }
        };
        let b = h
            .find(openapp_platform::query::Query::role(AxRole::Cell, None))
            .into_ax()
            .into_iter()
            .find(|c| c.node.state.row_index == Some(0) && c.node.state.col_index == Some(0))
            .unwrap()
            .bounds
            .unwrap();
        assert_eq!(
            b.size,
            Size {
                width: 160.0,
                height: 80.0
            }
        );
        color(&mut h, b.origin.x + 1.0, b.origin.y + 20.0, [204, 17, 34]);
        color(&mut h, b.origin.x + 155.0, b.origin.y + 20.0, [204, 17, 34]);
        color(&mut h, b.origin.x + 30.0, b.origin.y + 79.0, [17, 68, 204]);
        dump(&mut h, "merged-perimeter-hidden-anchor");
    });
}
#[test]
fn million_track_merge_queries_only_visible_perimeter_segments() {
    on_main(|| {
        let model = Rc::new(SparseGridModel::<CellContent>::new());
        model
            .replace_spans(&[Span::new(CellAddr::new(0, 0), 1_000_000, 1_000_000)])
            .unwrap();
        let queries = Rc::new(Count::new(0usize));
        let count = queries.clone();
        let app = WidgetApp::new(move || {
            let count = count.clone();
            WidgetApp::root(
                SheetView::from_shared_model(model.clone())
                    .row_axis(AxisMetrics::new(1_000_000, 40.0))
                    .col_axis(AxisMetrics::new(1_000_000, 80.0))
                    .cell_presentation(move |_| {
                        count.set(count.get() + 1);
                        {
                            let mut sync_fixture = SheetCellPresentation::default();
                            sync_fixture.borders = Some(Arc::new({
                                let mut sync_fixture = SheetCellBorders::default();
                                sync_fixture.top = Some(edge(3.0, (204, 17, 34), Pattern::Solid));
                                sync_fixture
                            }));
                            sync_fixture
                        }
                    })
                    .width(500.0)
                    .height(260.0),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 540.0,
            height: 300.0,
        })
        .unpainted()
        .install(app);
        {
            for _ in 0..4 {
                h.tick();
            }
        };
        let first = queries.get();
        assert!(first < 2000, "{first} projection queries for a viewport");
        {
            for _ in 0..2 {
                h.tick();
            }
        };
        assert!(queries.get() - first < 1000);
    });
}

#[test]
fn keyboard_navigation_reveals_a_complete_merge_and_leads_an_oversized_merge() {
    on_main(|| {
        let model = Rc::new(SparseGridModel::<CellContent>::new());
        model
            .replace_spans(&[Span::new(CellAddr::new(0, 5), 3, 3)])
            .unwrap();
        let grid = model.clone();
        let selection = Signal::new(Selection2D::default());
        let selected = selection.clone();
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                SheetView::from_shared_model(grid.clone())
                    .row_axis(AxisMetrics::new(20, 40.0))
                    .col_axis(AxisMetrics::new(20, 80.0))
                    .selection(selected.clone())
                    .width(500.0)
                    .height(260.0),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 540.0,
            height: 300.0,
        })
        .unpainted()
        .install(app);
        {
            for _ in 0..4 {
                h.tick();
            }
        };
        let first = h
            .find(openapp_platform::query::Query::role(AxRole::Cell, None))
            .into_ax()
            .into_iter()
            .find(|c| c.node.state.row_index == Some(0) && c.node.state.col_index == Some(0))
            .unwrap()
            .bounds
            .unwrap();
        let before = h
            .find(openapp_platform::query::Query::role(AxRole::Cell, None))
            .into_ax()
            .into_iter()
            .find(|c| c.node.state.row_index == Some(0) && c.node.state.col_index == Some(4))
            .unwrap();
        h.click_hit(&before);
        {
            for _ in 0..2 {
                h.tick();
            }
        };
        h.press_key(openapp_platform::Key::ArrowRight);
        {
            for _ in 0..4 {
                h.tick();
            }
        };
        let merged = h
            .find(openapp_platform::query::Query::role(AxRole::Cell, None))
            .into_ax()
            .into_iter()
            .find(|c| c.node.state.row_index == Some(0) && c.node.state.col_index == Some(5))
            .unwrap()
            .bounds
            .unwrap();
        assert!((merged.size.width - 240.0).abs() < 0.1, "{merged:?}");
        assert_eq!(selection.peek().active(), Cell { row: 0, col: 5 });
        model
            .replace_spans(&[Span::new(CellAddr::new(0, 5), 3, 10)])
            .unwrap();
        h.press_key(openapp_platform::Key::ArrowLeft);
        {
            for _ in 0..2 {
                h.tick();
            }
        };
        h.press_key(openapp_platform::Key::ArrowRight);
        {
            for _ in 0..4 {
                h.tick();
            }
        };
        let big = h
            .find(openapp_platform::query::Query::role(AxRole::Cell, None))
            .into_ax()
            .into_iter()
            .find(|c| c.node.state.row_index == Some(0) && c.node.state.col_index == Some(5))
            .unwrap()
            .bounds
            .unwrap();
        assert!((big.origin.x - first.origin.x).abs() < 0.1, "{big:?}");
        assert!(big.size.width > 400.0 && big.size.width < 500.0);
        dump(&mut h, "merged-navigation-reveal");
    });
}

#[test]
fn oversized_merged_navigation_leads_both_axes_with_frozen_headers_in_both_directions() {
    on_main(|| {
        for direction in [
            openapp_geo::LayoutDirection::Ltr,
            openapp_geo::LayoutDirection::Rtl,
        ] {
            let model = Rc::new(SparseGridModel::<CellContent>::new());
            model
                .replace_spans(&[Span::new(CellAddr::new(5, 5), 12, 10)])
                .unwrap();
            let scroll = ScrollController::new();
            let shared = scroll.clone();
            let mut initial = Selection2D::default();
            initial.click(Cell { row: 4, col: 4 });
            let selection = Signal::new(initial);
            let selected = selection.clone();
            let app = WidgetApp::new(move || {
                WidgetApp::root(
                    SheetView::from_shared_model(model.clone())
                        .row_axis(AxisMetrics::new(30, 40.0))
                        .col_axis(AxisMetrics::new(30, 80.0))
                        .frozen(openapp_grid::engine::Frozen::new(1, 1))
                        .scroll(shared.clone())
                        .selection(selected.clone())
                        .auto_focus(true)
                        .width(500.0)
                        .height(260.0),
                )
            });
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 540.0,
                height: 300.0,
            })
            .unpainted()
            .install(app);
            h.app_mut()
                .set_layout_direction(openapp_platform::WindowId::MAIN, direction);
            for _ in 0..4 {
                h.tick();
            }
            h.press_key(openapp_platform::Key::ArrowDown);
            for _ in 0..2 {
                h.tick();
            }
            h.press_key(if direction.is_rtl() {
                openapp_platform::Key::ArrowLeft
            } else {
                openapp_platform::Key::ArrowRight
            });
            for _ in 0..4 {
                h.tick();
            }
            assert_eq!(selection.peek().active(), Cell { row: 5, col: 5 });
            let offset = scroll.offset_signal().peek();
            assert!((offset.x - 320.0).abs() < 0.1, "{direction:?}: {offset:?}");
            assert!((offset.y - 160.0).abs() < 0.1, "{direction:?}: {offset:?}");
            let merged = h
                .find(openapp_platform::query::Query::role(AxRole::Cell, None))
                .into_ax()
                .into_iter()
                .find(|c| c.node.state.row_index == Some(5) && c.node.state.col_index == Some(5))
                .unwrap();
            assert!(merged.bounds.unwrap().size.width > 300.0);
            dump(
                &mut h,
                if direction.is_rtl() {
                    "merged-navigation-frozen-rtl"
                } else {
                    "merged-navigation-frozen-ltr"
                },
            );
        }
    });
}
