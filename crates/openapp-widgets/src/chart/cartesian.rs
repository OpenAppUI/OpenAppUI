//! Line (area, stacked), bar (grouped, stacked, horizontal) and the
//! cartesian half of the model: scales, ticks, plot rect, marks. Also the
//! `line_chart` / `bar_chart` constructors and the size door.
//!
//! Mark specs (the data-vis method; the metrics come from the theme's spacing
//! ramp): lines `xs` (2 px) with round joins and caps, an end dot of radius
//! `sm` (4 px) on each line's last point ringed by `xs` of the ground; bars at
//! most 24 px thick with a rounded data end of radius `sm` and a square
//! baseline end; an `xs` surface gap between touching bars (a group, a stack);
//! an area is the series hue at a ~10 % wash. Axes are quiet: hairline value
//! gridlines at the rule ink, one baseline at the border ink, labels in the
//! muted ink at the caption face. A right-to-left window mirrors the x axis
//! (the first x at the right) and puts the value axis at the trailing edge.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::space::{Local, Point, Rect};
use openapp_geo::Alignment;
use openapp_geo::LayoutDirection;
use openapp_paint::{
    Color, Paint, ParagraphPlacement, Path, PathBuilder, Stroke, StrokeCap, StrokeJoin,
    StrokePattern, TextBox,
};
use openapp_style::ComputedStyle;
use openapp_widget::{HairlineStyle, InkSurfaceStyle, LocalPaintCtx};

use super::data::{self as chart_data, IntoRows, TypedChart};
use super::model::{
    ChartKind, ChartModel, ChartOptions, ChartState, DataPoint, Mark, MarkIndex, MarkShape,
    PointKey, Scale, SeriesInfo, SeriesKey, SeriesKind, Tick, XValue,
};
use super::scale::seconds;
use super::ticks::{self, Labels, Role};
use super::Chart;

/// The widest a bar gets (the method's cap: a bar never fills its band).
const MAX_BAR: f32 = 24.0;
/// The outer padding around the plot and its labels.
const PAD: f32 = 4.0;
/// The room between the plot edge and its tick labels.
const LABEL_OFFSET: f32 = 6.0;
/// The share of a category band a group / stack of bars may take.
const BAND_FILL: f32 = 0.8;
/// The area wash: the series hue at ~10 % (the method's wash, never a
/// saturated block), as the opacity of the layer the areas are filled in.
const AREA_WASH: f32 = 0.1;

/// The cartesian charts' private state (path caches, downsampling caches, ...).
#[derive(Default)]
pub(crate) struct CartesianState {
    /// `.y_format(..)`.
    pub(crate) y_format: Option<ticks::AxisFormat>,
    /// `.x_format(..)`.
    pub(crate) x_format: Option<ticks::AxisFormat>,
    /// `.y_axis(..)`: the value axis' layout.
    pub(crate) y_axis: ticks::ChartAxis,
    /// `.y2_format(..)`: the secondary value axis' format.
    pub(crate) y2_format: Option<ticks::AxisFormat>,
    /// `.y2_axis(..)`: the secondary value axis' layout.
    pub(crate) y2_axis: ticks::ChartAxis,
    /// `.x_axis(..)`: a number / time x axis' layout.
    pub(crate) x_axis: ticks::ChartAxis,
    /// `.locale(..)`; else the app's format locale.
    pub(crate) locale: Option<openapp_geo::Locale>,
    /// Every series key the chart has seen, in first-seen order: a series'
    /// palette slot is its index here, so a series the app filters out of the
    /// data does not move the survivors to other slots. Append-only.
    pub(crate) slots: RefCell<Vec<SeriesKey>>,
    /// What the last model was built from; the model is rebuilt only when it changes.
    pub(crate) built: RefCell<Option<BuildKey>>,
    /// Bumped on every model rebuild; keys the path cache.
    pub(crate) generation: Cell<u64>,
    /// The title's band (chart-local) of the last model: the chart's first
    /// line, above the legend's reserve (`title_reserve`).
    pub(crate) title_band: Cell<Option<Rect<Local>>>,
    /// The last painted line / area paths (downsampled), keyed on the model
    /// generation and the chart's origin.
    pub(crate) paths: RefCell<Option<PathCache>>,
    /// A connected scatter's paths, from the last build: per series (its
    /// slot), its points' keys in DATA order, `None` where a value is missing.
    pub(crate) connected: RefCell<Vec<(usize, Vec<Option<PointKey>>)>>,
    /// The point labels as placed for the built model (its generation).
    pub(crate) labels: RefCell<Option<LabelCache>>,
}

/// One placed point label: its box (model-local), its text, and the fill it
/// sits on when it sits on its bar (`None`: on the ground).
#[derive(Clone, Debug)]
pub(crate) struct PlacedLabel {
    rect: Rect<Local>,
    text: String,
    on: Option<Color>,
}

/// The point labels placed for one model generation.
pub(crate) struct LabelCache {
    generation: u64,
    labels: Vec<PlacedLabel>,
}

/// The inputs a model is built from (the model cache key).
#[derive(PartialEq)]
pub(crate) struct BuildKey {
    pub(crate) points: Vec<DataPoint>,
    pub(crate) series: Vec<SeriesInfo>,
    pub(crate) area: Rect<Local>,
    pub(crate) rtl: bool,
    pub(crate) state: Option<ChartState>,
    pub(crate) cascade: ComputedStyle,
    /// The label and title faces (they follow the system reading scale,
    /// which the cascade does not carry).
    pub(crate) faces: (f32, f32),
    pub(crate) locale: String,
}

/// One line series' painted paths (chart-local).
pub(crate) struct LinePaths {
    slot: usize,
    line: Path<Local>,
    area: Option<Path<Local>>,
    /// Vertices after downsampling (read by `drawn_vertices_for_test`).
    #[cfg(any(test, feature = "__test-support"))]
    drawn: usize,
    end: Option<Point<Local>>,
    /// Points alone between missing values (no segment to draw): each gets a
    /// dot the size of the end dot, so it reads.
    lone: Vec<Point<Local>>,
}

/// The line paths of one model generation at one origin.
pub(crate) struct PathCache {
    generation: u64,
    origin: (f32, f32),
    lines: Vec<LinePaths>,
}

/// The "Other" basket's slot: one past the categorical hues
/// (`palette::SLOTS`), which `palette::series_color` paints in the neutral
/// Other grey. Series 1–8 keep their hues, every
/// series past the 8th shares this ONE slot — no hue is repeated or generated;
/// each basket series is still drawn and named on its own (never summed).
pub(crate) const BASKET_SLOT: usize = 8;

impl CartesianState {
    /// Re-number `series`' slots by first-seen order across rebuilds; the 9th
    /// series and later go into the Other basket ([`BASKET_SLOT`]).
    pub(crate) fn stabilize_slots(&self, series: &mut [SeriesInfo]) {
        let mut seen = self.slots.borrow_mut();
        for s in series.iter_mut() {
            let order = match seen.iter().position(|k| *k == s.key) {
                Some(i) => i,
                None => {
                    seen.push(s.key.clone());
                    seen.len() - 1
                }
            };
            s.slot = order.min(BASKET_SLOT);
        }
    }
}

/// A line chart over the data as the app holds it ([`IntoRows`]):
/// `line_chart(vec![3.2, 4.1, 3.8])`, `line_chart(vec![(day1, 3.2), (day2, 4.1)])`,
/// `line_chart(readings).x(|r| r.date).y(|r| r.temp).series(|r| r.city.clone())`.
/// [`Chart::area`] fills each line down to the baseline, [`Chart::stacked`]
/// stacks the series' areas.
pub fn line_chart<T: Clone + 'static>(data: impl IntoRows<T>) -> TypedChart<T> {
    chart_data::front(
        ChartKind::Line {
            area: false,
            stacked: false,
        },
        data,
    )
}

/// A bar chart over the data as the app holds it ([`IntoRows`]):
/// `bar_chart([("Mon", 3.0), ("Tue", 5.0)])`. Several series group side by
/// side; [`Chart::stacked`] stacks them, [`Chart::horizontal`] lays the bars along x.
pub fn bar_chart<T: Clone + 'static>(data: impl IntoRows<T>) -> TypedChart<T> {
    chart_data::front(
        ChartKind::Bar {
            horizontal: false,
            stacked: false,
        },
        data,
    )
}

impl Chart {
    /// The chart's title, painted above the plot; also its accessible name.
    pub fn title(mut self, title: impl Into<Rc<str>>) -> Self {
        self.options.title = Some(title.into());
        self
    }

    /// The x axis title.
    pub fn x_label(mut self, label: impl Into<Rc<str>>) -> Self {
        self.options.x_label = Some(label.into());
        self
    }

    /// The y axis title.
    pub fn y_label(mut self, label: impl Into<Rc<str>>) -> Self {
        self.options.y_label = Some(label.into());
        self
    }

    /// Scale `series` on a SECONDARY value axis at the trailing edge, with
    /// its own `.y2_axis(..)` and `.y2_format(..)` — a spreadsheet's
    /// secondary axis, for two measures of different units (a line or
    /// vertical bar chart, combos too). Two scales on one plot invite a
    /// reading neither supports (where the lines cross means nothing), so the
    /// chart never hides it: both value axes are titled (a title the app
    /// leaves out is its axis' series names), the secondary series read
    /// "(secondary axis)" in the legend and the data table, and only the
    /// primary axis draws gridlines.
    ///
    /// # Panics
    /// On a chart that is neither a line nor a vertical bar chart.
    pub fn secondary_axis(mut self, series: impl Into<SeriesKey>) -> Self {
        match self.kind {
            ChartKind::Line { .. }
            | ChartKind::Bar {
                horizontal: false, ..
            } => {
                let series = series.into();
                if !self.options.secondary.contains(&series) {
                    self.options.secondary.push(series);
                }
            }
            other => panic!(
                "Chart::secondary_axis applies to a line or vertical bar chart, not {other:?}"
            ),
        }
        self
    }

    /// The secondary value axis' title ([`Self::secondary_axis`]); without
    /// one it is titled by its series' names.
    pub fn y2_label(mut self, label: impl Into<Rc<str>>) -> Self {
        self.options.y2_label = Some(label.into());
        self
    }

    /// The value axes' titles as drawn: (primary, secondary).
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn value_axis_titles_for_test(&self) -> (Option<String>, Option<String>) {
        self.model.borrow().as_ref().map_or((None, None), |m| {
            value_titles(&self.options, &m.series, m.y2 != Scale::None)
        })
    }

    /// Fill each line down to the baseline (a line chart).
    ///
    /// # Panics
    /// On a chart that is not a line chart.
    pub fn area(mut self) -> Self {
        match &mut self.kind {
            ChartKind::Line { area, .. } => *area = true,
            other => panic!("Chart::area applies to a line chart, not {other:?}"),
        }
        self
    }

    /// Stack the series: a line chart stacks its areas (and fills them), a bar
    /// chart stacks its bars instead of grouping them.
    ///
    /// # Panics
    /// On a chart that is neither a line nor a bar chart.
    pub fn stacked(mut self) -> Self {
        match &mut self.kind {
            ChartKind::Line { area, stacked } => {
                *area = true;
                *stacked = true;
            }
            ChartKind::Bar { stacked, .. } => *stacked = true,
            other => panic!("Chart::stacked applies to a line or bar chart, not {other:?}"),
        }
        self
    }

    /// A 100% stack: [`Self::stacked`], each stack showing its series' shares
    /// of the stack (of their sizes), so every stack fills the value axis
    /// 0..100% (labelled as percent unless `.y_format(..)` says otherwise). A
    /// segment keeps its real value (tooltip, accessible name) and carries its
    /// share.
    ///
    /// # Panics
    /// On a chart that is neither a line nor a bar chart.
    pub fn stacked_percent(mut self) -> Self {
        self = self.stacked();
        self.options.stack_percent = true;
        self
    }

    /// Combo: draw `series` as `kind` — a line (or an area) through its
    /// categories' centres, over the bars, on the one value axis — while the
    /// other series stay bars (they group, or stack, among themselves).
    ///
    /// On a line chart, a series drawn as bars lays the chart's categories
    /// out as bands (a spreadsheet's column combo puts its x on a category
    /// axis); on a horizontal bar chart the line runs down the bands.
    ///
    /// # Panics
    /// On a chart that is neither a bar nor a line chart.
    pub fn series_as(mut self, series: impl Into<SeriesKey>, kind: SeriesKind) -> Self {
        match self.kind {
            ChartKind::Bar { .. } | ChartKind::Line { .. } => {
                let series = series.into();
                self.options.series_kinds.retain(|(s, _)| *s != series);
                self.options.series_kinds.push((series, kind));
            }
            other => panic!("Chart::series_as applies to a bar or line chart, not {other:?}"),
        }
        self
    }

    /// Write each mark's value beside it — a bar's at its data end, a point's
    /// above it — in the tooltip's format (a row's `.point_label(..)` text
    /// instead, when it has one). Labels never overlap one another: one that
    /// cannot be placed clear of the others is left out (the tooltip and the
    /// accessible name still carry it).
    pub fn point_labels(mut self) -> Self {
        self.options.point_labels = true;
        self
    }

    /// The point labels as last painted: (widget-local box, text).
    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn point_labels_for_test(&self) -> Vec<(Rect<Local>, String)> {
        self.cartesian
            .labels
            .borrow()
            .as_ref()
            .map_or_else(Vec::new, |c| {
                c.labels.iter().map(|l| (l.rect, l.text.clone())).collect()
            })
    }

    /// Bars grow along x, categories run down the y axis (a bar chart).
    ///
    /// # Panics
    /// On a chart that is not a bar chart, or one with a
    /// [`Self::secondary_axis`] (a vertical chart's).
    pub fn horizontal(mut self) -> Self {
        assert!(self.options.secondary.is_empty(), "Chart::horizontal: a secondary value axis is a vertical chart's (call .horizontal() without .secondary_axis)");
        match &mut self.kind {
            ChartKind::Bar { horizontal, .. } => *horizontal = true,
            other => panic!("Chart::horizontal applies to a bar chart, not {other:?}"),
        }
        self
    }

