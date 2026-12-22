//! Chart axis settings — `.y_axis(ChartAxis)` / `.x_axis(ChartAxis)`: explicit
//! ends, a logarithmic scale, a fixed tick step and the gridlines, as a
//! spreadsheet's axis options set them.
//!
//! - an explicit end replaces the automatic one (the other stays automatic);
//!   a value beyond it is clipped at the plot's edge, a bar cut flat there;
//! - a log axis puts each power of its base an equal distance apart, and a
//!   value at or below zero is not drawn;
//! - a fixed step puts a tick every step (an automatic end rounds to a step);
//! - gridlines: a value axis shows them unless turned off, an x axis only
//!   when turned on.

use openapp_widgets::chart_model::{ChartModel, MarkShape, Scale};
use openapp_widgets::{bar_chart, line_chart, scatter_chart, ChartAxis};

use super::chart_a_common::{differs, mount};

fn y_tick_labels(model: &ChartModel) -> Vec<String> {
    model.y_ticks.iter().map(|t| t.label.to_string()).collect()
}

fn vertex_ys(model: &ChartModel) -> Vec<f32> {
    model
        .marks
        .marks
        .iter()
        .filter_map(|m| {
            if let MarkShape::Vertex(p) = m.shape {
                Some(p.y)
            } else {
                None
            }
        })
        .collect()
}

/// Positions are evenly spaced (within half a pixel).
fn evenly_spaced(ps: &[f32]) -> bool {
    ps.windows(3)
        .all(|w| ((w[1] - w[0]) - (w[2] - w[1])).abs() < 0.5)
}

#[test]
fn explicit_ends_replace_the_automatic_ones() {
    super::common::on_main(|| {
        let model = mount(
            || line_chart(vec![1.0, 3.0, 5.0]).y_axis(ChartAxis::new().min(0.0).max(10.0)),
            false,
            false,
        )
        .model();
        assert_eq!(
            model.y,
            Scale::Linear {
                min: 0.0,
                max: 10.0
            },
            "both ends as set"
        );
        let (bottom, top) = (
            model.plot.origin.y + model.plot.size.height,
            model.plot.origin.y,
        );
        let ticks: Vec<f32> = model.y_ticks.iter().map(|t| t.position).collect();
        assert!(
            ticks.iter().any(|t| (t - bottom).abs() < 0.5)
                && ticks.iter().any(|t| (t - top).abs() < 0.5),
            "the ends are ticks: {:?}",
            y_tick_labels(&model)
        );

        let model = mount(
            || bar_chart(vec![("a", 3.0), ("b", 4.0)]).y_axis(ChartAxis::new().max(8.0)),
            false,
            false,
        )
        .model();
        assert_eq!(
            model.y,
            Scale::Linear { min: 0.0, max: 8.0 },
            "the max as set, the min automatic (a bar's zero)"
        );

        let model = mount(
            || {
                scatter_chart(vec![(1.0, 1.0), (2.0, 2.0)])
                    .x_axis(ChartAxis::new().min(0.0).max(10.0))
            },
            false,
            false,
        )
        .model();
        assert_eq!(
            model.x,
            Scale::Linear {
                min: 0.0,
                max: 10.0
            },
            "a number x axis takes its ends too"
        );
    });
}

