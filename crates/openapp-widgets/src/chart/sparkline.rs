//! `sparkline(..)`: an inline single-series line (or `.bars()`), no
//! axes, no legend; builds through `cartesian::build` with `ChartKind::Sparkline`.

use super::data::{self as chart_data, IntoRows, TypedChart};
use super::model::ChartKind;
use super::Chart;

/// An inline single-series line with no axes and no legend:
/// `sparkline(history)` over a `Vec<f64>` (x = index), static or a signal.
/// [`Chart::bars`] draws bars instead.
pub fn sparkline<T: Clone + 'static>(data: impl IntoRows<T>) -> TypedChart<T> {
    chart_data::front(ChartKind::Sparkline { bars: false }, data)
}

impl Chart {
    /// Bars instead of a line (a sparkline).
    ///
    /// # Panics
    /// On a chart that is not a sparkline.
    pub fn bars(mut self) -> Self {
        match &mut self.kind {
            ChartKind::Sparkline { bars } => *bars = true,
            other => panic!("Chart::bars applies to a sparkline, not {other:?}"),
        }
        self
    }
}
