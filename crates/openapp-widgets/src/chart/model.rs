//! The chart data model: the plain types every chart builder, paint pass and
//! hit test shares.
//!
//! Plain data: what a chart's source yields ([`DataPoint`]), the keys that give
//! a series and a point their identity ([`SeriesKey`], [`PointKey`]), the kind
//! and options a builder sets ([`ChartKind`], [`ChartOptions`]), and the
//! computed [`ChartModel`] with its [`MarkIndex`], the one mark-geometry index
//! that paint, hit-testing, hover, keyboard focus and accessibility all read.
//!
//! Behaviour lives in the files beside it; this file holds types and the few
//! trivial impls the types need (identity, conversions).

use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::sync::Arc;

use openapp_civil::{CalendarDate, DateTime};
use openapp_geo::space::{Local, Point, Rect};

/// An x value. Its variant decides the axis kind: numbers give a linear axis,
/// civil dates and date-times a time axis, strings a category axis.
#[derive(Clone, Debug)]
pub enum XValue {
    /// A number on a linear axis.
    Number(f64),
    /// A calendar date on a time axis.
    Date(CalendarDate),
    /// A civil date-time on a time axis.
    DateTime(DateTime),
    /// A category label (bar labels, pie slices, a categorical x axis).
    Category(Arc<str>),
    /// The "Other" slice / category `.fold_after(n)` folds into. A reserved
    /// key, not a translated label, so its identity (selection, AX focus)
    /// survives a locale switch; paint, tooltip and AX name it
    /// `tr!("chart-other")`.
    Other,
}

impl PartialEq for XValue {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Number(a), Self::Number(b)) => a.to_bits() == b.to_bits(),
            (Self::Date(a), Self::Date(b)) => a == b,
            (Self::DateTime(a), Self::DateTime(b)) => a == b,
            (Self::Category(a), Self::Category(b)) => a == b,
            (Self::Other, Self::Other) => true,
            _ => false,
        }
    }
}

impl Eq for XValue {}

impl Hash for XValue {
    fn hash<H: Hasher>(&self, state: &mut H) {
        std::mem::discriminant(self).hash(state);
        match self {
            Self::Number(v) => v.to_bits().hash(state),
            Self::Date(d) => d.hash(state),
            Self::DateTime(d) => d.hash(state),
            Self::Category(c) => c.hash(state),
            Self::Other => {}
        }
    }
}

/// A series' identity (`Arc`, not `Rc`: keys travel in `Signal`s —
/// `.selection(..)`, `.hidden(..)` — and a Signal payload must be `Send`).
/// the value the `series(..)` accessor returned, or the
/// label of a bar / slice. It fixes the series' palette slot and its AX
/// identity across data changes, so a series never changes colour because
/// another one was filtered out.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SeriesKey(pub Arc<str>);

impl SeriesKey {
    /// The key of a chart's only series (a chart with no `series(..)`).
    pub fn single() -> Self {
        Self(Arc::from(""))
    }
}

impl From<&str> for SeriesKey {
    fn from(s: &str) -> Self {
        Self(Arc::from(s))
    }
}

impl From<String> for SeriesKey {
    fn from(s: String) -> Self {
        Self(Arc::from(s))
    }
}

/// A point's (or a slice's / a bar's) identity: its series, its x value and
/// which occurrence of that x in its series it is. Stable across data changes,
/// so selection, hover and AX focus survive a reload that keeps the point.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PointKey {
    /// The series the point belongs to.
    pub series: SeriesKey,
    /// The point's x value (a slice's label for pie / donut).
    pub x: XValue,
    /// Which time its series has this x: `0` the first, `1` the second… A
    /// repeated category label is a position of its own and a repeated
    /// scatter x a point of its own ([`DataPoint::occurrence`]).
    pub occurrence: u32,
}

impl PointKey {
    /// The first (usually the only) point of `series` at `x`.
    pub fn new(series: impl Into<SeriesKey>, x: impl Into<XValue>) -> Self {
        Self {
            series: series.into(),
            x: x.into(),
            occurrence: 0,
        }
    }
    /// The `occurrence`-th point of the series at this x (`0` the first).
    #[must_use]
    pub fn with_occurrence(mut self, occurrence: u32) -> Self {
        self.occurrence = occurrence;
        self
    }
}

