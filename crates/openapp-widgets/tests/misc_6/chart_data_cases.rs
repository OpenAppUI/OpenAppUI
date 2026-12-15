//! Chart data cases — what a chart does with the data a spreadsheet hands it:
//! missing values, repeated category labels, negative stacked areas, repeated
//! scatter x values and a series with no values. Spreadsheet behaviour is the
//! reference (a chart imported from a workbook must read as it did there):
//!
//! - a missing value draws nothing: a line breaks, a bar is absent but its
//!   category keeps its place, a slice is left out;
//! - a stacked area sums its series in order, negatives included, a missing
//!   value adding nothing;
//! - every occurrence of a repeated category label is a position of its own
//!   (the n-th occurrence lines up across series);
//! - every point is its own point, even at a repeated x;
//! - a series with no values keeps its place, its colour and its legend entry.

use openapp_platform::{input_recipe, Key, Modifiers};
use openapp_widgets::chart_model::{ChartModel, MarkShape, Scale};
use openapp_widgets::{bar_chart, line_chart, pie_chart, scatter_chart, Chart, PointKey, XValue};

use super::chart_a_common::{mount, Rig};

#[derive(Clone, Debug)]
struct Row {
    series: &'static str,
    x: &'static str,
    y: f64,
}

fn row(series: &'static str, x: &'static str, y: f64) -> Row {
    Row { series, x, y }
}

/// The x tick labels of a category axis, in order.
fn category_labels(model: &ChartModel) -> Vec<String> {
    match &model.x {
        Scale::Category { labels, .. } => labels.iter().map(|l| l.to_string()).collect(),
        other => panic!("a category axis expected, got {other:?}"),
    }
}

fn vertex_ys(model: &ChartModel, series: &str) -> Vec<f32> {
    model
        .marks
        .marks
        .iter()
        .filter(|m| m.key.series.0.as_ref() == series)
        .filter_map(|m| match m.shape {
            MarkShape::Vertex(p) => Some(p.y),
            _ => None,
        })
        .collect()
}

/// The value a widget-local y sits at on the model's linear value axis.
fn value_at(model: &ChartModel, y: f32) -> f64 {
    let Scale::Linear { min, max } = model.y else {
        panic!("a linear value axis expected, got {:?}", model.y)
    };
    let (bottom, top) = (
        model.plot.origin.y + model.plot.size.height,
        model.plot.origin.y,
    );
    min + (max - min) * f64::from((bottom - y) / (bottom - top))
}

// ── missing values ──────────────────────────────────────────────────────────

#[test]
fn a_missing_value_breaks_a_line_and_draws_nothing_at_its_x() {
    super::common::on_main(|| {
        let mut rig: Rig = mount(
            || {
                line_chart(vec![
                    ("a", 1.0),
                    ("b", f64::NAN),
                    ("c", 3.0),
                    ("d", 2.0),
                    ("e", f64::NAN),
                    ("f", 1.5),
                    ("g", f64::NAN),
                ])
            },
            false,
            false,
        );
        rig.dump("chart/data-cases/line_gaps");
        let model = rig.model();
        let present: Vec<(XValue, f64)> = model
            .marks
            .marks
            .iter()
            .map(|m| (m.key.x.clone(), m.value))
            .collect();
        assert_eq!(
            present,
            vec![
                (XValue::Category("a".into()), 1.0),
                (XValue::Category("c".into()), 3.0),
                (XValue::Category("d".into()), 2.0),
                (XValue::Category("f".into()), 1.5)
            ],
            "the missing points are no marks (nothing to hover, focus or speak)"
        );
        assert_eq!(
            category_labels(&model),
            vec!["a", "b", "c", "d", "e", "f", "g"],
            "their categories keep their places on the axis"
        );
        // The column of the missing x reads as the plot's leading edge, where
        // only the gridlines run: the line breaks there.
        let bx = model
            .x_ticks
            .iter()
            .find(|t| t.label.as_ref() == "b")
            .expect("a tick for b")
            .position;
        let edge = model.plot.origin.x + 1.0;
        let (top, bottom) = (
            model.plot.origin.y,
            model.plot.origin.y + model.plot.size.height,
        );
        let mut y = top + 2.0;
        while y < bottom - 2.0 {
            let (at_b, at_edge) = (rig.px(bx, y), rig.px(edge, y));
            assert!(
                !super::chart_a_common::differs(at_b, at_edge, 24),
                "the line is broken at the missing x: {at_b:?} at ({bx}, {y}), the plot edge reads {at_edge:?}"
            );
            y += 1.0;
        }
    });
}

