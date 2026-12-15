//! Chart heat, lane A — framedumps light + dark for line / area / stacked /
//! bar / stacked bar / horizontal bar / sparkline (dumped under
//! `chart_a/<kind>_<mode>` for the LOOK), each pinned by invariants of its
//! own frame: every mark sits inside the plot and inks the pixel at its
//! centre; a cartesian chart has value ticks inside the plot, a sparkline has
//! none; bars are at most 24 px thick and touching bars (a stack, a group)
//! keep a 2 px surface gap.

use openapp_widgets::chart_model::{ChartModel, MarkShape};
use openapp_widgets::{bar_chart, line_chart, sparkline, Chart};

use super::chart_a_common::{centre, differs, mount, Rig};

#[derive(Clone, Debug)]
struct Sale {
    month: &'static str,
    units: f64,
    region: &'static str,
}

fn sales() -> Vec<Sale> {
    let mut out = Vec::new();
    for (i, month) in ["Jan", "Feb", "Mar", "Apr", "May", "Jun"]
        .into_iter()
        .enumerate()
    {
        let i = i as f64;
        out.push(Sale {
            month,
            units: 30.0 + 8.0 * i,
            region: "North",
        });
        out.push(Sale {
            month,
            units: 20.0 + 5.0 * (i * 1.3).sin().abs() * 10.0,
            region: "South",
        });
        out.push(Sale {
            month,
            units: 12.0 + 3.0 * i,
            region: "West",
        });
    }
    out
}

fn by_region(
    chart: fn(Vec<Sale>) -> openapp_widgets::TypedChart<Sale>,
) -> openapp_widgets::TypedChart<Sale, true> {
    chart(sales())
        .x(|s| s.month)
        .y(|s| s.units)
        .series(|s| s.region)
}