/// A chart value as the app holds it: a number (`f64`, `f32`, `i32`, `u32`,
/// `i64`, `u64`) or an `Option` of one. `None` — and a NaN or infinite number —
/// is a missing value: a line breaks there, a bar or a slice is left out, a
/// stacked area adds nothing, and its category or x keeps its place.
///
/// Sealed: the framework owns the accepted value types.
pub trait ChartValue: chart_value_sealed::Sealed + Copy + 'static {
    /// The value, `None` when it is missing.
    fn chart_value(self) -> Option<f64>;
}

mod chart_value_sealed {
    pub trait Sealed {}
}

macro_rules! chart_value {
    ($($t:ty),*) => {$(
        impl chart_value_sealed::Sealed for $t {}
        impl ChartValue for $t {
            #[allow(clippy::cast_lossless, clippy::cast_precision_loss, clippy::unnecessary_cast)]
            fn chart_value(self) -> Option<f64> {
                Some(self as f64).filter(|v| v.is_finite())
            }
        }
        impl chart_value_sealed::Sealed for Option<$t> {}
        impl ChartValue for Option<$t> {
            fn chart_value(self) -> Option<f64> {
                self.and_then(ChartValue::chart_value)
            }
        }
    )*};
}
chart_value!(f64, f32, i32, u32, i64, u64);

/// One datum after the source's accessors ran: its series, its x, its value
/// and (for bubbles) its size. An app that already holds points can hand them
/// over as rows and chain the accessors:
///
/// ```
/// use openapp_widgets::{line_chart, Chart, DataPoint};
/// fn chart(points: Vec<DataPoint>) -> Chart {
///     Chart::from(line_chart(points).x(|p: &DataPoint| p.x.clone()).y(|p: &DataPoint| p.y).series(|p: &DataPoint| p.series.clone()))
/// }
/// ```
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct DataPoint {
    /// The series it belongs to ([`SeriesKey::single`] for a one-series chart).
    pub series: SeriesKey,
    /// The series' display name when it differs from its key (two series may
    /// share a name: a spreadsheet's two "Sales" columns); `None` shows the key.
    pub series_label: Option<Arc<str>>,
    /// Its x value.
    pub x: XValue,
    /// Its y value (a slice's value for pie / donut); `None` when it is
    /// missing ([`ChartValue`]).
    pub y: Option<f64>,
    /// Bubble size for a scatter chart with `.size(..)`; `None` otherwise.
    pub size: Option<f64>,
    /// Its own label (`.point_label(..)`), written beside its mark instead of
    /// its value; `None` writes the value (with `.point_labels()`).
    pub label: Option<Arc<str>>,
    /// Which time its series has this x (`0` the first). The chart numbers the
    /// points it reads, in data order; a value set here is replaced.
    pub occurrence: u32,
}

impl DataPoint {
    /// The point `(x, y)` of `series`, with no bubble size; `y` may be missing
    /// ([`ChartValue`]).
    pub fn new(series: SeriesKey, x: XValue, y: impl ChartValue) -> Self {
        Self {
            series,
            series_label: None,
            x,
            y: y.chart_value(),
            size: None,
            label: None,
            occurrence: 0,
        }
    }
    /// This point's key.
    pub fn key(&self) -> PointKey {
        PointKey::new(self.series.clone(), self.x.clone()).with_occurrence(self.occurrence)
    }
    /// This point with its bubble size ([`Self::size`]).
    #[must_use]
    pub fn with_size(mut self, size: Option<f64>) -> Self {
        self.size = size;
        self
    }

    /// This point with its own label ([`Self::label`]).
    #[must_use]
    pub fn with_label(mut self, label: Option<Arc<str>>) -> Self {
        self.label = label;
        self
    }
}

/// What a chart's widget reads on every rebuild. Reading signals inside the
/// closure subscribes the chart to them (the one-state channel), so a data
/// change repaints the chart. Every supported data shape turns into one.
#[derive(Clone)]
pub(crate) struct ChartSource(Rc<dyn Fn() -> Vec<DataPoint>>);

impl ChartSource {
    // Crate-private: the typed chart front and the interaction layer build
    // one; an app hands the chart its data through `IntoRows`.
    pub(crate) fn new(points: impl Fn() -> Vec<DataPoint> + 'static) -> Self {
        Self(Rc::new(points))
    }
    /// Read the source once (a signal read inside subscribes the caller).
    pub(crate) fn read(&self) -> Vec<DataPoint> {
        (self.0)()
    }
}

impl std::fmt::Debug for ChartSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ChartSource(..)")
    }
}

