//! Scatter and bubbles (`.size(..)`), plus the `scatter_chart` constructor.
//!
//! The frame (axes, grid, ticks, titles) is the cartesian one: `cartesian::numeric_frame`
//! lays it out exactly as a line chart's (scales, ticks, gutter, RTL mirror)
//! and `cartesian::paint_axes` draws it; this file places the dots inside it
//! and paints them over it. A chart whose points carry a size (the
//! `.size(..)` accessor fills `DataPoint::size`) is a bubble chart: a dot's
//! AREA follows its size. Dots keep a minimum radius so the smallest stays a
//! visible, hittable marker.

use openapp_geo::space::{Local, Point, Rect};
use openapp_style::ComputedStyle;
use openapp_widget::LocalPaintCtx;

use super::data::{self as chart_data, IntoRows, TypedChart};
use super::model::{
    ChartKind, ChartModel, ChartState, DataPoint, Mark, MarkIndex, MarkShape, PointKey, Scale,
    SeriesInfo, XValue,
};
use super::{cartesian, palette, pie, Chart};

/// A scatter chart over the data as the app holds it ([`IntoRows`]): `(x, y)`
/// pairs, or rows with `.x(..)` / `.y(..)` accessors, `.series(..)` for
/// several series and `.size(..)` for bubbles (a dot's AREA follows it).
pub fn scatter_chart<T: Clone + 'static>(data: impl IntoRows<T>) -> TypedChart<T> {
    chart_data::front(ChartKind::Scatter { bubbles: false }, data)
}

impl Chart {
    /// Scatter: join each series' dots with a line in DATA order — a path
    /// through two measures (a connected scatter), not a line sorted by x. A
    /// missing value breaks the path.
    ///
    /// # Panics
    /// On a chart that is not a scatter chart.
    pub fn connected(mut self) -> Self {
        match self.kind {
            ChartKind::Scatter { .. } => self.options.connected = true,
            other => panic!("Chart::connected applies to a scatter chart, not {other:?}"),
        }
        self
    }
}

/// A plain dot's radius: 10 px across (the ≥ 8 px marker of the plan), from
/// the spacing ramp.
fn dot_radius(cascade: &ComputedStyle) -> f32 {
    (cascade.spacing.md + cascade.spacing.xs) / 2.0
}

/// The largest bubble's radius.
fn bubble_radius(cascade: &ComputedStyle) -> f32 {
    cascade.spacing.xl * 1.5
}