#[test]
fn a_value_beyond_an_end_is_clipped_at_the_plot_edge() {
    super::common::on_main(|| {
        let mut rig = mount(
            || bar_chart(vec![("a", 15.0), ("b", 5.0)]).y_axis(ChartAxis::new().min(0.0).max(10.0)),
            false,
            false,
        );
        rig.dump("chart/axis/clipped");
        let model = rig.model();
        let MarkShape::Rect(bar) = model.marks.marks[0].shape else {
            panic!("a bar")
        };
        let x = bar.origin.x + bar.size.width / 2.0;
        let ground = rig.ground();
        for above in [2.0, 6.0, 12.0] {
            let y = model.plot.origin.y - above;
            let px = rig.px(x, y);
            assert!(
                !differs(px, ground, 24),
                "nothing is drawn above the plot ({above} px over its top): {px:?}"
            );
        }
        // Cut flat at the edge: its top row is filled out to the corner (a
        // rounded data end would leave the corner paler, saying the value
        // ends there).
        let (corner, inside) = (
            rig.px(bar.origin.x + 1.0, model.plot.origin.y),
            rig.px(x, model.plot.origin.y),
        );
        assert!(
            !differs(corner, inside, 8),
            "the clipped bar's top row is filled to its corner: {corner:?} vs {inside:?}"
        );

        // A line's peak beyond the end stops at the plot (and its dots' reach):
        // where the rising segment would cross 10 px over the plot's top
        // (room the title leaves), nothing is drawn.
        let mut rig = mount(
            || {
                line_chart(vec![1.0, 30.0, 2.0])
                    .title("Peak")
                    .y_axis(ChartAxis::new().min(0.0).max(10.0))
            },
            false,
            false,
        );
        rig.dump("chart/axis/clipped_line");
        let model = rig.model();
        let (MarkShape::Vertex(a), MarkShape::Vertex(b)) =
            (model.marks.marks[0].shape, model.marks.marks[1].shape)
        else {
            panic!("vertices")
        };
        let y = model.plot.origin.y - 10.0;
        assert!(y > 2.0, "the title leaves room over the plot: {y}");
        let x = a.x + (b.x - a.x) * (y - a.y) / (b.y - a.y);
        let ground = rig.ground();
        let pxs = [rig.px(x - 1.0, y), rig.px(x, y), rig.px(x + 1.0, y)];
        assert!(
            pxs.iter().all(|px| !differs(*px, ground, 24)),
            "the line is clipped 10 px over the plot's top: {pxs:?}"
        );
    });
}

#[test]
fn a_log_axis_puts_each_power_an_equal_distance_apart() {
    super::common::on_main(|| {
        let mut rig = mount(
            || line_chart(vec![1.0, 10.0, 100.0, 1000.0]).y_axis(ChartAxis::new().log(10.0)),
            false,
            false,
        );
        rig.dump("chart/axis/log");
        let model = rig.model();
        assert!(
            format!("{:?}", model.y).starts_with("Log"),
            "a log scale: {:?}",
            model.y
        );
        let ys = vertex_ys(&model);
        assert_eq!(ys.len(), 4);
        assert!(
            evenly_spaced(&ys),
            "1, 10, 100, 1000 lie an equal distance apart: {ys:?}"
        );
        let ticks: Vec<f32> = model.y_ticks.iter().map(|t| t.position).collect();
        for y in &ys {
            assert!(
                ticks.iter().any(|t| (t - y).abs() < 0.5),
                "each power is a tick: vertex {y}, ticks {ticks:?}"
            );
        }

        let model = mount(
            || line_chart(vec![0.0, 10.0, -5.0, 100.0]).y_axis(ChartAxis::new().log(10.0)),
            false,
            false,
        )
        .model();
        let values: Vec<f64> = model.marks.marks.iter().map(|m| m.value).collect();
        assert_eq!(
            values,
            vec![10.0, 100.0],
            "a value at or below zero has no place on a log axis"
        );
        assert!(vertex_ys(&model).iter().all(|y| y.is_finite()));
    });
}

#[test]
fn a_fixed_step_puts_a_tick_every_step() {
    super::common::on_main(|| {
        let model = mount(
            || line_chart(vec![0.2, 1.7]).y_axis(ChartAxis::new().min(0.0).max(2.0).step(0.5)),
            false,
            false,
        )
        .model();
        let ticks: Vec<f32> = model.y_ticks.iter().map(|t| t.position).collect();
        assert_eq!(
            ticks.len(),
            5,
            "0, 0.5, 1, 1.5, 2: {:?}",
            y_tick_labels(&model)
        );
        assert!(evenly_spaced(&ticks), "evenly stepped: {ticks:?}");

        let model = mount(
            || line_chart(vec![0.3, 2.2]).y_axis(ChartAxis::new().step(1.0)),
            false,
            false,
        )
        .model();
        assert_eq!(
            model.y,
            Scale::Linear { min: 0.0, max: 3.0 },
            "automatic ends round to a whole step"
        );
        assert_eq!(
            model.y_ticks.len(),
            4,
            "0, 1, 2, 3: {:?}",
            y_tick_labels(&model)
        );
    });
}

