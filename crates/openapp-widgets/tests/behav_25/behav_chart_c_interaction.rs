//! **Chart heat, lane C — interaction through the one mark index.**
//!
//! Until lanes A and B land there are no real charts, so every arm runs over a
//! hand-built [`ChartModel`] (`Chart::from_model_for_test`); at consolidation
//! the same arms move onto real charts.
//!
//! * hit targets are larger than the marks, for all four mark shapes, and an
//!   overlap goes to the closest mark; `nearest` snaps to the crosshair column;
//! * the keyboard walks points (←/→) and series (↑/↓), stops at the ends, and
//!   the left / right arrows swap in a right-to-left chart;
//! * `.selection(..)` is two-way: Enter and a click write it, an app write
//!   moves the keyboard cursor;
//! * the legend reserves its side per placement (none for one series under
//!   `Auto`), a click toggles the series in `.hidden(..)` (or the chart's own
//!   set), and every entry keeps its series' palette slot;
//! * the tooltip speaks for the hovered (line: snapped) mark;
//! * a data change tweens from the old geometry, and reduce motion snaps.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::collections::HashSet;
use std::f32::consts::PI;
use std::rc::Rc;

use openapp_geo::space::{Committed, Local, Point, Rect};
use openapp_platform::{input_recipe, Key, Modifiers};
use openapp_signals::Signal;
use openapp_style::{ComputedStyle, Theme};
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::{EventResult, InkSurfaceStyle};
use openapp_widgets::chart_model::{
    ChartKind, ChartModel, Mark, MarkIndex, MarkShape, Scale, SeriesInfo, StepDir,
};
use openapp_widgets::Chart;
use openapp_widgets::{ChartState, LegendPlacement, PointKey, SeriesKey, XValue};

use crate::common::on_main;

/// The chart's committed origin: event positions are widget-local + this.
const OX: f32 = 10.0;
const OY: f32 = 20.0;
const W: f32 = 400.0;
const H: f32 = 300.0;

fn bounds() -> Rect<Committed> {
    Rect::new(OX, OY, W, H)
}

/// A widget-local point as the committed position an event carries.
fn at(p: Point<Local>) -> Point<Committed> {
    Point::new(p.x + OX, p.y + OY)
}

fn key(series: &str, x: f64) -> PointKey {
    PointKey::new(series, XValue::Number(x))
}

fn slice_key(label: &str) -> PointKey {
    PointKey::new(SeriesKey::single(), XValue::Category(label.into()))
}

fn series(names: &[&str]) -> Vec<SeriesInfo> {
    names
        .iter()
        .enumerate()
        .map(|(slot, n)| SeriesInfo {
            key: SeriesKey::from(*n),
            label: Rc::from(*n),
            slot,
            hidden: false,
        })
        .collect()
}

fn mark(key: PointKey, shape: MarkShape, slot: usize) -> Mark {
    Mark {
        key,
        value: 1.0,
        share: None,
        size: None,
        shape,
        slot,
        after_gap: false,
    }
}

fn model(kind: ChartKind, series: Vec<SeriesInfo>, marks: Vec<Mark>, rtl: bool) -> ChartModel {
    ChartModel {
        kind,
        state: ChartState::Ready,
        series,
        x: Scale::Linear { min: 0.0, max: 4.0 },
        y: Scale::Linear {
            min: 0.0,
            max: 10.0,
        },
        x_ticks: Vec::new(),
        y_ticks: Vec::new(),
        plot: Rect::new(30.0, 10.0, 340.0, 260.0),
        marks: MarkIndex { marks },
        rtl,
        total: None,
        trends: Vec::new(),
        y2: Scale::None,
        y2_ticks: Vec::new(),
    }
}

/// The x of column `i` (0..5); in RTL the columns run right to left.
fn column_x(i: usize, rtl: bool) -> f32 {
    let x = 50.0 + 75.0 * i as f32;
    if rtl {
        400.0 - x
    } else {
        x
    }
}

