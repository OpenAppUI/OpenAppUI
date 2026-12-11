//! Chart heat lane D — the accessibility tree of every chart kind.
//!
//! The PLAN's AX contract, with the coordinator's heat ruling (series are not
//! AxGrids): a chart publishes
//! 1. its own node, `AxRole::Group`, named by its title, else by the catalog
//!    summary (`chart-summary*`: the kind name from `chart-kind-*` and the
//!    series or slice count);
//! 2. FLAT point / slice items through the per-item machinery
//!    (`accessibility_items`): one `AxRole::ListItem` per visible mark, a
//!    stable key, an absolute position `0..total`, a widget-local rect inside
//!    the chart, and a catalog name that carries the value (and the series
//!    for a multi-series chart, the share for a slice);
//! 3. exactly ONE grid, the data table (`accessibility_grids`): `AxRole::Grid`
//!    named `chart-table`, a header row of `ColumnHeader` cells, then ONE ROW
//!    PER X with ONE COLUMN PER SERIES (coordinator ruling): the x column is
//!    `chart-column-category` / `chart-column-x`, each series column is named
//!    by the series label (a single unnamed series: `chart-column-value`;
//!    bubbles add `chart-column-size`); a pie is label | value | share.
//!
//! The words come from the bundled en-US catalog FILE (the oracle is the
//! file, not a transcription); values are integers so every formatter speaks
//! them as plain digits. A hidden series speaks no items; the empty and
//! loading states speak the state's catalog text and publish no items.
//! A consumer arm mounts a line chart and resolves the same tree through a
//! real `accesskit_consumer::Tree`: the items and the table are the chart
//! node's children and every item carries its own frame.
//!
//! COMPILE-GATED (heat rule): the kind constructors land with lanes A and B,
//! `.hidden(..)` / `.state(..)` with lanes C and A. Registered in `main.rs` by
//! lane D's integration commit.
//!
//! # DO NOT delete / `#[ignore]` / weaken.
#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::consumer_apply::ConsumerHarness;
use common::on_main;

use std::collections::{BTreeSet, HashSet};
use std::time::Duration;

use openapp_geo::space::{Committed, Rect};
use openapp_geo::{Locale, Size};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{AxRole, Widget, WidgetApp};
use openapp_widgets::{
    bar_chart, line_chart, pie_chart, scatter_chart, sparkline, Chart, ChartState, DataPoint,
    SeriesKey, TypedChart, XValue,
};

const W: f32 = 480.0;
const H: f32 = 300.0;

/// `key`'s value in the bundled en-US catalog (single-line messages only).
fn catalog(key: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n/en-US/widgets.ftl");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    text.lines()
        .find_map(|l| {
            let (k, v) = l.split_once('=')?;
            (k.trim() == key).then(|| v.trim().to_string())
        })
        .unwrap_or_else(|| panic!("the en-US catalog has no `{key}`"))
}

fn point(series: &str, x: XValue, y: f64, size: Option<f64>) -> DataPoint {
    DataPoint::new(SeriesKey(series.into()), x, y).with_size(size)
}

