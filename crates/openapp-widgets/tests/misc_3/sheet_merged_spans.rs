//! Merged blocks use one physical union for paint, input, editing and AX.
use crate::common::on_main;
use openapp_a11y::AxRole;
use openapp_geo::{Point, Size};
use openapp_grid::engine::{AxisMetrics, Selection2D};
use openapp_model::CellAddr as Cell;
use openapp_model::{CellAddr, CellContent, CellValue, Span, SparseGridModel};
use openapp_platform::Key;
use openapp_signals::Signal;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::SheetView;
use std::rc::Rc;

#[test]
fn merged_paint_hit_editor_navigation_and_unmerge_share_the_same_union() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let model = Rc::new(SparseGridModel::<CellContent>::new());
        model
            .replace_spans(&[Span::new(CellAddr::new(0, 0), 2, 3)])
            .unwrap();
        let selection = Signal::new(Selection2D::default());
        let chosen = selection.clone();
        let grid = model.clone();
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                SheetView::from_shared_model(grid.clone())
                    .row_axis(AxisMetrics::new(20, 40.0))
                    .col_axis(AxisMetrics::new(20, 80.0))
                    .selection(chosen.clone())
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
        let merged = h
            .find(openapp_platform::query::Query::role(AxRole::Cell, None))
            .into_ax()
            .into_iter()
            .find(|c| c.node.state.row_index == Some(0) && c.node.state.col_index == Some(0))
            .unwrap();
        let bounds = merged.bounds.unwrap();
        assert_eq!(merged.node.state.row_span, Some(2));
        assert_eq!(merged.node.state.col_span, Some(3));
        assert!((bounds.size.width - 240.0).abs() < 0.1);
        assert!((bounds.size.height - 80.0).abs() < 0.1);
        assert!(!h
            .find(openapp_platform::query::Query::role(AxRole::Cell, None))
            .into_ax()
            .iter()
            .any(|c| c.node.state.row_index == Some(1) && c.node.state.col_index == Some(2)));
        // A physical column/row boundary inside the union has no gridline.
        let middle = h.pixel_at_logical(bounds.origin.x + 80.0 - 0.5, bounds.origin.y + 60.0);
        let beside = h.pixel_at_logical(bounds.origin.x + 82.0, bounds.origin.y + 60.0);
        assert_eq!(middle, beside);
        h.click_at(Point::new(bounds.origin.x + 210.0, bounds.origin.y + 60.0));
        {
            for _ in 0..3 {
                h.tick();
            }
        };
        assert_eq!(selection.peek().active(), Cell { row: 0, col: 0 });
        assert_eq!(
            selection.peek().bounding(),
            Some(openapp_model::CellRect {
                r0: 0,
                c0: 0,
                r1: Some(1),
                c1: Some(2)
            })
        );
        h.chord(
            openapp_platform::Modifiers::default().with_shift(true),
            Key::ArrowRight,
        );
        {
            for _ in 0..3 {
                h.tick();
            }
        };
        assert_eq!(
            selection.peek().bounding(),
            Some(openapp_model::CellRect {
                r0: 0,
                c0: 0,
                r1: Some(1),
                c1: Some(3)
            })
        );
        h.click_at(Point::new(bounds.origin.x + 210.0, bounds.origin.y + 60.0));
        {
            for _ in 0..3 {
                h.tick();
            }
        };
        h.press_key(Key::ArrowRight);
        {
            for _ in 0..3 {
                h.tick();
            }
        };
        assert_eq!(selection.peek().active(), Cell { row: 0, col: 3 });
        h.press_key(Key::ArrowLeft);
        {
            for _ in 0..3 {
                h.tick();
            }
        };
        assert_eq!(selection.peek().active(), Cell { row: 0, col: 0 });
        h.press_key(Key::ArrowDown);
        {
            for _ in 0..3 {
                h.tick();
            }
        };
        assert_eq!(selection.peek().active(), Cell { row: 2, col: 0 });
        h.press_key(Key::ArrowUp);
        {
            for _ in 0..3 {
                h.tick();
            }
        };
        assert_eq!(selection.peek().active(), Cell { row: 0, col: 0 });
        h.press_key(Key::F2);
        {
            for _ in 0..3 {
                h.tick();
            }
        };
        let editor = h
            .find(openapp_platform::query::Query::role(
                AxRole::TextField,
                Some("Cell editor"),
            ))
            .unique_ax()
            .unwrap();
        assert!(editor.bounds.unwrap().size.width > 230.0);
        h.type_str("Merged title");
        h.press_key(Key::Enter);
        {
            for _ in 0..4 {
                h.tick();
            }
        };
        assert_eq!(
            model.cell(CellAddr::new(0, 0)),
            Some(CellContent::Value(CellValue::Text("Merged title".into())))
        );
        assert_eq!(selection.peek().active(), Cell { row: 2, col: 0 });
        model.replace_spans(&[]).unwrap();
        {
            for _ in 0..4 {
                h.tick();
            }
        };
        assert!(h
            .find(openapp_platform::query::Query::role(AxRole::Cell, None))
            .into_ax()
            .iter()
            .any(|c| c.node.state.row_index == Some(1) && c.node.state.col_index == Some(2)));
        let first = h
            .find(openapp_platform::query::Query::role(
                AxRole::Cell,
                Some("Merged title"),
            ))
            .into_ax()
            .into_iter()
            .next()
            .unwrap();
        assert!((first.bounds.unwrap().size.width - 80.0).abs() < 0.1);
        let out = openapp_env::dump_dir("openapp-merged-spans");
        std::fs::create_dir_all(&out).unwrap();
        h.snapshot().write_png(&out.join("unmerged.png"));
        model
            .replace_spans(&[Span::new(CellAddr::new(0, 0), 2, 3)])
            .unwrap();
        {
            for _ in 0..4 {
                h.tick();
            }
        };
        h.snapshot().write_png(&out.join("merged.png"));
    });
}