    /// **The AXIS part** — the baseline ([`HairlineStyle`]: colour,
    /// thickness). Stock: a 1 px hairline at the border ink.
    pub fn axis_style(mut self, style: HairlineStyle) -> Self {
        self.parts.axis = Some(style);
        self
    }

    /// **The GRID part** — the value gridlines behind the marks
    /// ([`HairlineStyle`]). Stock: a 1 px hairline at the rule ink.
    pub fn grid_style(mut self, style: HairlineStyle) -> Self {
        self.parts.grid = Some(style);
        self
    }

    /// **The LABEL part** — tick labels and axis titles ([`InkSurfaceStyle`]:
    /// colour, font size). Stock: the muted ink at the caption face.
    pub fn label_style(mut self, style: InkSurfaceStyle) -> Self {
        self.parts.label = Some(style);
        self
    }
}

#[cfg(any(test, feature = "__test-support"))]
impl Chart {
    /// The vertices each line series' path draws after downsampling, series by
    /// series (test-support).
    #[doc(hidden)]
    pub fn drawn_vertices_for_test(&self) -> Vec<usize> {
        self.cartesian
            .paths
            .borrow()
            .as_ref()
            .map(|c| c.lines.iter().map(|l| l.drawn).collect())
            .unwrap_or_default()
    }

    /// The band the title paints in (chart-local) for the last built model;
    /// none for an untitled chart or a sparkline (test-support).
    #[doc(hidden)]
    pub fn title_band_for_test(&self) -> Option<Rect<Local>> {
        self.cartesian.title_band.get()
    }
}

// ── model ───────────────────────────────────────────────────────────────────

/// A model with no marks: a non-data state, or the frame a kind fills in.
pub(crate) fn blank(
    kind: ChartKind,
    state: ChartState,
    series: &[SeriesInfo],
    area: Rect<Local>,
    rtl: bool,
) -> ChartModel {
    ChartModel {
        kind,
        state,
        series: series.to_vec(),
        x: Scale::None,
        y: Scale::None,
        x_ticks: Vec::new(),
        y_ticks: Vec::new(),
        plot: area,
        marks: MarkIndex::default(),
        rtl,
        total: None,
        trends: Vec::new(),
        y2: Scale::None,
        y2_ticks: Vec::new(),
    }
}

/// What the text around the plot measures: the tick labels' face (the title
/// has its own band above the legend, `title_reserve`).
pub(crate) struct Faces<'a> {
    /// Tick labels, formats, locale.
    pub(crate) labels: Labels<'a>,
    /// The secondary value axis' (its format and layout; else as `labels`).
    pub(crate) labels2: Labels<'a>,
}

/// Build the model for a cartesian kind (line, bar, sparkline) inside `area`
/// (the chart minus the legend's reserve); labels are measured in `cascade`'s
/// faces and formatted through the chart's formats in the format locale.
pub(crate) fn build(
    chart: &Chart,
    points: &[DataPoint],
    series: &[SeriesInfo],
    area: Rect<Local>,
    cascade: &ComputedStyle,
    rtl: bool,
) -> ChartModel {
    let label_face = label_face(chart, cascade);
    let measure = |s: &str| crate::typography::label_size(cascade, s, label_face);
    // A 100% stack's axis reads as percent unless the app formats it.
    let percent =
        ticks::AxisFormat::Percent(openapp_i18n::format::number::NumberOptions::defaults());
    let whole_days = points.iter().all(|p| matches!(p.x, XValue::Date(_)));
    let faces = Faces {
        labels: Labels {
            locale: ticks::locale(chart),
            y_format: chart
                .cartesian
                .y_format
                .as_ref()
                .or(chart.options.stack_percent.then_some(&percent)),
            x_format: chart.cartesian.x_format.as_ref(),
            y_axis: &chart.cartesian.y_axis,
            x_axis: &chart.cartesian.x_axis,
            whole_days,
            measure: &measure,
        },
        labels2: Labels {
            locale: ticks::locale(chart),
            y_format: chart.cartesian.y2_format.as_ref(),
            x_format: chart.cartesian.x_format.as_ref(),
            y_axis: &chart.cartesian.y2_axis,
            x_axis: &chart.cartesian.x_axis,
            whole_days,
            measure: &measure,
        },
    };
    build_with(
        points,
        series,
        chart.kind,
        &chart.options,
        area,
        rtl,
        &faces,
    )
}

fn build_with(
    points: &[DataPoint],
    series: &[SeriesInfo],
    kind: ChartKind,
    options: &ChartOptions,
    area: Rect<Local>,
    rtl: bool,
    faces: &Faces<'_>,
) -> ChartModel {
    let mut model = blank(kind, ChartState::Ready, series, area, rtl);
    if points.is_empty() {
        model.state = ChartState::Empty;
        return model;
    }
    let visible: Vec<&DataPoint> = points
        .iter()
        .filter(|p| super::data::has_place(&p.x))
        .filter(|p| !series.iter().any(|s| s.hidden && s.key == p.series))
        .collect();
    match kind {
        ChartKind::Sparkline { bars } => {
            sparkline_model(&mut model, &visible, series, bars, area, rtl)
        }
        // A line chart with a series drawn as bars lays its categories out as
        // bands (a spreadsheet's column combo); its other series stay lines.
        ChartKind::Line {
            area: filled,
            stacked,
        } if options
            .series_kinds
            .iter()
            .any(|(_, k)| *k == SeriesKind::Bar) =>
        {
            let default = if filled || stacked {
                SeriesKind::Area
            } else {
                SeriesKind::Line
            };
            bar_model(
                &mut model, &visible, points, series, false, false, options, area, rtl, faces,
                default,
            )
        }
        ChartKind::Line {
            area: filled,
            stacked,
        } => line_model(
            &mut model,
            &visible,
            points,
            series,
            filled || stacked,
            stacked,
            options,
            area,
            rtl,
            faces,
        ),
        ChartKind::Bar {
            horizontal,
            stacked,
        } => bar_model(
            &mut model,
            &visible,
            points,
            series,
            horizontal,
            stacked,
            options,
            area,
            rtl,
            faces,
            SeriesKind::Bar,
        ),
        _ => {}
    }
    model
}

/// The slot of `key` in `series`.
fn slot_of(series: &[SeriesInfo], key: &SeriesKey) -> usize {
    series.iter().find(|s| s.key == *key).map_or(0, |s| s.slot)
}

/// An x position: an x value and which occurrence of it in its series it is
/// ([`DataPoint::occurrence`]).
type Position = (XValue, u32);

/// A sortable position of a point (numbers, seconds; categories by their place
/// in `categories`, each occurrence of a repeated label a place of its own).
fn x_order(x: &XValue, occurrence: u32, categories: &[Position]) -> f64 {
    match x {
        XValue::Number(v) => *v,
        XValue::Date(_) | XValue::DateTime(_) => seconds(x).unwrap_or(0) as f64,
        XValue::Category(_) => categories
            .iter()
            .position(|(c, n)| c == x && *n == occurrence)
            .unwrap_or(0) as f64,
        // "Other" folds the tail: it sorts last.
        _ => f64::MAX,
    }
}

/// The category positions of `points` in first-appearance order: the n-th
/// occurrence of a label in a series is the n-th position with that label, so
/// it lines up across series.
fn categories(points: &[DataPoint]) -> Vec<Position> {
    let mut out: Vec<Position> = Vec::new();
    for p in points {
        if matches!(p.x, XValue::Category(_))
            && !out.iter().any(|(c, n)| *c == p.x && *n == p.occurrence)
        {
            out.push((p.x.clone(), p.occurrence));
        }
    }
    out
}

/// A category scale over `positions`, labelled by their own text.
fn category_scale(positions: Vec<Position>) -> Scale {
    let labels = positions
        .iter()
        .map(|(x, _)| match x {
            XValue::Category(c) => Rc::from(c.as_ref()),
            _ => Rc::from(""),
        })
        .collect();
    Scale::Category { labels, positions }
}

/// The x scale of a line / sparkline: by the first point's x kind.
fn x_scale(points: &[DataPoint]) -> Scale {
    match points.first().map(|p| &p.x) {
        Some(XValue::Category(_)) => category_scale(categories(points)),
        Some(XValue::Date(_) | XValue::DateTime(_)) => {
            let secs: Vec<i64> = points.iter().filter_map(|p| seconds(&p.x)).collect();
            Scale::Time {
                min: secs.iter().copied().min().unwrap_or(0),
                max: secs.iter().copied().max().unwrap_or(0),
            }
        }
        _ => {
            let xs = points.iter().filter_map(|p| {
                if let XValue::Number(v) = p.x {
                    v.is_finite().then_some(v)
                } else {
                    None
                }
            });
            let (min, max) = xs.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| {
                (a.min(v), b.max(v))
            });
            if min.is_finite() {
                Scale::Linear { min, max }
            } else {
                Scale::Linear { min: 0.0, max: 1.0 }
            }
        }
    }
}

/// The visible points of each visible series, in series order, each sorted by
/// x (a repeated x in data order). Missing values included: they are where a
/// line breaks.
fn by_series<'p>(
    visible: &[&'p DataPoint],
    series: &[SeriesInfo],
    cats: &[Position],
) -> Vec<(&'p SeriesKey, Vec<&'p DataPoint>)> {
    let mut out = Vec::new();
    for s in series.iter().filter(|s| !s.hidden) {
        let mut pts: Vec<&DataPoint> = visible
            .iter()
            .copied()
            .filter(|p| p.series == s.key)
            .collect();
        if pts.is_empty() {
            continue;
        }
        pts.sort_by(|a, b| {
            x_order(&a.x, a.occurrence, cats)
                .total_cmp(&x_order(&b.x, b.occurrence, cats))
                .then(a.occurrence.cmp(&b.occurrence))
        });
        out.push((&pts[0].series, pts));
    }
    out
}

/// `r`, laid out left-to-right inside `area`, placed for the chart's direction
/// through the one direction door (`LayoutDirection::visual`: reflected in a
/// right-to-left window). The model holds physical positions in the chart's
/// own frame (`ChartModel::plot` is a `Rect<Local>`), so the visual rect is
/// declared there again.
fn placed(r: Rect<Local>, area: Rect<Local>, rtl: bool) -> Rect<Local> {
    let direction = if rtl {
        LayoutDirection::Rtl
    } else {
        LayoutDirection::Ltr
    };
    let v = direction.visual(area, r);
    Rect::new(v.origin.x, v.origin.y, v.size.width, v.size.height)
}

/// The height the labels take above / below the plot (half a label line on
/// top, for the topmost value tick; the tick row and the x title below).
fn vertical_reserve(options: &ChartOptions, faces: &Faces<'_>, bottom_labels: bool) -> (f32, f32) {
    let line = (faces.labels.measure)("0").height;
    let top = PAD + line * 0.5;
    let mut bottom = PAD;
    if bottom_labels {
        bottom += line + LABEL_OFFSET;
    }
    if options.x_label.is_some() {
        bottom += line + PAD;
    }
    (top, bottom)
}

/// How a chart's series combine along the value axis.
#[derive(Clone, Copy, PartialEq)]
enum Stack {
    /// Each value on its own.
    None,
    /// Bars: positives stack up from the baseline, negatives down.
    Diverging,
    /// Areas: each series sits on the running sum of the ones before it,
    /// negatives included.
    Cumulative,
}

/// The value domain of `values` — `(position, value)` per series, in series
/// order — under `stack`, with zero included when the marks grow from a
/// baseline. Missing values are left out by the caller.
fn value_extent(values: &[Vec<(usize, f64)>], stack: Stack, zero: bool) -> (f64, f64) {
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    match stack {
        Stack::None => {
            for (_, v) in values.iter().flatten() {
                lo = lo.min(*v);
                hi = hi.max(*v);
            }
        }
        Stack::Diverging => {
            let mut sums: std::collections::HashMap<usize, (f64, f64)> =
                std::collections::HashMap::new();
            for (i, v) in values.iter().flatten() {
                let s = sums.entry(*i).or_default();
                if *v >= 0.0 {
                    s.0 += v
                } else {
                    s.1 += v
                }
            }
            for (pos, neg) in sums.into_values() {
                hi = hi.max(pos);
                lo = lo.min(neg);
            }
        }
        Stack::Cumulative => {
            let mut running: std::collections::HashMap<usize, f64> =
                std::collections::HashMap::new();
            for series in values {
                for (i, v) in series {
                    let total = running.entry(*i).or_default();
                    *total += v;
                    lo = lo.min(*total);
                    hi = hi.max(*total);
                }
            }
        }
    }
    if !lo.is_finite() {
        return (0.0, 1.0);
    }
    if zero {
        lo = lo.min(0.0);
        hi = hi.max(0.0);
    }
    (lo, hi)
}

/// Every x position the visible series have, in x order: the category
/// positions, or the distinct (x, occurrence) pairs of a number / time axis.
fn positions_of(groups: &[(&SeriesKey, Vec<&DataPoint>)], cats: &[Position]) -> Vec<Position> {
    if !cats.is_empty() {
        return cats.to_vec();
    }
    let mut out: Vec<Position> = Vec::new();
    for p in groups.iter().flat_map(|(_, pts)| pts) {
        if !out.iter().any(|(x, n)| *x == p.x && *n == p.occurrence) {
            out.push((p.x.clone(), p.occurrence));
        }
    }
    out.sort_by(|a, b| {
        x_order(&a.0, a.1, cats)
            .total_cmp(&x_order(&b.0, b.1, cats))
            .then(a.1.cmp(&b.1))
    });
    out
}

