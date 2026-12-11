//! Charts — line, bar, scatter, pie / donut and sparkline over the data shapes
//! an app already holds.
//!
//! The module is private; the public names are re-exported flat at the crate
//! root and the umbrella (the internal [`model`] is reachable under
//! `test-support` as `openapp_widgets::chart_model` for test doors).
//! [`model`] is the shared interface; each file below provides the hooks its
//! header names:
//!
//! | file | what it holds |
//! |---|---|
//! | `data.rs`, `scale.rs`, `ticks.rs`, `cartesian.rs`, `sparkline.rs`, `states.rs`, `widget.rs` | the cartesian core and the `Widget` impl |
//! | `pie.rs`, `scatter.rs`, `palette.rs` (+ openapp-style `ChartPalette`) | radial, scatter, palette |
//! | `interact.rs`, `legend.rs`, `tween.rs` | interaction |
//! | `ax.rs`, `embed.rs` | accessibility and the document embed |
//!
//! Private per-area state lives in `cartesian::CartesianState` and
//! `interact::InteractState`.

pub mod model;

mod ax;
mod cartesian;
mod data;
mod embed;
mod interact;
mod legend;
mod palette;
mod pie;
mod scale;
mod scatter;
mod sparkline;
mod states;
mod ticks;
mod trend;
mod tween;
mod widget;

// Public names, re-exported flat at the crate root and the umbrella.
pub use cartesian::{bar_chart, line_chart};
pub(crate) use data::pass_through as front_pass_through;
pub use data::{ChartDatum, IntoRows, TypedChart};
pub use pie::pie_chart;
pub use scatter::scatter_chart;
pub use sparkline::sparkline;
pub use ticks::{AxisFormat, ChartAxis, CustomAxisFormat, SerialEpoch};

// The model types an app names (data, keys, states) and the document renderer;
// the rest of `model` (ChartModel, Mark, Scale, ...) is internal.
pub(crate) use model::ChartSource;

pub use embed::ChartRenderer;
pub use model::{
    ChartPoint, ChartState, ChartValue, DataPoint, HiddenSeries, LegendPlacement, PointKey,
    SeriesKey, SeriesKind, Trendline, TrendlineSpec, XValue,
};

// The one embed seeding door (RichDocArea + PDF export).
pub(crate) use embed::seed_builtin;

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::ReadSignal;
use openapp_widget::{HairlineStyle, InkSurfaceStyle};

use model::{ChartKind, ChartModel, ChartOptions};

/// A chart. Built by the kind constructors (`line_chart`, `bar_chart`,
/// `scatter_chart`, `pie_chart`, `sparkline`); configured by the builders of
/// each chart file's `impl Chart` block.
pub struct Chart {
    /// What the chart reads on every rebuild.
    pub(crate) source: ChartSource,
    /// The kind and its switches.
    pub(crate) kind: ChartKind,
    /// Title, labels, legend, pie options, texture.
    pub(crate) options: ChartOptions,
    /// Two-way selection (`.selection(..)`).
    pub(crate) selection: Option<openapp_signals::SignalBinding<Option<PointKey>>>,
    /// Series turned off by the legend or the app (`.hidden(..)`).
    pub(crate) hidden: Option<openapp_signals::SignalBinding<HiddenSeries>>,
    /// The app's loading / error state (`.state(..)`); data-driven Empty otherwise.
    pub(crate) state: Option<ReadSignal<ChartState>>,
    /// The style parts (`axis_style`, `grid_style`, `label_style`, `legend_style`, `tooltip_style`).
    pub(crate) parts: ChartParts,
    /// Sizing declared through `Sizable`.
    pub(crate) sizing: openapp_widget::LayoutStyle,
    /// The last built model, rebuilt when the data, size or theme changes.
    pub(crate) model: RefCell<Option<Rc<ChartModel>>>,
    /// The cartesian charts' private state.
    pub(crate) cartesian: cartesian::CartesianState,
    /// The interaction's private state.
    pub(crate) interact: interact::InteractState,
    pub(crate) pie: pie::Presentation,
    pub(crate) point_formatter: Option<Box<PointFormatter>>,
    /// The accessibility declaration (`Accessible`): a declared name or role
    /// replaces the chart node's own, `accessibility_hidden()` removes it.
    pub(crate) ax: openapp_widget::AxDecl,
}

type PointFormatter = dyn Fn(ChartPoint<'_>, &openapp_geo::Locale) -> Option<String>;

/// The chart's style parts (the three-axes rule: kind-typed parts only).
#[derive(Default)]
pub(crate) struct ChartParts {
    /// Axis lines and tick marks.
    pub(crate) axis: Option<HairlineStyle>,
    /// Grid lines.
    pub(crate) grid: Option<HairlineStyle>,
    /// Tick and data labels (typography part).
    pub(crate) label: Option<InkSurfaceStyle>,
    /// The legend.
    pub(crate) legend: Option<InkSurfaceStyle>,
    /// The hover tooltip.
    pub(crate) tooltip: Option<InkSurfaceStyle>,
}

impl Chart {
    /// Set the text used in a mark's hover tooltip and accessible name.
    /// The callback sees the original value and, for pie and percentage
    /// stacks, its share. Return `None` for the localized default readout.
    pub fn point_formatter(
        mut self,
        formatter: impl Fn(ChartPoint<'_>, &openapp_geo::Locale) -> Option<String> + 'static,
    ) -> Self {
        self.point_formatter = Some(Box::new(formatter));
        self
    }

    /// The one constructor every kind constructor goes through.
    pub(crate) fn with_kind(kind: ChartKind, source: ChartSource) -> Self {
        Self {
            source,
            kind,
            options: ChartOptions::default(),
            selection: None,
            hidden: None,
            state: None,
            parts: ChartParts::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            model: RefCell::new(None),
            cartesian: cartesian::CartesianState::default(),
            interact: interact::InteractState::default(),
            pie: pie::Presentation::default(),
            point_formatter: None,
            ax: openapp_widget::AxDecl::default(),
        }
    }
}

pub(crate) use ticks::nice_step;
