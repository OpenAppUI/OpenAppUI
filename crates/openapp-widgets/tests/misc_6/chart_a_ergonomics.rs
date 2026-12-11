//! Chart heat, lane A — the "one constructor per shape" ergonomics arm: every
//! data shape an app already holds is ONE constructor call away from a chart
//! (no builder), static or as a signal, and the chart reads it as the shape
//! says: `Vec<f64>` is x = index, `(x, y)` pairs keep their x kind (number,
//! date, category), `(label, value)` is a category axis, app rows read through
//! their accessors, a `series` accessor splits the series in key insertion
//! order. A signal source rebuilds the chart on a write.

use openapp_civil::CalendarDate;
use openapp_signals::{MaybeSignal, Signal};
use openapp_widgets::chart_model::{ChartKind, ChartModel, Scale};
use openapp_widgets::{bar_chart, line_chart, sparkline};
use openapp_widgets::{SeriesKey, XValue};

use super::chart_a_common::{mount, Rig};

fn model_of(rig: &Rig) -> std::rc::Rc<ChartModel> {
    rig.model()
}

/// The x values of the marks, in mark order.
fn xs(model: &ChartModel) -> Vec<XValue> {
    model.marks.marks.iter().map(|m| m.key.x.clone()).collect()
}

fn values(model: &ChartModel) -> Vec<f64> {
    model.marks.marks.iter().map(|m| m.value).collect()
}

#[test]
fn chart_a_a_vec_of_values_is_a_sparkline_and_a_line_with_x_the_index() {
    super::common::on_main(|| {
        for rig in [
            mount(|| sparkline(vec![3.0, 1.0, 4.0]), false, false),
            mount(|| line_chart(vec![3.0, 1.0, 4.0]), false, false),
        ] {
            let model = model_of(&rig);
            assert_eq!(
                values(&model),
                vec![3.0, 1.0, 4.0],
                "every value is a mark, in data order"
            );
            assert_eq!(
                xs(&model),
                vec![
                    XValue::Number(0.0),
                    XValue::Number(1.0),
                    XValue::Number(2.0)
                ],
                "a bare value's x is its index"
            );
            assert_eq!(model.series.len(), 1, "a Vec<f64> is one series");
            assert!(
                matches!(model.x, Scale::Linear { .. }),
                "an index axis is linear: {:?}",
                model.x
            );
        }
        let model = mount(|| sparkline([2.0, 5.0]), false, false).model();
        assert!(
            matches!(model.kind, ChartKind::Sparkline { bars: false }),
            "sparkline(..) is a sparkline: {:?}",
            model.kind
        );
        assert_eq!(
            values(&model),
            vec![2.0, 5.0],
            "an array is the same shape as a Vec"
        );
    });
}

#[test]
fn chart_a_pairs_keep_their_x_kind() {
    super::common::on_main(|| {
        let numbers = mount(|| line_chart(vec![(1.5, 2.0), (3.0, 4.0)]), false, false).model();
        assert_eq!(xs(&numbers), vec![XValue::Number(1.5), XValue::Number(3.0)]);
        assert!(
            matches!(numbers.x, Scale::Linear { .. }),
            "a numeric x is a linear axis: {:?}",
            numbers.x
        );

        let ints = mount(|| line_chart(vec![(1, 2), (2, 3)]), false, false).model();
        assert_eq!(
            values(&ints),
            vec![2.0, 3.0],
            "integer pairs need no conversion by the app"
        );

        let d1 = CalendarDate::from_ymd(2026, 3, 1);
        let d2 = CalendarDate::from_ymd(2026, 6, 1);
        let dates = mount(move || line_chart(vec![(d1, 3.2), (d2, 4.1)]), false, false).model();
        assert_eq!(xs(&dates), vec![XValue::Date(d1), XValue::Date(d2)]);
        assert!(
            matches!(dates.x, Scale::Time { .. }),
            "a date x is a time axis: {:?}",
            dates.x
        );

        let labels = mount(|| bar_chart([("Mon", 3.0), ("Tue", 5.0)]), false, false).model();
        assert_eq!(
            xs(&labels),
            vec![
                XValue::Category("Mon".into()),
                XValue::Category("Tue".into())
            ]
        );
        match &labels.x {
            Scale::Category { labels, .. } => assert_eq!(
                labels.iter().map(|l| l.as_ref()).collect::<Vec<_>>(),
                vec!["Mon", "Tue"],
                "categories in data order"
            ),
            other => panic!("(label, value) is a category axis, got {other:?}"),
        }

        let owned = mount(|| bar_chart(vec![("Mon".to_string(), 3.0)]), false, false).model();
        assert_eq!(
            xs(&owned),
            vec![XValue::Category("Mon".into())],
            "owned labels are the same shape"
        );
    });
}

