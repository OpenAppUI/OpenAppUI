//! Accessibility: the chart node (title, else a catalog summary),
//! FLAT point / slice items with the series in the name, and ONE grid, the
//! data table — the same tree on every platform.
//!
//! Every word comes from the `## Charts` catalog block and every data text
//! from the one x / y formatter (`ticks::format_x` / `format_y`), so AX speaks
//! what the axes paint. Series are not grids (a point published
//! through the grid door would be announced as a cell). The publish engine
//! stamps `size_of_set` container-wide, so an item's position is its index
//! among the visible marks (series by series, x order).

use std::hash::{Hash, Hasher};

use openapp_a11y::{AxGrid, AxItem, AxRole};
use openapp_widget::{AccessibilityNode, AxItemCollection};

use super::model::{ChartKind, ChartModel, ChartState, Mark, MarkShape, Scale, SeriesInfo, XValue};
use super::scale::seconds;
use super::ticks::{format_series_y, format_size, format_x, format_y};
use super::Chart;
use crate::bundled_i18n::tr;
use crate::collection_a11y::{
    ax_readout, column_header, grid, grid_cell, grid_row, item_node_full, percent_readout,
    GridPlace,
};

/// Half the side of a line vertex's item frame: a vertex has no area of its
/// own, so its item claims a small square around it.
const VERTEX_HALF: f32 = 6.0;

/// One data-table cell: its text and the frame of the mark it reads from.
type TableCell = (String, Option<[f32; 4]>);
/// One data-table row: its stable key and its cells.
type TableRow = (u64, Vec<TableCell>);

/// The data table's grid key (one table per chart).
const TABLE_KEY: u64 = 0x6368_6172_745f_7462;
/// The data table's header-row key.
const HEADER_KEY: u64 = 0x6368_6172_745f_6864;

/// The chart's own node: a `Group` named by the title, else by the catalog
/// summary. A non-`Ready` state speaks its catalog text as the value.
pub(crate) fn node(chart: &Chart, model: &ChartModel) -> AccessibilityNode {
    let name = match &chart.options.title {
        Some(title) => title.to_string(),
        None => summary(chart, model),
    };
    let value = match &model.state {
        // The keyboard cursor's point: an arrow step moves it and the
        // chart speaks the point it landed on — the items carry no focus of
        // their own (they are synthetic, not focusable nodes).
        ChartState::Ready => super::interact::cursor(chart)
            .and_then(|key| model.marks.marks.iter().find(|m| m.key == key))
            .map(|mark| point_name(chart, model, mark)),
        ChartState::Empty => Some(ax_readout(tr!("chart-state-empty"))),
        ChartState::Loading => Some(ax_readout(tr!("chart-state-loading"))),
        ChartState::Error(_) => Some(ax_readout(tr!("chart-state-error"))),
    };
    AccessibilityNode::new(AxRole::Group)
        .with_name(Some(name))
        .with_value(value)
}

/// One `ListItem` per visible mark, named by [`point_name`], framed by its
/// mark geometry, selected when it is the chart's selection.
pub(crate) fn items(chart: &Chart, model: &ChartModel) -> Option<AxItemCollection> {
    if model.state != ChartState::Ready {
        return None;
    }
    let selected = chart.selection.as_ref().and_then(|s| s.peek());
    let mut items: Vec<AxItem> = visible(model)
        .into_iter()
        .enumerate()
        .map(|(position, mark)| {
            AxItem::new(
                hash_of(&mark.key),
                position,
                item_node_full(
                    AxRole::ListItem,
                    Some(point_name(chart, model, mark)),
                    selected.as_ref() == Some(&mark.key),
                    None,
                    None,
                ),
            )
            .with_rect(Some(rect_of(model, &mark.shape)))
        })
        .collect();
    // Each trendline after the points: its kind and (of several) its series.
    for t in &model.trends {
        let (l, tp, r, b) = t.path.iter().fold(
            (
                f32::INFINITY,
                f32::INFINITY,
                f32::NEG_INFINITY,
                f32::NEG_INFINITY,
            ),
            |(l, tp, r, b), p| (l.min(p.x), tp.min(p.y), r.max(p.x), b.max(p.y)),
        );
        let rect = l
            .is_finite()
            .then_some([l, tp, (r - l).max(1.0), (b - tp).max(1.0)]);
        let position = items.len();
        items.push(
            AxItem::new(
                hash_of(&("trend", &t.series)),
                position,
                item_node_full(
                    AxRole::ListItem,
                    Some(trend_name(model, t)),
                    false,
                    None,
                    None,
                ),
            )
            .with_rect(rect),
        );
    }
    Some(AxItemCollection::new(items.len(), items))
}

