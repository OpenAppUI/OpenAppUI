//! Edge cases of pointing at a chart and of its legend:
//!
//! - the tooltip follows a data change under a still pointer, and goes when
//!   its mark does;
//! - a point an axis end cuts off is not hovered, clicked or ringed;
//! - the mark drawn on top is the one the pointer reaches;
//! - hiding every series through the legend leaves the legend, so they can
//!   come back; a chart that draws no legend takes no clicks on it;
//! - a pie's categories keep their colours when a ring is hidden;
//! - the arrow keys walk each series of a scatter chart with more than eight.

use openapp_geo::Point;
use openapp_signals::Signal;
use openapp_widgets::chart_model::{MarkShape, StepDir};
use openapp_widgets::{
    bar_chart, line_chart, pie_chart, scatter_chart, Chart, ChartAxis, ChartState, LegendPlacement,
    SeriesKey, SeriesKind, XValue,
};

use super::chart_a_common::{centre, differs, mount, Rig};

type Row = (&'static str, &'static str, f64);

fn tooltip(rig: &Rig) -> String {
    rig.with_chart(|c| c.tooltip_text_for_test())
        .chars()
        .filter(|c| !matches!(c, '\u{2066}'..='\u{2069}'))
        .collect()
}

fn legend_centre(rig: &Rig, series: &str) -> Point {
    rig.with_chart(|c| {
        c.legend_entries_for_test()
            .into_iter()
            .find(|(k, ..)| *k == SeriesKey::from(series))
            .map(|(_, _, r, _)| {
                Point::new(
                    r.origin.x + r.size.width / 2.0,
                    r.origin.y + r.size.height / 2.0,
                )
            })
            .expect("the series has a legend entry")
    })
}

#[test]
fn the_tooltip_follows_the_data_under_a_still_pointer() {
    super::common::on_main(|| {
        openapp_widget::animation::set_reduce_motion_for_test(true);
        let data = Signal::new(vec![("a", 10.0), ("b", 20.0)]);
        let source = data.clone();
        let mut rig = mount(move || bar_chart(source), false, false);
        let over_b = centre(&rig.model().marks.marks[1]);
        let _ = rig.h.mouse_move(Point::new(over_b.0, over_b.1));
        rig.tick(2);
        assert!(tooltip(&rig).contains("20"), "got {:?}", tooltip(&rig));
        data.set(vec![("a", 10.0), ("b", 35.0)]);
        rig.tick(3);
        assert!(
            tooltip(&rig).contains("35"),
            "the bar under the pointer is 35 now, the tooltip says {:?}",
            tooltip(&rig)
        );
        let anchor = rig
            .with_chart(|c| c.tooltip_anchor_for_test())
            .expect("an anchor");
        let MarkShape::Rect(bar) = rig.model().marks.marks[1].shape else {
            panic!("a bar")
        };
        assert_eq!(anchor, bar, "the tooltip hangs under the bar as it is now");
        data.set(vec![("a", 10.0)]);
        rig.tick(3);
        assert_eq!(tooltip(&rig), "", "the bar is gone, and so is its tooltip");
        openapp_widget::animation::set_reduce_motion_for_test(false);
    });
}

