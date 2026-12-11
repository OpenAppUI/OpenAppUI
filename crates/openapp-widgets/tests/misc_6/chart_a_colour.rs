//! Chart heat, lane A — colour follows the entity, never its rank: a series'
//! palette slot is its key's insertion order, and a series that leaves the
//! data (the app filtered it out) does not repaint the survivors — each keeps
//! its slot, in the model and in the pixels. (The `.hidden(..)` arm, through
//! lane C's builder, is `chart_a_colour_hidden.rs`, compile-gated until the
//! consolidation.)

use openapp_signals::Signal;
use openapp_widgets::bar_chart;
use openapp_widgets::chart_model::ChartModel;
use openapp_widgets::SeriesKey;

use super::chart_a_common::{centre, mount};

#[derive(Clone, Debug)]
struct Row {
    q: &'static str,
    v: f64,
    team: &'static str,
}

fn data(teams: &[&'static str]) -> Vec<Row> {
    let mut out = Vec::new();
    for q in ["Q1", "Q2", "Q3"] {
        for (i, team) in teams.iter().enumerate() {
            out.push(Row {
                q,
                v: 10.0 + 5.0 * i as f64,
                team,
            });
        }
    }
    out
}

fn slot_of(model: &ChartModel, key: &str) -> usize {
    model
        .series
        .iter()
        .find(|s| s.key == SeriesKey::from(key))
        .unwrap_or_else(|| panic!("series {key} present"))
        .slot
}

#[test]
fn chart_a_a_filtered_out_series_does_not_repaint_the_survivors() {
    super::common::on_main(|| {
        let table = Signal::new(data(&["Ada", "Bea", "Cy"]));
        let t2 = table.clone();
        let mut rig = mount(
            move || bar_chart(t2).x(|r| r.q).y(|r| r.v).series(|r| r.team),
            false,
            false,
        );
        let before = rig.model();
        assert_eq!(
            (
                slot_of(&before, "Ada"),
                slot_of(&before, "Bea"),
                slot_of(&before, "Cy")
            ),
            (0, 1, 2),
            "slots in key insertion order"
        );
        let cy_bar = before
            .marks
            .marks
            .iter()
            .find(|m| m.key.series == SeriesKey::from("Cy"))
            .expect("a Cy bar")
            .clone();
        let (x, y) = centre(&cy_bar);
        let cy_ink = rig.px(x, y);

        table.set(data(&["Ada", "Cy"]));
        // The bars tween to the new layout (the write's paint starts the
        // tween); the colour claim is the settled frame's.
        rig.tick(1);
        rig.h.settle(std::time::Duration::from_millis(16), 120);
        let after = rig.model();
        assert_eq!(after.series.len(), 2, "Bea left the data");
        assert_eq!(
            (slot_of(&after, "Ada"), slot_of(&after, "Cy")),
            (0, 2),
            "the survivors keep their slots (Cy is not promoted to slot 1)"
        );
        for mark in &after.marks.marks {
            assert_eq!(
                mark.slot,
                slot_of(&after, &mark.key.series.0),
                "a mark carries its series' slot"
            );
        }
        let cy_bar = after
            .marks
            .marks
            .iter()
            .find(|m| m.key.series == SeriesKey::from("Cy"))
            .expect("a Cy bar");
        let (x, y) = centre(cy_bar);
        assert_eq!(
            rig.px(x, y),
            cy_ink,
            "Cy paints in the same colour after Bea left"
        );
    });
}
