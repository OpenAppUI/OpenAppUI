//! Edge cases of a chart's axes and value texts:
//!
//! - a 100% stack leaves the lines over it, and the series on the secondary
//!   axis that are not stacked, at their own values;
//! - an axis reaches its last tick (`0.3` at a step of `0.1`) and adds no
//!   empty one, whatever the floats round to;
//! - tick labels, the tooltip's text and the data table keep small values
//!   (`0.001`, `0.0000002`) apart from zero;
//! - a log axis drops only the values of its own series;
//! - an x that is not a finite number loses its point, not the whole line;
//! - the data table of a time axis lists its rows by time;
//! - a stacked area on the secondary axis fills to its own axis' zero;
//! - grouped bars stay inside their category's band;
//! - an area whose zero is past the axis' end hangs from that end;
//! - each axis of a 100% stack adds up to its own 100%;
//! - an axis title keeps clear of a legend beside the chart;
//! - a large value keeps its place on the axis;
//! - long names of categories and slices do not lie on each other, and those of
//!   slices follow the text size;
//! - bubble sizes do not read in the value axis' format.

use openapp_civil::CalendarDate;
use openapp_i18n::format::number::NumberOptions;
use openapp_widget::Widget as _;
use openapp_widgets::chart_model::{MarkShape, Scale};
use openapp_widgets::{
    bar_chart, line_chart, scatter_chart, AxisFormat, Chart, ChartAxis, SeriesKind, TypedChart,
    XValue,
};

use super::chart_a_common::{centre, differs, mount, mount_sized, Rig};

type Row = (&'static str, &'static str, f64);

fn en() -> openapp_geo::Locale {
    "en-US".parse().expect("en-US")
}

fn plain(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(c, '\u{2066}'..='\u{2069}'))
        .collect()
}

/// `front` over category rows `(series, category, value)`.
fn by_category(front: TypedChart<Row>) -> TypedChart<Row, true> {
    front
        .x(|r: &Row| XValue::Category(r.1.into()))
        .y(|r: &Row| r.2)
        .series(|r: &Row| r.0)
        .locale(en())
}

fn y_labels(rig: &Rig) -> Vec<String> {
    rig.model()
        .y_ticks
        .iter()
        .map(|t| plain(&t.label))
        .collect()
}

/// The data table's rows, each its cells' texts.
fn table(rig: &Rig) -> Vec<Vec<String>> {
    rig.with_chart(|c| {
        c.accessibility_grids()[0].1.rows[1..]
            .iter()
            .map(|row| {
                row.cells
                    .items
                    .iter()
                    .map(|c| plain(c.node.name.as_deref().unwrap_or("")))
                    .collect()
            })
            .collect()
    })
}

/// The points' accessible names (the tooltip's own words).
fn names(rig: &Rig) -> Vec<String> {
    rig.with_chart(|c| {
        c.accessibility_items()
            .expect("items")
            .items
            .iter()
            .map(|i| plain(i.node.name.as_deref().unwrap_or("")))
            .collect()
    })
}

fn stack_and_target() -> Vec<Row> {
    vec![
        ("a", "q1", 30.0),
        ("a", "q2", 40.0),
        ("b", "q1", 70.0),
        ("b", "q2", 60.0),
        ("target", "q1", 120.0),
        ("target", "q2", 60.0),
    ]
}

#[test]
fn a_line_on_the_secondary_axis_of_a_percent_stack_keeps_its_own_scale() {
    super::common::on_main(|| {
        let rig = mount(
            || {
                by_category(bar_chart(stack_and_target()))
                    .stacked_percent()
                    .series_as("target", SeriesKind::Line)
                    .secondary_axis("target")
            },
            false,
            false,
        );
        let m = rig.model();
        assert_eq!(
            m.y,
            Scale::Linear { min: 0.0, max: 1.0 },
            "the stack is 0..100%"
        );
        let Scale::Linear { max, .. } = m.y2 else {
            panic!("a linear secondary axis, got {:?}", m.y2)
        };
        assert!(max >= 120.0, "the secondary axis holds 120, got 0..{max}");
        let ys: Vec<f32> = m
            .marks
            .marks
            .iter()
            .filter(|k| k.key.series.0.as_ref() == "target")
            .map(|k| centre(k).1)
            .collect();
        assert!(
            ys[1] - ys[0] > 40.0,
            "60 sits half as high as 120, got {ys:?}"
        );
    });
}

