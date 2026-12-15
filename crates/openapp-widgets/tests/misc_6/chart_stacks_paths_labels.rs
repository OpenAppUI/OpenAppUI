//! Chart features, round 1 — 100% stacks, connected scatter, point labels:
//!
//! - `.stacked_percent()`: a stack shows each series' share of its category
//!   (of the sizes at that position), so every stack fills the value axis
//!   0..100%; a segment keeps its real value and carries its share;
//! - `.connected()` (scatter): a line joins each series' dots in DATA order
//!   (a path through two measures), not x order;
//! - `.point_labels()`: each mark's value written beside it (a bar's at its
//!   data end, a point's above it); `.point_label(|row| text)` writes the
//!   row's own text. Labels never overlap one another, a mark or the line;
//!   one that cannot be placed so is left out.

use openapp_geo::space::{Local, Rect};
use openapp_i18n::format::number::NumberOptions;
use openapp_i18n::format::{value, Value};
use openapp_widgets::chart_model::{ChartModel, MarkShape, Scale};
use openapp_widgets::{bar_chart, line_chart, scatter_chart, XValue};

use super::chart_a_common::{differs, mount, Rig};

type Row = (&'static str, &'static str, f64);

fn rows() -> Vec<Row> {
    vec![
        ("a", "x", 1.0),
        ("a", "y", 3.0),
        ("b", "x", 6.0),
        ("b", "y", 2.0),
    ]
}

fn labels(rig: &Rig) -> Vec<(Rect<Local>, String)> {
    rig.with_chart(|c| c.point_labels_for_test())
}

fn overlap(a: &Rect<Local>, b: &Rect<Local>) -> bool {
    a.origin.x < b.origin.x + b.size.width
        && b.origin.x < a.origin.x + a.size.width
        && a.origin.y < b.origin.y + b.size.height
        && b.origin.y < a.origin.y + a.size.height
}