/// The chart kinds and their per-kind switches.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum ChartKind {
    /// Lines; `area` fills to the baseline, `stacked` stacks the areas.
    Line {
        /// Fill each line down to the baseline.
        area: bool,
        /// Stack the series' areas.
        stacked: bool,
    },
    /// Bars, grouped when there is more than one series.
    Bar {
        /// Bars grow along x instead of y.
        horizontal: bool,
        /// Stack the series instead of grouping them.
        stacked: bool,
    },
    /// Dots; `bubbles` when a size accessor is set.
    Scatter {
        /// Dot area follows the size accessor.
        bubbles: bool,
    },
    /// Pie; `donut` is the hole radius as a fraction of the outer radius.
    Pie {
        /// Hole radius as a fraction of the outer radius; `None` is a full pie.
        donut: Option<f32>,
    },
    /// An inline single-series line (or bars), no axes and no legend.
    Sparkline {
        /// Bars instead of a line.
        bars: bool,
    },
}

/// Where the legend sits, set with `.legend(..)`. `Auto` lets the chart choose:
/// no legend for a single series, else a row of swatches above the plot; the
/// leading / trailing edges follow the layout direction (mirrored in RTL).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum LegendPlacement {
    /// The chart chooses; a single series gets no legend.
    #[default]
    Auto,
    /// Above the plot.
    Top,
    /// Below the plot.
    Bottom,
    /// At the leading edge (left in LTR, right in RTL).
    Leading,
    /// At the trailing edge.
    Trailing,
    /// No legend.
    Hidden,
}

/// Everything a builder sets besides the kind and the data.
#[derive(Clone, Debug, Default)]
pub struct ChartOptions {
    /// The chart's title (also its accessible name).
    pub title: Option<Rc<str>>,
    /// The x axis title.
    pub x_label: Option<Rc<str>>,
    /// The y axis title.
    pub y_label: Option<Rc<str>>,
    /// Legend placement.
    pub legend: LegendPlacement,
    /// Pie / donut: largest slice first instead of data order.
    pub sorted: bool,
    /// Pie / donut: fold everything after the first `n` slices into "Other".
    pub fold_after: Option<usize>,
    /// Pie / donut: where the first slice starts, in radians clockwise from
    /// 12 o'clock (`.rotation(degrees)`, normalised to one turn).
    pub rotation: f32,
    /// Donut: the text in the hole.
    pub center: Option<Rc<str>>,
    /// Texture fills on top of the series colours (CVD / print / forced colours).
    pub texture: bool,
    /// Stacked line / bar: each stack shows its series' shares (100%).
    pub stack_percent: bool,
    /// Scatter: a line joins each series' dots in data order.
    pub connected: bool,
    /// Each mark's value (or its row's own label) written beside it.
    pub point_labels: bool,
    /// The trendline every series gets (`.trendline(..)`).
    pub trendline: Option<TrendlineSpec>,
    /// A series' own trendline (`.trendline_for(..)`), over `trendline`.
    pub series_trendlines: Vec<(SeriesKey, TrendlineSpec)>,
    /// Combo: a series drawn as another kind than the chart's (`.series_as(..)`).
    pub series_kinds: Vec<(SeriesKey, SeriesKind)>,
    /// The series scaled on the secondary value axis (`.secondary_axis(..)`).
    pub secondary: Vec<SeriesKey>,
    /// The secondary value axis' title (`.y2_label(..)`).
    pub y2_label: Option<Rc<str>>,
}

/// A trendline: a least-squares fit of a series (or its moving average),
/// drawn over the series' x extent — a spreadsheet's trendline types.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum Trendline {
    /// `y = a + b·x`.
    Linear,
    /// `y = a·e^(b·x)`; every value must be above zero.
    Exponential,
    /// `y = a + b·ln x`; every x must be above zero.
    Logarithmic,
    /// `y = a·x^b`; every x and value must be above zero.
    Power,
    /// A polynomial of this order (2–6; clamped).
    Polynomial(u8),
    /// The mean of each run of this many points (2 or more; a smaller period
    /// is treated as 2), drawn from the
    /// run's last point.
    MovingAverage(usize),
}

/// A trendline with its options: `Trendline::Linear.forecast(2.0, 0.0)
/// .equation().r_squared()` — the forecast in the x axis' units (a number,
/// days, category positions), the equation and R² written beside the
/// trend's forward end. A [`Trendline`] alone is one with no options. A
/// moving average takes none of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrendlineSpec {
    pub(crate) kind: Trendline,
    pub(crate) forward: f64,
    pub(crate) backward: f64,
    pub(crate) equation: bool,
    pub(crate) r_squared: bool,
}

impl From<Trendline> for TrendlineSpec {
    fn from(kind: Trendline) -> Self {
        Self {
            kind,
            forward: 0.0,
            backward: 0.0,
            equation: false,
            r_squared: false,
        }
    }
}