#[test]
fn a_line_over_a_percent_stack_widens_the_shared_axis_to_its_values() {
    super::common::on_main(|| {
        // The line is a share too (a target of 120%), on the stack's own axis.
        let rig = mount(
            || {
                by_category(bar_chart(vec![
                    ("a", "q1", 30.0),
                    ("b", "q1", 70.0),
                    ("target", "q1", 1.2),
                ]))
                .stacked_percent()
                .series_as("target", SeriesKind::Line)
            },
            false,
            false,
        );
        let m = rig.model();
        let Scale::Linear { max, .. } = m.y else {
            panic!("a linear axis, got {:?}", m.y)
        };
        assert!(max >= 1.2, "the axis holds the 120% target, got 0..{max}");
    });
}

#[test]
fn an_axis_reaches_its_last_tick() {
    super::common::on_main(|| {
        for (axis, last) in [
            (ChartAxis::new().min(0.0).max(0.3), "0.3"),
            (ChartAxis::new().min(0.0).max(0.6), "0.6"),
        ] {
            let rig = mount(
                move || line_chart(vec![0.05, 0.1, 0.2]).y_axis(axis).locale(en()),
                false,
                false,
            );
            let labels = y_labels(&rig);
            assert!(
                labels.last().is_some_and(|l| l.starts_with(last)),
                "the top of the axis ({last}) is a tick, got {labels:?}"
            );
        }
    });
}

#[test]
fn an_automatic_axis_adds_no_empty_step() {
    super::common::on_main(|| {
        for (top, step) in [(0.07, 0.01), (0.55, 0.05), (1.1, 0.1)] {
            let rig = mount(
                move || {
                    bar_chart(vec![("a", top), ("b", top / 2.0)])
                        .y_axis(ChartAxis::new().step(step))
                        .locale(en())
                },
                false,
                false,
            );
            let Scale::Linear { max, .. } = rig.model().y else {
                panic!("a linear axis")
            };
            assert!(
                (max - top).abs() < step * 0.5,
                "{top} is a whole number of {step} steps, so the axis ends there, got {max}"
            );
        }
    });
}

#[test]
fn ticks_of_a_tiny_range_do_not_all_read_zero() {
    super::common::on_main(|| {
        let rig = mount(
            || line_chart(vec![1e-7, 3e-7, 6e-7]).locale(en()),
            false,
            false,
        );
        let labels = y_labels(&rig);
        let mut distinct = labels.clone();
        distinct.dedup();
        assert!(labels.len() > 2, "a tiny range has ticks, got {labels:?}");
        assert_eq!(labels, distinct, "each tick reads as its own value");
        let rig = mount(
            || {
                line_chart(vec![1e-8, 1e-6, 1e-4])
                    .y_axis(ChartAxis::new().log(10.0))
                    .locale(en())
            },
            false,
            false,
        );
        let labels = y_labels(&rig);
        assert!(
            labels.iter().all(|l| l != "0"),
            "a power of ten is never 0, got {labels:?}"
        );
    });
}

#[test]
fn a_small_value_is_not_read_as_zero() {
    super::common::on_main(|| {
        let rig = mount(
            || line_chart(vec![(0.001, 0.001), (0.002, 0.0042), (0.003, 1234.5678)]).locale(en()),
            false,
            false,
        );
        let rows = table(&rig);
        assert_eq!(rows[0], ["0.001", "0.001"], "the table keeps small values");
        assert_eq!(rows[1], ["0.002", "0.0042"]);
        assert_eq!(
            rows[2][1], "1,234.57",
            "a large value still rounds to cents"
        );
        assert!(
            names(&rig)[0].contains("0.001"),
            "the tooltip's text says 0.001, got {:?}",
            names(&rig)[0]
        );
    });
}

