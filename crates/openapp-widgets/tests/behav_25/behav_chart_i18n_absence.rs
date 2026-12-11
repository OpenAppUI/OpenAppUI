//! Chart heat lane D — no literal words: every word a chart speaks or paints
//! comes from the catalogs.
//!
//! Under `ja` and under `ar-EG`, every chart kind (and the empty, loading and
//! error states) is built over data whose labels are in the locale's own
//! script, laid out and painted. Then every string the chart SPEAKS (node
//! name and value, item names, the data table's grid / header / cell names)
//! and every text it PAINTS (axis ticks, labels, legend, state text, donut
//! centre) is collected. None may contain an ASCII letter: the data carries
//! none, the locale's digits and separators are not letters, so a Latin
//! letter can only be a literal English word in the chart code ("series",
//! "Other", "No data", "Data table", a kind name, a unit). The one exception
//! is a string that IS the locale's `chart-column-x` value (ja writes the x
//! column "X" by convention; the catalog file is the oracle). The arm is not
//! vacuous: each locale must speak its own catalog's kind name (oracle = the
//! bundled `.ftl` file) and paint at least one text per cartesian kind.
//!
//! COMPILE-GATED (heat rule): the kind constructors land with lanes A and B.
//! Registered in `main.rs` by lane D's integration commit.
//!
//! # DO NOT delete / `#[ignore]` / weaken.
#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use openapp_geo::space::{Committed, Rect};
use openapp_geo::Locale;
use openapp_paint::test_support::MockPainter;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::Widget;
use openapp_widgets::{
    bar_chart, line_chart, pie_chart, scatter_chart, sparkline, Chart, ChartState, DataPoint,
    SeriesKey, TypedChart, XValue,
};

const W: f32 = 480.0;
const H: f32 = 300.0;

