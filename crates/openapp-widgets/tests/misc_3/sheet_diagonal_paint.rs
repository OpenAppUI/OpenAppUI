//! Actual mounted sheet pixels: physical diagonal geometry and layout retention.
use crate::common::on_main;
use openapp_a11y::AxRole;
use openapp_geo::{LayoutDirection, Size};
use openapp_grid::engine::{AxisMetrics, Frozen, Selection2D};
use openapp_model::{CellAddr, CellContent, CellValue, Span, SparseGridModel};
use openapp_paint::Color;
use openapp_platform::{headless::HeadlessHarness, query::Query, WindowId};
use openapp_signals::Signal;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{
    SheetCellBorder, SheetCellBorderPattern, SheetCellDiagonals, SheetCellPresentation, SheetView,
};
use std::{rc::Rc, sync::Arc};
fn edge(rgb: (u8, u8, u8)) -> SheetCellBorder {
    SheetCellBorder::new(
        5.0,
        Some(Color::rgb(rgb.0, rgb.1, rgb.2).into()),
        SheetCellBorderPattern::Solid,
        None,
    )
}
fn source_bounds(h: &mut HeadlessHarness<WidgetApp>) -> openapp_geo::Rect {
    h.find(Query::role(AxRole::Cell, None))
        .into_ax()
        .into_iter()
        .find(|n| n.node.state.row_index == Some(0) && n.node.state.col_index == Some(0))
        .unwrap()
        .bounds
        .unwrap()
}
fn color(h: &mut HeadlessHarness<WidgetApp>, x: f32, y: f32, wanted: [u8; 3]) {
    let got = h.pixel_at_logical(x, y);
    assert!(
        got[..3].iter().zip(wanted).all(|(a, b)| a.abs_diff(b) <= 4),
        "{x},{y}: {got:?} != {wanted:?}"
    );
}
#[test]
fn mounted_diagonals_preserve_physical_slopes_in_rtl_merged_frozen_and_overflow_cells() {
    on_main(|| {
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            for merged in [false, true] {
                for frozen in [false, true] {
                    let model = Rc::new(SparseGridModel::<CellContent>::new());
                    model.set_cell(
                        CellAddr::new(0, 0),
                        CellContent::Value(CellValue::Text(
                            "native overflow text extends through the next cell".into(),
                        )),
                    );
                    if merged {
                        model
                            .replace_spans(&[Span::new(CellAddr::new(0, 0), 2, 2)])
                            .unwrap();
                    }
                    let mut selection = Selection2D::default();
                    selection.click(CellAddr::new(3, 3));
                    let enabled = Signal::new(true);
                    let source = enabled.clone();
                    let data = model.clone();
                    let app = WidgetApp::new(move || {
                        let enabled = source.clone();
                        WidgetApp::root(
                            SheetView::from_shared_model(data.clone())
                                .selection(Signal::new(selection.clone()))
                                .row_axis(AxisMetrics::new(12, 60.0))
                                .col_axis(AxisMetrics::new(12, 100.0))
                                .frozen(if frozen {
                                    Frozen::new(1, 1)
                                } else {
                                    Frozen::new(0, 0)
                                })
                                .cell_presentation(move |cell| {
                                    let mut look = SheetCellPresentation::default();
                                    look.text_overflow = Some(true);
                                    if enabled.get() {
                                        look.diagonals =
                                            Some(Arc::new(if cell.addr() == CellAddr::new(0, 0) {
                                                SheetCellDiagonals {
                                                    up: Some(edge((17, 170, 68))),
                                                    down: Some(edge((204, 17, 34))),
                                                }
                                            } else {
                                                SheetCellDiagonals {
                                                    up: None,
                                                    down: Some(edge((17, 68, 204))),
                                                }
                                            }));
                                    }
                                    look
                                })
                                .width(500.0)
                                .height(340.0),
                        )
                    });
                    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                        width: 540.0,
                        height: 380.0,
                    })
                    .unpainted()
                    .install(app);
                    h.app_mut().set_layout_direction(WindowId::MAIN, direction);
                    h.tick_until_idle();
                    let b = source_bounds(&mut h);
                    // Interior samples avoid text at the top and native grid seams.
                    color(
                        &mut h,
                        b.origin.x + b.size.width * 0.25,
                        b.origin.y + b.size.height * 0.25,
                        [204, 17, 34],
                    );
                    color(
                        &mut h,
                        b.origin.x + b.size.width * 0.25,
                        b.origin.y + b.size.height * 0.75,
                        [17, 170, 68],
                    );
                    let out = openapp_env::dump_dir("openapp-ledger-diagonals");
                    std::fs::create_dir_all(&out).unwrap();
                    h.snapshot().write_png(
                        &out.join(format!("{direction:?}-merged-{merged}-frozen-{frozen}.png")),
                    );
                    enabled.set(false);
                    h.tick_until_idle();
                    assert_eq!(
                        source_bounds(&mut h),
                        b,
                        "diagonal paint must not change source geometry"
                    );
                    assert_ne!(
                        h.pixel_at_logical(
                            b.origin.x + b.size.width * 0.25,
                            b.origin.y + b.size.height * 0.75
                        )[..3],
                        [17, 170, 68]
                    );
                    assert_eq!(model.spans().len(), usize::from(merged));
                }
            }
        }
    });
}