fn cat(label: &str) -> XValue {
    XValue::Category(label.into())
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

/// Two series over three categories: North 10 / 20 / 30, South 5 / 15 / 25.
fn two_series() -> Vec<DataPoint> {
    let mut out = Vec::new();
    for (series, ys) in [("North", [10.0, 20.0, 30.0]), ("South", [5.0, 15.0, 25.0])] {
        for (label, y) in ["Jan", "Feb", "Mar"].iter().zip(ys) {
            out.push(point(series, cat(label), y, None));
        }
    }
    out
}

/// One unnamed series: 4, 8, 6, 9 over x = 0..4.
fn one_series() -> Vec<DataPoint> {
    [4.0, 8.0, 6.0, 9.0]
        .iter()
        .enumerate()
        .map(|(i, y)| point("", XValue::Number(i as f64), *y, None))
        .collect()
}

/// Two slices: Europe 30 (75 %), Asia 10 (25 %).
fn slices() -> Vec<DataPoint> {
    vec![
        point("", cat("Europe"), 30.0, None),
        point("", cat("Asia"), 10.0, None),
    ]
}

/// Three bubble rows (x, y, size): the size ACCESSOR makes the scatter a
/// bubble chart (the accessors chain on the constructor).
fn bubbles() -> Vec<(f64, f64, f64)> {
    vec![(1.0, 2.0, 3.0), (4.0, 5.0, 6.0), (7.0, 8.0, 9.0)]
}

/// `chart`, titled when `title` is given, as the widget under test.
fn titled(chart: Chart, title: Option<&'static str>) -> Box<dyn Widget> {
    Box::new(match title {
        Some(title) => chart.title(title),
        None => chart,
    })
}

/// A data-table column header: a catalog key, or a series label (data).
#[derive(Clone, Copy)]
enum Head {
    Key(&'static str),
    Label(&'static str),
}

impl Head {
    fn text(self) -> String {
        match self {
            Head::Key(k) => catalog(k),
            Head::Label(l) => l.to_string(),
        }
    }
}

/// One kind under test: its catalog kind key, the chart, what each item must
/// say, the data table's header and what each of its rows carries.
struct Case {
    what: &'static str,
    kind_key: &'static str,
    /// Builds the chart, titled when given a title.
    chart: fn(Option<&'static str>) -> Box<dyn Widget>,
    /// Per visible point, the words its item name carries.
    items: Vec<Vec<&'static str>>,
    columns: Vec<Head>,
    /// Per data-table row (one per x / slice), the cell texts it carries.
    rows: Vec<Vec<&'static str>>,
}

fn cases() -> Vec<Case> {
    let multi_items = vec![
        vec!["North", "10"],
        vec!["North", "20"],
        vec!["North", "30"],
        vec!["South", "5"],
        vec!["South", "15"],
        vec!["South", "25"],
    ];
    let multi_cols = vec![
        Head::Key("chart-column-category"),
        Head::Label("North"),
        Head::Label("South"),
    ];
    let multi_rows = vec![
        vec!["Jan", "10", "5"],
        vec!["Feb", "20", "15"],
        vec!["Mar", "30", "25"],
    ];
    let single_items = vec![vec!["4"], vec!["8"], vec!["6"], vec!["9"]];
    let single_cols = vec![Head::Key("chart-column-x"), Head::Key("chart-column-value")];
    let single_rows = vec![
        vec!["0", "4"],
        vec!["1", "8"],
        vec!["2", "6"],
        vec!["3", "9"],
    ];
    let pie_cols = vec![
        Head::Key("chart-column-category"),
        Head::Key("chart-column-value"),
        Head::Key("chart-column-share"),
    ];
    let pie_rows = vec![vec!["Europe", "30", "75%"], vec!["Asia", "10", "25%"]];
    vec![
        Case {
            what: "line",
            kind_key: "chart-kind-line",
            chart: |t| titled(rows(line_chart(two_series())), t),
            items: multi_items.clone(),
            columns: multi_cols.clone(),
            rows: multi_rows.clone(),
        },
        Case {
            what: "area",
            kind_key: "chart-kind-area",
            chart: |t| titled(rows(line_chart(two_series())).area(), t),
            items: multi_items.clone(),
            columns: multi_cols.clone(),
            rows: multi_rows.clone(),
        },
        Case {
            what: "stacked area",
            kind_key: "chart-kind-area",
            chart: |t| titled(rows(line_chart(two_series())).area().stacked(), t),
            items: multi_items.clone(),
            columns: multi_cols.clone(),
            rows: multi_rows.clone(),
        },
        Case {
            what: "bar",
            kind_key: "chart-kind-bar",
            chart: |t| titled(rows(bar_chart(two_series())), t),
            items: multi_items.clone(),
            columns: multi_cols.clone(),
            rows: multi_rows.clone(),
        },
        Case {
            what: "stacked bar",
            kind_key: "chart-kind-bar",
            chart: |t| titled(rows(bar_chart(two_series())).stacked(), t),
            items: multi_items.clone(),
            columns: multi_cols.clone(),
            rows: multi_rows.clone(),
        },
        Case {
            what: "horizontal bar",
            kind_key: "chart-kind-bar",
            chart: |t| titled(rows(bar_chart(two_series())).horizontal(), t),
            items: multi_items,
            columns: multi_cols,
            rows: multi_rows,
        },
        Case {
            what: "scatter",
            kind_key: "chart-kind-scatter",
            chart: |t| titled(rows(scatter_chart(one_series())), t),
            items: single_items.clone(),
            columns: single_cols.clone(),
            rows: single_rows.clone(),
        },
        Case {
            what: "bubble",
            kind_key: "chart-kind-bubble",
            chart: |t| {
                let c = scatter_chart(bubbles())
                    .x(|r: &(f64, f64, f64)| r.0)
                    .y(|r: &(f64, f64, f64)| r.1)
                    .size(|r: &(f64, f64, f64)| r.2);
                titled(Chart::from(c), t)
            },
            items: vec![vec!["2", "3"], vec!["5", "6"], vec!["8", "9"]],
            columns: vec![
                Head::Key("chart-column-x"),
                Head::Key("chart-column-value"),
                Head::Key("chart-column-size"),
            ],
            rows: vec![
                vec!["1", "2", "3"],
                vec!["4", "5", "6"],
                vec!["7", "8", "9"],
            ],
        },
        Case {
            what: "pie",
            kind_key: "chart-kind-pie",
            chart: |t| titled(rows(pie_chart(slices())), t),
            items: vec![vec!["Europe", "75%", "30"], vec!["Asia", "25%", "10"]],
            columns: pie_cols.clone(),
            rows: pie_rows.clone(),
        },
        Case {
            what: "donut",
            kind_key: "chart-kind-donut",
            chart: |t| titled(rows(pie_chart(slices())).donut(0.6), t),
            items: vec![vec!["Europe", "75%", "30"], vec!["Asia", "25%", "10"]],
            columns: pie_cols.clone(),
            rows: pie_rows.clone(),
        },
        Case {
            what: "sparkline",
            kind_key: "chart-kind-sparkline",
            chart: |t| titled(rows(sparkline(one_series())), t),
            items: single_items,
            columns: single_cols,
            rows: single_rows,
        },
    ]
}

/// Lay out and paint `chart` at W×H (the model builds), then run `f`.
fn laid_out<R>(chart: Box<dyn Widget>, f: impl FnOnce(&dyn Widget) -> R) -> R {
    let mut chart = chart;
    let mut geometry = common::FixtureGeometry::default();
    geometry.prepare(&mut *chart, Rect::<Committed>::new(0.0, 0.0, W, H));
    let _ = geometry.paint_into_mock(&*chart);
    f(&*chart)
}

fn in_locale<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> R {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        let out = scope.run(|| {
            let _svc =
                openapp_i18n::install_locale_service("en-US".parse::<Locale>().expect("tag"));
            f()
        });
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
                .expect("register locale owner");
            registry
                .reset_selected(&["openapp_i18n::locale_service::signals"])
                .expect("reset locale after teardown")
        };
        out
    })
}

/// Every AX finding for one case.
fn audit(case: &Case, chart: &dyn Widget, titled: bool, findings: &mut Vec<String>) {
    let what = case.what;
    // 1. The chart node.
    match chart.accessibility() {
        None => findings.push(format!("{what}: publishes no node")),
        Some(node) => {
            if node.role != AxRole::Group {
                findings.push(format!("{what}: node role {:?}, want Group", node.role));
            }
            let name = node.name.clone().unwrap_or_default();
            if titled {
                if name != "Quarterly" {
                    findings.push(format!(
                        "{what}: titled chart named {name:?}, want its title \"Quarterly\""
                    ));
                }
            } else if !name.contains(&catalog(case.kind_key)) {
                findings.push(format!(
                    "{what}: untitled chart named {name:?}, want the catalog summary with {:?}",
                    catalog(case.kind_key)
                ));
            }
        }
    }
    // 2. The flat point / slice items.
    let want = case.items.len();
    match chart.accessibility_items() {
        None => findings.push(format!("{what}: publishes no items (want {want})")),
        Some(items) => {
            if items.total != want || items.items.len() != want {
                findings.push(format!(
                    "{what}: {} items of total {}, want {want} of {want}",
                    items.items.len(),
                    items.total
                ));
            }
            let keys: HashSet<u64> = items.items.iter().map(|i| i.key).collect();
            if keys.len() != items.items.len() {
                findings.push(format!("{what}: item keys are not distinct"));
            }
            let positions: BTreeSet<usize> = items.items.iter().map(|i| i.position).collect();
            if positions != (0..items.items.len()).collect() {
                findings.push(format!(
                    "{what}: item positions {positions:?}, want 0..{}",
                    items.items.len()
                ));
            }
            for (item, words) in items.items.iter().zip(&case.items) {
                let name = item.node.name.clone().unwrap_or_default();
                if item.node.role != AxRole::ListItem {
                    findings.push(format!(
                        "{what}: item {name:?} role {:?}, want ListItem",
                        item.node.role
                    ));
                }
                for word in words {
                    if !name.contains(word) {
                        findings.push(format!(
                            "{what}: item named {name:?} does not carry {word:?}"
                        ));
                    }
                }
                match item.rect {
                    None => findings.push(format!(
                        "{what}: item {name:?} has no rect (frameless items are unreachable)"
                    )),
                    Some([x, y, w, h]) => {
                        if !(x >= 0.0
                            && y >= 0.0
                            && w > 0.0
                            && h > 0.0
                            && x + w <= W + 0.5
                            && y + h <= H + 0.5)
                        {
                            findings.push(format!("{what}: item {name:?} rect {:?} is not a non-empty rect inside the chart", [x, y, w, h]));
                        }
                    }
                }
            }
        }
    }
    // 3. Exactly one grid: the data table.
    let grids = chart.accessibility_grids();
    if grids.len() != 1 {
        findings.push(format!(
            "{what}: {} grids, want exactly one (the data table)",
            grids.len()
        ));
        return;
    }
    let table = &grids[0].1;
    if table.grid.role != AxRole::Grid
        || table.grid.name.as_deref() != Some(catalog("chart-table").as_str())
    {
        findings.push(format!(
            "{what}: table node {:?} named {:?}, want Grid named {:?}",
            table.grid.role,
            table.grid.name,
            catalog("chart-table")
        ));
    }
    let want_rows = case.rows.len();
    if table.rows.len() != want_rows + 1 {
        findings.push(format!(
            "{what}: table has {} rows, want a header + {want_rows} (one per x)",
            table.rows.len()
        ));
        return;
    }
    let header: Vec<(AxRole, String)> = table.rows[0]
        .cells
        .items
        .iter()
        .map(|c| (c.node.role, c.node.name.clone().unwrap_or_default()))
        .collect();
    let want_header: Vec<(AxRole, String)> = case
        .columns
        .iter()
        .map(|h| (AxRole::ColumnHeader, h.text()))
        .collect();
    if header != want_header {
        findings.push(format!(
            "{what}: table header {header:?}, want {want_header:?}"
        ));
    }
    for (row, cells) in table.rows[1..].iter().zip(&case.rows) {
        let got: Vec<String> = row
            .cells
            .items
            .iter()
            .map(|c| c.node.name.clone().unwrap_or_default())
            .collect();
        if got.len() != case.columns.len() || got.iter().zip(cells).any(|(g, w)| !g.contains(w)) {
            findings.push(format!(
                "{what}: table row {got:?}, want cells carrying {cells:?}"
            ));
        }
    }
}

// SEAM-TEST-TAXONOMY: cell=D7 × L4; kind=behavioural; mechanism=line, area, stacked area, bar, stacked bar, horizontal bar, scatter, bubble, pie, donut and sparkline each publish a Group node named by the catalog summary, one ListItem per mark (distinct keys, positions 0..n, a rect inside the chart, a catalog name with the value / series / share) and exactly one Grid named chart-table with chart-column-* headers and one row per point
#[test]
fn every_kind_publishes_a_named_node_flat_point_items_and_one_data_table() {
    let findings = in_locale(|| {
        let mut findings = Vec::new();
        for case in cases() {
            laid_out((case.chart)(None), |chart| {
                audit(&case, chart, false, &mut findings)
            });
        }
        findings
    });
    assert!(
        findings.is_empty(),
        "[chart lane D — AX tree per kind] {} finding(s):\n{}",
        findings.len(),
        findings.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D7 × L4; kind=behavioural; mechanism=a titled chart of every kind is named exactly by its title (the summary is only the untitled fallback)
#[test]
fn a_titled_chart_is_named_by_its_title() {
    let findings = in_locale(|| {
        let mut findings = Vec::new();
        for case in cases() {
            laid_out((case.chart)(Some("Quarterly")), |chart| {
                audit(&case, chart, true, &mut findings)
            });
        }
        findings
    });
    assert!(
        findings.is_empty(),
        "[chart lane D — titled] {} finding(s):\n{}",
        findings.len(),
        findings.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D7 × L4; kind=behavioural; mechanism=hiding the South series leaves only North's three points as items and table rows, and the summary counts one series
#[test]
fn a_hidden_series_speaks_no_items() {
    let (items, rows, name) = in_locale(|| {
        let hidden = Signal::new(HashSet::from([SeriesKey("South".into())]));
        laid_out(
            Box::new(rows(line_chart(two_series())).hidden(hidden)),
            |chart| {
                let items: Vec<String> = chart
                    .accessibility_items()
                    .map(|c| {
                        c.items
                            .iter()
                            .map(|i| i.node.name.clone().unwrap_or_default())
                            .collect()
                    })
                    .unwrap_or_default();
                let rows = chart
                    .accessibility_grids()
                    .first()
                    .map_or(0, |(_, g)| g.rows.len());
                (
                    items,
                    rows,
                    chart
                        .accessibility()
                        .and_then(|n| n.name)
                        .unwrap_or_default(),
                )
            },
        )
    });
    assert_eq!(items.len(), 3, "only North's points are items: {items:?}");
    // One series is visible, so the points speak without a series name (the
    // single-series rule); none of them is a hidden South point.
    assert!(
        items.iter().all(|n| !n.contains("South")),
        "no hidden point speaks: {items:?}"
    );
    assert_eq!(rows, 4, "the data table keeps one row per x (header + 3)");
    assert!(
        name.contains("1 series"),
        "the summary counts the visible series: {name:?}"
    );
}

// SEAM-TEST-TAXONOMY: cell=D7 × L4; kind=behavioural; mechanism=an empty chart and a loading chart speak the state's catalog text (chart-state-empty / chart-state-loading) on their node and publish no point items and no data table
#[test]
fn the_empty_and_loading_states_speak_their_catalog_text_and_no_items() {
    let findings = in_locale(|| {
        let mut findings = Vec::new();
        let loading = Signal::new(ChartState::Loading);
        let charts: [(&str, Chart, &str); 2] = [
            (
                "empty",
                rows(line_chart(Vec::<DataPoint>::new())),
                "chart-state-empty",
            ),
            (
                "loading",
                rows(line_chart(two_series())).state(loading.read_only()),
                "chart-state-loading",
            ),
        ];
        for (what, chart, key) in charts {
            laid_out(Box::new(chart), |chart| {
                let node = chart
                    .accessibility()
                    .expect("a chart always publishes its node");
                let spoken = format!(
                    "{} {}",
                    node.name.unwrap_or_default(),
                    node.value.unwrap_or_default()
                );
                if !spoken.contains(&catalog(key)) {
                    findings.push(format!(
                        "{what}: speaks {spoken:?}, want {:?}",
                        catalog(key)
                    ));
                }
                if chart.accessibility_items().is_some_and(|c| c.total > 0) {
                    findings.push(format!("{what}: publishes point items"));
                }
                if !chart.accessibility_grids().is_empty() {
                    findings.push(format!("{what}: publishes a data table"));
                }
            });
        }
        findings
    });
    assert!(
        findings.is_empty(),
        "[chart lane D — states] {} finding(s):\n{}",
        findings.len(),
        findings.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D7 × L5; kind=behavioural; mechanism=a mounted two-series line chart resolves through a real accesskit_consumer tree: the Group node's children are its six ListItem points (each with a bounding box) and one Grid, the data table
#[test]
fn a_mounted_chart_resolves_its_points_and_table_in_the_consumer_tree() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let h = openapp_widget::build_arena::paint_build(|| {
            let app = WidgetApp::new(|| {
                WidgetApp::root(rows(line_chart(two_series())).title("Quarterly"))
            });
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: W,
                height: H,
            })
            .unpainted()
            .install(app);
            let _ = h.advance(Duration::from_millis(16));
            h
        });
        let seed = h
            .app()
            .runtime(WindowId::MAIN)
            .expect("main runtime")
            .publish_full_ax_tree()
            .into_accesskit();
        let consumer = ConsumerHarness::seed(seed.clone());
        let chart = seed
            .nodes
            .iter()
            .find(|(_, n)| n.role() == accesskit::Role::Group && n.label() == Some("Quarterly"))
            .map(|(id, _)| *id)
            .expect("the chart's Group node named by its title");
        let children = consumer.child_ids_of(chart);
        let role_of = |id: accesskit::NodeId| {
            seed.nodes
                .iter()
                .find(|(n, _)| *n == id)
                .map(|(_, n)| n.role())
        };
        let points: Vec<_> = children
            .iter()
            .copied()
            .filter(|id| role_of(*id) == Some(accesskit::Role::ListItem))
            .collect();
        let tables: Vec<_> = children
            .iter()
            .copied()
            .filter(|id| role_of(*id) == Some(accesskit::Role::Grid))
            .collect();
        assert_eq!(
            points.len(),
            6,
            "six point items are the chart node's children: {children:?}"
        );
        assert_eq!(
            tables.len(),
            1,
            "one data table is the chart node's child: {children:?}"
        );
        for id in points {
            let frame = consumer
                .bounding_box_of(id)
                .expect("every point item carries its own frame");
            assert!(
                frame.width() > 0.0 && frame.height() > 0.0,
                "a point item's frame is not empty: {frame:?}"
            );
        }
    });
}
