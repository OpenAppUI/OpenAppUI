//! Pie and donut options, as a spreadsheet's pie options set them:
//!
//! - `.rotation(degrees)`: the first slice starts that far clockwise from
//!   12 o'clock (normalised to one turn);
//! - a negative value is drawn by its size (a spreadsheet's rule) and still
//!   reads as itself: its mark keeps the signed value, its share is of the
//!   sizes;
//! - eight slices stay the default (the ninth onward fold into "Other");
//!   `.fold_after(n)` with `n` of eight or more lifts it: a slice past the
//!   eighth repeats the palette's hue in its next round, textured, so no two
//!   slices look alike;
//! - several series make several rings (the first series innermost), each
//!   ring a whole of its own, a category the same colour in every ring, and
//!   a ring slice's accessible name says its series.

use std::f32::consts::{FRAC_PI_2, TAU};

use openapp_widget::Widget as _;
use openapp_widgets::chart_model::{ChartModel, MarkShape};
use openapp_widgets::{pie_chart, XValue};

use super::chart_a_common::{differs, mount, Rig};

fn wedge(model: &ChartModel, i: usize) -> (f32, f32, f32, f32) {
    let MarkShape::Wedge {
        inner,
        outer,
        start,
        sweep,
        ..
    } = model.marks.marks[i].shape
    else {
        panic!("mark {i} is a wedge")
    };
    (inner, outer, start, sweep)
}

/// The pixel at a wedge's middle (mid-angle, mid-ring).
fn middle(model: &ChartModel, i: usize) -> (f32, f32) {
    let MarkShape::Wedge {
        center,
        inner,
        outer,
        start,
        sweep,
    } = model.marks.marks[i].shape
    else {
        panic!("a wedge")
    };
    let (a, r) = (start + sweep / 2.0, (inner + outer) / 2.0);
    (center.x + r * a.sin(), center.y - r * a.cos())
}

/// The distinct colours (24 apart) of a 13 × 13 px patch around `at`, most
/// common first.
fn patch(rig: &mut Rig, at: (f32, f32)) -> Vec<([u8; 4], usize)> {
    let mut seen: Vec<([u8; 4], usize)> = Vec::new();
    for dy in -6..=6 {
        for dx in -6..=6 {
            let px = rig.px(at.0 + dx as f32, at.1 + dy as f32);
            match seen.iter_mut().find(|(c, _)| !differs(*c, px, 24)) {
                Some((_, n)) => *n += 1,
                None => seen.push((px, 1)),
            }
        }
    }
    seen.sort_by_key(|c| std::cmp::Reverse(c.1));
    seen
}

#[test]
fn rotation_turns_the_first_slice() {
    super::common::on_main(|| {
        let start = |degrees: f32| {
            let model = mount(
                move || pie_chart(vec![("a", 1.0), ("b", 1.0)]).rotation(degrees),
                false,
                false,
            )
            .model();
            (
                wedge(&model, 0).2.rem_euclid(TAU),
                wedge(&model, 1).2.rem_euclid(TAU),
            )
        };
        let (a, b) = start(90.0);
        assert!(
            (a - FRAC_PI_2).abs() < 1e-4 && (b - 3.0 * FRAC_PI_2).abs() < 1e-4,
            "a quarter turn: {a}, {b}"
        );
        let (a, _) = start(450.0);
        assert!(
            (a - FRAC_PI_2).abs() < 1e-4,
            "a turn and a quarter is a quarter: {a}"
        );
        let (a, _) = start(-90.0);
        assert!((a - 3.0 * FRAC_PI_2).abs() < 1e-4, "minus a quarter: {a}");
        let (a, _) = start(0.0);
        assert!(a.abs() < 1e-4, "no rotation starts at 12 o'clock: {a}");
    });
}

#[test]
fn a_negative_value_is_drawn_by_its_size() {
    super::common::on_main(|| {
        let model = mount(|| pie_chart(vec![("a", 3.0), ("b", -1.0)]), false, false).model();
        assert_eq!(model.marks.marks.len(), 2, "the negative slice is drawn");
        let b = &model.marks.marks[1];
        assert_eq!(b.value, -1.0, "it reads as itself");
        assert!(
            (b.share.unwrap_or(0.0) - 0.25).abs() < 1e-9,
            "its share is of the sizes: {:?}",
            b.share
        );
        assert!(
            (wedge(&model, 1).3 - TAU / 4.0).abs() < 1e-4,
            "a quarter of the disc"
        );
    });
}

#[test]
fn fold_after_past_eight_keeps_every_slice_and_no_two_look_alike() {
    super::common::on_main(|| {
        let rows: Vec<(String, f64)> = (0..10).map(|i| (format!("s{i}"), 1.0)).collect();
        let default = rows.clone();
        let model = mount(move || pie_chart(default), false, false).model();
        assert_eq!(
            model.marks.marks.len(),
            8,
            "eight stays the default: seven and Other"
        );
        assert_eq!(model.marks.marks[7].key.x, XValue::Other);

        let mut rig = mount(move || pie_chart(rows).fold_after(10), false, false);
        rig.dump("chart/pie/ten_slices");
        let model = rig.model();
        assert_eq!(model.marks.marks.len(), 10, "every slice, no Other");
        assert!(model.marks.marks.iter().all(|m| m.key.x != XValue::Other));
        let first = patch(&mut rig, middle(&model, 0));
        let ninth = patch(&mut rig, middle(&model, 8));
        assert_eq!(first.len(), 1, "the first slice is flat: {first:?}");
        assert!(
            !differs(ninth[0].0, first[0].0, 24),
            "the ninth repeats the first's hue: {ninth:?} vs {first:?}"
        );
        assert!(
            ninth.len() >= 2,
            "the ninth is textured, so it never looks like the first: {ninth:?}"
        );
    });
}