#[allow(clippy::too_many_arguments)]
fn line_model(
    model: &mut ChartModel,
    visible: &[&DataPoint],
    all: &[DataPoint],
    series: &[SeriesInfo],
    filled: bool,
    stacked: bool,
    options: &ChartOptions,
    area: Rect<Local>,
    rtl: bool,
    faces: &Faces<'_>,
) {
    let cats = categories(all);
    let groups = by_series(visible, series, &cats);
    let positions = positions_of(&groups, &cats);
    let index = |p: &DataPoint| {
        positions
            .iter()
            .position(|(x, n)| *x == p.x && *n == p.occurrence)
            .unwrap_or(0)
    };
    // Trendlines (not on a stack), fitted before the scales so a forecast
    // widens them: a number x as it is, a date in days, a category by its
    // position from 1 (at its band's centre).
    let fits = if !stacked && super::trend::any(options) {
        let data = groups
            .iter()
            .map(|(key, pts)| {
                (
                    (*key).clone(),
                    slot_of(series, key),
                    pts.iter()
                        .filter_map(|p| Some((fit_x(&p.x, index(p)), p.y?)))
                        .collect(),
                )
            })
            .collect();
        super::trend::fits(options, data)
    } else {
        Vec::new()
    };
    // A number x axis takes the x axis' ends, step and log (and a forecast).
    let x = match x_scale(all) {
        Scale::Linear { min, max } => {
            let (min, max) = super::trend::widen_x(&fits, min, max);
            ticks::value_domain(min, max, 0.0, false, faces.labels.x_axis, false)
        }
        Scale::Time { min, max } => {
            let (lo, hi) =
                super::trend::widen_x(&fits, min as f64 / 86_400.0, max as f64 / 86_400.0);
            Scale::Time {
                // Out to whole seconds, past the rounding of the trip through days.
                min: (lo * 86_400.0 + 1e-3).floor() as i64,
                max: (hi * 86_400.0 - 1e-3).ceil() as i64,
            }
        }
        other => other,
    };
    // Each series' value at each position it has (a missing value is absent;
    // stacked, it adds nothing).
    let raw: Vec<Vec<(usize, f64)>> = groups
        .iter()
        .map(|(_, pts)| {
            pts.iter()
                .filter_map(|p| p.y.map(|y| (index(p), y)))
                .collect()
        })
        .collect();
    // A series on the secondary axis (`.secondary_axis`) takes its own scale
    // (its own stack too).
    let on2 = |key: &SeriesKey| options.secondary.contains(key);
    // A 100% stack draws each value's share of its position in its own stack.
    let percent = stacked && options.stack_percent;
    let values = if percent {
        let second: Vec<bool> = groups.iter().map(|(k, _)| on2(k)).collect();
        shares(&raw, &second, positions.len())
    } else {
        raw.clone()
    };
    let two = groups.iter().any(|(k, _)| on2(k));
    let extent = |second: bool, log: bool| {
        let side: Vec<Vec<(usize, f64)>> = groups
            .iter()
            .zip(&values)
            .filter(|((k, _), _)| on2(k) == second)
            .map(|(_, v)| v.clone())
            .collect();
        // A log axis has no zero for an area to reach down to.
        let (lo, hi) = value_extent(
            &side,
            if stacked {
                Stack::Cumulative
            } else {
                Stack::None
            },
            filled && !log,
        );
        let (lo, hi) = if percent {
            whole(lo, hi)
        } else {
            super::trend::widen_y(&fits, lo, hi, log, |k| on2(k) == second)
        };
        if options.point_labels && !percent {
            headroom(lo, hi, false)
        } else {
            (lo, hi)
        }
    };
    let (lo, hi) = extent(false, faces.labels.y_axis.log_base().is_some());
    let (top, bottom) = vertical_reserve(options, faces, true);
    let plot_top = area.origin.y + top;
    let plot_bottom = (area.origin.y + area.size.height - bottom).max(plot_top + 1.0);
    let y = ticks::value_domain(
        lo,
        hi,
        plot_bottom - plot_top,
        true,
        faces.labels.y_axis,
        true,
    );
    let y_ticks = ticks::ticks_with(&y, plot_bottom, plot_top, &faces.labels, Role::Value, true);
    let (y2, y2_ticks) = if two {
        let (lo, hi) = extent(true, faces.labels2.y_axis.log_base().is_some());
        let y2 = ticks::value_domain(
            lo,
            hi,
            plot_bottom - plot_top,
            true,
            faces.labels2.y_axis,
            true,
        );
        let ticks = ticks::ticks_with(
            &y2,
            plot_bottom,
            plot_top,
            &faces.labels2,
            Role::Value,
            true,
        );
        (y2, ticks)
    } else {
        (Scale::None, Vec::new())
    };
    let titles = value_titles(options, series, two);
    let gutter = gutter_width(&y_ticks, titles.0.is_some(), faces);
    let trailing = if two {
        gutter_width(&y2_ticks, titles.1.is_some(), faces)
    } else {
        PAD + 8.0
    };
    let plot = plot_rect_between(area, gutter, trailing, plot_top, plot_bottom, rtl);
    let scale_of = |key: &SeriesKey| if on2(key) { &y2 } else { &y };
    let (from, to) = x_range(plot, rtl);
    model.x_ticks = ticks::ticks_with(&x, from, to, &faces.labels, Role::X, false);
    model.y_ticks = y_ticks;
    if stacked {
        // Each series' edge runs through every position, at the running sum of
        // the series up to it (a missing value, or a position the series does
        // not have, adds nothing and reads as zero), so every band lies between
        // its neighbours' edges whatever the signs.
        let mut running = vec![0.0f64; positions.len()];
        let mut running2 = vec![0.0f64; positions.len()];
        for (((key, pts), vals), raws) in groups.iter().zip(&values).zip(&raw) {
            let slot = slot_of(series, key);
            let running = if on2(key) {
                &mut running2
            } else {
                &mut running
            };
            for (i, (px_value, occurrence)) in positions.iter().enumerate() {
                let Some(px) = x.map_at(px_value, *occurrence, from, to) else {
                    continue;
                };
                let v = vals.iter().find(|(j, _)| *j == i).map_or(0.0, |(_, v)| *v);
                let real = raws.iter().find(|(j, _)| *j == i).map_or(0.0, |(_, v)| *v);
                running[i] += v;
                let py = scale_of(key).map_value(running[i], plot_bottom, plot_top);
                let key = pts.iter().find(|p| index(p) == i).map_or_else(
                    || PointKey::new((*key).clone(), px_value.clone()).with_occurrence(*occurrence),
                    |p| p.key(),
                );
                model.marks.marks.push(Mark {
                    key,
                    value: real,
                    share: percent.then(|| v.abs()),
                    size: None,
                    shape: MarkShape::Vertex(Point::new(px, py)),
                    slot,
                    after_gap: false,
                });
            }
        }
    } else {
        for (key, pts) in &groups {
            let slot = slot_of(series, key);
            let mut gap = false;
            for p in pts {
                let (Some(v), Some(px)) = (p.y, x.map_at(&p.x, p.occurrence, from, to)) else {
                    // A missing value: the line breaks before the next point.
                    gap = true;
                    continue;
                };
                let py = scale_of(key).map_value(v, plot_bottom, plot_top);
                model.marks.marks.push(Mark {
                    key: p.key(),
                    value: v,
                    share: None,
                    size: None,
                    shape: MarkShape::Vertex(Point::new(px, py)),
                    slot,
                    after_gap: gap,
                });
                gap = false;
            }
        }
    }
    let n = positions.len().max(1) as f32;
    let category = matches!(x, Scale::Category { .. });
    model.trends = super::trend::place(
        fits,
        |key, t, v| {
            let px = if category {
                from + (to - from) * ((t as f32 - 0.5) / n)
            } else if matches!(x, Scale::Time { .. }) {
                x.map_value(t * 86_400.0, from, to)
            } else {
                x.map_value(t, from, to)
            };
            Point::new(px, scale_of(key).map_value(v, plot_bottom, plot_top))
        },
        plot,
        faces.labels.measure,
        &faces.labels.locale,
        LABEL_OFFSET,
    );
    model.x = x;
    model.y = y;
    model.y2 = y2;
    model.y2_ticks = y2_ticks;
    model.plot = plot;
}

/// A point's x for a trendline fit: a number as it is, a date in days, a
/// category by its position (`index`) from 1.
fn fit_x(x: &XValue, index: usize) -> f64 {
    match x {
        XValue::Number(v) => *v,
        XValue::Date(_) | XValue::DateTime(_) => seconds(x).map_or(0.0, |s| s as f64 / 86_400.0),
        _ => (index + 1) as f64,
    }
}

/// The value-axis gutter: the widest tick label, the room beside it, the axis title.
fn gutter_width(value_ticks: &[Tick], titled: bool, faces: &Faces<'_>) -> f32 {
    let widest = value_ticks
        .iter()
        .map(|t| (faces.labels.measure)(&t.label).width)
        .fold(0.0, f32::max);
    let mut gutter = PAD + widest + LABEL_OFFSET;
    if titled {
        gutter += (faces.labels.measure)("0").height + PAD;
    }
    gutter
}

/// The value axes' titles (primary, secondary). With a secondary axis both
/// are titled — the app's own title, else its axis' visible series' names —
/// so a chart never hides that it has two scales; without one, the app's y
/// title alone.
pub(crate) fn value_titles(
    options: &ChartOptions,
    series: &[SeriesInfo],
    two: bool,
) -> (Option<String>, Option<String>) {
    if !two {
        return (options.y_label.as_deref().map(str::to_string), None);
    }
    let separator = crate::bundled_i18n::tr!("chart-list-separator").into_owned();
    let names = |second: bool| {
        series
            .iter()
            .filter(|s| !s.hidden && options.secondary.contains(&s.key) == second)
            .map(|s| s.label.to_string())
            .collect::<Vec<_>>()
            .join(&separator)
    };
    (
        Some(
            options
                .y_label
                .as_deref()
                .map_or_else(|| names(false), str::to_string),
        ),
        Some(
            options
                .y2_label
                .as_deref()
                .map_or_else(|| names(true), str::to_string),
        ),
    )
}

/// The plot rect: the gutter at the leading edge (mirrored in RTL), `PAD` + an
/// end-dot's room at the trailing edge.
fn plot_rect(area: Rect<Local>, gutter: f32, top: f32, bottom: f32, rtl: bool) -> Rect<Local> {
    plot_rect_between(area, gutter, PAD + 8.0, top, bottom, rtl)
}

/// [`plot_rect`] with a `trailing` gutter (the secondary value axis').
fn plot_rect_between(
    area: Rect<Local>,
    gutter: f32,
    trailing: f32,
    top: f32,
    bottom: f32,
    rtl: bool,
) -> Rect<Local> {
    let ltr = Rect::new(
        area.origin.x + gutter,
        top,
        (area.size.width - gutter - trailing).max(1.0),
        bottom - top,
    );
    placed(ltr, area, rtl)
}

/// The x pixel range of `plot`, right→left in RTL.
fn x_range(plot: Rect<Local>, rtl: bool) -> (f32, f32) {
    let (l, r) = (plot.origin.x, plot.origin.x + plot.size.width);
    if rtl {
        (r, l)
    } else {
        (l, r)
    }
}

/// A bar chart's categories: the distinct x positions (each occurrence of a
/// repeated x a position of its own), labelled through the x format.
fn bar_categories(all: &[DataPoint], faces: &Faces<'_>) -> (Vec<Position>, Vec<Rc<str>>) {
    let mut xs: Vec<Position> = Vec::new();
    for p in all.iter().filter(|p| super::data::has_place(&p.x)) {
        if !xs.iter().any(|(x, n)| *x == p.x && *n == p.occurrence) {
            xs.push((p.x.clone(), p.occurrence));
        }
    }
    if !matches!(xs.first(), Some((XValue::Category(_), _))) {
        xs.sort_by(|a, b| {
            x_order(&a.0, a.1, &[])
                .total_cmp(&x_order(&b.0, b.1, &[]))
                .then(a.1.cmp(&b.1))
        });
    }
    let labels = xs
        .iter()
        .map(|(x, _)| Rc::from(ticks::x_label(&faces.labels, x)))
        .collect();
    (xs, labels)
}

