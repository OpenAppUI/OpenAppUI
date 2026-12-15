//! The secondary value axis — opt-in, with guardrails (spreadsheet
//! fidelity, but a chart never hides that it has two
//! scales):
//!
//! - `.secondary_axis(series)` (line and vertical bar charts, combos too):
//!   that series is scaled on a second value axis at the trailing edge, with
//!   its own `.y2_axis(..)` / `.y2_format(..)`; only the primary axis draws
//!   gridlines;
//! - guardrails: both value axes are titled whenever there are two (a title
//!   the app leaves out is its axis' series names), a secondary series reads
//!   "(secondary axis)" in the legend and in the data table's header, and its
//!   values speak in the secondary format;
//! - a chart with no secondary series is unchanged (no second scale).

use openapp_i18n::format::number::NumberOptions;
use openapp_widget::Widget as _;
use openapp_widgets::chart_model::{MarkShape, Scale};
use openapp_widgets::{bar_chart, line_chart, AxisFormat, SeriesKind, XValue};

use super::chart_a_common::{differs, mount, Rig};

type Row = (&'static str, &'static str, f64);

fn rows() -> Vec<Row> {
    vec![
        ("rev", "a", 300.0),
        ("margin", "a", 0.12),
        ("rev", "b", 500.0),
        ("margin", "b", 0.18),
        ("rev", "c", 400.0),
        ("margin", "c", 0.15),
    ]
}

fn combo() -> impl Fn() -> openapp_widgets::TypedChart<Row, true> {
    || {
        bar_chart(rows())
            .x(|r: &Row| XValue::Category(r.1.into()))
            .y(|r: &Row| r.2)
            .series(|r: &Row| r.0)
            .series_as("margin", SeriesKind::Line)
            .secondary_axis("margin")
            .y2_format(AxisFormat::Percent(NumberOptions::defaults()))
            .locale("en-US".parse().expect("en-US"))
    }
}

fn plain(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(c, '\u{2066}'..='\u{2069}'))
        .collect()
}

/// The bundled en-US catalog's text for `key` with `{ $series }` filled.
fn secondary(series: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n/en-US/widgets.ftl");
    let text = std::fs::read_to_string(path).expect("the en-US catalog");
    let line = text
        .lines()
        .find_map(|l| l.strip_prefix("chart-legend-secondary = "))
        .expect("chart-legend-secondary");
    line.replace("{ $series }", series)
}

fn inked_row(rig: &mut Rig, y: f32, from: f32, to: f32) -> bool {
    let ground = rig.ground();
    let mut x = from;
    let mut inked = false;
    while x < to {
        inked |= differs(rig.px(x, y), ground, 60);
        x += 1.0;
    }
    inked
}

#[test]
fn a_secondary_series_gets_its_own_scale_at_the_trailing_edge() {
    super::common::on_main(|| {
        let mut rig = mount(combo(), false, false);
        rig.dump("chart/features/secondary_axis");
        let model = rig.model();
        let (
            Scale::Linear { max: y_max, .. },
            Scale::Linear {
                min: y2_min,
                max: y2_max,
            },
        ) = (&model.y, &model.y2)
        else {
            panic!("two linear value axes: {:?} / {:?}", model.y, model.y2)
        };
        assert!(
            *y_max >= 500.0,
            "the primary axis holds the revenue: {y_max}"
        );
        assert!(
            *y2_min <= 0.12 && *y2_max >= 0.18 && *y2_max < 1.0,
            "the secondary axis holds the margin alone: {y2_min}..{y2_max}"
        );
        let margin: Vec<f32> = model
            .marks
            .marks
            .iter()
            .filter(|m| m.key.series.0.as_ref() == "margin")
            .filter_map(|m| {
                if let MarkShape::Vertex(p) = m.shape {
                    Some(p.y)
                } else {
                    None
                }
            })
            .collect();
        let spread = margin.iter().copied().fold(f32::NEG_INFINITY, f32::max)
            - margin.iter().copied().fold(f32::INFINITY, f32::min);
        // On the revenue scale (0..600) the 0.06 spread would be a fraction of a
        // pixel; on its own scale it spans a real share of the plot.
        assert!(
            spread > model.plot.size.height * 0.15,
            "the margin line uses the plot's height, not a sliver: {spread}"
        );
        assert!(
            !model.y2_ticks.is_empty() && model.y2_ticks.iter().all(|t| t.label.contains('%')),
            "secondary ticks in the secondary format: {:?}",
            model.y2_ticks
        );
        let right = model.plot.origin.x + model.plot.size.width;
        let tick = model.y2_ticks[model.y2_ticks.len() / 2].position;
        assert!(
            inked_row(&mut rig, tick, right + 2.0, (right + 60.0).min(479.0)),
            "its tick labels sit past the plot's trailing edge"
        );
        // Only the primary axis draws gridlines: a secondary tick's row (off
        // every primary tick) is ground at the plot's leading edge.
        let ground = rig.ground();
        let primary = model
            .y_ticks
            .iter()
            .find(|t| (t.position - (model.plot.origin.y + model.plot.size.height)).abs() > 3.0)
            .expect("a primary tick off the baseline");
        assert!(
            differs(
                rig.px(model.plot.origin.x + 2.0, primary.position),
                ground,
                8
            ),
            "the probe sees a primary gridline ({})",
            primary.label
        );
        if let Some(t) = model.y2_ticks.iter().find(|t| {
            model
                .y_ticks
                .iter()
                .all(|p| (p.position - t.position).abs() > 3.0)
        }) {
            let px = rig.px(model.plot.origin.x + 2.0, t.position);
            assert!(
                !differs(px, ground, 8),
                "no gridline at the secondary tick {}: {px:?}",
                t.label
            );
        }
    });
}