#[test]
fn several_series_make_rings() {
    super::common::on_main(|| {
        let rows = vec![
            ("in", "a", 1.0),
            ("in", "b", 3.0),
            ("out", "a", 2.0),
            ("out", "b", 2.0),
        ];
        let mut rig = mount(
            move || {
                pie_chart(rows)
                    .x(|r: &(&str, &str, f64)| XValue::Category(r.1.into()))
                    .y(|r: &(&str, &str, f64)| r.2)
                    .series(|r: &(&str, &str, f64)| r.0)
                    .donut(0.4)
            },
            false,
            false,
        );
        rig.dump("chart/pie/rings");
        let model = rig.model();
        assert_eq!(model.marks.marks.len(), 4, "a slice per category per ring");
        let ring = |series: &str| -> Vec<usize> {
            (0..4)
                .filter(|i| model.marks.marks[*i].key.series.0.as_ref() == series)
                .collect()
        };
        let (inner, outer) = (ring("in"), ring("out"));
        let (i_in, i_out) = (wedge(&model, inner[0]), wedge(&model, outer[0]));
        assert!(i_in.0 > 0.0, "the donut's hole stays");
        assert!(
            i_in.1 <= i_out.0,
            "the first series is the inner ring: {i_in:?} / {i_out:?}"
        );
        for r in [&inner, &outer] {
            let total: f64 = r
                .iter()
                .map(|i| model.marks.marks[*i].share.unwrap_or(0.0))
                .sum();
            assert!((total - 1.0).abs() < 1e-9, "each ring is a whole");
        }
        let share = |i: usize| model.marks.marks[i].share.unwrap_or(0.0);
        assert!(
            (share(inner[1]) - 0.75).abs() < 1e-9,
            "b is three quarters of the inner ring"
        );
        for (a, b) in inner.iter().zip(&outer) {
            assert_eq!(model.marks.marks[*a].key.x, model.marks.marks[*b].key.x);
            assert_eq!(
                model.marks.marks[*a].slot, model.marks.marks[*b].slot,
                "a category keeps its slot in every ring"
            );
            let (pa, pb) = (
                patch(&mut rig, middle(&model, *a)),
                patch(&mut rig, middle(&model, *b)),
            );
            assert!(
                !differs(pa[0].0, pb[0].0, 8),
                "a category is one colour in every ring: {pa:?} / {pb:?}"
            );
        }
        let names: Vec<String> = rig
            .with_chart(|c| c.accessibility_items())
            .map(|items| {
                items
                    .items
                    .iter()
                    .map(|i| i.node.name.clone().unwrap_or_default())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(names.len(), 4);
        assert!(
            names.iter().all(|n| n.contains("in") || n.contains("out")),
            "a ring slice names its series: {names:?}"
        );
        assert!(
            names.iter().filter(|n| n.contains("out")).count() == 2,
            "{names:?}"
        );
    });
}

#[test]
fn slice_keys_keep_equal_captions_separate_and_colors_follow_sort_order() {
    use openapp_paint::Color;
    use openapp_platform::query::Query;
    use openapp_widget::{AxRole, FillStyle};
    use openapp_widgets::PointKey;

    super::common::on_main(|| {
        let mut rig = mount(
            || {
                pie_chart([("store-1", 1), ("store-2", 3)])
                    .slice_label(|_| Some("Downtown".into()))
                    .slice_style(|key| match key {
                        XValue::Category(id) if id.as_ref() == "store-1" => {
                            Some(FillStyle::new().background(Color::rgb(210, 43, 51)))
                        }
                        _ => Some(FillStyle::new().background(Color::rgb(26, 130, 87))),
                    })
                    .sorted()
            },
            false,
            false,
        );
        let model = rig.model();
        let marks = &model.marks.marks;
        assert_eq!(marks.len(), 2);
        assert_eq!(
            marks[0].key,
            PointKey::new(marks[0].key.series.clone(), "store-2")
        );
        assert_eq!(
            marks[1].key,
            PointKey::new(marks[1].key.series.clone(), "store-1")
        );
        assert_eq!(patch(&mut rig, middle(&model, 0))[0].0, [26, 130, 87, 255]);
        assert_eq!(patch(&mut rig, middle(&model, 1))[0].0, [210, 43, 51, 255]);
        let items = rig.h.find(Query::role(AxRole::ListItem, None)).into_ax();
        assert_eq!(items.len(), 2);
        assert_ne!(items[0].target, items[1].target);
        assert!(items.iter().all(|item| item
            .node
            .name
            .as_deref()
            .is_some_and(|name| name.contains("Downtown") && !name.contains("store-"))));
    });
}
