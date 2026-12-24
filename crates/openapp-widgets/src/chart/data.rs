//! The data shapes a chart accepts, the typed constructor front, and
//! the series list.
//!
//! Every kind constructor (`line_chart`, `bar_chart`, `sparkline`,
//! `pie_chart`, `scatter_chart`) takes the app's data as it holds it —
//! a `Vec<T>` (or an array), or a `Signal` / `ReadSignal` / `MaybeSignal` of
//! one ([`IntoRows`]) — and returns a [`TypedChart<T>`]: the chart plus the
//! row type, so the accessors infer their closure's argument:
//!
//! | data | ready as is? | x | value |
//! |---|---|---|---|
//! | `Vec<f64>` (`f32`, `i32`, `u32`, `i64`, `u64`) | yes ([`ChartDatum`]) | the index | the number |
//! | `Vec<(X, Y)>`, `X: Into<XValue>`, `Y:` [`ChartValue`] (a number or an `Option` of one) | yes ([`ChartDatum`]) | `X`: a number (linear axis), a `CalendarDate` / `DateTime` (time axis), a string (category axis — so `(label, value)` is this shape) | `Y` |
//! | `Vec<Row>` where `Row:` [`ChartDatum`] (the app implements it) | yes | `datum`'s x | `datum`'s value |
//! | `Vec<Row>` of the app's own type | after `.y(..)` | `.x(..)`, else the index | `.y(..)` |
//!
//! `line_chart(rows).x(|r| r.date).y(|r| r.temp).series(|r| r.city.clone())`;
//! `.series(..)` splits the series (its key fixes the colour), `.size(..)`
//! sizes a bubble. A chart over app rows that do not implement
//! [`ChartDatum`] and have no `.y(..)` does not compile
//! (`TypedChart<Row, false>` is no widget). Every `Chart` builder is
//! available on the front before and after the accessors. Mounted, the front
//! hands the arena the [`Chart`] itself (`into_boxed_widget`), and
//! `Chart::from(front)` converts by hand.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use super::ticks::{AxisFormat, ChartAxis};
use openapp_civil::{CalendarDate, DateTime};
use openapp_geo::space::{Committed, Rect};
use openapp_geo::WidgetId;
use openapp_signals::{MaybeSignal, ReadSignal, Signal};
use openapp_widget::{
    ChildSlot, HairlineStyle, InkSurfaceStyle, PaintCtx, Renderable, TaffyStyleContribution,
    Widget, WidgetArena,
};

use super::model::{
    ChartKind, ChartSource, ChartState, ChartValue, DataPoint, HiddenSeries, LegendPlacement,
    PointKey, SeriesInfo, SeriesKey, SeriesKind, TrendlineSpec, XValue,
};
use super::Chart;

/// The points as the chart reads them: each numbered by how often its series
/// has had its x before, in data order ([`DataPoint::occurrence`] — a repeated
/// category label is a position of its own, a repeated x a point of its own),
/// and a NaN or infinite value (or x, which has no place on an axis) read as
/// missing.
pub(crate) fn numbered(mut points: Vec<DataPoint>) -> Vec<DataPoint> {
    let mut seen: std::collections::HashMap<(SeriesKey, XValue), u32> =
        std::collections::HashMap::new();
    for p in &mut points {
        let n = seen.entry((p.series.clone(), p.x.clone())).or_insert(0);
        p.occurrence = *n;
        *n += 1;
        p.y = p.y.filter(|v| v.is_finite() && has_place(&p.x));
    }
    points
}

/// Whether an axis has a place for `x`: a number only when it is finite.
pub(crate) fn has_place(x: &XValue) -> bool {
    !matches!(x, XValue::Number(v) if !v.is_finite())
}

/// The series in key insertion order, each with its palette slot (insertion
/// order, never rank), its name (its first point's `series_label`, else its
/// key) and whether it is hidden. A series whose values are all missing is
/// still a series: it keeps its slot and its legend entry.
pub(crate) fn series_info(points: &[DataPoint], hidden: &HiddenSeries) -> Vec<SeriesInfo> {
    let mut out: Vec<SeriesInfo> = Vec::new();
    for p in points {
        if out.iter().all(|s| s.key != p.series) {
            out.push(SeriesInfo {
                key: p.series.clone(),
                label: Rc::from(p.series_label.as_deref().unwrap_or(p.series.0.as_ref())),
                slot: out.len(),
                hidden: hidden.contains(&p.series),
            });
        }
    }
    out
}

