//! Chart heat, lane A — the widget-showcase Charts card, rebuilt from the same
//! constructors, data and 396-px cells (the showcase crate is no dev-dependency
//! here), light, dark and right-to-left: every titled chart (pies included)
//! opens with its title's band — above the plot, and above a Top legend whose
//! entries never meet it. Dumped under `chart_a/showcase_<mode>` for the LOOK.

use openapp_geo::Size;
use openapp_platform::query::Query;
use openapp_widget::{Dimension, Sizable, Widget};
use openapp_widgets::{bar_chart, line_chart, pie_chart, scatter_chart, sparkline, Chart};
use openapp_widgets::{column, row, Row};

use super::chart_a_common::mount_sized;

/// One chart cell's width (the showcase's `CHART_W`).
const CHART_W: f32 = 396.0;

#[derive(Clone, Debug)]
struct Reading {
    month: &'static str,
    city: &'static str,
    celsius: f64,
}

fn readings() -> Vec<Reading> {
    let mut out = Vec::new();
    for (city, temps) in [
        ("Berlin", [1.0, 2.5, 6.0, 10.5, 15.0, 18.5]),
        ("Paris", [5.0, 6.0, 9.5, 12.5, 16.0, 19.5]),
    ] {
        for (month, celsius) in ["Jan", "Feb", "Mar", "Apr", "May", "Jun"]
            .into_iter()
            .zip(temps)
        {
            out.push(Reading {
                month,
                city,
                celsius,
            });
        }
    }
    out
}

fn cell(chart: Chart) -> Chart {
    chart.min_width(Dimension::Px(CHART_W))
}

fn pair(a: impl Widget + 'static, b: impl Widget + 'static) -> Row {
    row().gap(16.0).child(a).child(b)
}

fn card() -> impl Widget {
    let temps = || {
        line_chart(readings())
            .x(|r: &Reading| r.month)
            .y(|r: &Reading| r.celsius)
            .series(|r: &Reading| r.city)
    };
    let bars = || {
        bar_chart(readings())
            .x(|r: &Reading| r.month)
            .y(|r: &Reading| r.celsius)
            .series(|r: &Reading| r.city)
    };
    column()
        .gap(16.0)
        .child(pair(
            cell(Chart::from(temps().title("Temperature"))),
            cell(Chart::from(temps().area().title("Temperature (area)"))),
        ))
        .child(pair(
            cell(Chart::from(bars().title("Temperature (bars)"))),
            cell(Chart::from(bars().stacked().title("Temperature (stacked)"))),
        ))
        .child(pair(
            cell(Chart::from(
                bar_chart([
                    ("Rust", 42.0),
                    ("Swift", 31.0),
                    ("Kotlin", 27.0),
                    ("Go", 18.0),
                ])
                .horizontal()
                .title("Survey"),
            )),
            cell(Chart::from(
                scatter_chart(vec![
                    (1.2, 3.4),
                    (2.0, 2.1),
                    (2.8, 4.6),
                    (3.5, 3.9),
                    (4.1, 5.2),
                    (5.0, 4.4),
                ])
                .title("Scatter"),
            )),
        ))
        .child(pair(
            cell(Chart::from(
                pie_chart(vec![
                    ("Europe", 32.0),
                    ("Asia", 41.0),
                    ("Americas", 19.0),
                    ("Africa", 5.0),
                    ("Oceania", 3.0),
                ])
                .fold_after(3)
                .title("Regions"),
            )),
            cell(Chart::from(
                pie_chart(vec![("Done", 62.0), ("Open", 38.0)])
                    .donut(0.6)
                    .center("62%")
                    .title("Tasks"),
            )),
        ))
        .child(
            Chart::from(sparkline(vec![
                12.0, 18.0, 15.0, 22.0, 30.0, 26.0, 34.0, 29.0, 38.0,
            ]))
            .min_width(Dimension::Px(160.0)),
        )
}

#[test]
fn chart_a_every_showcase_chart_opens_with_its_title() {
    super::common::on_main(|| {
        for (mode, dark, rtl) in [
            ("light", false, false),
            ("dark", true, false),
            ("rtl", false, true),
        ] {
            let mut rig = mount_sized(
                card,
                Size {
                    width: 840.0,
                    height: 1200.0,
                },
                dark,
                rtl,
            );
            let dir = rig.dump(&format!("showcase_{mode}"));
            let charts: Vec<_> = rig
                .h
                .find(Query::of::<Chart>())
                .iter()
                .map(|m| m.owner)
                .collect();
            assert!(
                charts.len() >= 9,
                "{mode}: the card mounts its charts (found {})",
                charts.len()
            );
            let mut checked = 0;
            for id in charts {
                let (band, entries, plot) = rig.with_chart_at(id, |c| {
                    (
                        c.title_band_for_test(),
                        c.legend_entries_for_test(),
                        c.model_for_test().map(|m| m.plot),
                    )
                });
                let Some(band) = band else { continue };
                checked += 1;
                let bottom = band.origin.y + band.size.height;
                for (key, _, rect, _) in &entries {
                    assert!(
                        bottom <= rect.origin.y,
                        "{mode}: the title band {band:?} opens the chart, above the Top legend entry {key:?} at {rect:?} ({})",
                        dir.display()
                    );
                }
                let plot = plot.expect("a mounted chart built a model");
                assert!(
                    bottom <= plot.origin.y,
                    "{mode}: the title band {band:?} ends above the plot {plot:?} ({})",
                    dir.display()
                );
            }
            assert!(
                checked >= 8,
                "{mode}: eight titled charts on the card (checked {checked})"
            );
        }
    });
}