#[test]
fn a_log_axis_drops_only_its_own_series_values() {
    super::common::on_main(|| {
        let rows: Vec<Row> = vec![
            ("sales", "q1", 10.0),
            ("sales", "q2", 1000.0),
            ("growth", "q1", -5.0),
            ("growth", "q2", 8.0),
        ];
        let kept = |rig: &Rig| {
            rig.model()
                .marks
                .marks
                .iter()
                .map(|m| (m.key.series.0.to_string(), m.value))
                .collect::<Vec<_>>()
        };
        let data = rows.clone();
        let rig = mount(
            move || {
                by_category(line_chart(data))
                    .secondary_axis("growth")
                    .y_axis(ChartAxis::new().log(10.0))
            },
            false,
            false,
        );
        assert!(
            kept(&rig).contains(&("growth".to_string(), -5.0)),
            "the secondary axis is linear: -5 is drawn on it, got {:?}",
            kept(&rig)
        );
        let rig = mount(
            move || {
                by_category(line_chart(rows))
                    .secondary_axis("growth")
                    .y2_axis(ChartAxis::new().log(10.0))
            },
            false,
            false,
        );
        assert!(
            !kept(&rig).contains(&("growth".to_string(), -5.0)),
            "a log secondary axis has no place for -5, got {:?}",
            kept(&rig)
        );
    });
}

#[test]
fn an_x_that_is_no_number_loses_its_point_not_the_line() {
    super::common::on_main(|| {
        for bad in [f64::NAN, f64::INFINITY] {
            let rig = mount(
                move || {
                    line_chart(vec![(0.0, 1.0), (1.0, 3.0), (bad, 2.0), (3.0, 5.0)]).locale(en())
                },
                false,
                false,
            );
            let m = rig.model();
            assert_eq!(m.marks.marks.len(), 3, "three points have an x");
            assert_eq!(m.x, Scale::Linear { min: 0.0, max: 3.0 });
            assert!(
                m.marks.marks.iter().all(|k| {
                    let (x, y) = centre(k);
                    x.is_finite() && y.is_finite()
                }),
                "every drawn point has a place"
            );
        }
    });
}