/// Read a `MaybeSignal<Vec<T>>` without cloning a static Vec; a signal read
/// subscribes the caller (the chart's paint).
fn with_data<T: Clone + 'static, R>(data: &MaybeSignal<Vec<T>>, f: impl FnOnce(&[T]) -> R) -> R {
    // `MaybeSignal` is growable and matched only at home (api-h2): its
    // `as_static` answers the static case.
    match data.as_static() {
        Some(v) => f(v),
        None => f(&data.get()),
    }
}

// ── x values ────────────────────────────────────────────────────────────────

impl From<f64> for XValue {
    fn from(v: f64) -> Self {
        Self::Number(v)
    }
}

impl From<f32> for XValue {
    fn from(v: f32) -> Self {
        Self::Number(f64::from(v))
    }
}

impl From<i32> for XValue {
    fn from(v: i32) -> Self {
        Self::Number(f64::from(v))
    }
}

impl From<u32> for XValue {
    fn from(v: u32) -> Self {
        Self::Number(f64::from(v))
    }
}

impl From<i64> for XValue {
    fn from(v: i64) -> Self {
        Self::Number(v as f64)
    }
}

impl From<usize> for XValue {
    fn from(v: usize) -> Self {
        Self::Number(v as f64)
    }
}

impl From<&str> for XValue {
    fn from(v: &str) -> Self {
        Self::Category(Arc::from(v))
    }
}

impl From<String> for XValue {
    fn from(v: String) -> Self {
        Self::Category(Arc::from(v))
    }
}

impl From<Arc<str>> for XValue {
    fn from(v: Arc<str>) -> Self {
        Self::Category(v)
    }
}

impl From<CalendarDate> for XValue {
    fn from(v: CalendarDate) -> Self {
        Self::Date(v)
    }
}

impl From<DateTime> for XValue {
    fn from(v: DateTime) -> Self {
        Self::DateTime(v)
    }
}

// ── the data an app holds ───────────────────────────────────────────────────

/// A row that is a datum by itself, so a chart over it needs no accessor: a
/// bare value (x = its index) or an `(x, y)` pair. Implement it for an app
/// type to make `line_chart(rows)` ready without `.y(..)`.
///
/// User-implementable: required `datum`; every other item has a default.
pub trait ChartDatum: Clone + 'static {
    /// The row's x and value; `index` is its position in the data.
    fn datum(&self, index: usize) -> (XValue, Option<f64>);
}

impl ChartDatum for f64 {
    fn datum(&self, index: usize) -> (XValue, Option<f64>) {
        (XValue::Number(index as f64), self.chart_value())
    }
}

impl ChartDatum for f32 {
    fn datum(&self, index: usize) -> (XValue, Option<f64>) {
        (XValue::Number(index as f64), self.chart_value())
    }
}

impl ChartDatum for i32 {
    fn datum(&self, index: usize) -> (XValue, Option<f64>) {
        (XValue::Number(index as f64), self.chart_value())
    }
}

impl ChartDatum for u32 {
    fn datum(&self, index: usize) -> (XValue, Option<f64>) {
        (XValue::Number(index as f64), self.chart_value())
    }
}

impl ChartDatum for i64 {
    fn datum(&self, index: usize) -> (XValue, Option<f64>) {
        (XValue::Number(index as f64), self.chart_value())
    }
}

impl ChartDatum for u64 {
    fn datum(&self, index: usize) -> (XValue, Option<f64>) {
        (XValue::Number(index as f64), self.chart_value())
    }
}

impl<X, Y> ChartDatum for (X, Y)
where
    X: Into<XValue> + Clone + 'static,
    Y: ChartValue,
{
    fn datum(&self, _: usize) -> (XValue, Option<f64>) {
        (self.0.clone().into(), self.1.chart_value())
    }
}

