//! Two chart contracts:
//!
//! - an app write to `.selection(..)` moves the keyboard cursor in the frame
//!   it lands: the chart's accessible value names the selected mark with no
//!   key event in between;
//! - `i64` and `u64` rows are datums, as `f64` / `f32` / `i32` / `u32` are:
//!   `line_chart(vec![1i64, 2, 3])` is a chart of three points.
//!
//! The datum arm builds its chart through a probe that compiles whether or not
//! the row type is a datum (method resolution takes the datum arm when the
//! type has it), so a missing implementation fails here, not on the build.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::Cell;

use openapp_signals::Signal;
use openapp_widget::Widget;
use openapp_widgets::{line_chart, Chart, ChartDatum, PointKey, TypedChart};

use super::chart_a_common::mount;
use crate::common::on_main;

/// The selected mark's item name and the chart node's value, read off the
/// mounted chart's published node and items.
fn value_and_selected_item(chart: &Chart) -> (Option<String>, Option<String>) {
    let node = chart
        .accessibility()
        .expect("a ready chart publishes its node");
    let selected = chart
        .accessibility_items()
        .expect("a ready chart publishes its marks")
        .items
        .into_iter()
        .find(|item| item.node.state.selected)
        .and_then(|item| item.node.name);
    (node.value, selected)
}

/// An app write to the selection is the keyboard cursor's position in the
/// next frame: the chart speaks the selected mark as its value.
#[test]
fn an_app_selection_write_moves_the_cursor_without_a_key() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let selection: Signal<Option<PointKey>> = Signal::new(None);
        let bound = selection.clone();
        let mut rig = mount(
            move || line_chart(vec![3.0, 5.0, 4.0, 6.0]).selection(bound),
            false,
            false,
        );
        let target = rig
            .model()
            .marks
            .marks
            .get(2)
            .expect("four marks")
            .key
            .clone();
        selection.set(Some(target));
        rig.tick(1);
        let (value, selected) = rig.with_chart(value_and_selected_item);
        assert!(
            selected.is_some(),
            "the written mark is published selected (setup)"
        );
        assert_eq!(
            value, selected,
            "after an app write to `.selection(..)` and one frame, the chart's \
             accessible value names the selected mark (the keyboard cursor moved \
             onto it); it still speaks the old cursor"
        );
    });
}

/// A probe that hands its front over as a chart when the rows are datums.
struct DatumProbe<T: 'static>(Cell<Option<TypedChart<T>>>);

trait AsDatums {
    fn chart(&self) -> Option<Chart>;
}
impl<T: ChartDatum> AsDatums for DatumProbe<T> {
    fn chart(&self) -> Option<Chart> {
        self.0.take().map(Chart::from)
    }
}

// The fallback arm is dead code once every probed type has the declaring
// arm; it is what keeps the witness compiling (and RED) when one does not.
#[allow(dead_code)]
trait NotDatums {
    fn chart(&self) -> Option<Chart>;
}
impl<T: 'static> NotDatums for &DatumProbe<T> {
    fn chart(&self) -> Option<Chart> {
        None
    }
}

/// The front as a chart when `$rows` are datums.
macro_rules! chart_of {
    ($rows:expr) => {{
        #[allow(unused_imports)]
        use {AsDatums as _, NotDatums as _};
        let probe = DatumProbe(Cell::new(Some(line_chart($rows))));
        (&probe).chart()
    }};
}

/// `Vec<i64>` and `Vec<u64>` are bare series, one point per row.
#[test]
fn wide_integer_rows_are_datums() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        for (ty, chart) in [
            ("i64", chart_of!(vec![1i64, 2, 3])),
            ("u64", chart_of!(vec![1u64, 2, 3])),
        ] {
            let chart = chart.unwrap_or_else(|| {
                panic!("`line_chart(Vec<{ty}>)` is no chart: `{ty}` is not a `ChartDatum`")
            });
            let rig = mount(move || chart, false, false);
            assert_eq!(
                rig.model().marks.marks.len(),
                3,
                "`line_chart(vec![1{ty}, 2, 3])` charts three points"
            );
        }
    });
}