#[test]
fn a_missing_bar_is_absent_and_its_category_keeps_its_place() {
    super::common::on_main(|| {
        let model = mount(
            || bar_chart(vec![("a", 1.0), ("b", f64::NAN), ("c", 3.0)]),
            false,
            false,
        )
        .model();
        let bars: Vec<(XValue, f64)> = model
            .marks
            .marks
            .iter()
            .map(|m| (m.key.x.clone(), m.value))
            .collect();
        assert_eq!(
            bars,
            vec![
                (XValue::Category("a".into()), 1.0),
                (XValue::Category("c".into()), 3.0)
            ],
            "no bar for the missing value"
        );
        assert_eq!(
            category_labels(&model),
            vec!["a", "b", "c"],
            "the empty category keeps its band"
        );
        assert!(
            model.marks.marks.iter().all(|m| match m.shape {
                MarkShape::Rect(r) => r.size.width.is_finite() && r.size.height.is_finite(),
                _ => true,
            }),
            "no geometry is built from a missing value"
        );
    });
}

#[test]
fn a_missing_slice_is_left_out_and_the_shares_still_add_up() {
    super::common::on_main(|| {
        let model = mount(
            || pie_chart(vec![("a", 1.0), ("b", f64::NAN), ("c", 3.0)]),
            false,
            false,
        )
        .model();
        let slices: Vec<XValue> = model.marks.marks.iter().map(|m| m.key.x.clone()).collect();
        assert_eq!(
            slices,
            vec![XValue::Category("a".into()), XValue::Category("c".into())],
            "no slice for the missing value"
        );
        let total: f64 = model.marks.marks.iter().filter_map(|m| m.share).sum();
        assert!(
            (total - 1.0).abs() < 1e-9,
            "the shown slices make the whole: {total}"
        );
    });
}

#[test]
fn a_series_with_no_values_keeps_its_place_colour_and_legend_entry() {
    super::common::on_main(|| {
        let rows = vec![
            row("a", "x1", 1.0),
            row("empty", "x1", f64::NAN),
            row("a", "x2", 2.0),
            row("empty", "x2", f64::NAN),
            row("c", "x1", 3.0),
        ];
        for build in [
            (|rows: Vec<Row>| {
                Chart::from(line_chart(rows).x(|r| r.x).y(|r| r.y).series(|r| r.series))
            }) as fn(Vec<Row>) -> Chart,
            |rows: Vec<Row>| {
                Chart::from(
                    scatter_chart(rows)
                        .x(|r| if r.x == "x1" { 1.0 } else { 2.0 })
                        .y(|r| r.y)
                        .series(|r| r.series),
                )
            },
        ] {
            let rows = rows.clone();
            let model = mount(move || build(rows), false, false).model();
            let series: Vec<(&str, usize)> = model
                .series
                .iter()
                .map(|s| (s.key.0.as_ref(), s.slot))
                .collect();
            assert_eq!(
                series,
                vec![("a", 0), ("empty", 1), ("c", 2)],
                "the empty series keeps its slot (its colour) between its neighbours"
            );
            assert!(
                model
                    .marks
                    .marks
                    .iter()
                    .all(|m| m.key.series.0.as_ref() != "empty"),
                "an empty series draws nothing"
            );
            assert!(
                model.marks.marks.iter().all(|m| m.value.is_finite()),
                "no mark carries a missing value"
            );
        }
    });
}

// ── stacked areas ───────────────────────────────────────────────────────────