#[test]
fn scrolled_merged_anchor_stays_painted_and_clickable_beside_frozen_headers() {
    on_main(|| {
        let model = Rc::new(SparseGridModel::<CellContent>::new());
        model
            .replace_spans(&[Span::new(CellAddr::new(1, 1), 3, 4)])
            .unwrap();
        let selected = Signal::new(Selection2D::default());
        let selection = selected.clone();
        let grid = model.clone();
        let scroll = openapp_widgets::ScrollController::new();
        let controller = scroll.clone();
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                SheetView::from_shared_model(grid.clone())
                    .row_axis(AxisMetrics::new(1000, 40.0))
                    .col_axis(AxisMetrics::new(1000, 80.0))
                    .selection(selection.clone())
                    .scroll(controller.clone())
                    .frozen(openapp_grid::engine::Frozen::new(1, 1))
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
        scroll
            .scroll_to(openapp_geo::space::Point::<openapp_geo::space::Content>::new(160.0, 80.0));
        {
            for _ in 0..4 {
                h.tick();
            }
        };
        let merged = h
            .find(openapp_platform::query::Query::role(AxRole::Cell, None))
            .into_ax()
            .into_iter()
            .find(|c| c.node.state.row_index == Some(1) && c.node.state.col_index == Some(1))
            .unwrap();
        let bounds = merged.bounds.unwrap();
        assert_eq!(merged.node.state.row_span, Some(3));
        assert_eq!(merged.node.state.col_span, Some(4));
        assert!(
            bounds.origin.x >= 120.0 && bounds.origin.y >= 60.0,
            "{bounds:?}"
        );
        assert!((bounds.size.width - 160.0).abs() < 0.1);
        assert!((bounds.size.height - 40.0).abs() < 0.1);
        let interior = h.pixel_at_logical(bounds.origin.x + 80.0 - 0.5, bounds.origin.y + 20.0);
        let beside = h.pixel_at_logical(bounds.origin.x + 82.0, bounds.origin.y + 20.0);
        assert_eq!(interior, beside);
        h.click_hit(&merged);
        {
            for _ in 0..3 {
                h.tick();
            }
        };
        assert_eq!(selected.peek().active(), Cell { row: 1, col: 1 });
        let out = openapp_env::dump_dir("openapp-merged-spans");
        std::fs::create_dir_all(&out).unwrap();
        h.snapshot()
            .write_png(&out.join("merged-scrolled-frozen.png"));
    });
}

#[test]
fn controlled_covered_selection_and_formula_seam_resolve_anchor_typography_and_source() {
    on_main(|| {
        let model = Rc::new(SparseGridModel::<CellContent>::new());
        let anchor = CellAddr::new(0, 0);
        let covered = CellAddr::new(1, 2);
        model.set_cell(
            anchor,
            CellContent::Value(CellValue::Text("Anchor title".into())),
        );
        model.set_cell(
            covered,
            CellContent::Value(CellValue::Text("Covered source retained by model".into())),
        );
        model.replace_spans(&[Span::new(anchor, 2, 3)]).unwrap();
        let selection = Signal::new(Selection2D::default());
        let chosen = selection.clone();
        let grid = model.clone();
        let handles = Rc::new(std::cell::RefCell::new(None));
        let bind = handles.clone();
        let app = WidgetApp::new(move || {
            let sheet = SheetView::from_shared_model(grid.clone())
                .row_axis(AxisMetrics::new(20, 40.0))
                .col_axis(AxisMetrics::new(1_000_000, 85.0))
                .selection(chosen.clone())
                .cell_presentation(move |c| {
                    let mut sync_fixture = openapp_widgets::SheetCellPresentation::default();
                    sync_fixture.font_size = Some(if c.addr() == anchor { 24.0 } else { 12.0 });
                    sync_fixture.wrap = true;
                    sync_fixture
                });
            *bind.borrow_mut() = Some((sheet.edit_session(), sheet.formula_bar_buffer_signal()));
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
        selection.update(|s| s.click(Cell { row: 1, col: 2 }));
        {
            for _ in 0..4 {
                h.tick();
            }
        };
        assert_eq!(selection.peek().active(), Cell { row: 0, col: 0 });
        assert_eq!(
            selection.peek().bounding(),
            Some(openapp_model::CellRect {
                r0: 0,
                c0: 0,
                r1: Some(1),
                c1: Some(2)
            })
        );
        let (session, source) = handles.borrow().clone().unwrap();
        assert_eq!(source.get(), "Anchor title");
        let text = "The merged title wraps using its complete width and anchor typography.";
        assert_eq!(
            session.measure_cell_text(covered, text),
            session.measure_cell_text(anchor, text)
        );
        let text = "abcdefghijklmnopqrstuvwxyz ".repeat(12);
        assert_eq!(
            session.measure_cell_text(CellAddr::new(3, 0), &text),
            session.measure_cell_text(CellAddr::new(3, 999_999), &text)
        );
        assert_eq!(
            model.cell(covered),
            Some(CellContent::Value(CellValue::Text(
                "Covered source retained by model".into()
            )))
        );
    });
}