impl TrendlineSpec {
    /// Extend the fit `forward` past the greatest x and `backward` before the
    /// least (in the x axis' units; a negative or non-finite one is none).
    #[must_use]
    pub fn forecast(mut self, forward: f64, backward: f64) -> Self {
        let span = |v: f64| if v.is_finite() { v.max(0.0) } else { 0.0 };
        (self.forward, self.backward) = (span(forward), span(backward));
        self
    }
    /// Write the fit's equation beside the trend.
    #[must_use]
    pub fn equation(mut self) -> Self {
        self.equation = true;
        self
    }
    /// Write the fit's R² beside the trend.
    #[must_use]
    pub fn r_squared(mut self) -> Self {
        self.r_squared = true;
        self
    }
}

impl Trendline {
    /// [`TrendlineSpec::forecast`] for this kind.
    #[must_use]
    pub fn forecast(self, forward: f64, backward: f64) -> TrendlineSpec {
        TrendlineSpec::from(self).forecast(forward, backward)
    }
    /// [`TrendlineSpec::equation`] for this kind.
    #[must_use]
    pub fn equation(self) -> TrendlineSpec {
        TrendlineSpec::from(self).equation()
    }
    /// [`TrendlineSpec::r_squared`] for this kind.
    #[must_use]
    pub fn r_squared(self) -> TrendlineSpec {
        TrendlineSpec::from(self).r_squared()
    }
}

/// How one series of a combo chart is drawn (`.series_as(..)` on a bar
/// chart): its own kind over the shared categories and value axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SeriesKind {
    /// Bars (the bar chart's own).
    Bar,
    /// A line through the categories' centres.
    Line,
    /// A line filled down to the baseline.
    Area,
}

/// A fitted trendline as drawn: its series, kind, palette slot and path
/// (widget-local, from the least x to the greatest).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Trend {
    /// The series it fits.
    pub series: SeriesKey,
    /// Its kind.
    pub kind: Trendline,
    /// Its series' palette slot.
    pub slot: usize,
    /// The drawn polyline.
    pub path: Vec<Point<Local>>,
    /// Its equation and R² labels as placed (widget-local box, text), when
    /// asked for.
    pub labels: Vec<(Rect<Local>, String)>,
}

/// The data state the chart paints: data, or one of the three non-data states.
/// `Empty` follows from the data; an app drives `Loading` and `Error(message)`
/// through `.state(ReadSignal<ChartState>)`, and each state paints and speaks
/// its catalog text instead of the plot.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub enum ChartState {
    /// The model has data to draw.
    #[default]
    Ready,
    /// The source yielded no points.
    Empty,
    /// The app says the data is loading.
    Loading,
    /// The app says the data failed to load; the message is shown.
    Error(Arc<str>),
}

/// A scale from data to widget-local pixels along one axis.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Scale {
    /// No axis (pie, donut, sparkline's hidden axes still use Linear).
    None,
    /// Numbers.
    Linear {
        /// The domain start.
        min: f64,
        /// The domain end.
        max: f64,
    },
    /// Numbers on a logarithmic axis: each power of `base` an equal distance
    /// apart. A value at or below zero has no place on it.
    Log {
        /// The domain start (above zero).
        min: f64,
        /// The domain end.
        max: f64,
        /// The logarithm's base (above one).
        base: f64,
    },
    /// Time, as seconds since the civil epoch of `openapp_civil`.
    Time {
        /// The domain start, seconds since the civil epoch.
        min: i64,
        /// The domain end, seconds since the civil epoch.
        max: i64,
    },
    /// Categories in display order.
    Category {
        /// The categories in display order. A label may repeat: each
        /// occurrence of a repeated label is a position of its own.
        labels: Vec<Rc<str>>,
        /// Each position's x and occurrence ([`PointKey::occurrence`]), aligned
        /// with `labels`.
        positions: Vec<(XValue, u32)>,
    },
}

/// One axis tick: where it sits along its axis (widget-local px) and its
/// already-localized label.
#[derive(Clone, Debug, PartialEq)]
pub struct Tick {
    /// Position along the axis in widget-local pixels.
    pub position: f32,
    /// The localized label.
    pub label: Rc<str>,
}

/// A series as the chart shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct SeriesInfo {
    /// Its identity.
    pub key: SeriesKey,
    /// Its display label (the key's text unless the app renames it).
    pub label: Rc<str>,
    /// Its palette slot: key insertion order, never rank.
    pub slot: usize,
    /// Hidden through the legend / `.hidden(..)`.
    pub hidden: bool,
}

