//! Chart heat lane D — umbrella reachability, COMPILE-TIME witness.
//!
//! Every chart symbol an app touches is named ONLY through `openapp::` paths,
//! so a missing umbrella re-export is unnameable and this file fails to
//! compile (E0432 / E0433). The mechanical completeness arm (every public
//! chart name, parsed from the sources) is the sibling
//! `apih_chart_every_public_name_reaches_the_umbrella.rs`; this file proves
//! the names resolve AND compose: each kind constructor, the data shapes, the
//! model keys an app reads back (selection, hidden series) and the RichDocArea
//! embed renderer. App rows chain their accessors on the constructor (there
//! is no `rows(..)` wrapper, coordinator ruling).
//!
//! Registered by lane D's integration commit (the flat re-exports).
//!
//! # DO NOT delete / `#[ignore]` / weaken.
#![allow(dead_code)]

use std::rc::Rc;

use openapp::{
    bar_chart, line_chart, pie_chart, scatter_chart, sparkline, Chart, ChartDatum, ChartRenderer,
    ChartState, DataPoint, HiddenSeries, IntoRows, LegendPlacement, PointKey, SeriesKey, Signal,
    TypedChart, XValue,
};

#[derive(Clone)]
struct Reading {
    day: u32,
    city: &'static str,
    temp: f64,
}

/// Every kind from ready data (`ChartDatum` rows); `Chart::from` hands back
/// the chart from the constructor's typed front.
fn _every_kind_constructor() -> Vec<Chart> {
    vec![
        Chart::from(sparkline(vec![1.0, 3.0, 2.0])),
        Chart::from(line_chart(vec![(1.0, 3.2), (2.0, 4.1)])),
        Chart::from(bar_chart([("Mon", 3.0), ("Tue", 5.0)]).horizontal()),
        Chart::from(pie_chart(vec![("North", 3.0), ("South", 1.0)]).donut(0.6)),
        Chart::from(scatter_chart(vec![(1.0, 2.0), (3.0, 4.0)])),
    ]
}

fn _bubbles() -> impl openapp::Widget {
    scatter_chart(vec![(1.0_f64, 2.0_f64, 3.0_f64)])
        .x(|r: &(f64, f64, f64)| r.0)
        .y(|r: &(f64, f64, f64)| r.1)
        .size(|r: &(f64, f64, f64)| r.2)
}

/// App rows: the accessors chain on the constructor (no `rows(..)` wrapper),
/// and every `Chart` builder stays reachable after them.
fn _rows_with_series(data: Vec<Reading>) -> impl openapp::Widget {
    line_chart(data)
        .x(|r: &Reading| r.day)
        .y(|r: &Reading| r.temp)
        .series(|r: &Reading| r.city)
        .title("Temperature")
}

/// App rows go through `IntoRows`; the typed front is `TypedChart`.
fn _rows_door<T: Clone + 'static>(data: impl IntoRows<T>) -> TypedChart<T> {
    line_chart(data)
}

fn _datum<D: ChartDatum>(_: D) {}

/// The points a chart reads (its accessors' output and the selection keys).
fn _point(_: &DataPoint) {}

fn _model_keys(
    selection: Signal<Option<PointKey>>,
    hidden: Signal<HiddenSeries>,
    state: Signal<ChartState>,
) -> Chart {
    let _ = (
        SeriesKey::single(),
        XValue::Number(1.0),
        LegendPlacement::default(),
    );
    Chart::from(line_chart(vec![(1.0, 2.0)]))
        .selection(selection)
        .hidden(hidden)
        .state(state.read_only())
}

/// The document embed: a `Chart` is the payload, `ChartRenderer` its renderer
/// (pre-seeded; an app registration overrides it).
fn _embed(
    model: openapp::SharedRichDocModel,
    handle: openapp::RichDocAreaHandle,
) -> openapp::RichDocArea {
    let _ = handle.insert_embed(Rc::new(Chart::from(line_chart(vec![1.0, 2.0]))));
    openapp::rich_doc_area_shared(model).embed_renderer_for(ChartRenderer)
}
