//! Wrapped grid values use the same finite-width contract in paint and measurement.
use openapp_geo::Size;
use openapp_grid::engine::AxisMetrics;
use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
use openapp_signals::Signal;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{SheetCellPresentation, SheetEditSession, SheetView};
use openapp_widgets_testkit::on_main;
use std::{cell::RefCell, rc::Rc};

#[test]
fn long_tokens_wrap_measure_at_actual_column_width_and_keep_line_limit_guard() {
    on_main(|| {
        let model = Rc::new(SparseGridModel::<CellContent>::new());
        let token = "UNBROKEN_IDENTIFIER_".repeat(8);
        model.set_cell(
            CellAddr::new(0, 0),
            CellContent::Value(CellValue::Text(token.clone())),
        );
        let wrap = Signal::new(false);
        let wrapping = wrap.clone();
        let session: Rc<RefCell<Option<SheetEditSession>>> = Rc::new(RefCell::new(None));
        let bind = session.clone();
        let app = WidgetApp::new(move || {
            let wrapping = wrapping.clone();
            let mut columns = AxisMetrics::new(8, 120.);
            columns.set_extent(1, 240.);
            let sheet = SheetView::from_shared_model(model.clone())
                .col_axis(columns)
                .cell_presentation(move |_| {
                    let mut sync_fixture = SheetCellPresentation::default();
                    sync_fixture.font_size = Some(18.);
                    sync_fixture.wrap = wrapping.get();
                    sync_fixture
                });
            *bind.borrow_mut() = Some(sheet.edit_session());
            WidgetApp::root(sheet.width(450.).height(250.))
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 500.,
            height: 300.,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        let session = session.borrow().clone().unwrap();
        let address = CellAddr::new(0, 0);
        let natural = session.measure_unwrapped_cell_text(address, &token);
        wrap.set(true);
        h.tick_until_idle();
        let narrow = session.measure_cell_text(address, &token);
        let wide = session.measure_cell_text(CellAddr::new(0, 1), &token);
        assert!(
            narrow.height > natural.height * 4.,
            "long wrapped token incorrectly stays one line: {narrow:?} / {natural:?}"
        );
        assert!(
            wide.height < narrow.height * 0.75,
            "column width must change the actual line count: {wide:?} / {narrow:?}"
        );
        assert!(narrow.width <= 120. && wide.width <= 240.);
        assert!(
            session
                .measure_complete_cell_text(address, &"W".repeat(4000))
                .is_none(),
            "overflow beyond 128 lines must remain visible to row fitting"
        );
        wrap.set(false);
        h.tick_until_idle();
        assert_eq!(session.measure_cell_text(address, &token), natural);
    });
}