#[allow(clippy::too_many_arguments)]
fn bar_model(
    model: &mut ChartModel,
    visible: &[&DataPoint],
    all: &[DataPoint],
    series: &[SeriesInfo],
    horizontal: bool,
    stacked: bool,
    options: &ChartOptions,
    area: Rect<Local>,
    rtl: bool,
    faces: &Faces<'_>,
    default: SeriesKind,
) {
    let (xs, labels) = bar_categories(all, faces);
    let index = |p: &DataPoint| {
        xs.iter()
            .position(|(x, n)| *x == p.x && *n == p.occurrence)
            .unwrap_or(0)
    };
    let cats_scale = Scale::Category {
        labels: labels.clone(),
        positions: xs.clone(),
    };
    // Combo: a series drawn as a line or an area (`.series_as`) is no bar.
    let kind_of = |key: &SeriesKey| {
        options
            .series_kinds
            .iter()
            .find(|(s, _)| s == key)
            .map_or(default, |(_, k)| *k)
    };
    let lines: Vec<(&SeriesKey, Vec<&DataPoint>)> = series
        .iter()
        .filter(|s| !s.hidden && kind_of(&s.key) != SeriesKind::Bar)
        .map(|s| {
            let mut pts: Vec<&DataPoint> = visible
                .iter()
                .copied()
                .filter(|p| p.series == s.key)
                .collect();
            pts.sort_by_key(|p| index(p));
            (&s.key, pts)
        })
        .filter(|(_, pts)| !pts.is_empty())
        .collect();
    // Group by series with x in category order; a missing value is no bar
    // (its category keeps its band).
    let mut groups: Vec<(&SeriesKey, Vec<(&DataPoint, f64)>)> = Vec::new();
    for s in series
        .iter()
        .filter(|s| !s.hidden && kind_of(&s.key) == SeriesKind::Bar)
    {
        let mut pts: Vec<(&DataPoint, f64)> = visible
            .iter()
            .copied()
            .filter(|p| p.series == s.key)
            .filter_map(|p| p.y.map(|y| (p, y)))
            .collect();
        if pts.is_empty() {
            continue;
        }
        pts.sort_by_key(|(p, _)| index(p));
        groups.push((&pts[0].0.series, pts));
    }
    // A series on the secondary axis (`.secondary_axis`, a vertical chart's)
    // takes its own scale (and its own stack).
    let on2 = |key: &SeriesKey| !horizontal && options.secondary.contains(key);
    // A 100% stack draws each value's share of its category (of the sizes) in
    // its own stack.
    let percent = stacked && options.stack_percent;
    let mut sizes = [vec![0.0f64; xs.len()], vec![0.0f64; xs.len()]];
    for (key, pts) in &groups {
        for (p, y) in pts {
            sizes[usize::from(on2(key))][index(p)] += y.abs();
        }
    }
    let drawn = |p: &DataPoint, y: f64| {
        let size = sizes[usize::from(on2(&p.series))][index(p)];
        if percent && size > 0.0 {
            y / size
        } else {
            y
        }
    };
    let two = groups.iter().any(|(k, _)| on2(k)) || lines.iter().any(|(k, _)| on2(k));
    // Trendlines (not on a stack), fitted before the value scale so it holds
    // them: each series over its categories' positions from 1.
    let fits = if !stacked && super::trend::any(options) {
        let data = groups
            .iter()
            .map(|(key, pts)| {
                (
                    (*key).clone(),
                    slot_of(series, key),
                    pts.iter()
                        .map(|(p, y)| ((index(p) + 1) as f64, *y))
                        .collect(),
                )
            })
            .chain(lines.iter().map(|(key, pts)| {
                (
                    (*key).clone(),
                    slot_of(series, key),
                    pts.iter()
                        .filter_map(|p| Some(((index(p) + 1) as f64, p.y?)))
                        .collect(),
                )
            }))
            .collect();
        super::trend::fits(options, data)
    } else {
        Vec::new()
    };
    let extent = |second: bool, log: bool| {
        let values: Vec<Vec<(usize, f64)>> = groups
            .iter()
            .filter(|(k, _)| on2(k) == second)
            .map(|(_, pts)| pts.iter().map(|(p, y)| (index(p), drawn(p, *y))).collect())
            .collect();
        let (lo, hi) = value_extent(
            &values,
            if stacked {
                Stack::Diverging
            } else {
                Stack::None
            },
            !log,
        );
        // Shares are the stack's alone: a line over it, or an axis with no bar
        // on it, keeps its own values.
        let percent = percent && !values.is_empty();
        let (lo, hi) = if percent { whole(lo, hi) } else { (lo, hi) };
        // The value axis holds the combo's lines on it too (an area's baseline).
        let line_values: Vec<Vec<(usize, f64)>> = lines
            .iter()
            .filter(|(k, _)| on2(k) == second)
            .map(|(_, pts)| pts.iter().filter_map(|p| Some((index(p), p.y?))).collect())
            .collect();
        let (lo, hi) = if line_values.iter().all(Vec::is_empty) {
            (lo, hi)
        } else {
            let (l, h) = value_extent(&line_values, Stack::None, false);
            if values.iter().all(Vec::is_empty) {
                (l.min(0.0), h.max(0.0))
            } else {
                (lo.min(l), hi.max(h))
            }
        };
        let (lo, hi) = if percent {
            (lo, hi)
        } else {
            super::trend::widen_y(&fits, lo, hi, log, |k| on2(k) == second)
        };
        if options.point_labels && !percent {
            headroom(lo, hi, true)
        } else {
            (lo, hi)
        }
    };
    let (lo, hi) = extent(false, faces.labels.y_axis.log_base().is_some());
    let (top, bottom) = vertical_reserve(options, faces, true);
    let plot_top = area.origin.y + top;
    let plot_bottom = (area.origin.y + area.size.height - bottom).max(plot_top + 1.0);
    let (value_scale, value_ticks, plot, band_from, band_to, val_from, val_to);
    let (mut value_scale2, mut value_ticks2) = (Scale::None, Vec::new());
    if horizontal {
        let widest = labels
            .iter()
            .map(|l| (faces.labels.measure)(l).width)
            .fold(0.0, f32::max)
            .min(area.size.width * 0.4);
        let mut gutter = PAD + widest + LABEL_OFFSET;
        if options.y_label.is_some() {
            gutter += (faces.labels.measure)("0").height + PAD;
        }
        plot = plot_rect(area, gutter, plot_top, plot_bottom, rtl);
        let (vf, vt) = x_range(plot, rtl);
        value_scale =
            ticks::value_domain(lo, hi, plot.size.width, false, faces.labels.y_axis, true);
        value_ticks = ticks::ticks_with(&value_scale, vf, vt, &faces.labels, Role::Value, false);
        (band_from, band_to, val_from, val_to) =
            (plot.origin.y, plot.origin.y + plot.size.height, vf, vt);
        model.x = value_scale.clone();
        model.y = cats_scale.clone();
        model.x_ticks = value_ticks;
        model.y_ticks = ticks::ticks_with(
            &cats_scale,
            band_from,
            band_to,
            &faces.labels,
            Role::X,
            true,
        );
    } else {
        value_scale = ticks::value_domain(
            lo,
            hi,
            plot_bottom - plot_top,
            true,
            faces.labels.y_axis,
            true,
        );
        value_ticks = ticks::ticks_with(
            &value_scale,
            plot_bottom,
            plot_top,
            &faces.labels,
            Role::Value,
            true,
        );
        if two {
            let (lo, hi) = extent(true, faces.labels2.y_axis.log_base().is_some());
            value_scale2 = ticks::value_domain(
                lo,
                hi,
                plot_bottom - plot_top,
                true,
                faces.labels2.y_axis,
                true,
            );
            value_ticks2 = ticks::ticks_with(
                &value_scale2,
                plot_bottom,
                plot_top,
                &faces.labels2,
                Role::Value,
                true,
            );
        }
        let titles = value_titles(options, series, two);
        let gutter = gutter_width(&value_ticks, titles.0.is_some(), faces);
        let trailing = if two {
            gutter_width(&value_ticks2, titles.1.is_some(), faces)
        } else {
            PAD + 8.0
        };
        plot = plot_rect_between(area, gutter, trailing, plot_top, plot_bottom, rtl);
        let (bf, bt) = x_range(plot, rtl);
        (band_from, band_to, val_from, val_to) = (bf, bt, plot_bottom, plot_top);
        model.x = cats_scale.clone();
        model.y = value_scale.clone();
        model.x_ticks = ticks::ticks_with(
            &cats_scale,
            band_from,
            band_to,
            &faces.labels,
            Role::X,
            false,
        );
        model.y_ticks = value_ticks;
        model.y2 = value_scale2.clone();
        model.y2_ticks = value_ticks2;
    }
    model.plot = plot;
    let n = xs.len().max(1);
    let band = (band_to - band_from).abs() / n as f32;
    let dir = if band_to >= band_from { 1.0 } else { -1.0 };
    let s = groups.len().max(1) as f32;
    let fill = band * BAND_FILL;
    let (thickness, gap) = if stacked || s == 1.0 {
        (fill.clamp(1.0, MAX_BAR), 2.0)
    } else {
        // Side by side inside the band: a band with no room for 1 px bars 2 px
        // apart gives up the gaps, then the bars' width, never its neighbour's.
        let gap = ((fill - s) / (s - 1.0)).clamp(0.0, 2.0);
        (((fill - (s - 1.0) * gap) / s).min(MAX_BAR), gap)
    };
    let scale_of = |key: &SeriesKey| {
        if on2(key) {
            &value_scale2
        } else {
            &value_scale
        }
    };
    let zero_of =
        |key: &SeriesKey| scale_of(key).map_value(baseline_value(scale_of(key)), val_from, val_to);
    // A bar beyond an axis end stops at the plot's edge.
    let (v_min, v_max) = (val_from.min(val_to), val_from.max(val_to));
    let rect = |b_lo: f32, b_hi: f32, v_a: f32, v_b: f32| -> Rect<Local> {
        let (bl, bh) = (b_lo.min(b_hi), b_lo.max(b_hi));
        let (vl, vh) = (
            v_a.min(v_b).clamp(v_min, v_max),
            v_a.max(v_b).clamp(v_min, v_max),
        );
        if horizontal {
            Rect::new(vl, bl, vh - vl, bh - bl)
        } else {
            Rect::new(bl, vl, bh - bl, vh - vl)
        }
    };
    let mut stack: Vec<(f64, f64)> = vec![(0.0, 0.0); n];
    let mut stack2: Vec<(f64, f64)> = vec![(0.0, 0.0); n];
    for (j, (key, pts)) in groups.iter().enumerate() {
        let slot = slot_of(series, key);
        let (value_scale, zero) = (scale_of(key), zero_of(key));
        let stack = if on2(key) { &mut stack2 } else { &mut stack };
        for &(p, real) in pts {
            let i = index(p);
            let y = drawn(p, real);
            let centre = band_from + dir * band * (i as f32 + 0.5);
            let (b_lo, b_hi) = if stacked {
                (centre - thickness * 0.5, centre + thickness * 0.5)
            } else {
                let group = s * thickness + (s - 1.0) * gap;
                let start = centre - dir * group * 0.5 + dir * j as f32 * (thickness + gap);
                (start, start + dir * thickness)
            };
            let (v_a, v_b) = if stacked {
                let total = if y >= 0.0 {
                    &mut stack[i].0
                } else {
                    &mut stack[i].1
                };
                let from_v = *total;
                *total += y;
                let a = value_scale.map_value(from_v, val_from, val_to);
                let b = value_scale.map_value(*total, val_from, val_to);
                // The surface gap: a segment that does not touch the baseline
                // starts `gap` further out.
                let a = if from_v != 0.0 {
                    a + (b - a).signum() * gap.min((b - a).abs())
                } else {
                    a
                };
                (a, b)
            } else {
                (zero, value_scale.map_value(y, val_from, val_to))
            };
            model.marks.marks.push(Mark {
                key: p.key(),
                value: real,
                share: percent.then(|| y.abs()),
                size: None,
                shape: MarkShape::Rect(rect(b_lo, b_hi, v_a, v_b)),
                slot,
                after_gap: false,
            });
        }
    }
    // The combo's lines: a vertex at each category's centre, over the bars;
    // a missing value breaks the line.
    for (key, pts) in &lines {
        let slot = slot_of(series, key);
        let mut gap = false;
        for p in pts {
            let Some(v) = p.y else {
                gap = true;
                continue;
            };
            let centre = band_from + dir * band * (index(p) as f32 + 0.5);
            let at = scale_of(key)
                .map_value(v, val_from, val_to)
                .clamp(v_min, v_max);
            let vertex = if horizontal {
                Point::new(at, centre)
            } else {
                Point::new(centre, at)
            };
            model.marks.marks.push(Mark {
                key: p.key(),
                value: v,
                share: None,
                size: None,
                shape: MarkShape::Vertex(vertex),
                slot,
                after_gap: gap,
            });
            gap = false;
        }
    }
    // The trendlines, at the bands' centres.
    model.trends = super::trend::place(
        fits,
        |key, t, v| {
            let (b, w) = (
                band_from + dir * band * (t as f32 - 0.5),
                scale_of(key).map_value(v, val_from, val_to),
            );
            if horizontal {
                Point::new(w, b)
            } else {
                Point::new(b, w)
            }
        },
        plot,
        faces.labels.measure,
        &faces.labels.locale,
        LABEL_OFFSET,
    );
}

/// Point labels' room: the value extent widened by a tenth of its range at
/// its data ends, so a label at the highest or lowest point fits in the plot
/// (a bar's zero side stays at zero).
pub(crate) fn headroom(lo: f64, hi: f64, bars: bool) -> (f64, f64) {
    let pad = (hi - lo).abs().max(f64::EPSILON) * 0.1;
    if bars {
        (
            if lo < 0.0 { lo - pad } else { lo },
            if hi > 0.0 { hi + pad } else { hi },
        )
    } else {
        (lo - pad, hi + pad)
    }
}

/// Each value's share of its position: the value over the sum of the sizes
/// of every value there in its stack (a 100% stack; `second`: which series
/// stack on the secondary axis).
fn shares(
    values: &[Vec<(usize, f64)>],
    second: &[bool],
    positions: usize,
) -> Vec<Vec<(usize, f64)>> {
    let mut sizes = [vec![0.0f64; positions], vec![0.0f64; positions]];
    for (series, second) in values.iter().zip(second) {
        for (i, v) in series {
            sizes[usize::from(*second)][*i] += v.abs();
        }
    }
    values
        .iter()
        .zip(second)
        .map(|(series, second)| {
            let sizes = &sizes[usize::from(*second)];
            series
                .iter()
                .map(|(i, v)| (*i, if sizes[*i] > 0.0 { v / sizes[*i] } else { 0.0 }))
                .collect()
        })
        .collect()
}

/// A 100% stack's extent: the whole, above (and below, when a share is
/// negative) the baseline.
fn whole(lo: f64, hi: f64) -> (f64, f64) {
    (
        if lo < -1e-9 { -1.0 } else { 0.0 },
        if hi > 1e-9 { 1.0 } else { 0.0 },
    )
}

/// Where a bar or area grows from: zero, or the axis end nearest it when the
/// domain does not hold it (a log axis: its start).
fn baseline_value(scale: &Scale) -> f64 {
    match scale {
        Scale::Linear { min, max } => 0.0f64.clamp(*min, *max),
        Scale::Log { min, .. } => *min,
        _ => 0.0,
    }
}