#[test]
fn a_time_axis_table_lists_its_rows_by_time() {
    super::common::on_main(|| {
        type Dated = (&'static str, CalendarDate, f64);
        let day = |d: u8| CalendarDate::from_ymd(2026, 3, d);
        let rows: Vec<Dated> = vec![
            ("a", day(1), 1.0),
            ("a", day(5), 5.0),
            ("b", day(3), 3.0),
            ("b", day(4), 4.0),
        ];
        let rig = mount(
            move || {
                line_chart(rows)
                    .x(|r: &Dated| r.1)
                    .y(|r: &Dated| r.2)
                    .series(|r: &Dated| r.0)
                    .locale(en())
            },
            false,
            false,
        );
        let days: Vec<String> = table(&rig).into_iter().map(|r| r[0].clone()).collect();
        assert_eq!(
            days,
            ["Mar 1, 2026", "Mar 3, 2026", "Mar 4, 2026", "Mar 5, 2026"]
        );
        let name = rig.with_chart(|c| c.accessibility().expect("node").name.expect("name"));
        let name = plain(&name);
        assert!(
            name.contains("Mar 1, 2026") && name.contains("Mar 5, 2026"),
            "the summary spans the whole range, got {name:?}"
        );
    });
}

/// How far `px` is from `ground`: each wash laid over it takes it further.
fn ink(px: [u8; 4], ground: [u8; 4]) -> i32 {
    (0..3)
        .map(|i| (i32::from(px[i]) - i32::from(ground[i])).abs())
        .sum()
}

#[test]
fn a_stacked_area_on_the_secondary_axis_fills_to_its_own_zero() {
    super::common::on_main(|| {
        // The primary series runs high on its axis, the secondary one low on
        // its own: under the low line lie both washes, between the two one.
        let rows: Vec<Row> = vec![
            ("high", "q1", 9.0),
            ("high", "q2", 9.0),
            ("low", "q1", 30.0),
            ("low", "q2", 30.0),
        ];
        let mut rig = mount(
            move || {
                by_category(line_chart(rows))
                    .stacked()
                    .secondary_axis("low")
                    .y_axis(ChartAxis::new().min(0.0).max(10.0).gridlines(false))
                    .y2_axis(ChartAxis::new().min(0.0).max(100.0).gridlines(false))
            },
            false,
            false,
        );
        let m = rig.model();
        let x = (centre(&m.marks.marks[0]).0 + centre(&m.marks.marks[1]).0) / 2.0;
        let bottom = m.plot.origin.y + m.plot.size.height;
        let ground = rig.ground();
        let between = ink(rig.px(x, bottom - m.plot.size.height * 0.6), ground);
        let under = ink(rig.px(x, bottom - m.plot.size.height * 0.15), ground);
        assert!(between > 3, "the primary area is washed");
        assert!(
            under > between,
            "the secondary area lies under its own line: {under} there, {between} above it"
        );
    });
}

#[test]
fn an_area_below_zero_hangs_from_the_top_of_its_axis() {
    super::common::on_main(|| {
        // Zero is above the axis' end, so the area grows from that end.
        let mut rig = mount(
            || {
                line_chart(vec![-20.0, -20.0])
                    .area()
                    .y_axis(ChartAxis::new().min(-30.0).max(-10.0).gridlines(false))
            },
            false,
            false,
        );
        let m = rig.model();
        let x = (centre(&m.marks.marks[0]).0 + centre(&m.marks.marks[1]).0) / 2.0;
        let (top, h) = (m.plot.origin.y, m.plot.size.height);
        let ground = rig.ground();
        let above = rig.px(x, top + h * 0.25);
        let below = rig.px(x, top + h * 0.75);
        assert!(differs(above, ground, 3), "the side toward zero is washed");
        assert!(!differs(below, ground, 3), "the side away from it is not");
    });
}

#[test]
fn each_axis_of_a_percent_stack_has_its_own_whole() {
    super::common::on_main(|| {
        let rows: Vec<Row> = vec![("a", "q1", 30.0), ("b", "q1", 70.0), ("other", "q1", 900.0)];
        let bars = rows.clone();
        let shares = |rig: &Rig| {
            rig.model()
                .marks
                .marks
                .iter()
                .map(|m| m.share.expect("a share"))
                .collect::<Vec<_>>()
        };
        let rig = mount(
            move || {
                by_category(bar_chart(bars))
                    .stacked_percent()
                    .secondary_axis("other")
            },
            false,
            false,
        );
        assert_eq!(shares(&rig), [0.3, 0.7, 1.0], "bars");
        let rig = mount(
            move || {
                by_category(line_chart(rows))
                    .stacked_percent()
                    .secondary_axis("other")
            },
            false,
            false,
        );
        assert_eq!(shares(&rig), [0.3, 0.7, 1.0], "areas");
    });
}

#[test]
fn grouped_bars_stay_in_their_category() {
    super::common::on_main(|| {
        const NAMES: [&str; 8] = ["a", "b", "c", "d", "e", "f", "g", "h"];
        const CATS: [&str; 30] = [
            "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16",
            "17", "18", "19", "20", "21", "22", "23", "24", "25", "26", "27", "28", "29", "30",
        ];
        let rows: Vec<Row> = NAMES
            .iter()
            .flat_map(|s| CATS.iter().map(move |c| (*s, *c, 5.0)))
            .collect();
        let rig = mount(move || by_category(bar_chart(rows)), false, false);
        let m = rig.model();
        let band = m.plot.size.width / CATS.len() as f32;
        for k in &m.marks.marks {
            let MarkShape::Rect(r) = k.shape else {
                continue;
            };
            let XValue::Category(c) = &k.key.x else {
                panic!("a category")
            };
            let i = CATS.iter().position(|n| *n == c.as_ref()).expect("known") as f32;
            let left = m.plot.origin.x + band * i;
            assert!(
                r.origin.x >= left - 0.1 && r.origin.x + r.size.width <= left + band + 0.1,
                "{} of category {c}: {r:?} leaves its band {left}..{}",
                k.key.series.0,
                left + band
            );
            assert!(r.size.width > 0.0);
        }
    });
}

#[test]
fn a_bubble_size_is_not_read_as_a_share() {
    super::common::on_main(|| {
        type Bubble = (f64, f64, f64);
        let rig = mount(
            || {
                scatter_chart(vec![(1.0, 0.25, 40.0), (2.0, 0.5, 90.0)])
                    .x(|r: &Bubble| r.0)
                    .y(|r: &Bubble| r.1)
                    .size(|r: &Bubble| r.2)
                    .y_format(AxisFormat::Percent(NumberOptions::defaults()))
                    .locale(en())
            },
            false,
            false,
        );
        assert_eq!(
            table(&rig)[0],
            ["1", "25%", "40"],
            "the size is a number of its own, not a share"
        );
        assert!(!names(&rig)[0].contains("4,000"), "{:?}", names(&rig)[0]);
    });
}

/// Every painted text box of `chart`, in the chart's own frame.
fn painted_text(chart: impl FnOnce() -> Chart + 'static, w: f32, h: f32) -> Vec<(f32, f32)> {
    let size = openapp_geo::Size {
        width: w,
        height: h,
    };
    let mut rig = mount_sized(chart, size, false, false);
    let window = rig.h.app().primary_window();
    let rt = rig.h.app_mut().runtime_mut(window).expect("runtime");
    rt.layout(size);
    assert!(rt.mark_root_paint_dirty_window_scoped());
    let mut painter = super::native_paint_recorder::NativePaintRecorder::new();
    rt.paint(&mut painter);
    painter
        .paragraph_rectangles
        .iter()
        .map(|r| (r.origin.x, r.origin.x + r.size.width))
        .collect()
}

#[test]
fn long_names_are_cut_inside_the_chart() {
    super::common::on_main(|| {
        const LONG: &str = "The regional distribution centre for replacement parts, north-east";
        let check = |what: &str, boxes: Vec<(f32, f32)>| {
            assert!(!boxes.is_empty(), "{what} paints its text");
            for (l, r) in boxes {
                assert!(
                    l >= -0.5 && r <= 320.5,
                    "{what}: text spans {l}..{r} in a chart 320 wide"
                );
            }
        };
        check(
            "a horizontal bar's category",
            painted_text(
                || {
                    Chart::from(
                        bar_chart(vec![(LONG, 3.0), ("short", 5.0)])
                            .horizontal()
                            .locale(en()),
                    )
                },
                320.0,
                200.0,
            ),
        );
        for side in [
            openapp_widgets::LegendPlacement::Top,
            openapp_widgets::LegendPlacement::Trailing,
        ] {
            check(
                "a legend entry",
                painted_text(
                    move || {
                        Chart::from(
                            by_category(line_chart(vec![(LONG, "a", 1.0), ("b", "a", 2.0)]))
                                .legend(side),
                        )
                    },
                    320.0,
                    200.0,
                ),
            );
        }
        check(
            "the title",
            painted_text(
                || {
                    Chart::from(
                        line_chart(vec![1.0, 2.0])
                            .title(format!("{LONG}, {LONG}"))
                            .locale(en()),
                    )
                },
                320.0,
                200.0,
            ),
        );
    });
}

#[test]
fn an_axis_title_keeps_clear_of_a_legend_beside_the_chart() {
    super::common::on_main(|| {
        let rows: Vec<Row> = vec![("north", "a", 1.0), ("south", "a", 2.0)];
        let mut rig = mount(
            move || {
                by_category(line_chart(rows))
                    .legend(openapp_widgets::LegendPlacement::Leading)
                    .y_label("Visitors a day")
            },
            false,
            false,
        );
        let m = rig.model();
        let legend = rig.with_chart(|c| c.legend_entries_for_test());
        let column = legend[0].2;
        let ground = rig.ground();
        // The title is centred on the plot's height, below the two entries.
        let from = column.origin.y + 3.0 * column.size.height;
        let mut under = false;
        let mut beside = false;
        for y in from as usize..(m.plot.origin.y + m.plot.size.height) as usize {
            for x in 0..m.plot.origin.x as usize {
                let inked = differs(rig.px(x as f32, y as f32), ground, 40);
                if (x as f32) < column.origin.x + column.size.width {
                    under |= inked;
                } else {
                    beside |= inked;
                }
            }
        }
        assert!(beside, "the title is drawn beside the plot");
        assert!(!under, "and none of it in the legend's column");
    });
}

/// Every painted text box of a chart that `mount_it` shows with `text_scale`.
fn text_boxes(
    chart: impl FnOnce() -> Chart + 'static,
    text_scale: f32,
) -> Vec<openapp_geo::space::Rect<openapp_geo::space::Window>> {
    let size = openapp_geo::Size {
        width: 420.0,
        height: 260.0,
    };
    let mut rig = mount_sized(chart, size, false, false);
    let mut prefs = openapp_style::AccessibilityPreferences::default();
    prefs.text_scale = text_scale;
    rig.h.env().set_accessibility_prefs(prefs);
    rig.tick(4);
    let window = rig.h.app().primary_window();
    let rt = rig.h.app_mut().runtime_mut(window).expect("runtime");
    rt.layout(size);
    assert!(rt.mark_root_paint_dirty_window_scoped());
    let mut painter = super::native_paint_recorder::NativePaintRecorder::new();
    rt.paint(&mut painter);
    painter.paragraph_rectangles
}

/// No two of `boxes` are on each other, and none is past the sides of the chart.
#[track_caller]
fn apart(what: &str, boxes: &[openapp_geo::space::Rect<openapp_geo::space::Window>]) {
    assert!(!boxes.is_empty(), "{what}: the chart paints its text");
    for (i, a) in boxes.iter().enumerate() {
        let right = a.origin.x + a.size.width;
        assert!(a.origin.x >= -1.0 && right <= 421.0, "{what}: {a:?} is cut");
        for b in &boxes[i + 1..] {
            let across = right.min(b.origin.x + b.size.width) - a.origin.x.max(b.origin.x);
            let down = (a.origin.y + a.size.height).min(b.origin.y + b.size.height)
                - a.origin.y.max(b.origin.y);
            // The space above and below the letters is in the box too.
            assert!(across < 1.0 || down < 4.0, "{what}: {a:?} is on {b:?}");
        }
    }
}

const LONG_WORD: &str = "Donaudampfschifffahrtsgesellschaftskapitänsmütze";

#[test]
fn a_value_axis_holds_large_values_that_are_close_together() {
    super::common::on_main(|| {
        for lowest in [1e9, 12_345_678_901_234.0, 1_790_000_000_000.0] {
            let values = vec![lowest, lowest + 65.0, lowest + 30.0];
            let rig = mount(move || line_chart(values).locale(en()), false, false);
            let Scale::Linear { min, max } = rig.model().y else {
                panic!("a linear axis")
            };
            assert!(
                min <= lowest && max >= lowest + 65.0,
                "the axis {min}..{max} leaves out a part of {lowest}..+65"
            );
        }
    });
}

#[test]
fn long_category_names_do_not_lie_on_each_other() {
    super::common::on_main(|| {
        let rows = || (0..6).map(|i| (format!("{LONG_WORD} {i}"), f64::from(i) + 1.0));
        let bars = move || Chart::from(bar_chart(rows().collect::<Vec<_>>()).locale(en()));
        apart("bars", &text_boxes(bars, 1.0));
    });
}

#[test]
fn long_slice_names_do_not_lie_on_each_other_and_are_cut_inside_the_chart() {
    super::common::on_main(|| {
        let pie = || {
            let rows = (0..6).map(|i| (format!("{LONG_WORD} {i}"), f64::from(i) + 1.0));
            let pie = openapp_widgets::pie_chart(rows.collect::<Vec<_>>()).locale(en());
            Chart::from(pie.legend(openapp_widgets::LegendPlacement::Hidden))
        };
        let boxes = text_boxes(pie, 1.0);
        apart("pie", &boxes);
        assert!(boxes.len() >= 2, "the larger slices keep their names");
    });
}

#[test]
fn the_names_of_slices_and_the_centre_of_a_donut_follow_the_text_size() {
    super::common::on_main(|| {
        let donut = || {
            let pie = openapp_widgets::pie_chart(vec![("a", 1.0), ("b", 1.0)]).locale(en());
            let pie = pie.donut(0.6).center("62");
            Chart::from(pie.legend(openapp_widgets::LegendPlacement::Hidden))
        };
        let heights = |scale| -> Vec<f32> {
            let boxes = text_boxes(donut, scale);
            boxes.iter().map(|r| r.size.height).collect()
        };
        let (usual, large) = (heights(1.0), heights(2.0));
        assert_eq!(usual.len(), 3, "two names and the centre");
        for (usual, large) in usual.iter().zip(&large) {
            assert!(large > &(usual * 1.7), "{usual} px, and {large} px at 2x");
        }
    });
}