/// A mark's geometry in widget-local coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum MarkShape {
    /// A bar.
    Rect(Rect<Local>),
    /// A scatter dot or bubble.
    Circle {
        /// The dot's centre.
        center: Point<Local>,
        /// The dot's radius.
        radius: f32,
    },
    /// A pie / donut slice. Angles in radians from 12 o'clock, clockwise.
    Wedge {
        /// The pie's centre.
        center: Point<Local>,
        /// Inner radius (0 for a pie, the hole for a donut).
        inner: f32,
        /// Outer radius.
        outer: f32,
        /// Start angle, radians clockwise from 12 o'clock.
        start: f32,
        /// Sweep, radians clockwise.
        sweep: f32,
    },
    /// A line or area vertex.
    Vertex(Point<Local>),
}

/// One drawn datum: what it is, what it shows, where it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    /// Its identity.
    pub key: PointKey,
    /// Its value (y, or the slice value).
    pub value: f64,
    /// Its share of the whole (0..=1): a pie / donut slice's of its ring, a
    /// 100% stack segment's of its stack; `None` elsewhere.
    pub share: Option<f64>,
    /// The datum's size for a bubble (`DataPoint::size`); `None` elsewhere.
    /// AX and the data table read it from here, never from the source.
    pub size: Option<f64>,
    /// Its geometry.
    pub shape: MarkShape,
    /// Its series' palette slot.
    pub slot: usize,
    /// A line vertex that follows a missing value of its series: the line
    /// breaks before it.
    pub after_gap: bool,
}

/// A point's data for hover and accessibility readouts, as
/// [`Chart::point_formatter`](crate::Chart::point_formatter) receives it.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct ChartPoint<'a> {
    /// The point's series and domain value, or a slice's key.
    pub key: &'a PointKey,
    /// The unnormalized source value.
    pub value: f64,
    /// The fraction of its pie ring or 100% stack, when applicable.
    pub share: Option<f64>,
    /// The source size of a scatter bubble, when applicable.
    pub size: Option<f64>,
}

/// The one mark-geometry index. Built by the kind's model builder; queried by
/// interaction (which owns the query bodies) and by accessibility. Marks are stored series by series, each series in
/// x order (pie: slice order).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MarkIndex {
    /// The marks.
    pub marks: Vec<Mark>,
}

/// A keyboard step through the marks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepDir {
    /// The next point / slice in the current series.
    Next,
    /// The previous point / slice.
    Prev,
    /// The same x in the next series.
    NextSeries,
    /// The same x in the previous series.
    PrevSeries,
}

/// The computed chart: everything paint, interaction and accessibility need.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartModel {
    /// The kind it was built for.
    pub kind: ChartKind,
    /// The data state.
    pub state: ChartState,
    /// The series, in key insertion order.
    pub series: Vec<SeriesInfo>,
    /// The x scale.
    pub x: Scale,
    /// The y scale.
    pub y: Scale,
    /// The x ticks.
    pub x_ticks: Vec<Tick>,
    /// The y ticks.
    pub y_ticks: Vec<Tick>,
    /// The plot area (inside axes and legend), widget-local.
    pub plot: Rect<Local>,
    /// The marks.
    pub marks: MarkIndex,
    /// Laid out right-to-left (category / time axes mirrored, y axis trailing).
    pub rtl: bool,
    /// Pie / donut: the total of the shown slices.
    pub total: Option<f64>,
    /// The fitted trendlines (`.trendline(..)`), drawn over the marks.
    pub trends: Vec<Trend>,
    /// The secondary value scale (`.secondary_axis(..)`); [`Scale::None`]
    /// when no visible series is on it.
    pub y2: Scale,
    /// The secondary value axis' ticks.
    pub y2_ticks: Vec<Tick>,
}

/// The series a chart's legend or `.hidden(..)` turned off. Survivors keep their
/// colours; a hidden series stays listed in the chart's series (so the legend
/// can turn it back on) but draws no marks and speaks no points.
pub type HiddenSeries = HashSet<SeriesKey>;

// `.selection(..)`, `.hidden(..)` and `.state(..)` take Signals, and a Signal
// payload must be `Send`: this fails to compile if a key or the state ever
// holds an `Rc` again (`Rc<str>` keys once broke it).
const _: fn() = || {
    fn signal_payload<T: Send + 'static>() {}
    signal_payload::<Option<PointKey>>();
    signal_payload::<HiddenSeries>();
    signal_payload::<ChartState>();
};
