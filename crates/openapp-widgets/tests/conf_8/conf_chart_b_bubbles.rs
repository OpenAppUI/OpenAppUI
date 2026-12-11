//! **Chart heat, lane B — a bubble's AREA follows its size, light and dark.**
//!
//! The bubble chart is spelled the way an app writes it (heat ruling: the
//! accessors chain on the constructor, no wrapper): `scatter_chart(rows)
//! .x(..).y(..).size(..)`. Two bubbles of sizes 1 and 4 paint areas 1 : 4
//! (± 25 %), counted as the pixels exactly in the series colour.
//!
//! Registered at consolidation (the chart candidate), on lane A's rows +
//! accessors front.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::rc::Rc;

use openapp_widget::Widget;
use openapp_widgets::scatter_chart;

use crate::conf_chart_b_radial_and_scatter::{blobs, each_theme, shoot, sized, slot};

/// One row of the app's data.
#[derive(Clone)]
struct Reading {
    x: f64,
    y: f64,
    weight: f64,
}

// SEAM-TEST-TAXONOMY: cell=D2 × L5; kind=behavioural; mechanism=bubbles: a dot's AREA follows its size (sizes 1 and 4 paint areas 1 : 4, ± 25 %), through the app-facing rows + accessors spelling
#[test]
fn a_bubble_area_follows_its_size() {
    let findings = each_theme(|tn, theme| {
        let build = || -> Box<dyn Widget> {
            let rows = vec![
                Reading {
                    x: 1.0,
                    y: 1.0,
                    weight: 1.0,
                },
                Reading {
                    x: 2.0,
                    y: 2.0,
                    weight: 4.0,
                },
            ];
            Box::new(sized(
                scatter_chart(rows)
                    .x(|r: &Reading| r.x)
                    .y(|r: &Reading| r.y)
                    .size(|r: &Reading| r.weight),
            ))
        };
        let shot = shoot("bubbles", tn, theme, Rc::new(build));
        let dots = blobs(&shot, slot(theme, 0));
        if dots.len() != 2 {
            return vec![format!("{tn}: {} bubble(s) painted (want 2)", dots.len())];
        }
        let ratio = dots[1].1 as f64 / dots[0].1 as f64;
        if (ratio - 4.0).abs() > 1.0 {
            vec![format!(
                "{tn}: bubble areas are 1 : {ratio:.2} (want 1 : 4 — area follows size)"
            )]
        } else {
            Vec::new()
        }
    });
    assert!(findings.is_empty(), "[bubbles] {}", findings.join("\n"));
}