/// The pixel nearest in colour to `want` within a 5 × 5 patch around `at`.
fn nearest(rig: &mut Rig, at: (f32, f32), want: [u8; 4]) -> [u8; 4] {
    let mut best = rig.px(at.0, at.1);
    let d = |c: [u8; 4]| {
        c.iter()
            .zip(want)
            .map(|(a, b)| a.abs_diff(b) as u32)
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

#[test]
fn a_percent_stack_fills_every_category() {
    super::common::on_main(|| {
        let mut rig = mount(
            || {
                bar_chart(rows())
                    .x(|r: &Row| XValue::Category(r.1.into()))
                    .y(|r: &Row| r.2)
                    .series(|r: &Row| r.0)
                    .stacked_percent()
            },
            false,
            false,
        );
        rig.dump("chart/features/percent_bars");
        let model = rig.model();
        assert_eq!(
            model.y,
            Scale::Linear { min: 0.0, max: 1.0 },
            "the value axis is the whole, 0..100%"
        );
        let last = model
            .y_ticks
            .last()
            .map(|t| t.label.to_string())
            .unwrap_or_default();
        assert!(
            last.contains("100") && !last.contains("1.0"),
            "the axis reads as percent: {last}"
        );
        let top = model.plot.origin.y;
        for cat in ["x", "y"] {
            let tops: Vec<f32> = model
                .marks
                .marks
                .iter()
                .filter(|m| m.key.x == XValue::Category(cat.into()))
                .filter_map(|m| {
                    if let MarkShape::Rect(r) = m.shape {
                        Some(r.origin.y)
                    } else {
                        None
                    }
                })
                .collect();
            let highest = tops.iter().copied().fold(f32::INFINITY, f32::min);
            assert!(
                (highest - top).abs() < 0.5,
                "{cat}'s stack fills the axis: {highest} vs {top}"
            );
        }
        let a_x = model
            .marks
            .marks
            .iter()
            .find(|m| m.key.series.0.as_ref() == "a" && m.key.x == XValue::Category("x".into()))
            .expect("a@x");
        assert_eq!(a_x.value, 1.0, "a segment keeps its real value");
        assert!(
            (a_x.share.unwrap_or(0.0) - 1.0 / 7.0).abs() < 1e-9,
            "and carries its share: {:?}",
            a_x.share
        );

        let model = mount(
            || {
                line_chart(rows())
                    .x(|r: &Row| XValue::Category(r.1.into()))
                    .y(|r: &Row| r.2)
                    .series(|r: &Row| r.0)
                    .stacked_percent()
            },
            false,
            false,
        )
        .model();
        let last_series: Vec<f32> = model
            .marks
            .marks
            .iter()
            .filter(|m| m.key.series.0.as_ref() == "b")
            .filter_map(|m| {
                if let MarkShape::Vertex(p) = m.shape {
                    Some(p.y)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(last_series.len(), 2);
        assert!(
            last_series
                .iter()
                .all(|y| (y - model.plot.origin.y).abs() < 0.5),
            "a 100% area's top edge runs along the axis' top: {last_series:?}"
        );
    });
}

fn dot(model: &ChartModel, x: f64, y: f64) -> (f32, f32) {
    model
        .marks
        .marks
        .iter()
        .find(|m| m.key.x == XValue::Number(x) && m.value == y)
        .map(|m| {
            if let MarkShape::Circle { center, .. } = m.shape {
                (center.x, center.y)
            } else {
                panic!("a dot")
            }
        })
        .expect("the dot")
}

#[test]
fn a_connected_scatter_joins_its_dots_in_data_order() {
    super::common::on_main(|| {
        let data = vec![(0.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
        let probe = |connected: bool| {
            let data = data.clone();
            let mut rig = mount(
                move || {
                    if connected {
                        scatter_chart(data).connected()
                    } else {
                        scatter_chart(data)
                    }
                },
                false,
                false,
            );
            if connected {
                rig.dump("chart/features/connected");
            }
            let model = rig.model();
            let (p0, p1, p2) = (
                dot(&model, 0.0, 0.0),
                dot(&model, 10.0, 10.0),
                dot(&model, 0.0, 10.0),
            );
            let ink = rig.px(p0.0, p0.1);
            let along = |a: (f32, f32), b: (f32, f32), t: f32| {
                (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
            };
            let on_first = nearest(&mut rig, along(p0, p1, 0.5), ink);
            let on_second = nearest(&mut rig, along(p1, p2, 0.5), ink);
            let x_order = nearest(&mut rig, along(p0, p2, 0.5), ink);
            (ink, on_first, on_second, x_order)
        };
        let (ink, first, second, x_order) = probe(true);
        assert!(
            !differs(first, ink, 40) && !differs(second, ink, 40),
            "the line runs 1 → 2 → 3: {first:?} {second:?} vs {ink:?}"
        );
        assert!(
            differs(x_order, ink, 40),
            "not in x order (1 → 3): {x_order:?}"
        );
        let (ink, first, _, _) = probe(false);
        assert!(
            differs(first, ink, 40),
            "a plain scatter draws no line: {first:?}"
        );
    });
}

#[test]
fn point_labels_write_each_value_beside_its_mark() {
    super::common::on_main(|| {
        let mut rig = mount(
            || bar_chart(vec![("a", 3.0), ("b", 5.0), ("c", -1.0)]).point_labels(),
            false,
            false,
        );
        rig.dump("chart/features/bar_labels");
        let model = rig.model();
        let placed = labels(&rig);
        let texts: Vec<&str> = placed.iter().map(|(_, t)| t.as_str()).collect();
        assert_eq!(
            texts,
            ["3", "5", "-1"],
            "each value, formatted as the tooltip formats it"
        );
        let ground = rig.ground();
        for ((rect, text), mark) in placed.iter().zip(&model.marks.marks) {
            let MarkShape::Rect(bar) = mark.shape else {
                panic!("a bar")
            };
            let (lc, bc) = (
                rect.origin.x + rect.size.width / 2.0,
                bar.origin.x + bar.size.width / 2.0,
            );
            assert!((lc - bc).abs() < 1.0, "{text} is centred on its bar");
            if mark.value >= 0.0 {
                assert!(
                    rect.origin.y + rect.size.height <= bar.origin.y + 0.5,
                    "{text} sits at its bar's top end"
                );
            } else {
                assert!(
                    rect.origin.y >= bar.origin.y + bar.size.height - 0.5,
                    "{text} sits at its bar's bottom end"
                );
            }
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
            assert!(inked, "{text} is drawn");
        }
    });
}

#[test]
fn point_labels_never_overlap_and_take_the_rows_own_text() {
    super::common::on_main(|| {
        let mut rig = mount(
            || {
                line_chart(
                    (0..200)
                        .map(|i| (f64::from(i) / 7.0).sin())
                        .collect::<Vec<_>>(),
                )
                .point_labels()
                .locale("en-US".parse().expect("en-US"))
            },
            false,
            false,
        );
        rig.dump("chart/features/dense_labels");
        let placed = labels(&rig);
        assert!(
            !placed.is_empty() && placed.len() < 200,
            "some labels, not all of 200: {}",
            placed.len()
        );
        for (i, (a, _)) in placed.iter().enumerate() {
            for (b, _) in &placed[i + 1..] {
                assert!(!overlap(a, b), "two labels overlap: {a:?} {b:?}");
            }
        }
        // Nor does a label cover the line it labels: no point of any segment
        // lies inside a label's box.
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
        // And a label reads as its own point's: the point nearest its centre
        // is one it names (its value formats to the label's text).
        let en: openapp_geo::Locale = "en-US".parse().expect("en-US");
        let says = |v: f64| value(&Value::number(v, NumberOptions::frac(0, 2)), &en);
        for (rect, text) in &placed {
            let c = (
                rect.origin.x + rect.size.width / 2.0,
                rect.origin.y + rect.size.height / 2.0,
            );
            let nearest = model
                .marks
                .marks
                .iter()
                .filter_map(|m| {
                    if let MarkShape::Vertex(p) = m.shape {
                        Some(((p.x - c.0).hypot(p.y - c.1), m.value))
                    } else {
                        None
                    }
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, v)| says(v));
            assert_eq!(
                nearest.as_deref(),
                Some(text.as_str()),
                "label {text} at {rect:?} sits nearer another point"
            );
        }
        for (rect, text) in &placed {
            let inner = |(x, y): (f32, f32)| {
                x > rect.origin.x + 0.5
                    && x < rect.origin.x + rect.size.width - 0.5
                    && y > rect.origin.y + 0.5
                    && y < rect.origin.y + rect.size.height - 0.5
            };
            for w in vertices.windows(2) {
                for k in 0..=40 {
                    let t = k as f32 / 40.0;
                    let at = (
                        w[0].0 + (w[1].0 - w[0].0) * t,
                        w[0].1 + (w[1].1 - w[0].1) * t,
                    );
                    assert!(
                        !inner(at),
                        "label {text} at {rect:?} covers the line at {at:?}"
                    );
                }
            }
        }

        let named = vec![("north", 1.0, 2.0), ("south", 4.0, 3.0)];
        let mut rig = mount(
            move || {
                scatter_chart(named)
                    .x(|r: &(&str, f64, f64)| r.1)
                    .y(|r: &(&str, f64, f64)| r.2)
                    .point_label(|r: &(&str, f64, f64)| r.0)
            },
            false,
            false,
        );
        rig.dump("chart/features/own_labels");
        let mut texts: Vec<String> = labels(&rig).into_iter().map(|(_, t)| t).collect();
        texts.sort();
        assert_eq!(
            texts,
            ["north", "south"],
            "a row's own label (and it turns labels on)"
        );
    });
}