#[derive(Clone, Debug)]
struct Reading {
    day: u32,
    temp: f64,
    city: String,
}

fn readings() -> Vec<Reading> {
    vec![
        Reading {
            day: 1,
            temp: 21.4,
            city: "Berlin".into(),
        },
        Reading {
            day: 1,
            temp: 25.0,
            city: "Rome".into(),
        },
        Reading {
            day: 2,
            temp: 22.0,
            city: "Berlin".into(),
        },
        Reading {
            day: 2,
            temp: 26.5,
            city: "Rome".into(),
        },
    ]
}

#[test]
fn chart_a_app_rows_read_through_their_accessors() {
    super::common::on_main(|| {
        let model = mount(
            || {
                line_chart(readings())
                    .x(|r| r.day)
                    .y(|r| r.temp)
                    .series(|r| r.city.clone())
            },
            false,
            false,
        )
        .model();
        let keys: Vec<&str> = model.series.iter().map(|s| s.key.0.as_ref()).collect();
        assert_eq!(
            keys,
            vec!["Berlin", "Rome"],
            "series in key insertion order"
        );
        assert_eq!(
            model.series.iter().map(|s| s.slot).collect::<Vec<_>>(),
            vec![0, 1],
            "palette slot = insertion order"
        );
        let berlin: Vec<f64> = model
            .marks
            .marks
            .iter()
            .filter(|m| m.key.series == SeriesKey::from("Berlin"))
            .map(|m| m.value)
            .collect();
        assert_eq!(berlin, vec![21.4, 22.0], "a series' marks in x order");

        let no_x = mount(|| bar_chart(readings()).y(|r| r.temp), false, false).model();
        assert_eq!(
            values(&no_x),
            vec![21.4, 25.0, 22.0, 26.5],
            "rows without an x accessor are indexed"
        );
    });
}

#[test]
fn chart_a_every_signal_flavour_is_a_source_and_a_write_rebuilds() {
    super::common::on_main(|| {
        let history = Signal::new(vec![1.0, 2.0]);
        let h2 = history.clone();
        let mut rig = mount(move || sparkline(h2), false, false);
        assert_eq!(values(&rig.model()), vec![1.0, 2.0]);
        history.set(vec![1.0, 2.0, 7.0]);
        rig.tick(2);
        assert_eq!(
            values(&rig.model()),
            vec![1.0, 2.0, 7.0],
            "a write to the source signal rebuilds the chart"
        );

        let read = Signal::new(vec![4.0]).read_only();
        assert_eq!(
            values(&mount(move || line_chart(read), false, false).model()),
            vec![4.0],
            "a ReadSignal source"
        );
        let maybe: MaybeSignal<Vec<f64>> = MaybeSignal::value(vec![5.0]);
        assert_eq!(
            values(&mount(move || line_chart(maybe), false, false).model()),
            vec![5.0],
            "a MaybeSignal source"
        );

        let shares = Signal::new(vec![("A", 1.0), ("B", 2.0)]);
        let s2 = shares.clone();
        let mut rig = mount(move || bar_chart(s2), false, false);
        shares.set(vec![("A", 1.0), ("B", 2.0), ("C", 3.0)]);
        rig.tick(2);
        assert_eq!(
            values(&rig.model()),
            vec![1.0, 2.0, 3.0],
            "a signal of pairs rebuilds"
        );

        let table = Signal::new(readings());
        let t2 = table.clone();
        let mut rig = mount(
            move || {
                line_chart(t2)
                    .x(|r| r.day)
                    .y(|r| r.temp)
                    .series(|r| r.city.clone())
            },
            false,
            false,
        );
        table.update(|t| {
            t.push(Reading {
                day: 3,
                temp: 23.0,
                city: "Berlin".into(),
            })
        });
        rig.tick(2);
        assert_eq!(
            rig.model().marks.marks.len(),
            5,
            "a signal of rows rebuilds"
        );
    });
}