/// Two line series `a` (y 100) and `b` (y 200), five points each.
fn line_model(rtl: bool) -> ChartModel {
    let mut marks = Vec::new();
    for (slot, (name, y)) in [("a", 100.0), ("b", 200.0)].into_iter().enumerate() {
        for i in 0..5 {
            marks.push(mark(
                key(name, i as f64),
                MarkShape::Vertex(Point::new(column_x(i, rtl), y)),
                slot,
            ));
        }
    }
    model(
        ChartKind::Line {
            area: false,
            stacked: false,
        },
        series(&["a", "b"]),
        marks,
        rtl,
    )
}

/// One series of four bars, 40 px wide, from y 100 down to the baseline 270.
fn bar_model() -> ChartModel {
    let marks = (0..4)
        .map(|i| {
            mark(
                key("a", i as f64),
                MarkShape::Rect(Rect::new(50.0 + 80.0 * i as f32, 100.0, 40.0, 170.0)),
                0,
            )
        })
        .collect();
    model(
        ChartKind::Bar {
            horizontal: false,
            stacked: false,
        },
        series(&["a"]),
        marks,
        false,
    )
}

/// A three-slice pie at (200, 150), radius 100 (`hole` the inner radius):
/// `p` 12→3 o'clock, `q` 3→6, `r` 6→12.
fn pie_model(hole: f32) -> ChartModel {
    let wedge = |start: f32, sweep: f32| MarkShape::Wedge {
        center: Point::new(200.0, 150.0),
        inner: hole,
        outer: 100.0,
        start,
        sweep,
    };
    let marks = vec![
        mark(slice_key("p"), wedge(0.0, PI / 2.0), 0),
        mark(slice_key("q"), wedge(PI / 2.0, PI / 2.0), 1),
        mark(slice_key("r"), wedge(PI, PI), 2),
    ];
    let mut m = model(
        ChartKind::Pie {
            donut: (hole > 0.0).then_some(hole / 100.0),
        },
        series(&[""]),
        marks,
        false,
    );
    m.x = Scale::None;
    m.y = Scale::None;
    m
}

/// The point at `angle` (radians clockwise from 12 o'clock) and `radius` from (200, 150).
fn polar(angle: f32, radius: f32) -> Point<Local> {
    Point::new(200.0 + radius * angle.sin(), 150.0 - radius * angle.cos())
}

fn hit_key(index: &MarkIndex, p: Point<Local>) -> Option<PointKey> {
    index.hit(p).map(|m| m.key.clone())
}

// ── MarkIndex: hit, nearest, step ──────────────────────────────────────────