fn sparkline_model(
    model: &mut ChartModel,
    visible: &[&DataPoint],
    series: &[SeriesInfo],
    bars: bool,
    area: Rect<Local>,
    rtl: bool,
) {
    let all: Vec<DataPoint> = visible.iter().map(|p| (*p).clone()).collect();
    let cats = categories(&all);
    let groups = by_series(visible, series, &cats);
    let values: Vec<Vec<(usize, f64)>> = groups
        .iter()
        .map(|(_, pts)| {
            pts.iter()
                .enumerate()
                .filter_map(|(i, p)| p.y.map(|y| (i, y)))
                .collect()
        })
        .collect();
    let (lo, hi) = value_extent(&values, Stack::None, bars);
    let (lo, hi) = if hi > lo {
        (lo, hi)
    } else {
        (lo - 1.0, hi + 1.0)
    };
    let inset = 6.0; // the end dot and its ring
    let plot = Rect::new(
        area.origin.x + inset,
        area.origin.y + 3.0,
        (area.size.width - 2.0 * inset).max(1.0),
        (area.size.height - 6.0).max(1.0),
    );
    let (from, to) = x_range(plot, rtl);
    let (bottom, top) = (plot.origin.y + plot.size.height, plot.origin.y);
    let y = Scale::Linear { min: lo, max: hi };
    let n = groups.first().map_or(0, |g| g.1.len()).max(1);
    let x = if bars {
        let labels: Vec<Rc<str>> = (0..n).map(|i| Rc::from(i.to_string())).collect();
        let positions = (0..n).map(|i| (XValue::Number(i as f64), 0)).collect();
        Scale::Category { labels, positions }
    } else {
        x_scale(&all)
    };
    for (key, pts) in &groups {
        let slot = slot_of(series, key);
        let mut gap = false;
        for (i, p) in pts.iter().enumerate() {
            // A missing value: no bar, and the line breaks before the next point.
            let Some(v) = p.y else {
                gap = true;
                continue;
            };
            let shape = if bars {
                let band = plot.size.width / n as f32;
                let t = (band * BAND_FILL).clamp(1.0, MAX_BAR);
                let c = super::scale::band_centre(i, n, from, to);
                let (a, b) = (
                    y.map_value(lo.max(0.0).min(hi), bottom, top),
                    y.map_value(v, bottom, top),
                );
                MarkShape::Rect(Rect::new(c - t * 0.5, a.min(b), t, (a - b).abs().max(1.0)))
            } else {
                let Some(px) = x.map_at(&p.x, p.occurrence, from, to) else {
                    continue;
                };
                MarkShape::Vertex(Point::new(px, y.map_value(v, bottom, top)))
            };
            model.marks.marks.push(Mark {
                key: p.key(),
                value: v,
                share: None,
                size: None,
                shape,
                slot,
                after_gap: gap && !bars,
            });
            gap = false;
        }
    }
    model.x = x;
    model.y = y;
    model.plot = plot;
}

// ── paint ───────────────────────────────────────────────────────────────────

/// Largest-Triangle-Three-Buckets: at most `threshold` of `pts`, keeping the
/// first and last and, per bucket, the point that spans the largest triangle.
pub(crate) fn lttb(pts: &[(f32, f32)], threshold: usize) -> Vec<(f32, f32)> {
    let n = pts.len();
    if threshold >= n || threshold < 3 {
        return pts.to_vec();
    }
    let mut out = Vec::with_capacity(threshold);
    out.push(pts[0]);
    let every = (n - 2) as f64 / (threshold - 2) as f64;
    let mut a = 0usize;
    for i in 0..threshold - 2 {
        let start = (i as f64 * every) as usize + 1;
        let end = (((i + 1) as f64 * every) as usize + 1).min(n - 1);
        let next_end = (((i + 2) as f64 * every) as usize + 1).min(n);
        let (mut ax, mut ay, mut count) = (0.0f64, 0.0f64, 0.0f64);
        for p in &pts[end..next_end.max(end + 1).min(n)] {
            ax += f64::from(p.0);
            ay += f64::from(p.1);
            count += 1.0;
        }
        let (avg_x, avg_y) = (ax / count.max(1.0), ay / count.max(1.0));
        let (px, py) = (f64::from(pts[a].0), f64::from(pts[a].1));
        let mut best = start;
        let mut best_area = -1.0;
        for (k, p) in pts.iter().enumerate().take(end.max(start + 1)).skip(start) {
            let area =
                ((px - avg_x) * (f64::from(p.1) - py) - (px - f64::from(p.0)) * (avg_y - py)).abs();
            if area > best_area {
                best_area = area;
                best = k;
            }
        }
        out.push(pts[best]);
        a = best;
    }
    out.push(pts[n - 1]);
    out
}

/// The resolved inks a cartesian paint uses.
struct Inks {
    grid: Color,
    grid_thickness: f32,
    axis: Color,
    axis_thickness: f32,
    label: Color,
    label_face: f32,
    ground: Color,
    series: Vec<(usize, Color)>,
    line: f32,
    dot: f32,
    radius: f32,
}

impl Inks {
    fn of(chart: &Chart, model: &ChartModel, ctx: &LocalPaintCtx<'_, '_>) -> Self {
        let theme = ctx.app_theme();
        let spacing = &ctx.theme.spacing;
        let grid = chart.parts.grid.as_ref();
        let axis = chart.parts.axis.as_ref();
        let label = chart.parts.label.as_ref();
        let muted = openapp_style::defaults::muted_ink(theme, openapp_style::GroundRole::Surface);
        let mut slots: Vec<usize> = model.marks.marks.iter().map(|m| m.slot).collect();
        slots.extend(model.series.iter().map(|s| s.slot));
        slots.sort_unstable();
        slots.dedup();
        Self {
            grid: grid.map_or_else(
                || openapp_style::defaults::rule(theme),
                |g| g.resolve_color(openapp_style::defaults::rule(theme), theme),
            ),
            grid_thickness: grid.map_or(1.0, |g| g.resolve_thickness(1.0)),
            axis: axis.map_or_else(
                || openapp_style::defaults::border(theme),
                |a| a.resolve_color(openapp_style::defaults::border(theme), theme),
            ),
            axis_thickness: axis.map_or(1.0, |a| a.resolve_thickness(1.0)),
            label: label.map_or_else(|| muted.resolve(theme), |l| l.resolve_color(muted, theme)),
            label_face: label_face(chart, ctx.theme),
            ground: theme.background,
            series: slots
                .into_iter()
                .map(|s| (s, super::palette::series_color(theme, s)))
                .collect(),
            line: spacing.xs,
            dot: spacing.sm,
            radius: spacing.sm,
        }
    }

    fn color(&self, slot: usize) -> Color {
        self.series
            .iter()
            .find(|(s, _)| *s == slot)
            .map_or(self.label, |(_, c)| *c)
    }
}

/// The tick-label face: the label part's font size, else the caption step —
/// under the reading scale once (the crate's one part-size resolver).
pub(crate) fn label_face(chart: &Chart, cascade: &ComputedStyle) -> f32 {
    crate::typography::part_font_size(cascade, cascade.type_scale.caption, |inherited| {
        chart.parts.label.as_ref().map_or(inherited, |l| {
            l.resolve_font_size(inherited, &cascade.type_scale)
        })
    })
}

/// The title face: the title step under the reading scale.
pub(crate) fn title_face(cascade: &ComputedStyle) -> f32 {
    crate::typography::font_size(cascade, cascade.type_scale.title, None)
}

fn solid(c: Color) -> Paint<Local> {
    Paint::Solid(c)
}

/// A hairline `thickness` thick across `run`, centred on `at`, its near edge on
/// a whole device pixel (the snap a mounted `PaintCtx::snap_fill_rect` gives).
fn hairline(
    ctx: &LocalPaintCtx<'_, '_>,
    horizontal: bool,
    at: f32,
    from: f32,
    length: f32,
    thickness: f32,
) -> Rect<Local> {
    let scale = ctx.scale_factor;
    let (edge, t) = openapp_paint::snap::snap_fill_extent(at - thickness * 0.5, thickness, scale);
    if horizontal {
        Rect::new(from, edge, length, t)
    } else {
        Rect::new(edge, from, t, length)
    }
}

/// A rect with its corners on the `end` side rounded by `radius`.
fn bar_path(r: Rect<Local>, radius: f32, end: End) -> Path<Local> {
    let (x, y, w, h) = (r.origin.x, r.origin.y, r.size.width, r.size.height);
    let k = radius.min(w * 0.5).min(h * 0.5).max(0.0);
    let (tl, tr, br, bl) = match end {
        End::Top => (k, k, 0.0, 0.0),
        End::Bottom => (0.0, 0.0, k, k),
        End::Left => (k, 0.0, 0.0, k),
        End::Right => (0.0, k, k, 0.0),
        End::None => (0.0, 0.0, 0.0, 0.0),
    };
    let p = Point::<Local>::new;
    PathBuilder::new()
        .move_to(p(x + tl, y))
        .line_to(p(x + w - tr, y))
        .quad_to(p(x + w, y), p(x + w, y + tr))
        .line_to(p(x + w, y + h - br))
        .quad_to(p(x + w, y + h), p(x + w - br, y + h))
        .line_to(p(x + bl, y + h))
        .quad_to(p(x, y + h), p(x, y + h - bl))
        .line_to(p(x, y + tl))
        .quad_to(p(x, y), p(x + tl, y))
        .close()
        .build()
}

/// Which end of a bar is its data end.
#[derive(Clone, Copy)]
enum End {
    Top,
    Bottom,
    Left,
    Right,
    None,
}

/// Draw a label in `area`, its cap band placed by the one helper
/// (`Paragraph::origin_in`) at the physical `alignment`. A label wider than
/// `area` is cut there, with an ellipsis.
fn draw_label(
    ctx: &mut LocalPaintCtx<'_, '_>,
    text: &str,
    face: f32,
    ink: Color,
    area: Rect<Local>,
    alignment: Alignment,
) {
    let para = crate::typography::fitted_paragraph(
        ctx.theme,
        ctx.direction,
        text,
        face,
        ink,
        area.size.width,
    );
    let origin = para.origin_in(area, TextBox::CapBand, alignment);
    ctx.painter.draw_paragraph(&para.recorded(), origin);
}

/// Paint axes, grid, ticks and the cartesian marks.
pub(crate) fn paint(
    chart: &Chart,
    model: &ChartModel,
    ctx: &mut LocalPaintCtx<'_, '_>,
    bounds: Rect<Local>,
) {
    paint_axes(chart, model, ctx, bounds);
    let inks = Inks::of(chart, model, ctx);
    paint_marks(chart, model, ctx, &inks, (bounds.origin.x, bounds.origin.y));
    paint_trends(model, ctx, &inks, bounds);
    paint_point_labels(chart, model, ctx, bounds);
}

/// The trendlines: dashed, in their series' colour, over the marks, inside
/// the plot.
fn paint_trends(
    model: &ChartModel,
    ctx: &mut LocalPaintCtx<'_, '_>,
    inks: &Inks,
    bounds: Rect<Local>,
) {
    if model.trends.is_empty() {
        return;
    }
    let stroke = Stroke::default()
        .with_width(inks.line)
        .with_cap(StrokeCap::Butt)
        .with_join(StrokeJoin::Round)
        .with_pattern(StrokePattern::Dashed);
    let plot = Rect::<Local>::new(
        bounds.origin.x + model.plot.origin.x,
        bounds.origin.y + model.plot.origin.y,
        model.plot.size.width,
        model.plot.size.height,
    );
    ctx.painter.save();
    ctx.painter.clip_rect(plot);
    for t in &model.trends {
        let mut at = t
            .path
            .iter()
            .map(|p| Point::<Local>::new(bounds.origin.x + p.x, bounds.origin.y + p.y));
        let Some(first) = at.next() else { continue };
        let path = at
            .fold(PathBuilder::new().move_to(first), |b, p| b.line_to(p))
            .build();
        ctx.painter
            .stroke_path(&path, &solid(inks.color(t.slot)), &stroke);
    }
    ctx.painter.restore();
    // The equations and R², in the label ink (text never wears a series hue).
    let ink = super::palette::label_ink(ctx.app_theme());
    for (rect, text) in model.trends.iter().flat_map(|t| &t.labels) {
        let area = Rect::<Local>::new(
            bounds.origin.x + rect.origin.x,
            bounds.origin.y + rect.origin.y,
            rect.size.width,
            rect.size.height,
        );
        let para = crate::typography::shared_paragraph(
            ctx.theme,
            ctx.direction,
            text,
            inks.label_face,
            ink,
        );
        let origin = para.origin_in(area, TextBox::Advance, Alignment::Center);
        ctx.painter.draw_paragraph(&para.recorded(), origin);
    }
}

/// The trendlines of a frame another chart kind paints (scatter).
pub(crate) fn paint_trends_of(
    chart: &Chart,
    model: &ChartModel,
    ctx: &mut LocalPaintCtx<'_, '_>,
    bounds: Rect<Local>,
) {
    let inks = Inks::of(chart, model, ctx);
    paint_trends(model, ctx, &inks, bounds);
}

/// A connected scatter's lines: each series' dots joined in data order (a
/// missing value breaks the path), under the dots, inside the plot.
pub(crate) fn paint_connections(
    chart: &Chart,
    model: &ChartModel,
    ctx: &mut LocalPaintCtx<'_, '_>,
    bounds: Rect<Local>,
) {
    let paths = chart.cartesian.connected.borrow();
    if paths.is_empty() {
        return;
    }
    let inks = Inks::of(chart, model, ctx);
    let centres: std::collections::HashMap<&PointKey, Point<Local>> = model
        .marks
        .marks
        .iter()
        .filter_map(|m| {
            if let MarkShape::Circle { center, .. } = m.shape {
                Some((
                    &m.key,
                    Point::new(bounds.origin.x + center.x, bounds.origin.y + center.y),
                ))
            } else {
                None
            }
        })
        .collect();
    let stroke = Stroke::default()
        .with_width(inks.line)
        .with_cap(StrokeCap::Round)
        .with_join(StrokeJoin::Round)
        .with_pattern(StrokePattern::Solid);
    let plot = Rect::<Local>::new(
        bounds.origin.x + model.plot.origin.x,
        bounds.origin.y + model.plot.origin.y,
        model.plot.size.width,
        model.plot.size.height,
    );
    ctx.painter.save();
    ctx.painter.clip_rect(plot);
    for (slot, keys) in paths.iter() {
        // A run: consecutive points with a value (a hidden series has none).
        for run in keys.split(|k| k.as_ref().is_none_or(|k| !centres.contains_key(k))) {
            if run.len() < 2 {
                continue;
            }
            let mut at = run
                .iter()
                .filter_map(|k| k.as_ref().and_then(|k| centres.get(k)));
            let Some(first) = at.next() else { continue };
            let path = at
                .fold(PathBuilder::new().move_to(*first), |b, p| b.line_to(*p))
                .build();
            ctx.painter
                .stroke_path(&path, &solid(inks.color(*slot)), &stroke);
        }
    }
    ctx.painter.restore();
}

