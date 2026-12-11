//! Chart features, round 3 — the gaps of round 2:
//!
//! - a trendline's forecast: `Trendline::Linear.forecast(forward, backward)`
//!   extends the fit that far past the data (in the x axis' units: a number,
//!   days, category positions), and the axes widen to hold it;
//! - its equation and R² (`.equation()`, `.r_squared()`): labels beside the
//!   trend's forward end, coefficients to four significant digits through
//!   the value door; a moving average has neither (nor a forecast);
//! - a combo on a horizontal bar chart (the line runs down the bands) and on
//!   a line chart (`.series_as(.., SeriesKind::Bar)`: the line chart lays its
//!   categories out as bands, as a spreadsheet's column combo does);
//! - point labels on a dense line: when the line has more points than labels
//!   fit along the plot, only its peaks, troughs and ends are labelled.

use openapp_widget::Widget as _;
use openapp_widgets::chart_model::{ChartKind, ChartModel, MarkShape, Scale};
use openapp_widgets::{bar_chart, line_chart, scatter_chart, SeriesKind, Trendline, XValue};

use super::chart_a_common::{differs, mount};

fn dots(model: &ChartModel) -> Vec<(f32, f32)> {
    model
        .marks
        .marks
        .iter()
        .filter_map(|m| {
            if let MarkShape::Circle { center, .. } = m.shape {
                Some((center.x, center.y))
            } else {
                None
            }
        })
        .collect()
}

/// A curve exact data lies on.
type Curve = fn(f64) -> f64;

fn plain(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(c, '\u{2066}'..='\u{2069}'))
        .collect()
}

#[test]
fn a_forecast_extends_the_fit_and_the_axes() {
    super::common::on_main(|| {
        let points: Vec<(f64, f64)> = (1..=5)
            .map(|i| (f64::from(i), 2.0 * f64::from(i) + 1.0))
            .collect();
        let model = mount(
            move || scatter_chart(points).trendline(Trendline::Linear.forecast(2.0, 1.0)),
            false,
            false,
        )
        .model();
        let (Scale::Linear { min: x0, max: x1 }, Scale::Linear { max: y1, .. }) =
            (&model.x, &model.y)
        else {
            panic!("number axes")
        };
        assert!(
            *x0 <= 0.0 && *x1 >= 7.0,
            "the x axis holds 0..7: {x0}..{x1}"
        );
        assert!(*y1 >= 15.0, "the value axis holds the forecast's 15: {y1}");
        // The dots fix the x and y mappings (both affine).
        let d = dots(&model);
        let (first, last) = (
            d.iter()
                .copied()
                .fold((f32::INFINITY, 0.0), |a, p| if p.0 < a.0 { p } else { a }),
            d.iter().copied().fold(
                (f32::NEG_INFINITY, 0.0),
                |a, p| if p.0 > a.0 { p } else { a },
            ),
        );
        let px = |x: f32| first.0 + (x - 1.0) * (last.0 - first.0) / 4.0;
        let py = |y: f32| first.1 + (y - 3.0) * (last.1 - first.1) / 8.0;
        let path = &model.trends[0].path;
        let (a, b) = (path[0], path[path.len() - 1]);
        assert!(
            (a.x - px(0.0)).abs() < 0.5 && (a.y - py(1.0)).abs() < 0.5,
            "back to x = 0: {a:?}"
        );
        assert!(
            (b.x - px(7.0)).abs() < 0.5 && (b.y - py(15.0)).abs() < 0.5,
            "forward to x = 7: {b:?}"
        );
    });
}