#[test]
fn hit_targets_are_larger_than_the_marks_for_every_shape() {
    let index = MarkIndex {
        marks: vec![
            mark(
                key("bar", 0.0),
                MarkShape::Rect(Rect::new(20.0, 100.0, 20.0, 100.0)),
                0,
            ),
            mark(
                key("bar", 1.0),
                MarkShape::Rect(Rect::new(100.0, 100.0, 2.0, 100.0)),
                0,
            ),
            mark(
                key("dot", 0.0),
                MarkShape::Circle {
                    center: Point::new(200.0, 60.0),
                    radius: 2.0,
                },
                1,
            ),
            mark(
                key("dot", 1.0),
                MarkShape::Circle {
                    center: Point::new(200.0, 200.0),
                    radius: 12.0,
                },
                1,
            ),
            mark(
                key("line", 0.0),
                MarkShape::Vertex(Point::new(300.0, 120.0)),
                2,
            ),
        ],
    };
    let cases: [(&str, Point<Local>, Option<PointKey>); 12] = [
        (
            "inside a bar",
            Point::new(30.0, 150.0),
            Some(key("bar", 0.0)),
        ),
        (
            "3 px right of a bar's edge",
            Point::new(43.0, 150.0),
            Some(key("bar", 0.0)),
        ),
        (
            "3 px above a bar's top",
            Point::new(30.0, 97.0),
            Some(key("bar", 0.0)),
        ),
        ("30 px right of a bar", Point::new(70.0, 150.0), None),
        (
            "6 px beside a 2 px bar",
            Point::new(107.0, 150.0),
            Some(key("bar", 1.0)),
        ),
        (
            "6 px beside a radius-2 dot",
            Point::new(206.0, 60.0),
            Some(key("dot", 0.0)),
        ),
        ("30 px from a radius-2 dot", Point::new(230.0, 60.0), None),
        (
            "inside a radius-12 bubble",
            Point::new(208.0, 200.0),
            Some(key("dot", 1.0)),
        ),
        (
            "3 px outside a radius-12 bubble",
            Point::new(215.0, 200.0),
            Some(key("dot", 1.0)),
        ),
        (
            "5 px from a line vertex",
            Point::new(304.0, 123.0),
            Some(key("line", 0.0)),
        ),
        ("30 px from a line vertex", Point::new(330.0, 120.0), None),
        ("nowhere near a mark", Point::new(380.0, 280.0), None),
    ];
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|(what, p, want)| {
            let got = hit_key(&index, *p);
            (got != *want).then(|| format!("{what} at {p:?}: hit {got:?}, want {want:?}"))
        })
        .collect();
    assert!(
        wrong.is_empty(),
        "rect / circle / vertex hit targets:\n{}",
        wrong.join("\n")
    );

    for hole in [0.0, 60.0] {
        let pie = pie_model(hole).marks;
        let cases: [(&str, Point<Local>, Option<PointKey>); 7] = [
            ("mid-slice p", polar(PI / 4.0, 80.0), Some(slice_key("p"))),
            (
                "3 px past p's rim",
                polar(PI / 4.0, 103.0),
                Some(slice_key("p")),
            ),
            ("30 px past the rim", polar(PI / 4.0, 130.0), None),
            (
                "just clockwise of 3 o'clock (q)",
                polar(PI / 2.0 + 0.05, 80.0),
                Some(slice_key("q")),
            ),
            (
                "just anticlockwise of 12 o'clock (r)",
                polar(2.0 * PI - 0.05, 80.0),
                Some(slice_key("r")),
            ),
            (
                "just clockwise of 12 o'clock (p)",
                polar(0.05, 80.0),
                Some(slice_key("p")),
            ),
            ("9 o'clock (r)", polar(1.5 * PI, 80.0), Some(slice_key("r"))),
        ];
        let wrong: Vec<String> = cases
            .iter()
            .filter_map(|(what, p, want)| {
                let got = hit_key(&pie, *p);
                (got != *want).then(|| format!("{what}: hit {got:?}, want {want:?}"))
            })
            .collect();
        assert!(
            wrong.is_empty(),
            "wedge hit targets (hole {hole}):\n{}",
            wrong.join("\n")
        );
    }
    let donut = pie_model(60.0).marks;
    assert_eq!(
        hit_key(&donut, polar(PI / 4.0, 30.0)),
        None,
        "a donut's hole is no slice"
    );
    assert_eq!(
        hit_key(&donut, polar(PI / 4.0, 57.0)),
        Some(slice_key("p")),
        "3 px inside the hole's rim still hits the ring"
    );
}

#[test]
fn overlapping_hit_targets_go_to_the_closest_mark() {
    let index = MarkIndex {
        marks: vec![
            mark(
                key("a", 0.0),
                MarkShape::Vertex(Point::new(100.0, 100.0)),
                0,
            ),
            mark(
                key("a", 1.0),
                MarkShape::Vertex(Point::new(110.0, 100.0)),
                0,
            ),
        ],
    };
    assert_eq!(
        hit_key(&index, Point::new(108.0, 100.0)),
        Some(key("a", 1.0))
    );
    assert_eq!(
        hit_key(&index, Point::new(103.0, 100.0)),
        Some(key("a", 0.0))
    );
}

#[test]
fn nearest_snaps_to_the_crosshair_column_then_the_closest_series() {
    let index = line_model(false).marks;
    let near = |p: Point<Local>| index.nearest(p).map(|m| m.key.clone());
    // Between columns 1 (x 125) and 2 (x 200), closer to 2; nearer series b.
    assert_eq!(near(Point::new(180.0, 190.0)), Some(key("b", 2.0)));
    // Far above the plot: still column 2, series a is the closer one.
    assert_eq!(near(Point::new(190.0, -500.0)), Some(key("a", 2.0)));
    // Left of everything: column 0.
    assert_eq!(near(Point::new(-50.0, 120.0)), Some(key("a", 0.0)));
    assert_eq!(
        MarkIndex::default().nearest(Point::new(0.0, 0.0)),
        None,
        "no marks, no snap"
    );
}

