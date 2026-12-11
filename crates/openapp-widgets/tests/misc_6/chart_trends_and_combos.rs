//! Chart features, round 2 — trendlines and combo charts:
//!
//! - `.trendline(Trendline)` fits every series (`.trendline_for(series, ..)`
//!   one): linear, exponential, logarithmic, power, polynomial (order 2–6)
//!   by least squares, or a moving average — a dashed line in the series'
//!   colour over its data's x extent (`ChartModel::trends`), named for
//!   assistive tech. A fit that cannot hold (an exponential or power over a
//!   value at or below zero, a logarithmic or power over an x at or below
//!   zero, fewer points than the fit needs, a stacked or radial chart) is
//!   not drawn;
//! - `.series_as(series, SeriesKind::Line | Area)` on a bar chart: that
//!   series draws as a line (or an area) through its categories' centres,
//!   over the bars, on the one value axis; the bars group among the bar
//!   series only.

use openapp_geo::space::{Local, Point};
use openapp_widget::Widget as _;
use openapp_widgets::chart_model::{ChartModel, MarkShape, Scale};
use openapp_widgets::{
    bar_chart, line_chart, pie_chart, scatter_chart, SeriesKind, Trendline, XValue,
};

use super::chart_a_common::{differs, mount, Rig};

/// A curve exact data lies on.
type Curve = fn(f64) -> f64;

