//! Chart heat, lane A — the value axis: nice-number ticks (each a 1 / 2 / 2.5
//! / 5 × 10ⁿ step from the last, covering the data) whose labels go through
//! the i18n `format::value` door in the FORMAT locale (German groups with a
//! dot), laid inside the plot and thinned so no two labels collide; and the
//! line downsampling: a long series draws at most about one vertex per plot
//! pixel (LTTB) while the mark index keeps every point.

use openapp_geo::Locale;
use openapp_widgets::line_chart;

use super::chart_a_common::mount;

fn is_nice(step: f64) -> bool {
    let mag = 10f64.powf(step.abs().log10().floor());
    let m = step.abs() / mag;
    [1.0, 2.0, 2.5, 5.0, 10.0]
        .iter()
        .any(|n| (m - n).abs() < 1e-6)
}

#[test]
fn chart_a_value_ticks_are_nice_localized_and_do_not_collide() {
    super::common::on_main(|| {
        let _locale = openapp_i18n::install_locale_service(Locale::from_bcp47("de-DE"));
        let data: Vec<f64> = (0..12).map(|i| 1_000.0 * i as f64 + 350.0).collect();
        let model = mount(move || line_chart(data), false, false).model();
        let ticks = &model.y_ticks;
        assert!(
            ticks.len() >= 3,
            "a 12k range has several value ticks: {ticks:?}"
        );
        let plot = model.plot;
        for t in ticks {
            assert!(
                t.position >= plot.origin.y - 0.5
                    && t.position <= plot.origin.y + plot.size.height + 0.5,
                "tick {t:?} lies along the plot {plot:?}"
            );
        }
        // Positions strictly ordered (value up = pixel up) and >= one label line apart.
        for pair in ticks.windows(2) {
            let gap = (pair[0].position - pair[1].position).abs();
            assert!(
                gap >= 14.0,
                "labels {:?} and {:?} collide ({gap} px apart)",
                pair[0].label,
                pair[1].label
            );
        }
        // Labels in German digits: "10.000" style grouping, never "10,000".
        let parsed: Vec<f64> = ticks
            .iter()
            .map(|t| {
                t.label
                    .replace('.', "")
                    .replace(',', ".")
                    .trim()
                    .parse::<f64>()
                    .unwrap_or_else(|_| panic!("label {:?} is a number", t.label))
            })
            .collect();
        assert!(
            ticks.iter().any(|t| t.label.contains('.')),
            "German grouping uses a dot: {ticks:?}"
        );
        assert!(
            ticks.iter().all(|t| !t.label.contains(',')),
            "no English grouping comma in a German axis: {ticks:?}"
        );
        let step = parsed[1] - parsed[0];
        assert!(
            is_nice(step),
            "the tick step {step} is a nice number ({parsed:?})"
        );
        for pair in parsed.windows(2) {
            assert!(
                ((pair[1] - pair[0]) - step).abs() < 1e-6,
                "ticks are evenly stepped: {parsed:?}"
            );
        }
        assert!(
            parsed[0] <= 350.0 && *parsed.last().unwrap() >= 11_350.0 - step,
            "ticks cover the data: {parsed:?}"
        );
    });
}

#[test]
fn chart_a_a_long_line_downsamples_to_the_plot_width() {
    super::common::on_main(|| {
        let data: Vec<f64> = (0..20_000)
            .map(|i| ((i as f64) * 0.01).sin() * 50.0 + (i % 7) as f64)
            .collect();
        let rig = mount(move || line_chart(data), false, false);
        let model = rig.model();
        assert_eq!(
            model.marks.marks.len(),
            20_000,
            "the mark index keeps every point (hit-testing, accessibility)"
        );
        let drawn = rig.with_chart(|c| c.drawn_vertices_for_test());
        assert_eq!(drawn.len(), 1, "one line series");
        let width = model.plot.size.width;
        assert!(
            drawn[0] >= 3 && drawn[0] as f32 <= width + 2.0,
            "the line draws about one vertex per plot pixel ({} for {width} px)",
            drawn[0]
        );
    });
}