#[test]
fn a_point_past_an_axis_end_is_out_of_reach() {
    super::common::on_main(|| {
        // 100 is far above the axis: its place is over the plot, in the title.
        let mut rig = mount(
            || {
                scatter_chart(vec![(0.0, 1.0), (1.0, 11.0), (2.0, 5.0)])
                    .y_axis(ChartAxis::new().min(0.0).max(10.0))
                    .title("Readings")
            },
            false,
            false,
        );
        let m = rig.model();
        let cut = m
            .marks
            .marks
            .iter()
            .find(|k| k.value == 11.0)
            .expect("the point is in the model");
        let at = centre(cut);
        assert!(at.1 < m.plot.origin.y, "it lies above the plot");
        let _ = rig.h.mouse_move(Point::new(at.0, at.1));
        rig.tick(2);
        assert_eq!(rig.with_chart(|c| c.hovered_for_test()), None);
        // A line's crosshair snaps to the columns in the plot.
        let mut rig = mount(
            || {
                line_chart(vec![(0.0, 1.0), (4.0, 2.0), (10.0, 3.0)])
                    .x_axis(ChartAxis::new().min(0.0).max(6.0))
            },
            false,
            false,
        );
        let plot = rig.model().plot;
        let _ = rig.h.mouse_move(Point::new(
            plot.origin.x + plot.size.width - 2.0,
            plot.origin.y + plot.size.height / 2.0,
        ));
        rig.tick(2);
        assert_eq!(
            rig.with_chart(|c| c.hovered_for_test()).map(|k| k.x),
            Some(XValue::Number(4.0)),
            "10 is off the axis; the nearest shown point is 4"
        );
    });
}

#[test]
fn the_mark_on_top_is_the_one_under_the_pointer() {
    super::common::on_main(|| {
        type Bubble = (f64, f64, f64);
        // A small bubble painted over the middle of a big one.
        let mut rig = mount(
            || {
                scatter_chart(vec![(1.0, 5.0, 100.0), (1.02, 5.0, 4.0), (3.0, 8.0, 50.0)])
                    .x(|r: &Bubble| r.0)
                    .y(|r: &Bubble| r.1)
                    .size(|r: &Bubble| r.2)
            },
            false,
            false,
        );
        let small = rig
            .model()
            .marks
            .marks
            .iter()
            .find(|k| k.size == Some(4.0))
            .map(centre)
            .expect("the small bubble");
        let _ = rig.h.mouse_move(Point::new(small.0, small.1));
        rig.tick(2);
        assert_eq!(
            rig.with_chart(|c| c.hovered_for_test()).map(|k| k.x),
            Some(XValue::Number(1.02))
        );
        // A combo's line runs over its bars.
        let rows: Vec<Row> = vec![("bars", "a", 10.0), ("line", "a", 5.0)];
        let mut rig = mount(
            move || {
                bar_chart(rows)
                    .x(|r: &Row| r.1)
                    .y(|r: &Row| r.2)
                    .series(|r: &Row| r.0)
                    .series_as("line", SeriesKind::Line)
            },
            false,
            false,
        );
        let dot = rig
            .model()
            .marks
            .marks
            .iter()
            .find(|k| matches!(k.shape, MarkShape::Vertex(_)))
            .map(centre)
            .expect("the line's point");
        let _ = rig.h.mouse_move(Point::new(dot.0, dot.1));
        rig.tick(2);
        assert_eq!(
            rig.with_chart(|c| c.hovered_for_test()).map(|k| k.series),
            Some(SeriesKey::from("line"))
        );
        // Beside the dot, still over the bar, the bar.
        let _ = rig.h.mouse_move(Point::new(dot.0, dot.1 + 30.0));
        rig.tick(2);
        assert_eq!(
            rig.with_chart(|c| c.hovered_for_test()).map(|k| k.series),
            Some(SeriesKey::from("bars"))
        );
    });
}