/// The data table: a header row, then one row per x with one column per
/// visible series (a pie: one row per slice, label | value | share).
pub(crate) fn grids(chart: &Chart, model: &ChartModel) -> Vec<(u64, AxGrid)> {
    if model.state != ChartState::Ready {
        return Vec::new();
    }
    let marks = visible(model);
    let (header, rows): (Vec<String>, Vec<TableRow>) = match model.kind {
        // Rings: a row per category, a column per ring (its values).
        ChartKind::Pie { .. } if super::pie::ring_count(model) > 1 => {
            let mut rings: Vec<&super::model::SeriesKey> = Vec::new();
            let mut cats: Vec<&XValue> = Vec::new();
            for m in &marks {
                if !rings.contains(&&m.key.series) {
                    rings.push(&m.key.series);
                }
                if !cats.contains(&&m.key.x) {
                    cats.push(&m.key.x);
                }
            }
            let mut header = vec![ax_readout(tr!("chart-column-category"))];
            header.extend(rings.iter().map(|k| {
                model
                    .series
                    .iter()
                    .find(|s| s.key == **k)
                    .map(|s| s.label.to_string())
                    .unwrap_or_default()
            }));
            let rows = cats
                .iter()
                .map(|x| {
                    let mut cells = vec![(super::pie::slice_name(chart, x), None)];
                    for k in &rings {
                        let mark = marks.iter().find(|m| m.key.series == **k && m.key.x == **x);
                        cells.push(mark.map_or((String::new(), None), |m| {
                            (format_y(chart, m.value), Some(rect_of(model, &m.shape)))
                        }));
                    }
                    (hash_of(*x), cells)
                })
                .collect();
            (header, rows)
        }
        ChartKind::Pie { .. } => (
            vec![
                ax_readout(tr!("chart-column-category")),
                ax_readout(tr!("chart-column-value")),
                ax_readout(tr!("chart-column-share")),
            ],
            marks
                .iter()
                .map(|m| {
                    let rect = Some(rect_of(model, &m.shape));
                    let share = percent_readout(m.share.unwrap_or(0.0) as f32);
                    (
                        hash_of(&m.key),
                        vec![
                            (super::pie::slice_name(chart, &m.key.x), rect),
                            (format_y(chart, m.value), rect),
                            (share, rect),
                        ],
                    )
                })
                .collect(),
        ),
        _ => {
            let series: Vec<&SeriesInfo> = model.series.iter().filter(|s| !s.hidden).collect();
            // Categories may run along either axis (a horizontal bar chart puts
            // them on y): the column follows the data's own x kind.
            let categorical = marks
                .first()
                .is_some_and(|m| matches!(m.key.x, XValue::Category(_) | XValue::Other));
            let x_column = if categorical {
                tr!("chart-column-category")
            } else {
                tr!("chart-column-x")
            };
            let mut header = vec![ax_readout(x_column)];
            // A secondary-axis series says so (a guardrail of the second scale).
            header.extend(
                series
                    .iter()
                    .map(|s| match (series.len(), s.label.is_empty()) {
                        (1, true) => ax_readout(tr!("chart-column-value")),
                        _ if model.y2 != Scale::None
                            && chart.options.secondary.contains(&s.key) =>
                        {
                            ax_readout(std::borrow::Cow::Owned(super::legend::secondary_label(
                                &s.label,
                            )))
                        }
                        _ => s.label.to_string(),
                    }),
            );
            // A single-series bubble chart adds its sizes as a column; with
            // several series the size is spoken in each point's name only.
            let sizes =
                series.len() == 1 && matches!(model.kind, ChartKind::Scatter { bubbles: true });
            if sizes {
                header.push(ax_readout(tr!("chart-column-size")));
            }
            let rows = xs_in_order(model, &marks)
                .into_iter()
                .map(|(x, occurrence)| {
                    let mut cells = vec![(format_x(chart, x), None)];
                    for s in &series {
                        let mark = marks.iter().find(|m| {
                            m.key.series == s.key && m.key.x == *x && m.key.occurrence == occurrence
                        });
                        cells.push(mark.map_or((String::new(), None), |m| {
                            (
                                format_series_y(chart, &m.key.series, m.value),
                                Some(rect_of(model, &m.shape)),
                            )
                        }));
                        if sizes {
                            let size = mark.and_then(|m| {
                                m.size.map(|size| {
                                    (format_size(chart, size), Some(rect_of(model, &m.shape)))
                                })
                            });
                            cells.push(size.unwrap_or((String::new(), None)));
                        }
                    }
                    (
                        if occurrence == 0 {
                            hash_of(x)
                        } else {
                            hash_of(&(x, occurrence))
                        },
                        cells,
                    )
                })
                .collect();
            (header, rows)
        }
    };
    let n = header.len();
    let row_count = rows.len();
    let mut out = Vec::with_capacity(row_count + 1);
    let header_cells = header
        .into_iter()
        .enumerate()
        .map(|(col, name)| column_header(HEADER_KEY ^ col as u64, col, col, n, Some(name), None))
        .collect();
    out.push(grid_row(HEADER_KEY, None, n, header_cells));
    for (row, (key, cells)) in rows.into_iter().enumerate() {
        let cells = cells
            .into_iter()
            .enumerate()
            .map(|(col, (name, rect))| {
                let at = GridPlace {
                    row: row + 1,
                    col,
                    col_count: n,
                    span: None,
                };
                grid_cell(hash_of(&(key, col)), col, at, Some(name), rect)
            })
            .collect();
        out.push(grid_row(key, Some((row, row_count)), n, cells));
    }
    let mut table = grid(row_count, out);
    table.grid.name = Some(ax_readout(tr!("chart-table")));
    vec![(TABLE_KEY, table)]
}