/// `inner` lies wholly inside `outer`.
fn holds(outer: Rect<Local>, inner: Rect<Local>) -> bool {
    inner.origin.x >= outer.origin.x
        && inner.origin.y >= outer.origin.y
        && inner.origin.x + inner.size.width <= outer.origin.x + outer.size.width
        && inner.origin.y + inner.size.height <= outer.origin.y + outer.size.height
}

fn overlaps(a: Rect<Local>, b: Rect<Local>) -> bool {
    a.origin.x < b.origin.x + b.size.width
        && b.origin.x < a.origin.x + a.size.width
        && a.origin.y < b.origin.y + b.size.height
        && b.origin.y < a.origin.y + a.size.height
}

/// Whether the segment `a`–`b` passes through `r` (Liang–Barsky).
fn crosses(r: Rect<Local>, a: (f32, f32), b: (f32, f32)) -> bool {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for (p, q) in [
        (-dx, a.0 - r.origin.x),
        (dx, r.origin.x + r.size.width - a.0),
        (-dy, a.1 - r.origin.y),
        (dy, r.origin.y + r.size.height - a.1),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return false;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                if t > t1 {
                    return false;
                }
                t0 = t0.max(t);
            } else {
                if t < t0 {
                    return false;
                }
                t1 = t1.min(t);
            }
        }
    }
    true
}

/// What a point label must keep clear of: a mark's box (with its mark's
/// index) or a line segment.
enum Obstacle {
    Mark(usize, Rect<Local>),
    Segment((f32, f32), (f32, f32)),
}

impl Obstacle {
    fn bounds(&self) -> Rect<Local> {
        match *self {
            Self::Mark(_, r) => r,
            Self::Segment(a, b) => Rect::new(
                a.0.min(b.0),
                a.1.min(b.1),
                (a.0 - b.0).abs(),
                (a.1 - b.1).abs(),
            ),
        }
    }
}

/// The obstacles, bucketed in square cells so a label tests only those near
/// it (a dense chart stays linear).
struct Obstacles {
    items: Vec<Obstacle>,
    cells: std::collections::HashMap<(i32, i32), Vec<usize>>,
}

/// The side of an obstacle cell, logical px.
const CELL: f32 = 32.0;

impl Obstacles {
    fn new(items: Vec<Obstacle>) -> Self {
        let mut cells: std::collections::HashMap<(i32, i32), Vec<usize>> =
            std::collections::HashMap::new();
        for (i, o) in items.iter().enumerate() {
            for cell in Self::cells_of(o.bounds()) {
                cells.entry(cell).or_default().push(i);
            }
        }
        Self { items, cells }
    }

    fn cells_of(r: Rect<Local>) -> impl Iterator<Item = (i32, i32)> {
        let c = |v: f32| (v / CELL).floor() as i32;
        let (x0, y0, x1, y1) = (
            c(r.origin.x),
            c(r.origin.y),
            c(r.origin.x + r.size.width),
            c(r.origin.y + r.size.height),
        );
        (x0..=x1).flat_map(move |x| (y0..=y1).map(move |y| (x, y)))
    }

    /// `r` keeps clear of every obstacle but `own` (a label on its own bar).
    fn clear(&self, r: Rect<Local>, own: Option<usize>) -> bool {
        Self::cells_of(r)
            .filter_map(|cell| self.cells.get(&cell))
            .flatten()
            .all(|&i| match self.items[i] {
                Obstacle::Mark(m, b) => Some(m) == own || !overlaps(b, r),
                Obstacle::Segment(a, b) => !crosses(r, a, b),
            })
    }
}

/// Place the point labels, mark by mark: each at the first of its places
/// that lies in the plot clear of every label placed before it, of every
/// other mark and of every line (so a dense line keeps labels only where
/// they read: its peaks, its troughs, its open stretches) — a bar's
/// past its data end, else on its end inside it (when a text role reads on
/// its fill), a stacked segment's in its middle, a point's above it, else
/// below, right, left. A label with no such place is left out.
fn place_labels(
    chart: &Chart,
    model: &ChartModel,
    cascade: &ComputedStyle,
    theme: &openapp_style::Theme,
) -> Vec<PlacedLabel> {
    let face = label_face(chart, cascade);
    let gap = cascade.spacing.xs;
    let built = chart.cartesian.built.borrow();
    let own: std::collections::HashMap<PointKey, &str> = built
        .as_ref()
        .map(|k| {
            k.points
                .iter()
                .filter_map(|p| p.label.as_deref().map(|l| (p.key(), l)))
                .collect()
        })
        .unwrap_or_default();
    let (horizontal, stacked) = match model.kind {
        ChartKind::Bar {
            horizontal,
            stacked,
        } => (horizontal, stacked),
        _ => (false, false),
    };
    // Every mark's box and every line segment (a series' consecutive
    // vertices, not across a gap): a label covers none of them.
    let marks = &model.marks.marks;
    let mut items: Vec<Obstacle> = marks
        .iter()
        .enumerate()
        .filter_map(|(i, m)| match m.shape {
            MarkShape::Rect(r) => Some(Obstacle::Mark(i, r)),
            MarkShape::Circle { center, radius } => Some(Obstacle::Mark(
                i,
                Rect::new(
                    center.x - radius,
                    center.y - radius,
                    2.0 * radius,
                    2.0 * radius,
                ),
            )),
            MarkShape::Vertex(p) => {
                let r = cascade.spacing.sm;
                Some(Obstacle::Mark(
                    i,
                    Rect::new(p.x - r, p.y - r, 2.0 * r, 2.0 * r),
                ))
            }
            MarkShape::Wedge { .. } => None,
        })
        .collect();
    for w in marks.windows(2) {
        if let (MarkShape::Vertex(a), MarkShape::Vertex(b)) = (w[0].shape, w[1].shape)
            && w[0].key.series == w[1].key.series
            && !w[1].after_gap
        {
            items.push(Obstacle::Segment((a.x, a.y), (b.x, b.y)));
        }
    }
    let obstacles = Obstacles::new(items);
    let texts: Vec<String> = marks
        .iter()
        .map(|m| {
            own.get(&m.key).map_or_else(
                || ticks::format_series_y(chart, &m.key.series, m.value),
                |l| (*l).to_string(),
            )
        })
        .collect();
    let sizes: Vec<openapp_geo::Size> = texts
        .iter()
        .map(|t| crate::typography::label_size(cascade, t, face))
        .collect();
    let chosen = selective(marks, &sizes, model.plot.size.width);
    let mut placed: Vec<PlacedLabel> = Vec::new();
    for (i, m) in marks.iter().enumerate() {
        if !chosen[i] {
            continue;
        }
        let (text, size) = (texts[i].clone(), sizes[i]);
        let (w, h) = (size.width, size.height);
        let fill = super::palette::series_color(theme, m.slot);
        let on = super::palette::text_on(theme, fill).map(|_| fill);
        let at = |x: f32, y: f32, on: Option<Color>| (Rect::<Local>::new(x, y, w, h), on);
        let candidates: Vec<(Rect<Local>, Option<Color>)> = match m.shape {
            MarkShape::Rect(r) => {
                let (cx, cy) = (
                    r.origin.x + r.size.width / 2.0,
                    r.origin.y + r.size.height / 2.0,
                );
                let (left, top, right, bottom) = (
                    r.origin.x,
                    r.origin.y,
                    r.origin.x + r.size.width,
                    r.origin.y + r.size.height,
                );
                let up = m.value >= 0.0;
                let mut c = Vec::new();
                if stacked {
                    if on.is_some() {
                        c.push(at(cx - w / 2.0, cy - h / 2.0, on));
                    }
                } else if horizontal {
                    let toward_right = up != model.rtl;
                    c.push(if toward_right {
                        at(right + gap, cy - h / 2.0, None)
                    } else {
                        at(left - gap - w, cy - h / 2.0, None)
                    });
                    if on.is_some() {
                        c.push(if toward_right {
                            at(right - gap - w, cy - h / 2.0, on)
                        } else {
                            at(left + gap, cy - h / 2.0, on)
                        });
                    }
                } else {
                    c.push(if up {
                        at(cx - w / 2.0, top - gap - h, None)
                    } else {
                        at(cx - w / 2.0, bottom + gap, None)
                    });
                    if on.is_some() {
                        c.push(if up {
                            at(cx - w / 2.0, top + gap, on)
                        } else {
                            at(cx - w / 2.0, bottom - gap - h, on)
                        });
                    }
                }
                // A label on its bar must lie wholly on it.
                c.retain(|(rect, on)| on.is_none() || holds(r, *rect));
                c
            }
            MarkShape::Circle { center, radius } => {
                point_places(model.plot, center, radius, gap, w, h)
            }
            MarkShape::Vertex(p) => {
                // A trough's label goes below it first (above, it sits in the V).
                let same = |j: Option<usize>| {
                    j.and_then(|j| marks.get(j)).filter(|n| {
                        n.key.series == m.key.series && matches!(n.shape, MarkShape::Vertex(_))
                    })
                };
                let lower = |n: Option<&Mark>| n.is_none_or(|n| n.value > m.value);
                let trough = lower(same(i.checked_sub(1)))
                    && lower(same(Some(i + 1)))
                    && (same(i.checked_sub(1)).is_some() || same(Some(i + 1)).is_some());
                let mut places = point_places(model.plot, p, cascade.spacing.sm, gap, w, h);
                if trough {
                    places.swap(0, 1);
                }
                places
            }
            MarkShape::Wedge { .. } => Vec::new(),
        };
        // In the plot, a gap clear of every label placed before it, and clear
        // of the marks and lines (a label on its bar clears the others).
        let fits = |r: &Rect<Local>, on: &Option<Color>| {
            holds(model.plot, *r)
                && !placed.iter().any(|q| overlaps(q.rect.inset(-gap), *r))
                && obstacles.clear(r.inset(-1.0), on.map(|_| i))
        };
        if let Some((rect, on)) = candidates.into_iter().find(|(r, on)| fits(r, on)) {
            placed.push(PlacedLabel { rect, text, on });
        }
    }
    placed
}

/// Which marks may take a label: every one, except along a DENSE line — one
/// whose labels, side by side, would not fit along the plot — where only its
/// peaks, troughs and ends do (a label on every point of it would bury the
/// line).
fn selective(marks: &[Mark], sizes: &[openapp_geo::Size], width: f32) -> Vec<bool> {
    let mut chosen = vec![true; marks.len()];
    let mut i = 0;
    while i < marks.len() {
        let series = &marks[i].key.series;
        let run: Vec<usize> = (i..marks.len())
            .take_while(|j| marks[*j].key.series == *series)
            .filter(|j| matches!(marks[*j].shape, MarkShape::Vertex(_)))
            .collect();
        i += (i..marks.len())
            .take_while(|j| marks[*j].key.series == *series)
            .count()
            .max(1);
        if run.iter().map(|j| sizes[*j].width).sum::<f32>() <= width {
            continue;
        }
        let v: Vec<f64> = run.iter().map(|j| marks[*j].value).collect();
        for (k, j) in run.iter().enumerate() {
            let end = k == 0
                || k + 1 == v.len()
                || marks[*j].after_gap
                || marks.get(j + 1).is_some_and(|n| n.after_gap);
            let peak = k > 0
                && k + 1 < v.len()
                && ((v[k] > v[k - 1] && v[k] >= v[k + 1]) || (v[k] >= v[k - 1] && v[k] > v[k + 1]));
            let trough = k > 0
                && k + 1 < v.len()
                && ((v[k] < v[k - 1] && v[k] <= v[k + 1]) || (v[k] <= v[k - 1] && v[k] < v[k + 1]));
            chosen[*j] = end || peak || trough;
        }
    }
    chosen
}

/// A point label's places, in preference order: above, below, right, left —
/// each slid along its side to stay in `plot` (a point near a corner keeps
/// its label beside it, not cut off).
fn point_places(
    plot: Rect<Local>,
    c: Point<Local>,
    radius: f32,
    gap: f32,
    w: f32,
    h: f32,
) -> Vec<(Rect<Local>, Option<Color>)> {
    let d = radius + gap;
    let x = (c.x - w / 2.0).clamp(
        plot.origin.x,
        (plot.origin.x + plot.size.width - w).max(plot.origin.x),
    );
    let y = (c.y - h / 2.0).clamp(
        plot.origin.y,
        (plot.origin.y + plot.size.height - h).max(plot.origin.y),
    );
    vec![
        (Rect::new(x, c.y - d - h, w, h), None),
        (Rect::new(x, c.y + d, w, h), None),
        (Rect::new(c.x + d, y, w, h), None),
        (Rect::new(c.x - d - w, y, w, h), None),
    ]
}

/// Paint the point labels (`.point_labels()`): placed once per built model,
/// a tween frame's afresh. A label on the ground wears the label ink; one on
/// its bar the text role that reads on its fill.
pub(crate) fn paint_point_labels(
    chart: &Chart,
    model: &ChartModel,
    ctx: &mut LocalPaintCtx<'_, '_>,
    bounds: Rect<Local>,
) {
    if !chart.options.point_labels || matches!(model.kind, ChartKind::Sparkline { .. }) {
        return;
    }
    let theme = ctx.app_theme().clone();
    let built = chart
        .model
        .borrow()
        .as_ref()
        .is_some_and(|m| std::ptr::eq(Rc::as_ptr(m), model));
    let generation = chart.cartesian.generation.get();
    let cached = chart
        .cartesian
        .labels
        .borrow()
        .as_ref()
        .filter(|c| built && c.generation == generation)
        .map(|c| c.labels.clone());
    let labels = match cached {
        Some(labels) => labels,
        None => {
            let labels = place_labels(chart, model, ctx.theme, &theme);
            if built {
                *chart.cartesian.labels.borrow_mut() = Some(LabelCache {
                    generation,
                    labels: labels.clone(),
                });
            }
            labels
        }
    };
    let face = label_face(chart, ctx.theme);
    let ground_ink = super::palette::label_ink(&theme);
    for l in &labels {
        let ink = match l.on {
            Some(fill) => match super::palette::text_on(&theme, fill) {
                Some(ink) => ink,
                None => continue,
            },
            None => ground_ink,
        };
        let area = Rect::<Local>::new(
            bounds.origin.x + l.rect.origin.x,
            bounds.origin.y + l.rect.origin.y,
            l.rect.size.width,
            l.rect.size.height,
        );
        let para =
            crate::typography::shared_paragraph(ctx.theme, ctx.direction, &l.text, face, ink);
        let origin = para.origin_in(area, TextBox::Advance, Alignment::Center);
        ctx.painter.draw_paragraph(&para.recorded(), origin);
    }
}