#[test]
fn a_stacked_area_sums_its_series_in_order_negatives_and_missing_values_included() {
    super::common::on_main(|| {
        let rows = vec![
            row("a", "p", 3.0),
            row("a", "q", 3.0),
            row("a", "r", 3.0),
            row("b", "p", -2.0),
            row("b", "q", 1.0),
            row("b", "r", f64::NAN),
            row("c", "p", 1.0),
            row("c", "q", -5.0),
            row("c", "r", 2.0),
        ];
        let mut rig = mount(
            move || {
                Chart::from(line_chart(rows).x(|r| r.x).y(|r| r.y).series(|r| r.series)).stacked()
            },
            false,
            false,
        );
        rig.dump("chart/data-cases/stacked_area_negatives");
        let model = rig.model();
        // Each series' edge sits at the running sum of the series up to it
        // (a missing value adds nothing).
        let expected = [
            ("a", vec![3.0, 3.0, 3.0]),
            ("b", vec![1.0, 4.0, 3.0]),
            ("c", vec![2.0, -1.0, 5.0]),
        ];
        for (series, sums) in expected {
            let edge: Vec<f64> = vertex_ys(&model, series)
                .iter()
                .map(|y| value_at(&model, *y))
                .collect();
            assert_eq!(
                edge.len(),
                3,
                "series {series} has an edge vertex at every x: {edge:?}"
            );
            for (got, want) in edge.iter().zip(&sums) {
                assert!(
                    (got - want).abs() < 1e-3,
                    "series {series}: edge {edge:?}, running sums {sums:?}"
                );
            }
        }
        assert!(
            model
                .marks
                .marks
                .iter()
                .filter(|m| m.key.series.0.as_ref() == "b")
                .all(|m| m.value.is_finite()),
            "the missing value is no mark to hover or speak"
        );
        let Scale::Linear { min, max } = model.y else {
            unreachable!()
        };
        assert!(
            min <= -1.0 && max >= 5.0,
            "the value axis spans every running sum: {min}..{max}"
        );
    });
}

// ── repeated labels and x values ────────────────────────────────────────────

#[test]
fn every_occurrence_of_a_repeated_category_is_a_position_of_its_own() {
    super::common::on_main(|| {
        let mut rig = mount(
            || bar_chart(vec![("East", 1.0), ("West", 2.0), ("East", 3.0)]),
            false,
            false,
        );
        rig.dump("chart/data-cases/repeated_categories");
        let model = rig.model();
        assert_eq!(
            category_labels(&model),
            vec!["East", "West", "East"],
            "three positions, labelled as the data labels them"
        );
        let centres: Vec<f32> = model
            .marks
            .marks
            .iter()
            .map(|m| match m.shape {
                MarkShape::Rect(r) => r.origin.x + r.size.width / 2.0,
                other => panic!("a bar expected, got {other:?}"),
            })
            .collect();
        assert_eq!(centres.len(), 3, "three bars");
        assert!(
            centres[0] < centres[1] && centres[1] < centres[2],
            "in data order, one per position: {centres:?}"
        );
        let keys: std::collections::HashSet<PointKey> =
            model.marks.marks.iter().map(|m| m.key.clone()).collect();
        assert_eq!(
            keys.len(),
            3,
            "each bar is its own point (hover, selection, focus)"
        );
    });
}

#[test]
fn the_nth_occurrence_of_a_label_lines_up_across_series() {
    super::common::on_main(|| {
        let rows = vec![
            row("a", "East", 1.0),
            row("a", "West", 2.0),
            row("a", "East", 3.0),
            row("b", "East", 4.0),
            row("b", "West", 5.0),
            row("b", "East", 6.0),
        ];
        let model = mount(
            move || Chart::from(bar_chart(rows).x(|r| r.x).y(|r| r.y).series(|r| r.series)),
            false,
            false,
        )
        .model();
        assert_eq!(category_labels(&model), vec!["East", "West", "East"]);
        let band_of = |series: &str, value: f64| {
            let m = model
                .marks
                .marks
                .iter()
                .find(|m| m.key.series.0.as_ref() == series && m.value == value)
                .expect("bar");
            let MarkShape::Rect(r) = m.shape else {
                unreachable!()
            };
            ((r.origin.x + r.size.width / 2.0 - model.plot.origin.x) / model.plot.size.width * 3.0)
                .floor() as i32
        };
        assert_eq!(
            (band_of("a", 3.0), band_of("b", 6.0)),
            (2, 2),
            "the second East of each series shares the third band"
        );
        assert_eq!(
            (band_of("a", 1.0), band_of("b", 4.0)),
            (0, 0),
            "the first East of each series shares the first band"
        );
    });
}