/// THE text of one point or slice: its AX item name and its hover tooltip.
/// A slice speaks label, share and value; a point its x and value, with the
/// series when more than one series is visible, and a bubble its size. The
/// fold slice's key is `XValue::Other`, which `format_x` names from the
/// catalog (`chart-other`).
pub(crate) fn point_name(chart: &Chart, model: &ChartModel, mark: &Mark) -> String {
    if let Some(format) = &chart.point_formatter {
        let point = super::ChartPoint {
            key: &mark.key,
            value: mark.value,
            share: mark.share,
            size: mark.size,
        };
        if let Some(text) = format(point, &super::ticks::locale(chart)) {
            return text;
        }
    }
    let x = if matches!(model.kind, ChartKind::Pie { .. }) {
        super::pie::slice_name(chart, &mark.key.x)
    } else {
        format_x(chart, &mark.key.x)
    };
    let value = format_series_y(chart, &mark.key.series, mark.value);
    if let Some(share) = mark.share {
        let share = percent_readout(share as f32);
        // A ring of several says which series it is.
        if super::pie::ring_count(model) > 1 {
            let series = model
                .series
                .iter()
                .find(|s| s.key == mark.key.series)
                .map(|s| s.label.to_string())
                .unwrap_or_default();
            return ax_readout(tr!(
                "chart-slice-series",
                label = x,
                series = series,
                share = share,
                value = value
            ));
        }
        return ax_readout(tr!("chart-slice", label = x, share = share, value = value));
    }
    let point = if visible_series(model) > 1 {
        let series = model
            .series
            .iter()
            .find(|s| s.key == mark.key.series)
            .map(|s| s.label.to_string())
            .unwrap_or_default();
        ax_readout(tr!(
            "chart-point-series",
            x = x,
            series = series,
            value = value
        ))
    } else {
        ax_readout(tr!("chart-point", x = x, value = value))
    };
    match mark.size {
        Some(size) => ax_readout(tr!(
            "chart-point-size",
            point = point,
            size = format_size(chart, size)
        )),
        None => point,
    }
}