/// A locale under test: its BCP-47 tag, its catalog directory, and the data
/// labels in its own script (two series, three categories, two slices).
struct Script {
    tag: &'static str,
    dir: &'static str,
    series: [&'static str; 2],
    categories: [&'static str; 3],
    slices: [&'static str; 2],
    error: &'static str,
}

const SCRIPTS: [Script; 2] = [
    Script {
        tag: "ja",
        dir: "ja",
        series: ["東京", "大阪"],
        categories: ["一月", "二月", "三月"],
        slices: ["欧州", "亜州"],
        error: "読み込みに失敗",
    },
    Script {
        tag: "ar-EG",
        dir: "ar",
        series: ["القاهرة", "دبي"],
        categories: ["يناير", "فبراير", "مارس"],
        slices: ["أوروبا", "آسيا"],
        error: "تعذر التحميل",
    },
];

fn catalog(dir: &str, key: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("i18n")
        .join(dir)
        .join("widgets.ftl");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    text.lines()
        .find_map(|l| {
            let (k, v) = l.split_once('=')?;
            (k.trim() == key).then(|| v.trim().to_string())
        })
        .unwrap_or_else(|| panic!("the {dir} catalog has no `{key}`"))
}

fn point(series: &str, x: XValue, y: f64, size: Option<f64>) -> DataPoint {
    DataPoint::new(SeriesKey(series.into()), x, y).with_size(size)
}

/// App rows of `DataPoint`s as a chart: the accessors chain on the
/// constructor's typed front, `Chart::from` hands back the chart.
fn rows(front: TypedChart<DataPoint>) -> Chart {
    Chart::from(
        front
            .x(|p: &DataPoint| p.x.clone())
            .y(|p: &DataPoint| p.y)
            .series(|p: &DataPoint| p.series.clone()),
    )
}

fn two_series(s: &Script) -> Vec<DataPoint> {
    let mut out = Vec::new();
    for (series, ys) in s.series.iter().zip([[10.0, 20.0, 30.0], [5.0, 15.0, 25.0]]) {
        for (label, y) in s.categories.iter().zip(ys) {
            out.push(point(series, XValue::Category((*label).into()), y, None));
        }
    }
    out
}

fn numbers() -> Vec<DataPoint> {
    [4.0, 8.0, 6.0, 9.0]
        .iter()
        .enumerate()
        .map(|(i, y)| point("", XValue::Number(i as f64), *y, None))
        .collect()
}

/// A bubble chart: the size ACCESSOR (chained on the constructor) makes it one.
fn bubbles() -> Box<dyn Widget> {
    let rows = vec![(1.0_f64, 2.0_f64, 3.0_f64), (4.0, 5.0, 6.0)];
    Box::new(Chart::from(
        scatter_chart(rows)
            .x(|r: &(f64, f64, f64)| r.0)
            .y(|r: &(f64, f64, f64)| r.1)
            .size(|r: &(f64, f64, f64)| r.2),
    ))
}

/// Eight slices, folded after three: the fold speaks the catalog's "Other".
fn slices(s: &Script) -> Vec<DataPoint> {
    let mut out = vec![
        point("", XValue::Category(s.slices[0].into()), 30.0, None),
        point("", XValue::Category(s.slices[1].into()), 10.0, None),
    ];
    for (i, label) in s.categories.iter().enumerate() {
        out.push(point(
            "",
            XValue::Category((*label).into()),
            1.0 + i as f64,
            None,
        ));
    }
    out
}

/// `chart` as the widget under test.
fn boxed(chart: Chart) -> Box<dyn Widget> {
    Box::new(chart)
}

/// Every chart under test, with the catalog kind key its summary names
/// (`None` for a state chart, which speaks its state instead).
fn charts(s: &Script) -> Vec<(&'static str, Option<&'static str>, Box<dyn Widget>)> {
    let error = Signal::new(ChartState::Error(s.error.into()));
    let loading = Signal::new(ChartState::Loading);
    vec![
        (
            "line",
            Some("chart-kind-line"),
            boxed(rows(line_chart(two_series(s)))),
        ),
        (
            "area",
            Some("chart-kind-area"),
            boxed(rows(line_chart(two_series(s))).area().stacked()),
        ),
        (
            "bar",
            Some("chart-kind-bar"),
            boxed(rows(bar_chart(two_series(s))).stacked()),
        ),
        (
            "horizontal bar",
            Some("chart-kind-bar"),
            boxed(rows(bar_chart(two_series(s))).horizontal()),
        ),
        (
            "scatter",
            Some("chart-kind-scatter"),
            boxed(rows(scatter_chart(numbers()))),
        ),
        ("bubble", Some("chart-kind-bubble"), bubbles()),
        (
            "pie",
            Some("chart-kind-pie"),
            boxed(rows(pie_chart(slices(s))).fold_after(3)),
        ),
        (
            "donut",
            Some("chart-kind-donut"),
            boxed(rows(pie_chart(slices(s))).donut(0.6).center(s.series[0])),
        ),
        (
            "sparkline",
            Some("chart-kind-sparkline"),
            boxed(rows(sparkline(numbers()))),
        ),
        (
            "empty",
            None,
            boxed(rows(line_chart(Vec::<DataPoint>::new()))),
        ),
        (
            "loading",
            None,
            boxed(rows(line_chart(two_series(s))).state(loading.read_only())),
        ),
        (
            "error",
            None,
            boxed(rows(line_chart(two_series(s))).state(error.read_only())),
        ),
    ]
}

/// Every string `chart` speaks.
fn spoken(chart: &dyn Widget) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(node) = chart.accessibility() {
        out.extend(node.name);
        out.extend(node.value);
    }
    if let Some(items) = chart.accessibility_items() {
        out.extend(items.items.into_iter().filter_map(|i| i.node.name));
    }
    for (_, grid) in chart.accessibility_grids() {
        out.extend(grid.grid.name);
        for row in grid.rows {
            out.extend(row.row.name);
            out.extend(row.cells.items.into_iter().filter_map(|c| c.node.name));
        }
    }
    out
}

/// Every text `painter` recorded, in paint order.
fn painted(painter: &MockPainter) -> Vec<String> {
    painter
        .paragraph_records()
        .iter()
        .filter_map(|r| {
            r.cache_key
                .as_ref()
                .map(|k| k.paragraph_inputs_for_test().0.to_owned())
        })
        .collect()
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=under ja and ar-EG, every chart kind and the empty / loading / error states built over native-script data speak (node, items, data table) and paint (ticks, labels, legend, state text) no ASCII letter, while each speaks its locale's catalog kind name and every cartesian kind paints text
#[test]
fn no_chart_word_is_a_literal_under_ja_and_ar() {
    let findings = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let mut findings = Vec::new();
        let scope = SignalScope::new();
        scope.run(|| {
            let svc = openapp_i18n::install_locale_service("en-US".parse::<Locale>().expect("tag"));
            for s in &SCRIPTS {
                svc.set_locale(s.tag.parse::<Locale>().expect("tag"));
                for (what, kind_key, chart) in charts(s) {
                    let mut chart = chart;
                    let mut geometry = common::FixtureGeometry::default();
                    geometry.prepare(&mut *chart, Rect::<Committed>::new(0.0, 0.0, W, H));
                    let painter = geometry.paint_into_mock(&*chart);
                    let says = spoken(&*chart);
                    let paints = painted(&painter);
                    // The one catalog value that is a Latin letter by the
                    // locale's own convention (ja writes the x column "X").
                    let column_x = catalog(s.dir, "chart-column-x");
                    for text in says.iter().map(|t| ("speaks", t)).chain(paints.iter().map(|t| ("paints", t))) {
                        if *text.1 != column_x && text.1.chars().any(|c| c.is_ascii_alphabetic()) {
                            findings.push(format!("{} {what}: {} {:?} — a Latin letter is a literal word", s.tag, text.0, text.1));
                        }
                    }
                    if let Some(key) = kind_key {
                        let kind = catalog(s.dir, key);
                        if !says.iter().any(|t| t.contains(&kind)) {
                            findings.push(format!("{} {what}: speaks {says:?}, none carries its catalog kind name {kind:?}", s.tag));
                        }
                        if !matches!(what, "pie" | "donut" | "sparkline") && paints.is_empty() {
                            findings.push(format!("{} {what}: paints no text (axis ticks expected)", s.tag));
                        }
                    }
                }
            }
        });
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
                .expect("register locale owner");
            registry
                .reset_selected(&["openapp_i18n::locale_service::signals"])
                .expect("reset locale after teardown")
        };
        findings
    });
    assert!(
        findings.is_empty(),
        "[chart lane D — i18n absence] {} finding(s):\n{}",
        findings.len(),
        findings.join("\n")
    );
}