/// A named chart builder.
type Kind = (&'static str, fn() -> Chart);

fn kinds() -> Vec<Kind> {
    vec![
        // Builders before and after the accessors reach the same chart.
        ("line", || {
            line_chart(sales())
                .title("Units by region")
                .x(|s| s.month)
                .y(|s| s.units)
                .series(|s| s.region)
                .into()
        }),
        ("area", || by_region(line_chart).area().into()),
        ("stacked_area", || by_region(line_chart).stacked().into()),
        ("bar", || by_region(bar_chart).into()),
        ("stacked_bar", || {
            bar_chart(sales())
                .stacked()
                .x(|s| s.month)
                .y(|s| s.units)
                .series(|s| s.region)
                .into()
        }),
        ("horizontal_bar", || {
            bar_chart([("Mon", 3.0), ("Tue", 5.0), ("Wed", 4.2), ("Thu", 6.8)])
                .horizontal()
                .into()
        }),
        ("sparkline", || {
            sparkline(vec![3.0, 4.0, 3.5, 5.0, 4.2, 6.0, 5.5]).into()
        }),
    ]
}

fn assert_marks_ink_their_centres(rig: &mut Rig, model: &ChartModel, what: &str) {
    let ground = rig.ground();
    let plot = model.plot;
    assert!(!model.marks.marks.is_empty(), "{what}: the chart has marks");
    for mark in &model.marks.marks {
        let (x, y) = centre(mark);
        assert!(
            x >= plot.origin.x - 0.5
                && x <= plot.origin.x + plot.size.width + 0.5
                && y >= plot.origin.y - 0.5
                && y <= plot.origin.y + plot.size.height + 0.5,
            "{what}: mark {:?} centre ({x}, {y}) outside the plot {plot:?}",
            mark.key
        );
        let px = rig.px(x, y);
        assert!(
            differs(px, ground, 24),
            "{what}: mark {:?} at ({x}, {y}) paints nothing (pixel {px:?} = ground {ground:?})",
            mark.key
        );
    }
}

#[test]
fn chart_a_every_cartesian_kind_paints_its_marks_light_and_dark() {
    super::common::on_main(|| {
        for (name, build) in kinds() {
            for dark in [false, true] {
                let what = format!("{name} {}", if dark { "dark" } else { "light" });
                let mut rig = mount(build, dark, false);
                let dir = rig.dump(&format!("{name}_{}", if dark { "dark" } else { "light" }));
                let model = rig.model();
                assert_marks_ink_their_centres(
                    &mut rig,
                    &model,
                    &format!("{what} ({})", dir.display()),
                );
                if name == "sparkline" {
                    assert!(
                        model.x_ticks.is_empty() && model.y_ticks.is_empty(),
                        "{what}: a sparkline has no axes"
                    );
                } else {
                    let value_ticks = if name == "horizontal_bar" {
                        &model.x_ticks
                    } else {
                        &model.y_ticks
                    };
                    assert!(
                        value_ticks.len() >= 2,
                        "{what}: the value axis has ticks: {value_ticks:?}"
                    );
                    for tick in value_ticks {
                        assert!(!tick.label.is_empty(), "{what}: every tick has a label");
                    }
                }
            }
        }
    });
}

fn rects(model: &ChartModel) -> Vec<openapp_geo::space::Rect<openapp_geo::space::Local>> {
    model
        .marks
        .marks
        .iter()
        .filter_map(|m| match m.shape {
            MarkShape::Rect(r) => Some(r),
            _ => None,
        })
        .collect()
}

#[test]
fn chart_a_bars_are_thin_and_touching_bars_keep_a_surface_gap() {
    super::common::on_main(|| {
        for (name, build, horizontal) in [
            (
                "bar",
                (|| by_region(bar_chart).into()) as fn() -> Chart,
                false,
            ),
            (
                "stacked_bar",
                || by_region(bar_chart).stacked().into(),
                false,
            ),
            (
                "horizontal_bar",
                || by_region(bar_chart).horizontal().into(),
                true,
            ),
        ] {
            let model = mount(build, false, false).model();
            let bars = rects(&model);
            assert_eq!(bars.len(), 18, "{name}: one bar per datum");
            for b in &bars {
                let thickness = if horizontal {
                    b.size.height
                } else {
                    b.size.width
                };
                assert!(
                    thickness <= 24.0 + 0.01,
                    "{name}: a bar is at most 24 px thick, got {thickness}"
                );
                assert!(
                    thickness >= 2.0,
                    "{name}: a bar is visible, got {thickness}"
                );
            }
            // Any two bars that would touch along either axis keep >= 2 px apart.
            for (i, a) in bars.iter().enumerate() {
                for b in bars.iter().skip(i + 1) {
                    let gap_x = (b.origin.x - (a.origin.x + a.size.width))
                        .max(a.origin.x - (b.origin.x + b.size.width));
                    let gap_y = (b.origin.y - (a.origin.y + a.size.height))
                        .max(a.origin.y - (b.origin.y + b.size.height));
                    assert!(gap_x.max(gap_y) >= 2.0 - 0.01, "{name}: bars {a:?} and {b:?} keep a 2 px surface gap (gap x {gap_x}, y {gap_y})");
                }
            }
        }
    });
}

#[test]
fn chart_a_the_title_opens_the_chart_above_the_legend_and_the_plot() {
    super::common::on_main(|| {
        let mut rig = mount(
            || {
                line_chart(sales())
                    .title("Units by region")
                    .x(|s| s.month)
                    .y(|s| s.units)
                    .series(|s| s.region)
            },
            false,
            false,
        );
        let dir = rig.dump("title_legend");
        let model = rig.model();
        let band = rig
            .with_chart(|c| c.title_band_for_test())
            .expect("a titled chart has a title band");
        let entries = rig.with_chart(|c| c.legend_entries_for_test());
        assert!(!entries.is_empty(), "three series show a legend");
        for (key, _, rect, _) in &entries {
            assert!(
                band.origin.y + band.size.height <= rect.origin.y,
                "the title band {band:?} sits above the legend entry {key:?} at {rect:?} ({})",
                dir.display()
            );
        }
        assert!(
            band.origin.y + band.size.height <= model.plot.origin.y,
            "the title band {band:?} ends above the plot {:?}",
            model.plot
        );
    });
}