/// The title's own band, the chart's first line: `PAD` in from the top and
/// the sides of `area`, one title line tall, `PAD` above what follows. Returns
/// the band (none for an untitled chart or a sparkline) and the area below it
/// — where the legend reserves its band and the kind builds (every kind: the
/// widget paints the title, [`paint_title`]).
pub(crate) fn title_reserve(
    chart: &Chart,
    area: Rect<Local>,
    cascade: &ComputedStyle,
) -> (Option<Rect<Local>>, Rect<Local>) {
    let Some(title) = chart
        .options
        .title
        .as_ref()
        .filter(|_| !matches!(chart.kind, ChartKind::Sparkline { .. }))
    else {
        return (None, area);
    };
    let height = crate::typography::label_size(cascade, title, title_face(cascade)).height;
    let band = Rect::new(
        area.origin.x + PAD,
        area.origin.y + PAD,
        (area.size.width - 2.0 * PAD).max(0.0),
        height,
    );
    let taken = (2.0 * PAD + height).min(area.size.height);
    (
        Some(band),
        Rect::new(
            area.origin.x,
            area.origin.y + taken,
            area.size.width,
            area.size.height - taken,
        ),
    )
}

/// Paint the title in its band ([`title_reserve`]), at the reading side.
pub(crate) fn paint_title(
    chart: &Chart,
    model: &ChartModel,
    ctx: &mut LocalPaintCtx<'_, '_>,
    bounds: Rect<Local>,
) {
    let (Some(title), Some(band)) = (
        chart.options.title.as_ref(),
        chart.cartesian.title_band.get(),
    ) else {
        return;
    };
    let band = Rect::<Local>::new(
        bounds.origin.x + band.origin.x,
        bounds.origin.y + band.origin.y,
        band.size.width,
        band.size.height,
    );
    let ink = ctx.app_theme().on_background;
    let face = title_face(ctx.theme);
    draw_label(
        ctx,
        title,
        face,
        ink,
        band,
        if model.rtl {
            Alignment::TopRight
        } else {
            Alignment::TopLeft
        },
    );
}

/// The cartesian FRAME only (axes, grid, ticks, axis titles) with no marks.
/// `cartesian::paint` draws it before the line / bar marks;
/// `scatter::paint` draws it before its dots.
pub(crate) fn paint_axes(
    chart: &Chart,
    model: &ChartModel,
    ctx: &mut LocalPaintCtx<'_, '_>,
    bounds: Rect<Local>,
) {
    if matches!(model.kind, ChartKind::Sparkline { .. }) {
        return;
    }
    let inks = Inks::of(chart, model, ctx);
    let o = (bounds.origin.x, bounds.origin.y);
    let plot = Rect::<Local>::new(
        o.0 + model.plot.origin.x,
        o.1 + model.plot.origin.y,
        model.plot.size.width,
        model.plot.size.height,
    );
    let horizontal = matches!(
        model.kind,
        ChartKind::Bar {
            horizontal: true,
            ..
        }
    );
    let value_scale = if horizontal { &model.x } else { &model.y };
    let value_ticks = if horizontal {
        &model.x_ticks
    } else {
        &model.y_ticks
    };
    // Gridlines, behind the marks: the value axis' unless turned off, the x
    // axis' when turned on (a horizontal bar chart's categories run along y).
    let (domain_ticks, value_grid, domain_grid) = (
        if horizontal {
            &model.y_ticks
        } else {
            &model.x_ticks
        },
        chart.cartesian.y_axis.gridlines != Some(false),
        chart.cartesian.x_axis.gridlines == Some(true),
    );
    let along_x = value_ticks
        .iter()
        .filter(|_| value_grid && !horizontal)
        .chain(domain_ticks.iter().filter(|_| domain_grid && horizontal));
    let along_y = value_ticks
        .iter()
        .filter(|_| value_grid && horizontal)
        .chain(domain_ticks.iter().filter(|_| domain_grid && !horizontal));
    for t in along_x {
        let line = hairline(
            ctx,
            true,
            o.1 + t.position,
            plot.origin.x,
            plot.size.width,
            inks.grid_thickness,
        );
        ctx.painter.fill_rect(line, &solid(inks.grid));
    }
    for t in along_y {
        let line = hairline(
            ctx,
            false,
            o.0 + t.position,
            plot.origin.y,
            plot.size.height,
            inks.grid_thickness,
        );
        ctx.painter.fill_rect(line, &solid(inks.grid));
    }
    // The baseline: value 0 when the domain holds it, else the plot's low edge.
    let (from, to) = if horizontal {
        x_range(model.plot, model.rtl)
    } else {
        (
            model.plot.origin.y + model.plot.size.height,
            model.plot.origin.y,
        )
    };
    let zero = match value_scale {
        Scale::Linear { min, max } if *min <= 0.0 && *max >= 0.0 => {
            value_scale.map_value(0.0, from, to)
        }
        _ => from,
    };
    let base = if horizontal {
        hairline(
            ctx,
            false,
            o.0 + zero,
            plot.origin.y,
            plot.size.height,
            inks.axis_thickness,
        )
    } else {
        hairline(
            ctx,
            true,
            o.1 + zero,
            plot.origin.x,
            plot.size.width,
            inks.axis_thickness,
        )
    };
    ctx.painter.fill_rect(base, &solid(inks.axis));
    paint_labels(chart, model, ctx, &inks, o, bounds);
}

fn paint_marks(
    chart: &Chart,
    model: &ChartModel,
    ctx: &mut LocalPaintCtx<'_, '_>,
    inks: &Inks,
    o: (f32, f32),
) {
    let stacked_bars = matches!(model.kind, ChartKind::Bar { stacked: true, .. });
    let horizontal = matches!(
        model.kind,
        ChartKind::Bar {
            horizontal: true,
            ..
        }
    );
    let marks = &model.marks.marks;
    // The area washes first, under the bars.
    with_lines(chart, model, o, |lines| {
        draw_areas(model, ctx, inks, lines, o)
    });
    let domain = |scale: &Scale| match scale {
        Scale::Linear { min, max } | Scale::Log { min, max, .. } => (*min, *max),
        _ => (f64::NEG_INFINITY, f64::INFINITY),
    };
    let (primary, secondary) = (
        domain(if horizontal { &model.x } else { &model.y }),
        domain(&model.y2),
    );
    let second =
        |m: &Mark| chart.options.secondary.contains(&m.key.series) && model.y2 != Scale::None;
    let domain_of = |m: &Mark| {
        if second(m) {
            secondary
        } else {
            primary
        }
    };
    // Each stack's running totals (above, below the baseline), in mark order.
    type Totals<'a> = ((&'a XValue, u32, bool), (f64, f64));
    let mut totals: Vec<Totals<'_>> = Vec::new();
    for (i, m) in marks.iter().enumerate() {
        let MarkShape::Rect(r) = m.shape else {
            continue;
        };
        // A stacked segment rounds its data end only when it is the outermost
        // of its stack on its side of the baseline.
        let outermost = !stacked_bars
            || !marks[i + 1..].iter().any(|n| {
                n.key.x == m.key.x
                    && n.key.occurrence == m.key.occurrence
                    && second(n) == second(m)
                    && (n.value >= 0.0) == (m.value >= 0.0)
                    && matches!(n.shape, MarkShape::Rect(_))
            });
        // A 100% stack's segment is drawn by its signed share.
        let drawn = m.share.map_or(m.value, |s| s.copysign(m.value));
        let reach = if stacked_bars {
            let at = (&m.key.x, m.key.occurrence, second(m));
            let i = totals
                .iter()
                .position(|(k, _)| *k == at)
                .unwrap_or_else(|| {
                    totals.push((at, (0.0, 0.0)));
                    totals.len() - 1
                });
            let total = if drawn >= 0.0 {
                &mut totals[i].1 .0
            } else {
                &mut totals[i].1 .1
            };
            *total += drawn;
            *total
        } else {
            drawn
        };
        // A bar beyond an axis end is cut flat at the plot's edge: a rounded
        // end would say its value ends there.
        let (d_min, d_max) = domain_of(m);
        let clipped = reach > d_max || reach < d_min;
        let up = m.value >= 0.0;
        let end = match (outermost && !clipped, horizontal) {
            (false, _) => End::None,
            (true, false) => {
                if up {
                    End::Top
                } else {
                    End::Bottom
                }
            }
            (true, true) => {
                if up != model.rtl {
                    End::Right
                } else {
                    End::Left
                }
            }
        };
        let r = Rect::<Local>::new(
            o.0 + r.origin.x,
            o.1 + r.origin.y,
            r.size.width,
            r.size.height,
        );
        ctx.painter
            .fill_path(&bar_path(r, inks.radius, end), &solid(inks.color(m.slot)));
    }
    // Then the lines over everything (a combo's lines over its bars).
    with_lines(chart, model, o, |lines| {
        draw_lines(model, ctx, inks, lines, o)
    });
}

/// Run `draw` over the line / area paths of `model`, if it has any. The cache
/// holds the BUILT model's paths; a tween frame (a blend of two models)
/// is drawn from its own vertices, uncached.
fn with_lines(chart: &Chart, model: &ChartModel, o: (f32, f32), draw: impl FnOnce(&[LinePaths])) {
    if !model
        .marks
        .marks
        .iter()
        .any(|m| matches!(m.shape, MarkShape::Vertex(_)))
    {
        return;
    }
    let built = chart
        .model
        .borrow()
        .as_ref()
        .is_some_and(|m| std::ptr::eq(Rc::as_ptr(m), model));
    if !built {
        draw(&line_paths(model, o, &|s| is_area(chart, s), &|s| {
            chart.options.secondary.contains(s)
        }));
        return;
    }
    let generation = chart.cartesian.generation.get();
    let fresh = chart
        .cartesian
        .paths
        .borrow()
        .as_ref()
        .is_some_and(|c| c.generation == generation && c.origin == o);
    if !fresh {
        let lines = line_paths(model, o, &|s| is_area(chart, s), &|s| {
            chart.options.secondary.contains(s)
        });
        *chart.cartesian.paths.borrow_mut() = Some(PathCache {
            generation,
            origin: o,
            lines,
        });
    }
    let cache = chart.cartesian.paths.borrow();
    if let Some(cache) = cache.as_ref() {
        draw(&cache.lines);
    }
}

/// The area washes, under everything else (a combo's area under its bars).
fn draw_areas(
    model: &ChartModel,
    ctx: &mut LocalPaintCtx<'_, '_>,
    inks: &Inks,
    lines: &[LinePaths],
    o: (f32, f32),
) {
    if lines.iter().all(|l| l.area.is_none()) {
        return;
    }
    let plot = Rect::<Local>::new(
        o.0 + model.plot.origin.x,
        o.1 + model.plot.origin.y,
        model.plot.size.width,
        model.plot.size.height,
    );
    ctx.painter.save();
    ctx.painter
        .clip_rect(plot.inset(-(inks.dot + inks.line + 1.0)));
    for l in lines {
        if let Some(area) = &l.area {
            ctx.painter.push_layer(AREA_WASH);
            ctx.painter.fill_path(area, &solid(inks.color(l.slot)));
            ctx.painter.pop_layer();
        }
    }
    ctx.painter.restore();
}

/// Stroke each line series' paths (its wash is [`draw_areas`]'), then its end dot — clipped to
/// the plot (and its dots' reach), so a value beyond an axis end stops at the
/// plot's edge.
fn draw_lines(
    model: &ChartModel,
    ctx: &mut LocalPaintCtx<'_, '_>,
    inks: &Inks,
    lines: &[LinePaths],
    o: (f32, f32),
) {
    let stroke = Stroke::default()
        .with_width(inks.line)
        .with_cap(StrokeCap::Round)
        .with_join(StrokeJoin::Round)
        .with_pattern(StrokePattern::Solid);
    let plot = Rect::<Local>::new(
        o.0 + model.plot.origin.x,
        o.1 + model.plot.origin.y,
        model.plot.size.width,
        model.plot.size.height,
    );
    ctx.painter.save();
    ctx.painter
        .clip_rect(plot.inset(-(inks.dot + inks.line + 1.0)));
    for l in lines {
        ctx.painter
            .stroke_path(&l.line, &solid(inks.color(l.slot)), &stroke);
    }
    let spark = matches!(model.kind, ChartKind::Sparkline { .. });
    for l in lines {
        let r = if spark { inks.dot * 0.75 } else { inks.dot };
        // A point alone between missing values: a dot, or it would not show.
        for at in l.lone.iter().filter(|at| Some(**at) != l.end) {
            ctx.painter.fill_circle(*at, r, &solid(inks.color(l.slot)));
        }
        if let Some(end) = l.end {
            // The end dot, ringed by the ground so it reads over a crossing line.
            ctx.painter
                .fill_circle(end, r + inks.line, &solid(inks.ground));
            ctx.painter.fill_circle(end, r, &solid(inks.color(l.slot)));
        }
    }
    ctx.painter.restore();
}

/// A combo series drawn as an area (`.series_as(.., SeriesKind::Area)`).
pub(crate) fn is_area(chart: &Chart, series: &SeriesKey) -> bool {
    chart
        .options
        .series_kinds
        .iter()
        .any(|(s, k)| s == series && *k == SeriesKind::Area)
}