/// The app's data as a chart reads it: a `Vec<T>` or an array, static, or a
/// `Signal` / `ReadSignal` / `MaybeSignal` of a `Vec<T>` (the chart reads it
/// on every rebuild, so a write repaints the chart).
///
/// Sealed: the framework owns the accepted row containers.
pub trait IntoRows<T: 'static>: rows_sealed::Sealed<T> {
    /// The rows, static or reactive.
    fn into_rows(self) -> MaybeSignal<Vec<T>>;
}

impl<T: 'static> IntoRows<T> for Vec<T> {
    fn into_rows(self) -> MaybeSignal<Vec<T>> {
        MaybeSignal::value(self)
    }
}

impl<T: 'static, const N: usize> IntoRows<T> for [T; N] {
    fn into_rows(self) -> MaybeSignal<Vec<T>> {
        MaybeSignal::value(Vec::from(self))
    }
}

impl<T: 'static> IntoRows<T> for Signal<Vec<T>> {
    fn into_rows(self) -> MaybeSignal<Vec<T>> {
        MaybeSignal::signal(ReadSignal::from(self))
    }
}

impl<T: 'static> IntoRows<T> for ReadSignal<Vec<T>> {
    fn into_rows(self) -> MaybeSignal<Vec<T>> {
        MaybeSignal::signal(self)
    }
}

impl<T: 'static> IntoRows<T> for MaybeSignal<Vec<T>> {
    fn into_rows(self) -> MaybeSignal<Vec<T>> {
        self
    }
}

mod rows_sealed {
    use openapp_signals::{MaybeSignal, ReadSignal, Signal};
    /// The seal of [`super::IntoRows`]: a `Vec` or an array, static or in a
    /// signal shape.
    pub trait Sealed<T> {}
    impl<T> Sealed<T> for Vec<T> {}
    impl<T, const N: usize> Sealed<T> for [T; N] {}
    impl<T> Sealed<T> for Signal<Vec<T>> {}
    impl<T> Sealed<T> for ReadSignal<Vec<T>> {}
    impl<T> Sealed<T> for MaybeSignal<Vec<T>> {}
}

// ── the typed front ─────────────────────────────────────────────────────────

/// An accessor: one row to one datum part.
type Accessor<T, R> = Option<Rc<dyn Fn(&T) -> R>>;
/// A [`ChartDatum`] row's own x and value.
type DatumFn<T> = fn(&T, usize) -> (XValue, Option<f64>);

/// What turns rows into data points: the rows, their accessors, and — for a
/// [`ChartDatum`] row — its own x / value.
struct Front<T: 'static> {
    data: MaybeSignal<Vec<T>>,
    datum: Option<DatumFn<T>>,
    x: Accessor<T, XValue>,
    y: Accessor<T, Option<f64>>,
    series: Accessor<T, SeriesKey>,
    series_label: Accessor<T, Arc<str>>,
    size: Accessor<T, f64>,
    label: Accessor<T, Arc<str>>,
}

/// The chart's source over a front: read the rows (subscribing), map each
/// through the accessors, else through the row's own datum, else x = index.
fn source_of<T: Clone + 'static>(front: &Rc<RefCell<Front<T>>>) -> ChartSource {
    let front = Rc::clone(front);
    ChartSource::new(move || {
        let f = front.borrow();
        let single = SeriesKey::single();
        with_data(&f.data, |rows| {
            rows.iter()
                .enumerate()
                .map(|(i, r)| {
                    let own = f.datum.map(|d| d(r, i));
                    let y = match (&f.y, &own) {
                        (Some(y), _) => y(r),
                        (None, Some(own)) => own.1,
                        // Unreachable by type: only `TypedChart<T, true>` (with `.y`) and
                        // `TypedChart<T: ChartDatum, false>` (datum installed) are sources.
                        (None, None) => {
                            unreachable!("a chart front reads a value through .y(..) or ChartDatum")
                        }
                    };
                    DataPoint {
                        series: f.series.as_ref().map_or_else(|| single.clone(), |s| s(r)),
                        series_label: f.series_label.as_ref().map(|l| l(r)),
                        x: f.x
                            .as_ref()
                            .map(|x| x(r))
                            .or_else(|| own.map(|o| o.0))
                            .unwrap_or(XValue::Number(i as f64)),
                        y,
                        size: f.size.as_ref().map(|s| s(r)),
                        label: None,
                        occurrence: 0,
                    }
                    .with_label(f.label.as_ref().map(|l| l(r)))
                })
                .collect()
        })
    })
}