#[test]
fn the_guardrails_title_both_axes_and_name_the_secondary_series() {
    super::common::on_main(|| {
        let rig = mount(combo(), false, false);
        let _ = rig.model();
        assert_eq!(
            rig.with_chart(|c| c.value_axis_titles_for_test()),
            (Some("rev".to_string()), Some("margin".to_string())),
            "each axis titled by its series"
        );
        let legend: Vec<String> = rig
            .with_chart(|c| c.legend_labels_for_test())
            .iter()
            .map(|l| plain(l))
            .collect();
        assert_eq!(
            legend,
            ["rev".to_string(), secondary("margin")],
            "the legend says which series is on the secondary axis"
        );
        let header: Vec<String> = rig
            .with_chart(|c| c.accessibility_grids())
            .first()
            .map(|(_, g)| {
                g.rows[0]
                    .cells
                    .items
                    .iter()
                    .map(|c| plain(&c.node.name.clone().unwrap_or_default()))
                    .collect()
            })
            .unwrap_or_default();
        assert!(
            header.contains(&secondary("margin")),
            "the data table says it too: {header:?}"
        );
        let names: Vec<String> = rig
            .with_chart(|c| c.accessibility_items())
            .map(|i| {
                i.items
                    .iter()
                    .map(|x| plain(&x.node.name.clone().unwrap_or_default()))
                    .collect()
            })
            .unwrap_or_default();
        assert!(
            names
                .iter()
                .filter(|n| n.contains("margin"))
                .all(|n| n.contains('%')),
            "a margin point speaks in the secondary format: {names:?}"
        );

        let mut rig = mount(
            || combo()().y_label("Revenue").y2_label("Margin"),
            false,
            true,
        );
        rig.dump("chart/features/secondary_axis_rtl");
        let model = rig.model();
        // Mirrored: the secondary ticks lead, at the plot's left.
        let tick = model.y2_ticks[model.y2_ticks.len() / 2].position;
        assert!(
            inked_row(&mut rig, tick, 2.0, model.plot.origin.x - 2.0),
            "right-to-left, its tick labels sit left of the plot"
        );
        // A percent keeps its sign right-to-left: no isolate parts the digits
        // from it (an isolated number read "%20").
        assert!(
            model
                .y2_ticks
                .iter()
                .all(|t| !t.label.contains(|c| matches!(c, '\u{2066}'..='\u{2069}'))),
            "bare percent text: {:?}",
            model.y2_ticks
        );
        assert_eq!(
            rig.with_chart(|c| c.value_axis_titles_for_test()),
            (Some("Revenue".to_string()), Some("Margin".to_string())),
            "the app's own titles win"
        );
    });
}

#[test]
fn each_series_scales_on_its_own_axis_and_one_axis_charts_are_unchanged() {
    super::common::on_main(|| {
        let two = vec![
            ("big", "a", 100.0),
            ("small", "a", 1.0),
            ("big", "b", 900.0),
            ("small", "b", 9.0),
        ];
        let model = mount(
            move || {
                line_chart(two)
                    .x(|r: &Row| XValue::Category(r.1.into()))
                    .y(|r: &Row| r.2)
                    .series(|r: &Row| r.0)
                    .secondary_axis("small")
            },
            false,
            false,
        )
        .model();
        let top = |series: &str| {
            model
                .marks
                .marks
                .iter()
                .filter(|m| m.key.series.0.as_ref() == series)
                .filter_map(|m| {
                    if let MarkShape::Vertex(p) = m.shape {
                        Some(p.y)
                    } else {
                        None
                    }
                })
                .fold(f32::INFINITY, f32::min)
        };
        let reach = model.plot.size.height * 0.25;
        assert!(
            top("big") - model.plot.origin.y < reach && top("small") - model.plot.origin.y < reach,
            "both series reach their axis' top: {} {}",
            top("big"),
            top("small")
        );

        let one = mount(|| bar_chart(vec![("a", 1.0), ("b", 2.0)]), false, false);
        let model = one.model();
        assert_eq!(
            model.y2,
            Scale::None,
            "no secondary series, no second scale"
        );
        assert!(model.y2_ticks.is_empty());
        assert_eq!(
            one.with_chart(|c| c.value_axis_titles_for_test()),
            (None, None),
            "and no titles it did not ask for"
        );
    });
}
