//! Accessibility hit targets must stay inside their painted frozen-pane fragments.
use openapp_a11y::AxRole;
use openapp_geo::{
    space::{Content, Point},
    Size,
};
use openapp_grid::engine::{AxisMetrics, Frozen, Selection2D};
use openapp_model::CellAddr as Cell;
use openapp_model::{CellContent, SparseGridModel};
use openapp_platform::query::Query;
use openapp_signals::Signal;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{ScrollController, SheetView};
use openapp_widgets_testkit::on_main;
#[test]
fn partially_scrolled_plain_cell_ax_bounds_and_click_stay_in_the_correct_pane() {
    on_main(|| {
        let selected = Signal::new(Selection2D::default());
        let selection = selected.clone();
        let scroll = ScrollController::new();
        let scrolling = scroll.clone();
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                SheetView::new(SparseGridModel::<CellContent>::new())
                    .row_axis(AxisMetrics::new(100, 30.0))
                    .col_axis(AxisMetrics::new(100, 80.0))
                    .frozen(Frozen::new(1, 1))
                    .scroll(scrolling.clone())
                    .selection(selection.clone())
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
        scroll.scroll_to(Point::<Content>::new(70.0, 25.0));
        h.tick_until_idle();
        let cells = h.find(Query::role(AxRole::Cell, None)).into_ax();
        let cell = |r, c| {
            cells
                .iter()
                .find(|n| n.node.state.row_index == Some(r) && n.node.state.col_index == Some(c))
                .unwrap()
        };
        let a = cell(0, 0).bounds.unwrap();
        let target = cell(1, 1);
        let b = target.bounds.unwrap();
        h.click_hit(target);
        h.tick_until_idle();
        assert_eq!(selected.peek().active(), Cell { row: 1, col: 1 });
        assert!(
            b.origin.x >= a.origin.x + a.size.width,
            "scrolled AX cell overlaps frozen column: {a:?}, {b:?}"
        );
        assert!(
            b.origin.y >= a.origin.y + a.size.height,
            "scrolled AX cell overlaps frozen row: {a:?}, {b:?}"
        );
        assert!(b.size.width <= 10.01 && b.size.height <= 5.01);
    });
}