/// A chart with its row type `T` known, as every kind constructor returns it:
/// the accessors ([`Self::x`], [`Self::y`], [`Self::series`], [`Self::size`])
/// infer their closure's argument from the data, and every [`Chart`] builder
/// is here too (before and after the accessors). `HAS_Y` records that `.y(..)`
/// was given: a front is a widget (and converts into a [`Chart`]) when it has
/// `.y(..)` or its rows are [`ChartDatum`].
///
/// Inserted through a container (`.child(front)`, `WidgetApp::root(front)`,
/// `front.into_boxed_widget()`), the front hands over its [`Chart`]: the
/// mounted widget is the chart. A front boxed by hand (`Box::new(front)`)
/// still mounts correctly — it registers its chart as its one child and is a
/// transparent pass-through around it (the chart fills it), with no ink of
/// its own.
pub struct TypedChart<T: 'static, const HAS_Y: bool = false> {
    chart: ChildSlot<Chart>,
    front: Rc<RefCell<Front<T>>>,
    /// The front's `Sizable` declarations (`.width(..)`, `.height(..)`, …),
    /// handed to the chart with it.
    sizing: openapp_widget::LayoutStyle,
}

/// The one constructor front every kind constructor goes through.
pub(crate) fn front<T: Clone + 'static>(kind: ChartKind, data: impl IntoRows<T>) -> TypedChart<T> {
    let front = Rc::new(RefCell::new(Front {
        data: data.into_rows(),
        datum: None,
        x: None,
        y: None,
        series: None,
        series_label: None,
        size: None,
        label: None,
    }));
    let chart = Chart::with_kind(kind, source_of(&front));
    TypedChart {
        chart: ChildSlot::deferred(chart),
        front,
        sizing: openapp_widget::LayoutStyle::default(),
    }
}

impl<T: Clone + 'static, const HAS_Y: bool> TypedChart<T, HAS_Y> {
    /// The x value of a row (a number, a date, a date-time or a category).
    /// Without it a row's x is its own (a [`ChartDatum`]'s), else its index.
    pub fn x<X: Into<XValue>>(self, x: impl Fn(&T) -> X + 'static) -> Self {
        self.front.borrow_mut().x = Some(Rc::new(move |r| x(r).into()));
        self
    }

    /// The value of a row: a number, or an `Option` of one where a value may
    /// be missing ([`ChartValue`]). Required for app rows that are not a
    /// [`ChartDatum`].
    pub fn y<Y: ChartValue>(self, y: impl Fn(&T) -> Y + 'static) -> TypedChart<T, true> {
        self.front.borrow_mut().y = Some(Rc::new(move |r| y(r).chart_value()));
        TypedChart {
            chart: self.chart,
            front: self.front,
            sizing: self.sizing,
        }
    }

    /// The series a row belongs to; its key fixes the series' colour and
    /// accessible identity. Without it the chart has one series.
    pub fn series<S: Into<SeriesKey>>(self, series: impl Fn(&T) -> S + 'static) -> Self {
        self.front.borrow_mut().series = Some(Rc::new(move |r| series(r).into()));
        self
    }

    /// The name a row's series shows (legend, tooltip, accessible name) when
    /// it is not its key — two series may share a name, as a spreadsheet's
    /// two "Sales" columns do: `.series(|r| r.column).series_label(|r| r.title.clone())`.
    /// A series shows the name of its first row.
    pub fn series_label<L: Into<Arc<str>>>(self, label: impl Fn(&T) -> L + 'static) -> Self {
        self.front.borrow_mut().series_label = Some(Rc::new(move |r| label(r).into()));
        self
    }

    /// Each row's own label, written beside its mark instead of its value
    /// (`.point_label(|r| r.name.clone())`); turns the point labels on.
    pub fn point_label<L: Into<Arc<str>>>(self, label: impl Fn(&T) -> L + 'static) -> Self {
        self.front.borrow_mut().label = Some(Rc::new(move |r| label(r).into()));
        self.configure(|chart| chart.point_labels())
    }

    /// The bubble size of a row (scatter charts).
    pub fn size<Y: Into<f64>>(self, size: impl Fn(&T) -> Y + 'static) -> Self {
        self.front.borrow_mut().size = Some(Rc::new(move |r| size(r).into()));
        self
    }
}