/// A trendline's name: its kind, with its series when several are visible.
fn trend_name(model: &ChartModel, trend: &super::model::Trend) -> String {
    use super::model::Trendline;
    let kind = ax_readout(match trend.kind {
        Trendline::Linear => tr!("chart-trend-linear"),
        Trendline::Exponential => tr!("chart-trend-exponential"),
        Trendline::Logarithmic => tr!("chart-trend-logarithmic"),
        Trendline::Power => tr!("chart-trend-power"),
        Trendline::Polynomial(_) => tr!("chart-trend-polynomial"),
        Trendline::MovingAverage(_) => tr!("chart-trend-moving-average"),
    });
    let name = if visible_series(model) > 1 {
        let series = model
            .series
            .iter()
            .find(|s| s.key == trend.series)
            .map(|s| s.label.to_string())
            .unwrap_or_default();
        ax_readout(tr!("chart-trendline-series", kind = kind, series = series))
    } else {
        ax_readout(tr!("chart-trendline", kind = kind))
    };
    // With its equation and R² when shown.
    match trend.labels.as_slice() {
        [] => name,
        [(_, one)] => ax_readout(tr!(
            "chart-trendline-equation",
            trend = name,
            equation = one.clone()
        )),
        [(_, equation), (_, r_squared), ..] => ax_readout(tr!(
            "chart-trendline-fit",
            trend = name,
            equation = equation.clone(),
            r_squared = r_squared.clone()
        )),
    }
}

/// The summary name of an untitled chart: the kind and the visible series
/// count (slices for a pie), plus the x range on a time axis.
fn summary(chart: &Chart, model: &ChartModel) -> String {
    let kind = kind_name(model.kind);
    if matches!(model.kind, ChartKind::Pie { .. }) {
        // Rings are series; one ring is counted in slices.
        let rings = super::pie::ring_count(model);
        if rings > 1 {
            return ax_readout(tr!("chart-summary", kind = kind, series = rings as u64));
        }
        return ax_readout(tr!(
            "chart-summary-slices",
            kind = kind,
            count = model.marks.marks.len() as u64
        ));
    }
    let series = visible_series(model) as u64;
    let marks = visible(model);
    let times = marks.iter().filter_map(|m| Some((seconds(&m.key.x)?, *m)));
    if let (Scale::Time { .. }, Some((_, first)), Some((_, last))) = (
        &model.x,
        times.clone().min_by_key(|(at, _)| *at),
        times.max_by_key(|(at, _)| *at),
    ) {
        let (from, to) = (format_x(chart, &first.key.x), format_x(chart, &last.key.x));
        return ax_readout(tr!(
            "chart-summary-range",
            kind = kind,
            series = series,
            from = from,
            to = to
        ));
    }
    ax_readout(tr!("chart-summary", kind = kind, series = series))
}

fn kind_name(kind: ChartKind) -> String {
    ax_readout(match kind {
        ChartKind::Line { area: false, .. } => tr!("chart-kind-line"),
        ChartKind::Line { area: true, .. } => tr!("chart-kind-area"),
        ChartKind::Bar { .. } => tr!("chart-kind-bar"),
        ChartKind::Scatter { bubbles: false } => tr!("chart-kind-scatter"),
        ChartKind::Scatter { bubbles: true } => tr!("chart-kind-bubble"),
        ChartKind::Pie { donut: None } => tr!("chart-kind-pie"),
        ChartKind::Pie { donut: Some(_) } => tr!("chart-kind-donut"),
        ChartKind::Sparkline { .. } => tr!("chart-kind-sparkline"),
    })
}

