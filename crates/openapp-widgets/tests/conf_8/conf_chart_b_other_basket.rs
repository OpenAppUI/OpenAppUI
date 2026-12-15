//! **Chart heat, lane B — past the eighth series, one grey "Other" basket;
//! no hue is ever painted for two series, light and dark.**
//!
//! Owner ruling (2026-10-22): series 1–8 keep their palette hues, series 9+
//! are drawn in the palette's one neutral `other` grey (never a clamped,
//! wrapped or generated hue). A scatter of ten one-point series, spelled the
//! way an app writes it (`scatter_chart(rows).x(..).y(..).series(..)`):
//! each of the eight categorical hues paints exactly ONE dot, and the Other
//! grey paints exactly TWO (series 9 and 10).
//!
//! Registered at consolidation (the chart candidate), with lane A's basket in
//! `series_info` and lane C's "Other (+N)" legend entry.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::rc::Rc;

use openapp_widget::Widget;
use openapp_widgets::{scatter_chart, Chart, LegendPlacement};

use crate::conf_chart_b_radial_and_scatter::{blobs, each_theme, shoot, sized};

/// One row of the app's data: a point and the series it belongs to.
#[derive(Clone)]
struct Reading {
    series: &'static str,
    x: f64,
    y: f64,
}

const SERIES: [&str; 10] = ["s1", "s2", "s3", "s4", "s5", "s6", "s7", "s8", "s9", "s10"];

// SEAM-TEST-TAXONOMY: cell=D2 × L5; kind=behavioural; mechanism=a scatter of ten one-point series paints each of the eight categorical hues on exactly one dot and the palette's Other grey on exactly two (series 9 and 10): no hue twice, the basket one grey, light and dark
#[test]
fn past_the_eighth_series_the_basket_is_one_grey_and_no_hue_repeats() {
    let findings = each_theme(|tn, theme| {
        let build = || -> Box<dyn Widget> {
            let rows: Vec<Reading> = SERIES
                .iter()
                .enumerate()
                .map(|(i, s)| Reading {
                    series: s,
                    x: i as f64,
                    y: (i % 3) as f64,
                })
                .collect();
            // The marks only: the legend's one "Other (+N)" entry is lane C's.
            let chart = Chart::from(
                scatter_chart(rows)
                    .x(|r: &Reading| r.x)
                    .y(|r: &Reading| r.y)
                    .series(|r: &Reading| r.series),
            );
            Box::new(sized(chart.legend(LegendPlacement::Hidden)))
        };
        let shot = shoot("scatter-other-basket", tn, theme, Rc::new(build));
        let mut f = Vec::new();
        for (i, hue) in theme.chart.categorical().into_iter().enumerate() {
            let n = blobs(&shot, hue).len();
            if n != 1 {
                f.push(format!("{tn}: hue of series {} paints {n} dot(s) (want exactly 1 — a hue is one series)", i + 1));
            }
        }
        let n = blobs(&shot, theme.chart.other).len();
        if n != 2 {
            f.push(format!(
                "{tn}: the Other grey paints {n} dot(s) (want 2: series 9 and 10 share it)"
            ));
        }
        f
    });
    assert!(
        findings.is_empty(),
        "[other basket] {}",
        findings.join("\n")
    );
}