#[test]
fn step_walks_points_then_series_and_stops_at_the_ends() {
    let index = line_model(false).marks;
    let step = |from: PointKey, dir| index.step(&from, dir).map(|m| m.key.clone());
    assert_eq!(step(key("a", 0.0), StepDir::Next), Some(key("a", 1.0)));
    assert_eq!(step(key("a", 3.0), StepDir::Prev), Some(key("a", 2.0)));
    assert_eq!(
        step(key("a", 0.0), StepDir::Prev),
        None,
        "stops at the series' first point"
    );
    assert_eq!(
        step(key("b", 4.0), StepDir::Next),
        None,
        "stops at the series' last point, never wraps into the next series"
    );
    assert_eq!(
        step(key("a", 2.0), StepDir::NextSeries),
        Some(key("b", 2.0))
    );
    assert_eq!(
        step(key("b", 2.0), StepDir::PrevSeries),
        Some(key("a", 2.0))
    );
    assert_eq!(
        step(key("b", 2.0), StepDir::NextSeries),
        None,
        "stops at the last series"
    );
    assert_eq!(
        step(key("z", 0.0), StepDir::Next),
        None,
        "an unknown key steps nowhere"
    );

    let pie = pie_model(0.0).marks;
    assert_eq!(
        pie.step(&slice_key("p"), StepDir::Next)
            .map(|m| m.key.clone()),
        Some(slice_key("q"))
    );
    assert_eq!(
        pie.step(&slice_key("p"), StepDir::NextSeries),
        None,
        "a pie has one series"
    );
}

// ── Keyboard ───────────────────────────────────────────────────────────────