#[test]
fn every_scatter_point_at_a_repeated_x_is_its_own_point() {
    super::common::on_main(|| {
        let rig = mount(
            || scatter_chart(vec![(1.0, 2.0), (1.0, 3.0), (2.0, 1.0)]),
            false,
            false,
        );
        let model = rig.model();
        assert_eq!(model.marks.marks.len(), 3, "every point is drawn");
        let keys: std::collections::HashSet<PointKey> =
            model.marks.marks.iter().map(|m| m.key.clone()).collect();
        assert_eq!(
            keys.len(),
            3,
            "points at the same x are distinct points: {:?}",
            model.marks.marks.iter().map(|m| &m.key).collect::<Vec<_>>()
        );
        // The keyboard reaches each of them.
        let mut visited = std::collections::HashSet::new();
        for _ in 0..4 {
            rig.with_chart(|chart| {
                chart.dispatch_for_test(
                    &input_recipe::KeyDown {
                        key: Key::ArrowRight,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                if let Some(focused) = chart.focused_for_test() {
                    visited.insert(focused);
                }
            });
        }
        assert_eq!(
            visited.len(),
            3,
            "stepping visits all three points: {visited:?}"
        );
    });
}

// ── the app's own shapes ────────────────────────────────────────────────────

#[test]
fn an_app_hands_missing_values_over_as_options() {
    super::common::on_main(|| {
        #[derive(Clone)]
        struct Reading {
            day: &'static str,
            temp: Option<f32>,
        }
        let rows = vec![
            Reading {
                day: "mon",
                temp: Some(3.0),
            },
            Reading {
                day: "tue",
                temp: None,
            },
            Reading {
                day: "wed",
                temp: Some(4.5),
            },
        ];
        let from_rows = mount(
            move || line_chart(rows).x(|r| r.day).y(|r| r.temp),
            false,
            false,
        )
        .model();
        let from_pairs = mount(
            || line_chart(vec![("mon", Some(3.0)), ("tue", None), ("wed", Some(4.5))]),
            false,
            false,
        )
        .model();
        for model in [from_rows, from_pairs] {
            let values: Vec<f64> = model.marks.marks.iter().map(|m| m.value).collect();
            assert_eq!(values, vec![3.0, 4.5], "None is a missing value");
            assert!(model.marks.marks[1].after_gap, "the line breaks before wed");
            assert_eq!(category_labels(&model), vec!["mon", "tue", "wed"]);
        }
    });
}

#[test]
fn two_series_may_share_a_name() {
    super::common::on_main(|| {
        #[derive(Clone)]
        struct Cell {
            column: &'static str,
            title: &'static str,
            x: &'static str,
            y: f64,
        }
        let rows = vec![
            Cell {
                column: "B",
                title: "Sales",
                x: "q1",
                y: 1.0,
            },
            Cell {
                column: "C",
                title: "Sales",
                x: "q1",
                y: 2.0,
            },
            Cell {
                column: "B",
                title: "Sales",
                x: "q2",
                y: 3.0,
            },
            Cell {
                column: "C",
                title: "Sales",
                x: "q2",
                y: 4.0,
            },
        ];
        let model = mount(
            move || {
                bar_chart(rows)
                    .x(|r| r.x)
                    .y(|r| r.y)
                    .series(|r| r.column)
                    .series_label(|r| r.title)
            },
            false,
            false,
        )
        .model();
        let series: Vec<(&str, &str, usize)> = model
            .series
            .iter()
            .map(|s| (s.key.0.as_ref(), s.label.as_ref(), s.slot))
            .collect();
        assert_eq!(
            series,
            vec![("B", "Sales", 0), ("C", "Sales", 1)],
            "two series, two colours, one name"
        );
        assert_eq!(model.marks.marks.len(), 4, "each keeps its own bars");
    });
}

#[test]
fn a_missing_slice_keeps_its_colour_slot() {
    super::common::on_main(|| {
        let with_gap = mount(
            || pie_chart(vec![("a", 1.0), ("b", f64::NAN), ("c", 3.0)]),
            false,
            false,
        )
        .model();
        let complete = mount(
            || pie_chart(vec![("a", 1.0), ("b", 2.0), ("c", 3.0)]),
            false,
            false,
        )
        .model();
        let slot = |model: &ChartModel, label: &str| {
            model
                .marks
                .marks
                .iter()
                .find(|m| m.key.x == XValue::Category(label.into()))
                .map(|m| m.slot)
        };
        assert_eq!(
            slot(&with_gap, "c"),
            slot(&complete, "c"),
            "c keeps its colour whether or not b has a value"
        );
    });
}
