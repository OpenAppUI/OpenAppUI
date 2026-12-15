//! A pending cut is a paint-only range, independent of selection and pane seams.
use openapp_a11y::AxRole;
use openapp_geo::space::{Content, Point};
use openapp_geo::Size;
use openapp_grid::engine::{AxisMetrics, Selection2D};
use openapp_model::CellAddr as Cell;
use openapp_model::{CellAddr, CellContent, CellRect, CellValue, SparseGridModel};
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{ScrollController, SheetView};
use openapp_widgets_testkit::on_main;
use std::{cell::RefCell, rc::Rc};

fn pixels(h: &mut HeadlessHarness<WidgetApp>) -> Vec<[u8; 4]> {
    (0..260)
        .flat_map(|y| (0..480).map(move |x| (x, y)))
        .map(|(x, y)| h.pixel_at_logical(x as f32, y as f32))
        .collect()
}

#[test]
fn cut_outline_repaints_without_selection_style_or_model_changes_and_clears_exactly() {
    on_main(|| {
        let model = Rc::new(SparseGridModel::<CellContent>::new());
        model.set_cell(
            CellAddr::new(0, 0),
            CellContent::Value(CellValue::Text("kept".into())),
        );
        let cut = Signal::new(None::<CellRect>);
        let state = cut.clone();
        let mut initial = Selection2D::default();
        initial.click(Cell { row: 4, col: 4 });
        let selection = Signal::new(initial);
        let selected = selection.clone();
        let session = Rc::new(RefCell::new(None));
        let bind = session.clone();
        let data = model.clone();
        let app = WidgetApp::new(move || {
            let state = state.clone();
            let sheet = SheetView::from_shared_model(data.clone())
                .row_axis(AxisMetrics::new(100, 30.0))
                .col_axis(AxisMetrics::new(100, 80.0))
                .selection(selected.clone())
                .cut_range(state);
            *bind.borrow_mut() = Some(sheet.edit_session());
            WidgetApp::root(sheet.width(480.0).height(260.0))
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 480.0,
            height: 260.0,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        let session = session.borrow().clone().unwrap();
        let measured = session.measure_cell_text(CellAddr::new(0, 0), "kept");
        let before = pixels(&mut h);
        let selected_before = selection.peek();
        cut.set(Some(CellRect::new(0, 0, 2, 2)));
        h.tick_until_idle();
        let outlined = pixels(&mut h);
        assert_ne!(before, outlined, "reactive cut state must invalidate paint");
        assert_eq!(selection.peek(), selected_before);
        assert_eq!(
            session.measure_cell_text(CellAddr::new(0, 0), "kept"),
            measured
        );
        assert_eq!(
            model.cell(CellAddr::new(0, 0)),
            Some(CellContent::Value(CellValue::Text("kept".into())))
        );
        h.tick_until_idle();
        assert_eq!(pixels(&mut h), outlined, "static dashes must not animate");
        cut.set(None);
        h.tick_until_idle();
        assert_eq!(
            pixels(&mut h),
            before,
            "cancellation must restore every pixel"
        );
        for invalid in [
            CellRect::new(3, 0, 2, 2),
            CellRect::new(0, 0, 100, 2),
            CellRect {
                r0: 0,
                c0: 0,
                r1: None,
                c1: Some(2),
            },
        ] {
            cut.set(Some(invalid));
            h.tick_until_idle();
            assert_eq!(pixels(&mut h), before, "invalid ranges must not paint");
        }
    });
}

#[test]
fn cut_outline_clips_outer_edges_across_frozen_hidden_scrolled_and_scaled_tracks() {
    on_main(|| {
        for scale in [1.0, 1.5] {
            let cut = Signal::new(None::<CellRect>);
            let state = cut.clone();
            let scroll = ScrollController::new();
            let scrolling = scroll.clone();
            let app = WidgetApp::new(move || {
                let state = state.clone();
                let mut rows = AxisMetrics::new(1_048_576, 30.0 * scale);
                let mut cols = AxisMetrics::new(16_384, 80.0 * scale);
                rows.set_hidden_ranges(std::iter::once(1..2));
                cols.set_hidden_ranges(std::iter::once(1..2));
                WidgetApp::root(
                    SheetView::new(SparseGridModel::<CellContent>::new())
                        .row_axis(rows)
                        .col_axis(cols)
                        .frozen(openapp_grid::engine::Frozen::new(1, 1))
                        .scroll(scrolling.clone())
                        .cut_range(state)
                        .width(480.0)
                        .height(260.0),
                )
            });
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 480.0,
                height: 260.0,
            })
            .unpainted()
            .install(app);
            h.tick_until_idle();
            scroll.scroll_to(Point::<Content>::new(40.0 * scale, 15.0 * scale));
            h.tick_until_idle();
            let cell = h
                .find(openapp_platform::query::Query::role(AxRole::Cell, None))
                .into_ax()
                .into_iter()
                .find(|c| c.node.state.row_index == Some(0) && c.node.state.col_index == Some(0))
                .unwrap();
            let b = cell.bounds.unwrap();
            let (x0, y0) = (b.origin.x, b.origin.y);
            let before = pixels(&mut h);
            cut.set(Some(CellRect::new(0, 0, 3, 3)));
            h.tick_until_idle();
            let after = pixels(&mut h);
            let mut changed = 0;
            for (i, (a, b)) in before.iter().zip(&after).enumerate() {
                if a == b {
                    continue;
                }
                changed += 1;
                let (x, y) = ((i % 480) as f32, (i / 480) as f32);
                let outer = (x - x0).abs() <= 3.0
                    || (y - y0).abs() <= 3.0
                    || (x - (x0 + 200.0 * scale)).abs() <= 3.0
                    || (y - (y0 + 75.0 * scale)).abs() <= 3.0;
                assert!(
                    outer,
                    "invented interior/seam edge at {x},{y} scale {scale}"
                );
            }
            assert!(changed > 100);
            // Huge sparse source: only its visible top/left edges may paint;
            // there is no bottom/right border at the viewport or frozen seam.
            cut.set(Some(CellRect::new(0, 0, 1_048_575, 16_383)));
            h.tick_until_idle();
            for (i, (a, b)) in before.iter().zip(pixels(&mut h)).enumerate() {
                if *a == b {
                    continue;
                }
                let (x, y) = ((i % 480) as f32, (i / 480) as f32);
                assert!(
                    (x - x0).abs() <= 3.0 || (y - y0).abs() <= 3.0,
                    "huge range invented edge at {x},{y}"
                );
            }
        }
    });
}