#[test]
fn arrows_walk_points_and_series_and_swap_in_rtl() {
    on_main(|| {
        for rtl in [false, true] {
            let chart = Chart::from_model_for_test(line_model(rtl), bounds());
            // (key, the cursor after it). The first arrow lands on the first mark.
            let (next, prev) = if rtl {
                (Key::ArrowLeft, Key::ArrowRight)
            } else {
                (Key::ArrowRight, Key::ArrowLeft)
            };
            let walk = [
                (next.clone(), key("a", 0.0)),
                (next.clone(), key("a", 1.0)),
                (next.clone(), key("a", 2.0)),
                (Key::ArrowDown, key("b", 2.0)),
                (prev.clone(), key("b", 1.0)),
                (Key::ArrowDown, key("b", 1.0)),
                (Key::ArrowUp, key("a", 1.0)),
                (Key::ArrowUp, key("a", 1.0)),
            ];
            for (step, (k, want)) in walk.into_iter().enumerate() {
                let result = chart.dispatch_for_test(
                    &input_recipe::KeyDown {
                        key: k.clone(),
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                assert_eq!(
                    result,
                    EventResult::Handled,
                    "rtl={rtl} step {step}: {k:?} is the chart's"
                );
                assert_eq!(
                    chart.focused_for_test(),
                    Some(want),
                    "rtl={rtl} step {step}: after {k:?}"
                );
            }
        }
    });
}

// ── Selection (two-way) ────────────────────────────────────────────────────

#[test]
fn enter_and_a_click_write_the_selection_and_an_app_write_moves_the_cursor() {
    on_main(|| {
        let selection: Signal<Option<PointKey>> = Signal::new(None);
        let chart =
            Chart::from_model_for_test(line_model(false), bounds()).selection(selection.clone());
        for k in [Key::ArrowRight, Key::ArrowRight, Key::Enter] {
            chart.dispatch_for_test(
                &input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
        }
        assert_eq!(
            selection.get(),
            Some(key("a", 1.0)),
            "Enter selects the focused mark"
        );

        let b3 = at(Point::new(column_x(3, false), 200.0));
        chart.dispatch_for_test(&input_recipe::MouseDown::new(b3).build());
        chart.dispatch_for_test(&input_recipe::MouseUp::new(b3).build());
        assert_eq!(
            selection.get(),
            Some(key("b", 3.0)),
            "a click selects the mark under it"
        );

        let empty = at(Point::new(column_x(3, false), 150.0 + 2.0));
        chart.dispatch_for_test(&input_recipe::MouseDown::new(empty).build());
        chart.dispatch_for_test(&input_recipe::MouseUp::new(empty).build());
        assert_eq!(
            selection.get(),
            Some(key("b", 3.0)),
            "a click on no mark leaves the selection"
        );

        selection.set(Some(key("a", 0.0)));
        chart.dispatch_for_test(
            &input_recipe::KeyDown {
                key: Key::ArrowRight,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        assert_eq!(
            chart.focused_for_test(),
            Some(key("a", 1.0)),
            "the app's selection moved the cursor; → steps from it"
        );
        chart.dispatch_for_test(
            &input_recipe::KeyDown {
                key: Key::Enter,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        assert_eq!(selection.get(), Some(key("a", 1.0)));
    });
}

// ── Legend ─────────────────────────────────────────────────────────────────

fn three_series_model() -> ChartModel {
    let mut marks = Vec::new();
    for (slot, name) in ["a", "b", "c"].into_iter().enumerate() {
        marks.push(mark(
            key(name, 0.0),
            MarkShape::Vertex(Point::new(100.0, 50.0 + 50.0 * slot as f32)),
            slot,
        ));
    }
    model(
        ChartKind::Line {
            area: false,
            stacked: false,
        },
        series(&["a", "b", "c"]),
        marks,
        false,
    )
}

fn edges(r: Rect<Local>) -> (f32, f32, f32, f32) {
    (
        r.origin.x,
        r.origin.y,
        r.origin.x + r.size.width,
        r.origin.y + r.size.height,
    )
}

#[test]
fn the_legend_reserves_its_side_per_placement() {
    on_main(|| {
        let cascade = ComputedStyle::from_theme(&Theme::light());
        let area: Rect<Local> = Rect::new(0.0, 0.0, W, H);
        let (l, t, r, b) = edges(area);
        let plot = |m: ChartModel, placement: LegendPlacement, rtl: bool| {
            let chart = Chart::from_model_for_test(m, bounds()).legend(placement);
            edges(chart.plot_area_for_test(area, &cascade, rtl))
        };
        assert_ne!(
            plot(line_model(false), LegendPlacement::Auto, false),
            (l, t, r, b),
            "Auto: two series get a legend"
        );
        let one = model(
            ChartKind::Line {
                area: false,
                stacked: false,
            },
            series(&["a"]),
            Vec::new(),
            false,
        );
        assert_eq!(
            plot(one, LegendPlacement::Auto, false),
            (l, t, r, b),
            "Auto: one series gets no legend"
        );
        assert_eq!(
            plot(three_series_model(), LegendPlacement::Hidden, false),
            (l, t, r, b),
            "Hidden reserves nothing"
        );

        let (pl, pt, pr, pb) = plot(three_series_model(), LegendPlacement::Top, false);
        assert!(
            pt > t && (pl, pr, pb) == (l, r, b),
            "Top takes the top edge only: {:?}",
            (pl, pt, pr, pb)
        );
        let (pl, pt, pr, pb) = plot(three_series_model(), LegendPlacement::Bottom, false);
        assert!(
            pb < b && (pl, pt, pr) == (l, t, r),
            "Bottom takes the bottom edge only: {:?}",
            (pl, pt, pr, pb)
        );
        // The legend part's size reaches the reservation: larger labels take more of the top.
        let stock = edges(
            Chart::from_model_for_test(three_series_model(), bounds())
                .legend(LegendPlacement::Top)
                .plot_area_for_test(area, &cascade, false),
        )
        .1;
        let large = edges(
            Chart::from_model_for_test(three_series_model(), bounds())
                .legend(LegendPlacement::Top)
                .legend_style(InkSurfaceStyle::new().font_size(40.0))
                .plot_area_for_test(area, &cascade, false),
        )
        .1;
        assert!(large > stock, "legend_style's font size reaches the legend's band: plot top {large} with 40 px labels, {stock} stock");
        for (placement, rtl, left_side) in [
            (LegendPlacement::Leading, false, true),
            (LegendPlacement::Leading, true, false),
            (LegendPlacement::Trailing, false, false),
            (LegendPlacement::Trailing, true, true),
        ] {
            let (pl, pt, pr, pb) = plot(three_series_model(), placement, rtl);
            let ok = if left_side {
                pl > l && (pt, pr, pb) == (t, r, b)
            } else {
                pr < r && (pl, pt, pb) == (l, t, b)
            };
            assert!(
                ok,
                "{placement:?} rtl={rtl} takes the {} edge only: {:?}",
                if left_side { "left" } else { "right" },
                (pl, pt, pr, pb)
            );
        }
    });
}

#[test]
fn a_legend_click_toggles_the_series_and_every_entry_keeps_its_slot() {
    on_main(|| {
        let cascade = ComputedStyle::from_theme(&Theme::light());
        let area: Rect<Local> = Rect::new(0.0, 0.0, W, H);
        for bound in [true, false] {
            let hidden: Signal<HashSet<SeriesKey>> = Signal::new(HashSet::new());
            let mut chart = Chart::from_model_for_test(three_series_model(), bounds())
                .legend(LegendPlacement::Top);
            if bound {
                chart = chart.hidden(hidden.clone());
            }
            chart.plot_area_for_test(area, &cascade, false);
            let entries = chart.legend_entries_for_test();
            let slots: Vec<(SeriesKey, usize, bool)> = entries
                .iter()
                .map(|(k, s, _, h)| (k.clone(), *s, *h))
                .collect();
            assert_eq!(
                slots,
                vec![
                    (SeriesKey::from("a"), 0, false),
                    (SeriesKey::from("b"), 1, false),
                    (SeriesKey::from("c"), 2, false)
                ]
            );

            let b = entries[1].2;
            let centre = at(Point::new(
                b.origin.x + b.size.width / 2.0,
                b.origin.y + b.size.height / 2.0,
            ));
            chart.dispatch_for_test(&input_recipe::MouseDown::new(centre).build());
            chart.dispatch_for_test(&input_recipe::MouseUp::new(centre).build());
            let want: HashSet<SeriesKey> = [SeriesKey::from("b")].into_iter().collect();
            assert_eq!(
                chart.hidden_for_test(),
                want,
                "bound={bound}: a click on b's entry hides b"
            );
            if bound {
                assert_eq!(
                    hidden.get(),
                    want,
                    "the app's `.hidden(..)` signal is the set the legend writes"
                );
            }

            // The rebuild after the toggle: b hidden, its slot kept.
            let mut next = three_series_model();
            next.series[1].hidden = true;
            next.marks
                .marks
                .retain(|m| m.key.series != SeriesKey::from("b"));
            chart.set_model_for_test(next);
            chart.plot_area_for_test(area, &cascade, false);
            let slots: Vec<(SeriesKey, usize, bool)> = chart
                .legend_entries_for_test()
                .iter()
                .map(|(k, s, _, h)| (k.clone(), *s, *h))
                .collect();
            assert_eq!(
                slots,
                vec![
                    (SeriesKey::from("a"), 0, false),
                    (SeriesKey::from("b"), 1, true),
                    (SeriesKey::from("c"), 2, false)
                ],
                "bound={bound}: a hidden series stays listed and c keeps slot 2"
            );

            chart.dispatch_for_test(&input_recipe::MouseDown::new(centre).build());
            chart.dispatch_for_test(&input_recipe::MouseUp::new(centre).build());
            assert!(
                chart.hidden_for_test().is_empty(),
                "bound={bound}: a second click shows b again"
            );
        }
    });
}

// ── Tooltip ────────────────────────────────────────────────────────────────

#[test]
fn the_tooltip_speaks_for_the_hovered_mark() {
    on_main(|| {
        let bars = Chart::from_model_for_test(bar_model(), bounds());
        bars.dispatch_for_test(&input_recipe::MouseMove::new(at(Point::new(150.0, 200.0))).build());
        assert_eq!(bars.hovered_for_test(), Some(key("a", 1.0)));
        assert_eq!(bars.tooltip_for_test(), Some(key("a", 1.0)), "over bar 1");
        assert_eq!(
            bars.tooltip_anchor_for_test(),
            Some(Rect::new(130.0, 100.0, 40.0, 170.0)),
            "the bubble hangs under bar 1's box"
        );
        bars.dispatch_for_test(&input_recipe::MouseMove::new(at(Point::new(150.0, 40.0))).build());
        assert_eq!(
            bars.tooltip_for_test(),
            None,
            "above the bars: no mark, no tooltip"
        );
        assert_eq!(bars.tooltip_anchor_for_test(), None, "no mark, no anchor");

        let line = Chart::from_model_for_test(line_model(false), bounds());
        line.dispatch_for_test(
            &input_recipe::MouseMove::new(at(Point::new(column_x(3, false) - 20.0, 190.0))).build(),
        );
        assert_eq!(
            line.tooltip_for_test(),
            Some(key("b", 3.0)),
            "a line snaps to the crosshair column's closest mark"
        );
        line.dispatch_for_test(&input_recipe::MouseMove::new(at(Point::new(5.0, 5.0))).build());
        assert_eq!(
            line.tooltip_for_test(),
            None,
            "outside the plot there is no crosshair"
        );

        let pie = Chart::from_model_for_test(pie_model(60.0), bounds());
        pie.dispatch_for_test(&input_recipe::MouseMove::new(at(polar(0.75 * PI, 80.0))).build());
        assert_eq!(pie.tooltip_for_test(), Some(slice_key("q")));
        pie.dispatch_for_test(&input_recipe::MouseMove::new(at(polar(0.75 * PI, 20.0))).build());
        assert_eq!(pie.tooltip_for_test(), None, "the donut's hole");
    });
}

// ── Tween ──────────────────────────────────────────────────────────────────

/// `m` with every value raised and its vertex moved: a data change.
fn shifted(m: &ChartModel, dy: f32) -> ChartModel {
    let mut next = relaid(m, dy);
    for mk in &mut next.marks.marks {
        mk.value += 1.0;
    }
    next
}

/// `m` with every vertex moved and no value changed: a re-layout (a resize).
fn relaid(m: &ChartModel, dy: f32) -> ChartModel {
    let mut next = m.clone();
    for mk in &mut next.marks.marks {
        if let MarkShape::Vertex(p) = &mut mk.shape {
            p.y += dy;
        }
    }
    next
}

#[test]
fn a_data_change_starts_from_the_old_geometry() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let before = line_model(false);
        let after = shifted(&before, 40.0);
        let chart = Chart::from_model_for_test(before.clone(), bounds());
        assert_eq!(*chart.displayed_for_test(), before, "no change, no tween");
        chart.retarget_for_test(after.clone());
        let shown = chart.displayed_for_test();
        assert_ne!(
            *shown, after,
            "the change tweens: the first frame is not the new geometry yet"
        );
        let shapes = |m: &ChartModel| m.marks.marks.iter().map(|mk| mk.shape).collect::<Vec<_>>();
        assert_eq!(
            shapes(&shown),
            shapes(&before),
            "the tween starts from the geometry that was on screen"
        );
    });
}

#[test]
fn a_relayout_without_a_data_change_does_not_tween() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let before = line_model(false);
        let after = relaid(&before, 40.0);
        let chart = Chart::from_model_for_test(before, bounds());
        chart.retarget_for_test(after.clone());
        assert_eq!(
            *chart.displayed_for_test(),
            after,
            "a resize / theme rebuild moves the marks at once; only a data change tweens"
        );
    });
}

#[test]
fn reduce_motion_snaps_a_data_change() {
    on_main(|| {
        set_reduce_motion_for_test(true);
        let before = line_model(false);
        let after = shifted(&before, 40.0);
        let chart = Chart::from_model_for_test(before, bounds());
        chart.retarget_for_test(after.clone());
        assert_eq!(
            *chart.displayed_for_test(),
            after,
            "reduce motion: the new geometry at once"
        );
        set_reduce_motion_for_test(false);
    });
}