#[test]
fn a_trendline_shows_its_equation_and_r_squared() {
    super::common::on_main(|| {
        let cases: Vec<(Trendline, Curve, &str)> = vec![
            (Trendline::Linear, |x| 2.0 * x + 1.0, "y = 2x + 1"),
            (
                Trendline::Exponential,
                |x| 2.0 * (0.4 * x).exp(),
                "y = 2e^(0.4x)",
            ),
            (
                Trendline::Logarithmic,
                |x| 3.0 * x.ln() + 1.0,
                "y = 3ln(x) + 1",
            ),
            (Trendline::Power, |x| 2.0 * x.powf(1.5), "y = 2x^1.5"),
            (
                Trendline::Polynomial(2),
                |x| x * x - 4.0 * x + 5.0,
                "y = x² - 4x + 5",
            ),
        ];
        for (kind, f, equation) in cases {
            let points: Vec<(f64, f64)> =
                (1..=6).map(|i| (f64::from(i), f(f64::from(i)))).collect();
            let mut rig = mount(
                move || {
                    scatter_chart(points)
                        .locale("en-US".parse().expect("en-US"))
                        .trendline(kind.equation().r_squared())
                },
                false,
                false,
            );
            let model = rig.model();
            let labels: Vec<String> = model.trends[0]
                .labels
                .iter()
                .map(|(_, t)| plain(t))
                .collect();
            assert_eq!(
                labels,
                [equation.to_string(), "R² = 1".to_string()],
                "{kind:?}"
            );
            let ground = rig.ground();
            for (rect, text) in &model.trends[0].labels {
                assert!(
                    rect.origin.x >= model.plot.origin.x
                        && rect.origin.x + rect.size.width
                            <= model.plot.origin.x + model.plot.size.width + 0.5,
                    "{text} lies in the plot"
                );
                let mut inked = false;
                for dy in 0..rect.size.height as i32 {
                    for dx in 0..rect.size.width as i32 {
                        inked |= differs(
                            rig.px(
                                rect.origin.x + dx as f32 + 0.5,
                                rect.origin.y + dy as f32 + 0.5,
                            ),
                            ground,
                            60,
                        );
                    }
                }
                assert!(inked, "{kind:?}: {text} is drawn");
            }
            if matches!(kind, Trendline::Linear) {
                rig.dump("chart/features/trend_equation");
                let names: Vec<String> = rig
                    .with_chart(|c| c.accessibility_items())
                    .map(|i| {
                        i.items
                            .iter()
                            .map(|x| x.node.name.clone().unwrap_or_default())
                            .collect()
                    })
                    .unwrap_or_default();
                assert!(
                    names
                        .iter()
                        .any(|n| n.contains("y = 2x + 1") && n.contains("R² = 1")),
                    "the trend's name says its equation: {names:?}"
                );
            }
        }
        let model = mount(
            || {
                line_chart(vec![1.0, 3.0, 5.0, 9.0]).trendline(
                    Trendline::MovingAverage(2)
                        .forecast(3.0, 3.0)
                        .equation()
                        .r_squared(),
                )
            },
            false,
            false,
        )
        .model();
        assert!(
            model.trends[0].labels.is_empty() && model.trends[0].path.len() == 3,
            "a moving average has no forecast, equation or R²"
        );
    });
}

type Row = (&'static str, &'static str, f64);

fn rows() -> Vec<Row> {
    vec![
        ("rev", "a", 3.0),
        ("target", "a", 6.0),
        ("rev", "b", 5.0),
        ("target", "b", 6.0),
        ("rev", "c", 4.0),
        ("target", "c", 6.0),
    ]
}

fn of<'m>(model: &'m ChartModel, series: &str) -> Vec<&'m MarkShape> {
    model
        .marks
        .marks
        .iter()
        .filter(|m| m.key.series.0.as_ref() == series)
        .map(|m| &m.shape)
        .collect()
}