/// A combo series drawn as a line or an area: its legend swatch is a line.
pub(crate) fn is_line(chart: &Chart, series: &SeriesKey) -> bool {
    let kinds = &chart.options.series_kinds;
    match kinds.iter().find(|(s, _)| s == series) {
        Some((_, k)) => *k != SeriesKind::Bar,
        // A line chart's own series, in a combo with bars.
        None => matches!(chart.kind, ChartKind::Line { .. }) && !kinds.is_empty(),
    }
}

/// Each line series' downsampled line (and area) paths, offset by `o`.
fn line_paths(
    model: &ChartModel,
    o: (f32, f32),
    area_of: &dyn Fn(&SeriesKey) -> bool,
    on_secondary: &dyn Fn(&SeriesKey) -> bool,
) -> Vec<LinePaths> {
    let (filled, stacked) = match model.kind {
        ChartKind::Line { area, stacked } => (area || stacked, stacked),
        _ => (false, false),
    };
    // An area fills to zero, or to the axis end nearest it (as a bar does).
    let (y_from, y_to) = (
        model.plot.origin.y + model.plot.size.height,
        model.plot.origin.y,
    );
    let grows_from =
        |scale: &Scale, from: f32, to: f32| scale.map_value(baseline_value(scale), from, to);
    let baseline = grows_from(&model.y, y_from, y_to);
    // A secondary series' area fills to its own axis' zero.
    let baseline2 = grows_from(&model.y2, y_from, y_to);
    // A horizontal bar chart's combo area fills across to its value axis' zero.
    let horizontal = matches!(
        model.kind,
        ChartKind::Bar {
            horizontal: true,
            ..
        }
    );
    let (x_from, x_to) = x_range(model.plot, model.rtl);
    let baseline_x = if horizontal {
        grows_from(&model.x, x_from, x_to)
    } else {
        x_from
    };
    // A combo's lines never stack (only its bars do).
    let stacked = stacked
        && !model
            .marks
            .marks
            .iter()
            .any(|m| matches!(m.shape, MarkShape::Rect(_)));
    let threshold = (model.plot.size.width.round() as usize).max(3);
    let mut out = Vec::new();
    // The edge each axis' next stacked band sits on (primary, secondary).
    let mut previous: [Option<Vec<(f32, f32)>>; 2] = [None, None];
    let mut i = 0;
    let marks = &model.marks.marks;
    while i < marks.len() {
        let key = &marks[i].key.series;
        let slot = marks[i].slot;
        // The series' runs: a missing value (a mark `after_gap`) starts a new one.
        let mut runs: Vec<Vec<(f32, f32)>> = Vec::new();
        while i < marks.len() && marks[i].key.series == *key {
            if let MarkShape::Vertex(p) = marks[i].shape {
                if marks[i].after_gap || runs.is_empty() {
                    runs.push(Vec::new());
                }
                if let Some(run) = runs.last_mut() {
                    run.push((o.0 + p.x, o.1 + p.y));
                }
            }
            i += 1;
        }
        let pts: Vec<(f32, f32)> = runs.iter().flatten().copied().collect();
        if pts.is_empty() {
            continue;
        }
        let p = |q: (f32, f32)| Point::<Local>::new(q.0, q.1);
        let drawn_runs: Vec<Vec<(f32, f32)>> =
            runs.iter().map(|run| lttb(run, threshold)).collect();
        let mut b = PathBuilder::new();
        for run in drawn_runs.iter().filter(|run| run.len() > 1) {
            b = b.move_to(p(run[0]));
            for q in &run[1..] {
                b = b.line_to(p(*q));
            }
        }
        let line = b.build();
        let lone: Vec<Point<Local>> = drawn_runs
            .iter()
            .filter(|run| run.len() == 1)
            .map(|run| p(run[0]))
            .collect();
        let previous = &mut previous[usize::from(on_secondary(key))];
        let area = (filled || area_of(key)).then(|| {
            let mut a = PathBuilder::new();
            match previous.as_ref().filter(|_| stacked) {
                // A stacked series has a vertex at every position (no gaps):
                // its band runs back along the edge below it.
                Some(prev) => {
                    let drawn = &drawn_runs[0];
                    a = a.move_to(p(drawn[0]));
                    for q in &drawn[1..] {
                        a = a.line_to(p(*q));
                    }
                    for q in lttb(prev, threshold).iter().rev() {
                        a = a.line_to(p(*q));
                    }
                    a = a.close();
                }
                // Each run fills down to the baseline on its own.
                None => {
                    for drawn in &drawn_runs {
                        a = a.move_to(p(drawn[0]));
                        for q in &drawn[1..] {
                            a = a.line_to(p(*q));
                        }
                        let last = drawn[drawn.len() - 1];
                        let baseline = if on_secondary(key) {
                            baseline2
                        } else {
                            baseline
                        };
                        a = if horizontal {
                            a.line_to(p((o.0 + baseline_x, last.1)))
                                .line_to(p((o.0 + baseline_x, drawn[0].1)))
                                .close()
                        } else {
                            a.line_to(p((last.0, o.1 + baseline)))
                                .line_to(p((drawn[0].0, o.1 + baseline)))
                                .close()
                        };
                    }
                }
            }
            a.build()
        });
        let end = pts.last().map(|q| p(*q));
        out.push(LinePaths {
            slot,
            line,
            area,
            #[cfg(any(test, feature = "__test-support"))]
            drawn: drawn_runs.iter().map(Vec::len).sum(),
            end,
            lone,
        });
        *previous = Some(pts);
    }
    out
}

fn paint_labels(
    chart: &Chart,
    model: &ChartModel,
    ctx: &mut LocalPaintCtx<'_, '_>,
    inks: &Inks,
    o: (f32, f32),
    bounds: Rect<Local>,
) {
    let plot = model.plot;
    let rtl = model.rtl;
    let line = crate::typography::label_size(ctx.theme, "0", inks.label_face).height;
    let (title, title2) = value_titles(&chart.options, &model.series, model.y2 != Scale::None);
    // What a legend beside the chart leaves it, across.
    let (left, right) = chart
        .interact
        .legend
        .borrow()
        .as_ref()
        .map_or((0.0, bounds.size.width), |l| {
            (l.rest.origin.x, l.rest.origin.x + l.rest.size.width)
        });
    // A gutter's label room, from the plot edge out to the axis' title.
    let room = |leading: bool, titled: bool| {
        let title = if titled { line + PAD } else { 0.0 };
        let (from, to) = if leading {
            (left + PAD + title, plot.origin.x - LABEL_OFFSET)
        } else {
            (
                plot.origin.x + plot.size.width + LABEL_OFFSET,
                right - PAD - title,
            )
        };
        Rect::<Local>::new(o.0 + from, 0.0, (to - from).max(0.0), 0.0)
    };
    // The y ticks sit in the gutter (values, or a horizontal chart's
    // categories), set against the plot edge and centred on their tick.
    let gutter = room(!rtl, title.is_some());
    let toward_plot = if rtl {
        Alignment::CenterLeft
    } else {
        Alignment::CenterRight
    };
    for t in &model.y_ticks {
        let band = Rect::<Local>::new(
            gutter.origin.x,
            o.1 + t.position - line * 0.5,
            gutter.size.width,
            line,
        );
        draw_label(
            ctx,
            &t.label,
            inks.label_face,
            inks.label,
            band,
            toward_plot,
        );
    }
    // The x ticks, centred under their tick and kept inside the chart. That
    // moves a long first or last label towards its neighbour, so the one that
    // no longer has room is left out.
    let below = plot.origin.y + plot.size.height + LABEL_OFFSET;
    let mut before: Option<(f32, f32)> = None;
    for t in &model.x_ticks {
        let width = crate::typography::label_size(ctx.theme, &t.label, inks.label_face).width;
        let width = width.min(right - left);
        let x = (t.position - width * 0.5).clamp(left, (right - width).max(left));
        if before.is_some_and(|(from, to)| x < to && x + width > from) {
            continue;
        }
        before = Some((x, x + width));
        draw_label(
            ctx,
            &t.label,
            inks.label_face,
            inks.label,
            Rect::new(o.0 + x, o.1 + below, width, line),
            Alignment::TopCenter,
        );
    }
    if let Some(text) = &chart.options.x_label {
        let band = Rect::<Local>::new(
            o.0 + plot.origin.x,
            o.1 + below + line + PAD,
            plot.size.width,
            line,
        );
        draw_label(
            ctx,
            text,
            inks.label_face,
            inks.label,
            band,
            Alignment::TopCenter,
        );
    }
    // The secondary axis' ticks in the trailing gutter, set against the plot.
    let trailing = room(rtl, title2.is_some());
    let toward_plot2 = if rtl {
        Alignment::CenterRight
    } else {
        Alignment::CenterLeft
    };
    for t in &model.y2_ticks {
        let band = Rect::<Local>::new(
            trailing.origin.x,
            o.1 + t.position - line * 0.5,
            trailing.size.width,
            line,
        );
        draw_label(
            ctx,
            &t.label,
            inks.label_face,
            inks.label,
            band,
            toward_plot2,
        );
    }
    if let Some(text) = &title2 {
        // Rotated a quarter turn the other way, along the trailing edge.
        let cx = if rtl {
            left + PAD + line * 0.5
        } else {
            right - PAD - line * 0.5
        };
        let cy = plot.origin.y + plot.size.height * 0.5;
        ctx.painter.save();
        ctx.painter.translate(o.0 + cx, o.1 + cy);
        ctx.painter.rotate(if rtl {
            -std::f32::consts::FRAC_PI_2
        } else {
            std::f32::consts::FRAC_PI_2
        });
        let band = Rect::<Local>::new(-plot.size.height * 0.5, -line * 0.5, plot.size.height, line);
        draw_label(
            ctx,
            text,
            inks.label_face,
            inks.label,
            band,
            Alignment::Center,
        );
        ctx.painter.restore();
    }
    if let Some(text) = &title {
        // Rotated a quarter turn, set along the leading edge, centred on the plot.
        let cx = if rtl {
            right - PAD - line * 0.5
        } else {
            left + PAD + line * 0.5
        };
        let cy = plot.origin.y + plot.size.height * 0.5;
        ctx.painter.save();
        ctx.painter.translate(o.0 + cx, o.1 + cy);
        ctx.painter.rotate(if rtl {
            std::f32::consts::FRAC_PI_2
        } else {
            -std::f32::consts::FRAC_PI_2
        });
        let band = Rect::<Local>::new(-plot.size.height * 0.5, -line * 0.5, plot.size.height, line);
        draw_label(
            ctx,
            text,
            inks.label_face,
            inks.label,
            band,
            Alignment::Center,
        );
        ctx.painter.restore();
    }
}

/// The frame of an all-numeric chart (scatter):
/// both axes linear over the data extents (nice domains), laid out exactly as a
/// line chart's — the same faces, gutter, reserves, ticks and RTL mirror — so
/// `paint_axes` frames the dots with no second layout. The x and y pixel
/// ranges are pulled in by `inset` at each end, so a dot of that radius stays
/// inside the plot; the ticks are laid along the same ranges as the dots.
pub(crate) struct NumericFrame {
    /// The x scale.
    pub(crate) x: Scale,
    /// The y scale.
    pub(crate) y: Scale,
    /// The x ticks.
    pub(crate) x_ticks: Vec<Tick>,
    /// The y ticks.
    pub(crate) y_ticks: Vec<Tick>,
    /// The plot rect.
    pub(crate) plot: Rect<Local>,
    /// The x pixel range (`from`, `to`; right → left in RTL), inset.
    pub(crate) x_px: (f32, f32),
    /// The y pixel range (bottom, top), inset.
    pub(crate) y_px: (f32, f32),
}

/// See [`NumericFrame`].
pub(crate) fn numeric_frame(
    chart: &Chart,
    x: (f64, f64),
    y: (f64, f64),
    area: Rect<Local>,
    cascade: &ComputedStyle,
    rtl: bool,
    inset: f32,
) -> NumericFrame {
    let label_face = label_face(chart, cascade);
    let measure = |s: &str| crate::typography::label_size(cascade, s, label_face);
    let faces = Faces {
        labels: Labels {
            locale: ticks::locale(chart),
            y_format: chart.cartesian.y_format.as_ref(),
            x_format: chart.cartesian.x_format.as_ref(),
            y_axis: &chart.cartesian.y_axis,
            x_axis: &chart.cartesian.x_axis,
            whole_days: false,
            measure: &measure,
        },
        labels2: Labels {
            locale: ticks::locale(chart),
            y_format: chart.cartesian.y2_format.as_ref(),
            x_format: chart.cartesian.x_format.as_ref(),
            y_axis: &chart.cartesian.y2_axis,
            x_axis: &chart.cartesian.x_axis,
            whole_days: false,
            measure: &measure,
        },
    };
    let (top, bottom) = vertical_reserve(&chart.options, &faces, true);
    let plot_top = area.origin.y + top;
    let plot_bottom = (area.origin.y + area.size.height - bottom).max(plot_top + 1.0);
    let inset_y = inset.min((plot_bottom - plot_top) / 2.0);
    let y_px = (plot_bottom - inset_y, plot_top + inset_y);
    let ys = ticks::value_domain(y.0, y.1, y_px.0 - y_px.1, true, faces.labels.y_axis, true);
    let y_ticks = ticks::ticks_with(&ys, y_px.0, y_px.1, &faces.labels, Role::Value, true);
    let plot = plot_rect(
        area,
        gutter_width(&y_ticks, chart.options.y_label.is_some(), &faces),
        plot_top,
        plot_bottom,
        rtl,
    );
    let (from, to) = x_range(plot, rtl);
    let inset_x = inset.min(plot.size.width / 2.0) * (to - from).signum();
    let x_px = (from + inset_x, to - inset_x);
    let xs = ticks::value_domain(
        x.0,
        x.1,
        (x_px.1 - x_px.0).abs(),
        false,
        faces.labels.x_axis,
        true,
    );
    let x_ticks = ticks::ticks_with(&xs, x_px.0, x_px.1, &faces.labels, Role::X, false);
    NumericFrame {
        x: xs,
        y: ys,
        x_ticks,
        y_ticks,
        plot,
        x_px,
        y_px,
    }
}