impl<T: 'static, const HAS_Y: bool> TypedChart<T, HAS_Y> {
    /// The chart with the front's sizing declarations. A front holds its chart
    /// pending until it is handed over or registered — once.
    fn hand_over(mut self) -> Chart {
        let mut chart = self
            .chart
            .take_pending()
            .expect("a chart front hands its chart over once");
        chart.sizing = self.sizing;
        chart
    }

    /// Apply a `Chart` builder to the pending chart.
    fn configure(mut self, build: impl FnOnce(Chart) -> Chart) -> Self {
        self.chart.update_pending(build);
        self
    }
}

impl<T: ChartDatum> TypedChart<T, false> {
    /// Rows that are datums read their own x and value.
    fn prepare(&self) {
        self.front.borrow_mut().datum = Some(<T as ChartDatum>::datum as DatumFn<T>);
    }
}

impl<T: ChartDatum> From<TypedChart<T, false>> for Chart {
    fn from(front: TypedChart<T, false>) -> Chart {
        front.prepare();
        front.hand_over()
    }
}

impl<T: Clone + 'static> From<TypedChart<T, true>> for Chart {
    fn from(front: TypedChart<T, true>) -> Chart {
        front.hand_over()
    }
}

impl<T: 'static, const HAS_Y: bool> openapp_widget::Sizable for TypedChart<T, HAS_Y> {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

/// The shared accessibility builders, written onto the chart the front hands
/// over (see [`Chart`]'s implementation).
impl<T: 'static, const HAS_Y: bool> openapp_widget::Accessible for TypedChart<T, HAS_Y> {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self
            .chart
            .pending_mut()
            .expect("a chart front holds its chart until it hands it over")
            .ax
    }
}

/// A hand-boxed front has no ink of its own: the runtime paints its chart child.
impl<T: ChartDatum> Renderable for TypedChart<T, false> {
    fn paint(&self, _: &mut PaintCtx<'_>, _: Rect<Committed>) {}
}

/// A hand-boxed front has no ink of its own: the runtime paints its chart child.
impl<T: Clone + 'static> Renderable for TypedChart<T, true> {
    fn paint(&self, _: &mut PaintCtx<'_>, _: Rect<Committed>) {}
}

/// The pass-through a hand-boxed front is (`ThemeScope`'s shape): it takes its
/// chart's flex-item style and the chart fills it.
pub(crate) fn pass_through() -> TaffyStyleContribution {
    TaffyStyleContribution::fill()
        .with_anchor(openapp_geo::Alignment::TopLeft)
        .with_pass_through(true)
}

impl<T: ChartDatum> Widget for TypedChart<T, false> {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "TypedChart"
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.chart.id());
    }

    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        Some(openapp_widget::ContentFloor::overlay(self.chart.id()))
    }

    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(pass_through())
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.prepare();
        self.chart.realize(arena);
    }

    fn forget_child(&mut self, id: WidgetId) {
        self.chart.forget(id);
    }
    // A front: every arena insert mounts the chart it hands over (the
    // provided `into_boxed_widget` boxes what `handed_over` returns).
    fn handed_over(self: Box<Self>) -> Box<dyn Widget> {
        Box::new(Chart::from(*self))
    }
}

impl<T: Clone + 'static> Widget for TypedChart<T, true> {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "TypedChart"
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.chart.id());
    }

    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        Some(openapp_widget::ContentFloor::overlay(self.chart.id()))
    }

    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(pass_through())
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.chart.realize(arena);
    }

    fn forget_child(&mut self, id: WidgetId) {
        self.chart.forget(id);
    }
    // A front: every arena insert mounts the chart it hands over (the
    // provided `into_boxed_widget` boxes what `handed_over` returns).
    fn handed_over(self: Box<Self>) -> Box<dyn Widget> {
        Box::new(Chart::from(*self))
    }
}