/// The distance from `p` to the polyline `path`.
fn distance(path: &[Point<Local>], p: (f32, f32)) -> f32 {
    path.windows(2)
        .map(|w| {
            let (a, b) = ((w[0].x, w[0].y), (w[1].x, w[1].y));
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let len = dx * dx + dy * dy;
            let t = if len > 0.0 {
                (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (a.0 + dx * t - p.0).hypot(a.1 + dy * t - p.1)
        })
        .fold(f32::INFINITY, f32::min)
}

fn centres(model: &ChartModel) -> Vec<(f32, f32)> {
    model
        .marks
        .marks
        .iter()
        .filter_map(|m| match m.shape {
            MarkShape::Circle { center, .. } => Some((center.x, center.y)),
            MarkShape::Vertex(p) => Some((p.x, p.y)),
            _ => None,
        })
        .collect()
}

/// The pixel nearest in colour to `want` within a 5 × 5 patch around `at`.
fn nearest(rig: &mut Rig, at: (f32, f32), want: [u8; 4]) -> [u8; 4] {
    let mut best = rig.px(at.0, at.1);
    let d = |c: [u8; 4]| {
        c.iter()
            .zip(want)
            .map(|(a, b)| u32::from(a.abs_diff(b)))
            .sum::<u32>()
    };
    for dy in -2..=2 {
        for dx in -2..=2 {
            let px = rig.px(at.0 + dx as f32, at.1 + dy as f32);
            if d(px) < d(best) {
                best = px;
            }
        }
    }
    best
}

fn item_names(rig: &Rig) -> Vec<String> {
    rig.with_chart(|c| c.accessibility_items())
        .map(|items| {
            items
                .items
                .iter()
                .map(|i| i.node.name.clone().unwrap_or_default())
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn a_trendline_fits_its_series() {
    super::common::on_main(|| {
        let curves: Vec<(Trendline, Curve)> = vec![
            (Trendline::Linear, |x| 2.0 * x + 1.0),
            (Trendline::Exponential, |x| 2.0 * (0.4 * x).exp()),
            (Trendline::Logarithmic, |x| 1.0 + 3.0 * x.ln()),
            (Trendline::Power, |x| 2.0 * x.powf(1.5)),
            (Trendline::Polynomial(2), |x| x * x - 4.0 * x + 5.0),
        ];
        for (kind, f) in curves {
            let points: Vec<(f64, f64)> =
                (1..=6).map(|i| (f64::from(i), f(f64::from(i)))).collect();
            let model = mount(move || scatter_chart(points).trendline(kind), false, false).model();
            assert_eq!(model.trends.len(), 1, "{kind:?}: one trend");
            let path = &model.trends[0].path;
            let dots = centres(&model);
            for d in &dots {
                assert!(
                    distance(path, *d) < 1.0,
                    "{kind:?}: the fit passes through {d:?}"
                );
            }
            let (lo, hi) = dots
                .iter()
                .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), d| {
                    (lo.min(d.0), hi.max(d.0))
                });
            assert!(
                (path[0].x - lo).abs() < 0.5 && (path[path.len() - 1].x - hi).abs() < 0.5,
                "{kind:?}: over the data's x extent"
            );
        }
    });
}

#[test]
fn a_moving_average_follows_the_points() {
    super::common::on_main(|| {
        let model = mount(
            || line_chart(vec![1.0, 3.0, 5.0, 9.0, 9.0]).trendline(Trendline::MovingAverage(2)),
            false,
            false,
        )
        .model();
        let v = centres(&model);
        let path = &model.trends[0].path;
        assert_eq!(path.len(), 4, "a point per full window");
        for (k, p) in path.iter().enumerate() {
            let want = ((v[k].0 + v[k + 1].0) / 2.0, (v[k].1 + v[k + 1].1) / 2.0);
            assert!(
                (p.y - want.1).abs() < 0.5 && (p.x - v[k + 1].0).abs() < 0.5,
                "window {k}: {p:?} vs mean {want:?} at the window's last x"
            );
        }
    });
}

#[test]
fn a_trendline_that_cannot_hold_is_not_drawn() {
    super::common::on_main(|| {
        let zero = vec![(1.0, 2.0), (2.0, 0.0), (3.0, 5.0)];
        assert_eq!(
            mount(
                move || scatter_chart(zero).trendline(Trendline::Exponential),
                false,
                false
            )
            .model()
            .trends
            .len(),
            0,
            "an exponential over a zero"
        );
        let short = vec![(1.0, 2.0), (2.0, 3.0)];
        assert_eq!(
            mount(
                move || scatter_chart(short).trendline(Trendline::Polynomial(2)),
                false,
                false
            )
            .model()
            .trends
            .len(),
            0,
            "two points cannot hold a parabola"
        );
        let stacked = mount(
            || {
                bar_chart(vec![("a", 1.0), ("b", 2.0), ("c", 4.0)])
                    .stacked()
                    .trendline(Trendline::Linear)
            },
            false,
            false,
        )
        .model();
        assert_eq!(stacked.trends.len(), 0, "a stack takes no trendline");
        let pie = mount(
            || pie_chart(vec![("a", 1.0), ("b", 2.0)]).trendline(Trendline::Linear),
            false,
            false,
        )
        .model();
        assert_eq!(pie.trends.len(), 0, "a pie takes no trendline");
    });
}

#[test]
fn trendline_for_draws_one_series_dashed_and_named() {
    super::common::on_main(|| {
        type Row = (&'static str, &'static str, f64);
        let rows: Vec<Row> = ["p", "q", "r", "s", "t", "u"]
            .iter()
            .enumerate()
            .flat_map(|(i, x)| {
                [
                    ("a", *x, 20.0 + i as f64),
                    ("b", *x, if i % 2 == 0 { 0.0 } else { 10.0 }),
                ]
            })
            .collect();
        let mut rig = mount(
            move || {
                line_chart(rows)
                    .x(|r: &Row| XValue::Category(r.1.into()))
                    .y(|r: &Row| r.2)
                    .series(|r: &Row| r.0)
                    .trendline_for("b", Trendline::Linear)
            },
            false,
            false,
        );
        rig.dump("chart/features/trendline");
        let model = rig.model();
        assert_eq!(model.trends.len(), 1);
        assert_eq!(model.trends[0].series.0.as_ref(), "b", "only b");
        let b: Vec<(f32, f32)> = model
            .marks
            .marks
            .iter()
            .filter(|m| m.key.series.0.as_ref() == "b")
            .filter_map(|m| {
                if let MarkShape::Vertex(p) = m.shape {
                    Some((p.x, p.y))
                } else {
                    None
                }
            })
            .collect();
        let path = model.trends[0].path.clone();
        assert!(
            (path[0].x - b[0].0).abs() < 0.5,
            "a category axis fits over the band centres"
        );
        // Dashed: along the path, some samples are the series' ink, some ground.
        let ink = rig.px(b[1].0, b[1].1);
        let (mut on, mut off) = (0, 0);
        for w in path.windows(2) {
            let steps = ((w[1].x - w[0].x).hypot(w[1].y - w[0].y)).ceil() as i32;
            for k in 0..steps {
                let t = k as f32 / steps as f32;
                let px = rig.px(
                    w[0].x + (w[1].x - w[0].x) * t,
                    w[0].y + (w[1].y - w[0].y) * t,
                );
                if differs(px, ink, 60) {
                    off += 1
                } else {
                    on += 1
                }
            }
        }
        let share = f64::from(on) / f64::from(on + off);
        assert!(
            (0.2..0.8).contains(&share),
            "a dashed line: {on} inked of {}",
            on + off
        );
        let names = item_names(&rig);
        assert!(
            names
                .iter()
                .any(|n| n.contains("Linear") && n.contains('b')),
            "the trend is named: {names:?}"
        );
    });
}

#[test]
fn a_combo_chart_draws_a_series_as_a_line_over_the_bars() {
    super::common::on_main(|| {
        type Row = (&'static str, &'static str, f64);
        let rows = || -> Vec<Row> {
            vec![
                ("rev", "a", 3.0),
                ("target", "a", 6.0),
                ("rev", "b", 5.0),
                ("target", "b", 6.0),
                ("rev", "c", 4.0),
                ("target", "c", 6.0),
            ]
        };
        let combo = |kind: SeriesKind| {
            move || {
                bar_chart(rows())
                    .x(|r: &Row| XValue::Category(r.1.into()))
                    .y(|r: &Row| r.2)
                    .series(|r: &Row| r.0)
                    .series_as("target", kind)
            }
        };
        let mut rig = mount(combo(SeriesKind::Line), false, false);
        rig.dump("chart/features/combo_line");
        let model = rig.model();
        let Scale::Linear { max, .. } = model.y else {
            panic!("a linear value axis")
        };
        assert!(max >= 6.0, "one value axis holds both series: {max}");
        let rev: Vec<_> = model
            .marks
            .marks
            .iter()
            .filter(|m| m.key.series.0.as_ref() == "rev")
            .collect();
        let target: Vec<_> = model
            .marks
            .marks
            .iter()
            .filter(|m| m.key.series.0.as_ref() == "target")
            .collect();
        assert!(
            rev.iter().all(|m| matches!(m.shape, MarkShape::Rect(_))),
            "rev stays bars"
        );
        assert!(
            target
                .iter()
                .all(|m| matches!(m.shape, MarkShape::Vertex(_))),
            "target is a line"
        );
        for (r, t) in rev.iter().zip(&target) {
            let (MarkShape::Rect(bar), MarkShape::Vertex(v)) = (r.shape, t.shape) else {
                unreachable!()
            };
            assert!(
                (bar.origin.x + bar.size.width / 2.0 - v.x).abs() < 0.5,
                "the line's vertex and the lone bar series share the band centre"
            );
        }
        let (MarkShape::Vertex(a), MarkShape::Vertex(b), MarkShape::Vertex(c)) =
            (target[0].shape, target[1].shape, target[2].shape)
        else {
            unreachable!()
        };
        let ink = rig.px(c.x, c.y);
        let mid = nearest(&mut rig, ((a.x + b.x) / 2.0, (a.y + b.y) / 2.0), ink);
        assert!(
            !differs(mid, ink, 40),
            "the line runs between the vertices: {mid:?} vs {ink:?}"
        );

        // Between two bars, halfway down from the target line (off any
        // gridline): an area's wash; a line's ground.
        let probe = |rig: &mut Rig| {
            let model = rig.model();
            let target: Vec<(f32, f32)> = model
                .marks
                .marks
                .iter()
                .filter(|m| m.key.series.0.as_ref() == "target")
                .filter_map(|m| {
                    if let MarkShape::Vertex(p) = m.shape {
                        Some((p.x, p.y))
                    } else {
                        None
                    }
                })
                .collect();
            let bottom = model.plot.origin.y + model.plot.size.height;
            let x = (target[0].0 + target[1].0) / 2.0;
            let mut y = (target[0].1 + bottom) / 2.0;
            while model.y_ticks.iter().any(|t| (t.position - y).abs() < 2.0) {
                y += 3.0;
            }
            (rig.px(x, y), rig.ground())
        };
        let (line_px, ground) = probe(&mut rig);
        assert!(
            !differs(line_px, ground, 3),
            "a line series leaves the ground: {line_px:?}"
        );
        let mut rig = mount(combo(SeriesKind::Area), false, false);
        rig.dump("chart/features/combo_area");
        let (washed, ground) = probe(&mut rig);
        assert!(
            differs(washed, ground, 3),
            "an area series fills to the baseline: {washed:?} vs {ground:?}"
        );
    });
}