#[test]
fn gridlines_follow_the_axis_settings() {
    super::common::on_main(|| {
        // Value gridlines off: the row of a value tick (not the baseline) is
        // ground at the plot's leading edge.
        let mut rig = mount(
            || line_chart(vec![(0.0, 1.0), (10.0, 4.0)]).y_axis(ChartAxis::new().gridlines(false)),
            false,
            false,
        );
        let model = rig.model();
        let ground = rig.ground();
        let x = model.plot.origin.x + 2.0;
        let bottom = model.plot.origin.y + model.plot.size.height;
        for t in model
            .y_ticks
            .iter()
            .filter(|t| (t.position - bottom).abs() > 2.0)
        {
            let px = rig.px(x, t.position);
            assert!(
                !differs(px, ground, 8),
                "no value gridline at {}: {px:?}",
                t.label
            );
        }

        // X gridlines on: a vertical hairline at each x tick, along the plot
        // (probed halfway down, clear of the line along the plot's top).
        let mut rig = mount(
            || {
                line_chart(vec![(0.0, 1.0), (10.0, 1.0)])
                    .x_axis(ChartAxis::new().gridlines(true))
                    .y_axis(ChartAxis::new().gridlines(false))
            },
            false,
            false,
        );
        rig.dump("chart/axis/x_gridlines");
        let model = rig.model();
        let ground = rig.ground();
        let y = model.plot.origin.y + model.plot.size.height * 0.5;
        let inner: Vec<f32> = model
            .x_ticks
            .iter()
            .map(|t| t.position)
            .filter(|p| {
                *p > model.plot.origin.x + 2.0
                    && *p < model.plot.origin.x + model.plot.size.width - 2.0
            })
            .collect();
        assert!(!inner.is_empty(), "the x axis has inner ticks");
        for p in inner {
            // The hairline snaps to the pixel grid: within a pixel of its tick.
            let pxs = [rig.px(p - 1.0, y), rig.px(p, y), rig.px(p + 1.0, y)];
            assert!(
                pxs.iter().any(|px| differs(*px, ground, 4)),
                "an x gridline at {p}: {pxs:?}"
            );
        }
    });
}

/// The x labels of a line through `xs`, without the no-break spaces a locale
/// puts inside a time.
fn time_labels<X: Into<openapp_widgets::XValue> + Clone + 'static>(xs: Vec<X>) -> Vec<String> {
    let points: Vec<(X, f64)> = xs.into_iter().zip((0..).map(f64::from)).collect();
    mount(move || line_chart(points.clone()), false, false)
        .model()
        .x_ticks
        .iter()
        .map(|t| t.label.replace('\u{202f}', " "))
        .collect()
}

#[test]
fn a_time_axis_labels_every_span_from_seconds_to_days() {
    use openapp_civil::{CalendarDate, DateTime, Time};
    super::common::on_main(|| {
        let day = |d| CalendarDate::from_ymd(2026, 3, d);
        let at = |d, h, m, s| DateTime::new(day(d), Time::from_hms(h, m, s));

        let minutes = time_labels((0..5).map(|i| at(2, 9, 10 + 5 * i, 0)).collect());
        assert!(
            minutes.len() >= 2 && minutes.contains(&"9:20 AM".to_string()),
            "twenty minutes tick in minutes: {minutes:?}"
        );
        let seconds = time_labels((0..4).map(|i| at(2, 9, 10, 10 * i)).collect());
        assert!(
            seconds.len() >= 2 && seconds.contains(&"9:10:20 AM".to_string()),
            "half a minute ticks in seconds: {seconds:?}"
        );
        assert_eq!(
            time_labels(vec![at(2, 9, 10, 0)]),
            ["9:10 AM"],
            "one reading"
        );

        let night = time_labels(vec![at(2, 18, 0, 0), at(3, 6, 0, 0)]);
        assert!(
            night.contains(&"Mar 3, 2026".to_string()),
            "midnight names the day it begins: {night:?}"
        );
        let working = time_labels(vec![at(2, 0, 0, 0), at(2, 18, 0, 0)]);
        assert_eq!(working[0], "12:00 AM", "one day needs no date: {working:?}");

        assert_eq!(time_labels(vec![day(2)]), ["Mar 2, 2026"], "one date");
        assert_eq!(
            time_labels(vec![day(2), day(3)]),
            ["Mar 2, 2026", "Mar 3, 2026"],
            "two dates have no hours between them"
        );
    });
}
