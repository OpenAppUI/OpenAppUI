//! Chart heat, lane A — colour follows the entity through `.hidden(..)` (lane
//! C's builder): hiding a series removes its marks, keeps it in the series
//! list marked hidden, and the survivors keep their slots and their pixels.

use std::collections::HashSet;

use openapp_signals::Signal;
use openapp_widgets::chart_model::ChartModel;
use openapp_widgets::line_chart;
use openapp_widgets::{HiddenSeries, SeriesKey};

use super::chart_a_common::{centre, mount};

#[derive(Clone, Debug)]
struct Row {
    t: u32,
    v: f64,
    s: &'static str,
}

fn slot_of(model: &ChartModel, key: &str) -> usize {
    model
        .series
        .iter()
        .find(|s| s.key == SeriesKey::from(key))
        .expect("series present")
        .slot
}

#[test]
fn chart_a_hiding_a_series_keeps_the_survivors_slots() {
    super::common::on_main(|| {
        let data: Vec<Row> = (0..4)
            .flat_map(|t| {
                ["A", "B", "C"]
                    .into_iter()
                    .enumerate()
                    .map(move |(i, s)| Row {
                        t,
                        v: (t as f64) * 3.0 + 10.0 * i as f64,
                        s,
                    })
            })
            .collect();
        let hidden: Signal<HiddenSeries> = Signal::new(HashSet::new());
        let h2 = hidden.clone();
        let mut rig = mount(
            move || {
                line_chart(data)
                    .x(|r| r.t)
                    .y(|r| r.v)
                    .series(|r| r.s)
                    .hidden(h2)
            },
            false,
            false,
        );
        let before = rig.model();
        let c_end = before
            .marks
            .marks
            .iter()
            .rfind(|m| m.key.series == SeriesKey::from("C"))
            .expect("C marks")
            .clone();
        let (x, y) = centre(&c_end);
        let c_ink = rig.px(x, y);

        hidden.set(HashSet::from([SeriesKey::from("A")]));
        // Hiding a series is a data change: the marks tween to their new
        // geometry (lane C). Colour is pinned on the settled frame (a bare tick
        // advances no clock, so the tween would still be mid-flight).
        rig.tick(1);
        rig.h.settle(std::time::Duration::from_millis(16), 120);
        let after = rig.model();
        assert!(
            after
                .series
                .iter()
                .any(|s| s.key == SeriesKey::from("A") && s.hidden),
            "A stays listed, hidden"
        );
        assert!(
            after
                .marks
                .marks
                .iter()
                .all(|m| m.key.series != SeriesKey::from("A")),
            "A draws no marks"
        );
        assert_eq!(
            (slot_of(&after, "B"), slot_of(&after, "C")),
            (1, 2),
            "B and C keep their slots"
        );
        let c_end = after
            .marks
            .marks
            .iter()
            .rfind(|m| m.key.series == SeriesKey::from("C"))
            .expect("C marks");
        let (x, y) = centre(c_end);
        assert_eq!(rig.px(x, y), c_ink, "C keeps its colour");
    });
}