/// The marks of the visible series, in index order (series by series, x order).
fn visible(model: &ChartModel) -> Vec<&Mark> {
    model
        .marks
        .marks
        .iter()
        .filter(|m| {
            !model
                .series
                .iter()
                .any(|s| s.key == m.key.series && s.hidden)
        })
        .collect()
}

fn visible_series(model: &ChartModel) -> usize {
    model.series.iter().filter(|s| !s.hidden).count()
}

/// The distinct x values of `marks`: in category order on a category axis,
/// ascending on a number or time axis, else in first-seen order.
fn xs_in_order<'m>(model: &ChartModel, marks: &[&'m Mark]) -> Vec<(&'m XValue, u32)> {
    let mut xs: Vec<(&XValue, u32)> = Vec::new();
    for m in marks {
        if !xs
            .iter()
            .any(|(x, n)| **x == m.key.x && *n == m.key.occurrence)
        {
            xs.push((&m.key.x, m.key.occurrence));
        }
    }
    match &model.x {
        Scale::Category { positions, .. } => {
            xs.sort_by_key(|(x, n)| {
                positions
                    .iter()
                    .position(|(p, k)| p == *x && k == n)
                    .unwrap_or(usize::MAX)
            });
        }
        _ => xs.sort_by(|(a, _), (b, _)| match (a, b) {
            (XValue::Number(a), XValue::Number(b)) => a.total_cmp(b),
            _ => match (seconds(a), seconds(b)) {
                (Some(a), Some(b)) => a.cmp(&b),
                _ => std::cmp::Ordering::Equal,
            },
        }),
    }
    xs
}

/// A mark's widget-local frame `[x, y, w, h]`, clipped to the plot: a vertex
/// or dot at the plot's edge would otherwise claim a frame outside the chart.
fn rect_of(model: &ChartModel, shape: &MarkShape) -> [f32; 4] {
    let [x, y, w, h] = match *shape {
        MarkShape::Rect(r) => [r.origin.x, r.origin.y, r.size.width, r.size.height],
        MarkShape::Circle { center, radius } => [
            center.x - radius,
            center.y - radius,
            2.0 * radius,
            2.0 * radius,
        ],
        MarkShape::Vertex(p) => [
            p.x - VERTEX_HALF,
            p.y - VERTEX_HALF,
            2.0 * VERTEX_HALF,
            2.0 * VERTEX_HALF,
        ],
        MarkShape::Wedge {
            center,
            inner,
            outer,
            start,
            sweep,
        } => wedge_bounds(center.x, center.y, inner, outer, start, sweep),
    };
    let p = model.plot;
    let (x0, y0) = (x.max(p.origin.x), y.max(p.origin.y));
    let (x1, y1) = (
        (x + w).min(p.origin.x + p.size.width),
        (y + h).min(p.origin.y + p.size.height),
    );
    if x1 > x0 && y1 > y0 {
        [x0, y0, x1 - x0, y1 - y0]
    } else {
        [x, y, w, h]
    }
}

/// The bounding box of a ring sector (angles clockwise from 12 o'clock): its
/// four corners plus every axis extreme the sweep crosses.
fn wedge_bounds(cx: f32, cy: f32, inner: f32, outer: f32, start: f32, sweep: f32) -> [f32; 4] {
    let at = |r: f32, a: f32| (cx + r * a.sin(), cy - r * a.cos());
    let mut points = vec![
        at(inner, start),
        at(outer, start),
        at(inner, start + sweep),
        at(outer, start + sweep),
    ];
    let quarter = std::f32::consts::FRAC_PI_2;
    let mut k = (start / quarter).ceil();
    while k * quarter <= start + sweep {
        points.push(at(outer, k * quarter));
        k += 1.0;
    }
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for (x, y) in points {
        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
    }
    [x0, y0, x1 - x0, y1 - y0]
}

/// A stable AX key: the hash of a point's identity, so a point keeps its node
/// across data changes that keep it.
fn hash_of(value: &impl Hash) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    value.hash(&mut h);
    h.finish()
}