#[test]
fn combos_run_on_horizontal_bars_and_on_line_charts() {
    super::common::on_main(|| {
        let mut rig = mount(
            || {
                bar_chart(rows())
                    .x(|r: &Row| XValue::Category(r.1.into()))
                    .y(|r: &Row| r.2)
                    .series(|r: &Row| r.0)
                    .horizontal()
                    .series_as("target", SeriesKind::Line)
            },
            false,
            false,
        );
        rig.dump("chart/features/combo_horizontal");
        let model = rig.model();
        for (bar, vertex) in of(&model, "rev").into_iter().zip(of(&model, "target")) {
            let (MarkShape::Rect(r), MarkShape::Vertex(v)) = (bar, vertex) else {
                panic!("rev bars, target a line: {bar:?} {vertex:?}")
            };
            assert!(
                (r.origin.y + r.size.height / 2.0 - v.y).abs() < 0.5,
                "the line runs down the bands' centres"
            );
        }

        let mut rig = mount(
            || {
                line_chart(rows())
                    .x(|r: &Row| XValue::Category(r.1.into()))
                    .y(|r: &Row| r.2)
                    .series(|r: &Row| r.0)
                    .series_as("rev", SeriesKind::Bar)
            },
            false,
            false,
        );
        rig.dump("chart/features/combo_on_line");
        let model = rig.model();
        assert!(
            matches!(model.kind, ChartKind::Line { .. }),
            "still a line chart"
        );
        for (bar, vertex) in of(&model, "rev").into_iter().zip(of(&model, "target")) {
            let (MarkShape::Rect(r), MarkShape::Vertex(v)) = (bar, vertex) else {
                panic!("rev bars, target a line: {bar:?} {vertex:?}")
            };
            assert!(
                (r.origin.x + r.size.width / 2.0 - v.x).abs() < 0.5,
                "the line's vertices at the bars' band centres"
            );
        }
    });
}

fn local_extremum(v: &[f64], i: usize) -> bool {
    i == 0
        || i + 1 == v.len()
        || (v[i] >= v[i - 1] && v[i] >= v[i + 1])
        || (v[i] <= v[i - 1] && v[i] <= v[i + 1])
}

#[test]
fn a_dense_line_labels_only_its_peaks_troughs_and_ends() {
    super::common::on_main(|| {
        let values: Vec<f64> = (0..200).map(|i| (f64::from(i) / 7.0).sin()).collect();
        let v = values.clone();
        let mut rig = mount(
            move || {
                line_chart(v)
                    .point_labels()
                    .locale("en-US".parse().expect("en-US"))
            },
            false,
            false,
        );
        rig.dump("chart/features/dense_extremes");
        let model = rig.model();
        let vertices: Vec<(f32, f32)> = model
            .marks
            .marks
            .iter()
            .filter_map(|m| {
                if let MarkShape::Vertex(p) = m.shape {
                    Some((p.x, p.y))
                } else {
                    None
                }
            })
            .collect();
        let placed = rig.with_chart(|c| c.point_labels_for_test());
        assert!(!placed.is_empty());
        let extrema = (0..values.len())
            .filter(|i| local_extremum(&values, *i))
            .count();
        assert!(
            placed.len() <= extrema,
            "no more labels than peaks, troughs and ends: {} > {extrema}",
            placed.len()
        );
        // Each label names a peak, a trough or an end within a label's width
        // of it (an end's label slides inside the plot).
        let en: openapp_geo::Locale = "en-US".parse().expect("en-US");
        let says = |v: f64| {
            openapp_i18n::format::value(
                &openapp_i18n::format::Value::number(
                    v,
                    openapp_i18n::format::number::NumberOptions::frac(0, 2),
                ),
                &en,
            )
        };
        for (rect, text) in &placed {
            let named = vertices.iter().enumerate().any(|(j, p)| {
                local_extremum(&values, j)
                    && p.0 >= rect.origin.x - rect.size.width
                    && p.0 <= rect.origin.x + 2.0 * rect.size.width
                    && says(values[j]) == plain(text)
            });
            assert!(
                named,
                "label {text} at {rect:?} names a peak, a trough or an end"
            );
        }

        // A sparse line still labels every point.
        let mut rig = mount(
            || line_chart(vec![1.0, 4.0, 2.0, 5.0, 3.0]).point_labels(),
            false,
            false,
        );
        rig.dump("chart/features/sparse_labels");
        assert_eq!(
            rig.with_chart(|c| c.point_labels_for_test()).len(),
            5,
            "five points, five labels"
        );
    });
}
