//! Border geometry and mounted text measurements use physical edges.
use crate::common::on_main;
use openapp_geo::{
    space::{Committed, Point, Rect},
    Size,
};
use openapp_model::{CellAddr, CellContent, SparseGridModel};
use openapp_signals::Signal;
use openapp_widget::{InkSurfaceStyle, Sizable, WidgetApp};
use openapp_widgets::{
    SheetCellBorder, SheetCellBorderPattern as Pattern, SheetCellBorderSide as Side,
    SheetCellBorders, SheetCellPresentation, SheetEditSession, SheetView,
};
use std::{cell::RefCell, rc::Rc, sync::Arc};
fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect<Committed> {
    Rect {
        origin: Point::new(x, y),
        size: Size {
            width: w,
            height: h,
        },
    }
}
#[test]
fn clipped_patterns_keep_phase_and_double_strokes_keep_their_proportions() {
    let cell = rect(100.0, 100.0, 20.0, 30.0);
    let mut edge = SheetCellBorder::new(1.0, None, Pattern::Dashed, None);
    let fragments = edge.fragments(cell, rect(111.0, 100.0, 8.0, 30.0), Side::Top);
    assert_eq!(fragments.len(), 2);
    assert_eq!(fragments[0].origin.x, 112.0);
    assert_eq!(fragments[0].size.width, 4.0);
    assert_eq!(fragments[1].origin.x, 118.0);
    assert_eq!(fragments[1].size.width, 1.0);
    edge.width = 3.0;
    edge.pattern = Pattern::Double;
    edge.double_parts = Some([1.0, 3.0, 2.0]);
    let fragments = edge.fragments(cell, cell, Side::Top);
    assert_eq!(fragments.len(), 2);
    assert_eq!(fragments[0].size.height, 1.0);
    assert_eq!(fragments[1].size.height, 0.5);
    assert_eq!(fragments[1].origin.y, 102.5);
    for side in [Side::Top, Side::Right, Side::Bottom, Side::Left] {
        for p in edge.fragments(cell, cell, side) {
            assert!(
                p.origin.x >= 100.0
                    && p.origin.y >= 100.0
                    && p.origin.x + p.size.width <= 120.0
                    && p.origin.y + p.size.height <= 130.0
            );
        }
    }
}
#[test]
fn malformed_edge_geometry_does_not_emit_nonfinite_or_unbounded_fragments() {
    let cell = rect(-10_000_000.0, 0.0, 20_000_000.0, 30.0);
    let clip = rect(0.0, 0.0, 1200.0, 30.0);
    let mut edge = SheetCellBorder::new(0.01, None, Pattern::Dotted, None);
    let f = edge.fragments(cell, clip, Side::Top);
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].size.width, 1200.0);
    for width in [f32::NAN, f32::INFINITY, -1.0, 0.0] {
        edge.width = width;
        assert!(edge.fragments(cell, clip, Side::Top).is_empty());
    }
    edge.width = 3.0;
    edge.pattern = Pattern::Double;
    edge.double_parts = Some([1.0, f32::NAN, 2.0]);
    let f = edge.fragments(cell, clip, Side::Top);
    assert_eq!(f.len(), 2);
    assert!(f
        .iter()
        .all(|r| r.origin.x.is_finite() && r.size.height == 1.0));
}
#[test]
fn mounted_border_changes_increase_the_real_measured_text_padding() {
    on_main(|| {
        let model = Rc::new(SparseGridModel::<CellContent>::new());
        let enabled = Signal::new(false);
        let state = enabled.clone();
        let session: Rc<RefCell<Option<SheetEditSession>>> = Rc::new(RefCell::new(None));
        let bind = session.clone();
        let app = WidgetApp::new(move || {
            let enabled = state.clone();
            let sheet = SheetView::from_shared_model(model.clone())
                .cell_style(InkSurfaceStyle::new().font_size(12.0))
                .cell_presentation(move |_| {
                    let mut sync_fixture = SheetCellPresentation::default();
                    sync_fixture.borders = enabled.get().then(|| {
                        let edge = SheetCellBorder::new(8.0, None, Pattern::Solid, None);
                        Arc::new({
                            let mut sync_fixture = SheetCellBorders::default();
                            sync_fixture.top = Some(edge.clone());
                            sync_fixture.right = Some(edge.clone());
                            sync_fixture.bottom = Some(edge.clone());
                            sync_fixture.left = Some(edge);
                            sync_fixture
                        })
                    });
                    sync_fixture
                });
            *bind.borrow_mut() = Some(sheet.edit_session());
            WidgetApp::root(sheet.width(450.0).height(250.0))
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 500.0,
            height: 300.0,
        })
        .unpainted()
        .install(app);
        {
            for _ in 0..4 {
                h.tick();
            }
        };
        let session = session.borrow().clone().unwrap();
        let addr = CellAddr::new(0, 0);
        let plain = session.measure_cell_text(addr, "Bordered text");
        enabled.set(true);
        {
            for _ in 0..3 {
                h.tick();
            }
        };
        let framed = session.measure_cell_text(addr, "Bordered text");
        assert!(framed.height > plain.height + 6.0);
        assert!(framed.width > plain.width + 6.0);
    });
}