/// Build the model for `ChartKind::Scatter` inside `area`.
pub(crate) fn build(
    chart: &Chart,
    points: &[DataPoint],
    series: &[SeriesInfo],
    area: Rect<Local>,
    cascade: &ComputedStyle,
    rtl: bool,
) -> ChartModel {
    let kind = chart.kind;
    // A point with a missing value (or no numeric x) is not drawn; its series
    // stays a series (slot, legend entry) all the same.
    let shown: Vec<(&DataPoint, f64, f64)> = points
        .iter()
        .filter(|p| !series.iter().any(|s| s.hidden && s.key == p.series))
        .filter_map(|p| match (&p.x, p.y) {
            (XValue::Number(x), Some(y)) if x.is_finite() => Some((p, *x, y)),
            _ => None,
        })
        .collect();
    let bubbles = matches!(kind, ChartKind::Scatter { bubbles: true })
        || shown.iter().any(|(p, ..)| p.size.is_some());
    let kind = ChartKind::Scatter { bubbles };
    let empty = |state| ChartModel {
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
    };
    // A connected scatter's paths: each series' keys in DATA order, a gap
    // where a value is missing.
    let mut paths: Vec<(usize, Vec<Option<PointKey>>)> = Vec::new();
    if chart.options.connected {
        for s in series.iter().filter(|s| !s.hidden) {
            let keys = points
                .iter()
                .filter(|p| p.series == s.key)
                .map(|p| {
                    matches!((&p.x, p.y), (XValue::Number(x), Some(_)) if x.is_finite())
                        .then(|| p.key())
                })
                .collect();
            paths.push((s.slot, keys));
        }
    }
    *chart.cartesian.connected.borrow_mut() = paths;
    if shown.is_empty() {
        return empty(ChartState::Empty);
    }
    let (mut x0, mut x1, mut y0, mut y1) = (
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
    );
    for &(_, x, y) in &shown {
        (x0, x1, y0, y1) = (x0.min(x), x1.max(x), y0.min(y), y1.max(y));
    }
    // Trendlines, fitted before the frame so a forecast widens its axes.
    let fits = if super::trend::any(&chart.options) {
        let data = series
            .iter()
            .filter(|s| !s.hidden)
            .map(|s| {
                (
                    s.key.clone(),
                    s.slot,
                    shown
                        .iter()
                        .filter(|(p, ..)| p.series == s.key)
                        .map(|&(_, x, y)| (x, y))
                        .collect(),
                )
            })
            .collect();
        super::trend::fits(&chart.options, data)
    } else {
        Vec::new()
    };
    let (x0, x1) = super::trend::widen_x(&fits, x0, x1);
    let (y0, y1) = super::trend::widen_y(
        &fits,
        y0,
        y1,
        chart.cartesian.y_axis.log_base().is_some(),
        |_| true,
    );
    let (y0, y1) = if chart.options.point_labels {
        cartesian::headroom(y0, y1, false)
    } else {
        (y0, y1)
    };
    // The frame is the cartesian one (`numeric_frame`: one layout with `paint_axes`);
    // the dots stay inside it by the largest radius.
    let r_max = if bubbles {
        bubble_radius(cascade)
    } else {
        dot_radius(cascade)
    };
    let frame =
        cartesian::numeric_frame(chart, (x0, x1), (y0, y1), area, cascade, rtl, r_max + 1.0);
    let s_max = shown
        .iter()
        .filter_map(|(p, ..)| p.size)
        .filter(|s| s.is_finite() && *s > 0.0)
        .fold(0.0f64, f64::max);
    let slot_of = |p: &DataPoint| {
        series
            .iter()
            .find(|s| s.key == p.series)
            .map_or(0, |s| s.slot)
    };
    let mut marks: Vec<Mark> = shown
        .iter()
        .map(|&(p, x, y)| {
            let center = Point::new(
                frame.x.map_value(x, frame.x_px.0, frame.x_px.1),
                frame.y.map_value(y, frame.y_px.0, frame.y_px.1),
            );
            let radius = match p.size {
                Some(s) if bubbles && s.is_finite() && s > 0.0 && s_max > 0.0 => {
                    (((s / s_max).sqrt() as f32) * r_max).max(cascade.spacing.sm)
                }
                _ if bubbles => cascade.spacing.sm,
                _ => r_max,
            };
            Mark {
                key: p.key(),
                value: y,
                share: None,
                size: p.size,
                shape: MarkShape::Circle { center, radius },
                slot: slot_of(p),
                after_gap: false,
            }
        })
        .collect();
    // Series by series, each in x order (the index's storage contract). By the
    // series' place, not its slot: every series past the palette shares one.
    let place = |m: &Mark| series.iter().position(|s| s.key == m.key.series);
    marks.sort_by(|a, b| {
        let x = |m: &Mark| {
            if let XValue::Number(v) = m.key.x {
                v
            } else {
                0.0
            }
        };
        // A repeated x keeps its points in data order.
        place(a)
            .cmp(&place(b))
            .then(x(a).total_cmp(&x(b)))
            .then(a.key.occurrence.cmp(&b.key.occurrence))
    });
    let trends = super::trend::place(
        fits,
        |_, x, y| {
            Point::new(
                frame.x.map_value(x, frame.x_px.0, frame.x_px.1),
                frame.y.map_value(y, frame.y_px.0, frame.y_px.1),
            )
        },
        frame.plot,
        &|t: &str| crate::typography::label_size(cascade, t, cartesian::label_face(chart, cascade)),
        &super::ticks::locale(chart),
        cascade.spacing.sm,
    );
    ChartModel {
        kind,
        state: ChartState::Ready,
        series: series.to_vec(),
        x_ticks: frame.x_ticks,
        y_ticks: frame.y_ticks,
        x: frame.x,
        y: frame.y,
        plot: frame.plot,
        marks: MarkIndex { marks },
        rtl,
        total: None,
        trends,
        y2: Scale::None,
        y2_ticks: Vec::new(),
    }
}

/// Paint the dots / bubbles.
pub(crate) fn paint(
    chart: &Chart,
    model: &ChartModel,
    ctx: &mut LocalPaintCtx<'_, '_>,
    bounds: Rect<Local>,
) {
    let options = &chart.options;
    cartesian::paint_axes(chart, model, ctx, bounds);
    cartesian::paint_connections(chart, model, ctx, bounds);
    let theme = ctx.app_theme();
    let looks: Vec<_> = model
        .marks
        .marks
        .iter()
        .map(|m| {
            let fill = palette::mark_color(theme, m);
            (fill, palette::texture_ink(theme, fill))
        })
        .collect();
    let (spacing, width) = palette::texture_metrics(theme);
    // Largest first, so a small bubble is never hidden under a big one.
    let mut order: Vec<usize> = (0..model.marks.marks.len()).collect();
    let radius = |i: &usize| {
        if let MarkShape::Circle { radius, .. } = model.marks.marks[*i].shape {
            radius
        } else {
            0.0
        }
    };
    order.sort_by(|a, b| radius(b).total_cmp(&radius(a)));
    // A dot beyond an axis end is clipped at the plot's edge (one inside it
    // keeps clear of the edge by the frame's inset).
    let plot = Rect::<Local>::new(
        bounds.origin.x + model.plot.origin.x,
        bounds.origin.y + model.plot.origin.y,
        model.plot.size.width,
        model.plot.size.height,
    );
    ctx.painter.save();
    ctx.painter.clip_rect(plot);
    for i in order {
        let m = &model.marks.marks[i];
        let MarkShape::Circle { center, radius } = m.shape else {
            continue;
        };
        let (fill, line_ink) = looks[i];
        // A dot too small to carry lines stays flat.
        let texture = (options.texture && radius >= spacing)
            .then(|| (line_ink, palette::texture_normal(m.slot), spacing, width));
        let disc = pie::wedge_rings(center, 0.0, radius, 0.0, std::f32::consts::TAU, 0.0);
        pie::fill_mark(ctx, &disc, fill, texture);
    }
    ctx.painter.restore();
    cartesian::paint_trends_of(chart, model, ctx, bounds);
    cartesian::paint_point_labels(chart, model, ctx, bounds);
}