/// Every `Chart` builder, forwarded onto the front (no `Deref`: the front owns
/// its chart and hands it over at mount). A builder added to `impl Chart`
/// gets its line here; a builder census test names a missing one.
macro_rules! forward_builders {
    ($( $(#[$meta:meta])* fn $name:ident($($arg:ident: $ty:ty),*); )*) => {
        impl<T: Clone + 'static, const HAS_Y: bool> TypedChart<T, HAS_Y> {
            $(
                $(#[$meta])*
                pub fn $name(self, $($arg: $ty),*) -> Self {
                    self.configure(move |chart| chart.$name($($arg),*))
                }
            )*
        }
    };
}

forward_builders! {
    /// [`Chart::title`].
    fn title(title: impl Into<Rc<str>>);
    /// [`Chart::x_label`].
    fn x_label(label: impl Into<Rc<str>>);
    /// [`Chart::y_label`].
    fn y_label(label: impl Into<Rc<str>>);
    /// [`Chart::area`].
    fn area();
    /// [`Chart::stacked`].
    fn stacked();
    /// [`Chart::horizontal`].
    fn horizontal();
    /// [`Chart::bars`].
    fn bars();
    /// [`Chart::axis_style`].
    fn axis_style(style: HairlineStyle);
    /// [`Chart::grid_style`].
    fn grid_style(style: HairlineStyle);
    /// [`Chart::label_style`].
    fn label_style(style: InkSurfaceStyle);
    /// [`Chart::y_format`].
    fn y_format(format: AxisFormat);
    /// [`Chart::x_format`].
    fn x_format(format: AxisFormat);
    /// [`Chart::y_axis`].
    fn y_axis(axis: ChartAxis);
    /// [`Chart::x_axis`].
    fn x_axis(axis: ChartAxis);
    /// [`Chart::locale`].
    fn locale(locale: openapp_geo::Locale);
    /// [`Chart::state`].
    fn state(state: impl Into<ReadSignal<ChartState>>);
    /// [`Chart::donut`].
    fn donut(ratio: f32);
    /// [`Chart::center`].
    fn center(text: impl Into<Rc<str>>);
    /// [`Chart::sorted`].
    fn sorted();
    /// [`Chart::fold_after`].
    fn fold_after(n: usize);
    /// [`Chart::stacked_percent`].
    fn stacked_percent();
    /// [`Chart::connected`].
    fn connected();
    /// [`Chart::point_labels`].
    fn point_labels();
    /// [`Chart::trendline`].
    fn trendline(kind: impl Into<TrendlineSpec>);
    /// [`Chart::trendline_for`].
    fn trendline_for(series: impl Into<SeriesKey>, kind: impl Into<TrendlineSpec>);
    /// [`Chart::series_as`].
    fn series_as(series: impl Into<SeriesKey>, kind: SeriesKind);
    /// [`Chart::secondary_axis`].
    fn secondary_axis(series: impl Into<SeriesKey>);
    /// [`Chart::y2_label`].
    fn y2_label(label: impl Into<Rc<str>>);
    /// [`Chart::y2_format`].
    fn y2_format(format: AxisFormat);
    /// [`Chart::y2_axis`].
    fn y2_axis(axis: ChartAxis);
    /// [`Chart::rotation`].
    fn rotation(degrees: f32);
    /// [`Chart::slice_label`].
    fn slice_label(label: impl Fn(&XValue) -> Option<String> + 'static);
    /// [`Chart::slice_style`].
    fn slice_style(style: impl Fn(&XValue) -> Option<openapp_widget::FillStyle> + 'static);
    /// [`Chart::point_formatter`].
    fn point_formatter(formatter: impl Fn(super::ChartPoint<'_>, &openapp_geo::Locale) -> Option<String> + 'static);
    /// [`Chart::texture`].
    fn texture(on: bool);
    /// [`Chart::selection`].
    fn selection(selection: impl Into<openapp_signals::SignalBinding<Option<PointKey>>>);
    /// [`Chart::hidden`].
    fn hidden(hidden: impl Into<openapp_signals::SignalBinding<HiddenSeries>>);
    /// [`Chart::legend`].
    fn legend(placement: LegendPlacement);
    /// [`Chart::legend_style`].
    fn legend_style(style: InkSurfaceStyle);
    /// [`Chart::tooltip_style`].
    fn tooltip_style(style: InkSurfaceStyle);
}