#[test]
fn hiding_every_series_leaves_the_legend_to_bring_them_back() {
    super::common::on_main(|| {
        type P = (&'static str, f64, f64);
        let scatter = || {
            Chart::from(
                scatter_chart(vec![("a", 1.0, 2.0), ("b", 2.0, 3.0)])
                    .x(|r: &P| r.1)
                    .y(|r: &P| r.2)
                    .series(|r: &P| r.0),
            )
        };
        let rings = || {
            Chart::from(
                pie_chart(vec![("a", "x", 2.0), ("b", "x", 3.0)])
                    .x(|r: &Row| r.1)
                    .y(|r: &Row| r.2)
                    .series(|r: &Row| r.0),
            )
            .legend(LegendPlacement::Top)
        };
        for (what, build) in [
            ("scatter", Box::new(scatter) as Box<dyn Fn() -> Chart>),
            ("rings", Box::new(rings)),
        ] {
            let mut rig = mount(build, false, false);
            for s in ["a", "b"] {
                let at = legend_centre(&rig, s);
                let _ = rig.h.click_at(at);
                rig.tick(2);
            }
            assert_eq!(rig.model().state, ChartState::Empty, "{what}: all hidden");
            let ground = rig.ground();
            let entry = rig.with_chart(|c| c.legend_entries_for_test())[0].2;
            let mut inked = false;
            for i in 0..entry.size.width as usize {
                inked |= differs(
                    rig.px(
                        entry.origin.x + i as f32,
                        entry.origin.y + entry.size.height / 2.0,
                    ),
                    ground,
                    20,
                );
            }
            assert!(inked, "{what}: the legend is still drawn");
            let at = legend_centre(&rig, "a");
            let _ = rig.h.click_at(at);
            rig.tick(2);
            assert_eq!(rig.model().state, ChartState::Ready, "{what}: a is back");
        }
    });
}

#[test]
fn a_loading_chart_takes_no_clicks_on_a_legend_it_does_not_draw() {
    super::common::on_main(|| {
        let state = Signal::new(ChartState::Ready);
        let bound = state.clone();
        let rows: Vec<Row> = vec![("a", "x", 1.0), ("b", "x", 2.0)];
        let mut rig = mount(
            move || {
                bar_chart(rows)
                    .x(|r: &Row| r.1)
                    .y(|r: &Row| r.2)
                    .series(|r: &Row| r.0)
                    .state(bound)
            },
            false,
            false,
        );
        let at = legend_centre(&rig, "a");
        state.set(ChartState::Loading);
        rig.tick(2);
        let _ = rig.h.click_at(at);
        rig.tick(2);
        assert!(
            rig.with_chart(|c| c.hidden_for_test()).is_empty(),
            "nothing is drawn there, so nothing is hidden"
        );
    });
}

#[test]
fn a_pie_category_keeps_its_colour_when_a_ring_hides() {
    super::common::on_main(|| {
        let rows: Vec<Row> = vec![
            ("2025", "apples", 1.0),
            ("2025", "pears", 2.0),
            ("2026", "pears", 3.0),
            ("2026", "plums", 4.0),
        ];
        let mut rig = mount(
            move || {
                Chart::from(
                    pie_chart(rows)
                        .x(|r: &Row| r.1)
                        .y(|r: &Row| r.2)
                        .series(|r: &Row| r.0),
                )
                .legend(LegendPlacement::Top)
            },
            false,
            false,
        );
        let slots = |rig: &Rig| {
            rig.model()
                .marks
                .marks
                .iter()
                .filter(|m| m.key.series == SeriesKey::from("2026"))
                .map(|m| (m.key.x.clone(), m.slot))
                .collect::<Vec<_>>()
        };
        let before = slots(&rig);
        let at = legend_centre(&rig, "2025");
        let _ = rig.h.click_at(at);
        rig.tick(2);
        assert_eq!(slots(&rig), before, "pears and plums keep their colours");
    });
}

#[test]
fn the_arrows_walk_the_ninth_and_tenth_series_of_a_scatter() {
    super::common::on_main(|| {
        type P = (usize, f64);
        let rows: Vec<P> = (0..10)
            .flat_map(|s| (0..3).map(move |i| (s, f64::from(i) + s as f64 * 0.1)))
            .collect();
        let rig = mount(
            move || {
                scatter_chart(rows)
                    .x(|r: &P| r.1)
                    .y(|r: &P| r.1)
                    .series(|r: &P| format!("s{}", r.0))
            },
            false,
            false,
        );
        let m = rig.model();
        let first = m
            .marks
            .marks
            .iter()
            .find(|k| k.key.series == SeriesKey::from("s9"))
            .expect("the tenth series");
        let second = m
            .marks
            .step(&first.key, StepDir::Next)
            .expect("its second point");
        assert_eq!(second.key.series, SeriesKey::from("s9"));
        assert_eq!(second.key.x, XValue::Number(1.9));
    });
}
