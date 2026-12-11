//! Chart heat, lane A — the Other basket (owner ruling 2026-10-22): a chart
//! with more than 8 series repeats no hue. Series 1–8 keep their own slots;
//! every series past the 8th shares ONE basket slot (the neutral Other) and
//! is still drawn and listed on its own, never summed. Model and pixels.

use std::collections::BTreeSet;

use openapp_widgets::chart_model::{ChartModel, MarkShape};
use openapp_widgets::line_chart;
use openapp_widgets::SeriesKey;

use super::chart_a_common::mount;

#[derive(Clone, Debug)]
struct Row {
    t: u32,
    v: f64,
    s: String,
}

fn rows() -> Vec<Row> {
    (0..10)
        .flat_map(|i| {
            (0..3u32).map(move |t| Row {
                t,
                v: 10.0 * f64::from(i) + f64::from(t),
                s: format!("S{i}"),
            })
        })
        .collect()
}

/// The pixel under each series' end dot (its last vertex).
fn end_ink(rig: &mut super::chart_a_common::Rig, model: &ChartModel, key: &str) -> [u8; 4] {
    let end = model
        .marks
        .marks
        .iter()
        .rfind(|m| m.key.series == SeriesKey::from(key))
        .expect("the series is drawn");
    let MarkShape::Vertex(p) = end.shape else {
        panic!("a line vertex")
    };
    rig.px(p.x, p.y)
}

#[test]
fn chart_a_a_ten_series_line_repeats_no_hue() {
    super::common::on_main(|| {
        let mut rig = mount(
            || {
                line_chart(rows())
                    .x(|r| r.t)
                    .y(|r| r.v)
                    .series(|r| r.s.clone())
            },
            false,
            false,
        );
        let model = rig.model();
        assert_eq!(model.series.len(), 10, "every series is listed on its own");
        let slots: Vec<usize> = model.series.iter().map(|s| s.slot).collect();
        assert_eq!(
            &slots[..8],
            &[0, 1, 2, 3, 4, 5, 6, 7],
            "series 1–8 keep their slots"
        );
        assert_eq!(
            slots[8], slots[9],
            "series 9 and 10 share the one basket slot"
        );
        assert!(
            slots[8] >= 8,
            "the basket slot is none of the 8 hues: {slots:?}"
        );
        for s in ["S8", "S9"] {
            assert_eq!(
                model
                    .marks
                    .marks
                    .iter()
                    .filter(|m| m.key.series == SeriesKey::from(s))
                    .count(),
                3,
                "{s} is drawn point by point, not summed"
            );
        }
        rig.dump("basket_ten_series_light");
        let inks: Vec<[u8; 4]> = (0..10)
            .map(|i| end_ink(&mut rig, &model, &format!("S{i}")))
            .collect();
        let hues: BTreeSet<[u8; 4]> = inks[..8].iter().copied().collect();
        assert_eq!(
            hues.len(),
            8,
            "the first 8 series paint 8 different hues: {inks:?}"
        );
        assert_eq!(inks[8], inks[9], "the basket paints one colour: {inks:?}");
        assert!(
            !hues.contains(&inks[8]),
            "the basket colour repeats no series hue: {inks:?}"
        );
    });
}
