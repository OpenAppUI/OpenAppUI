//! **Chart heat, lane B — a pie / donut paints its title, and its slice labels
//! never straddle a slice edge or sit unreadably on a mark, light and dark.**
//!
//! The LOOK round on the chart candidate (lane D's showcase) found three
//! radial defects; each arm reads the real widget's pixels:
//!
//! - the title: `.title(..)` paints ink in the chart's top title band (a
//!   50 / 50 pie puts its two labels left and right, so nothing else reaches
//!   that band; the untitled twin keeps it ground);
//! - placement: every label's ink lies wholly ON one mark (inside its slice's
//!   band) or wholly OFF every mark (outside the disc / ring, or in the hole) —
//!   never across a slice's outer or inner edge;
//! - contrast: text laid on a mark is inked ≥ 4.5:1 against that mark (text
//!   wears a text role, never the series colour).
//!
//! Fixtures follow lane D's showcase cards: "Regions" (five regions,
//! `.fold_after(3)`) and "Tasks" (a 62 / 38 donut, centre "62%"), at the
//! showcase cell's 16:9 card size ([`CARD`]). The legend is hidden so the arms
//! read slices and labels only (the legend is lane C's).
//!
//! A text pixel is a pixel away from every slice edge (outer / inner circle,
//! radial boundaries, ± 2 px) whose colour is none of the flat colours (the
//! ground, the slots, Other); text pixels within 4 px of each other form one
//! label.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::f64::consts::TAU;
use std::rc::Rc;

use openapp_paint::Color;
use openapp_style::Theme;
use openapp_widget::{Sizable as _, Widget};
use openapp_widgets::{pie_chart, Chart, LegendPlacement};

use crate::conf_chart_b_radial_and_scatter::{each_theme, shoot, themes, Shot};

/// A showcase chart cell: 16:9, the cell's aspect (the showcase cell is 396
/// wide; this one fits the 360 px fixture window).
const CARD: (f32, f32) = (352.0, 198.0);

/// A chart at the card size.
fn card(chart: Chart) -> Box<dyn Widget> {
    Box::new(
        chart
            .legend(LegendPlacement::Hidden)
            .width(CARD.0)
            .height(CARD.1),
    )
}

/// A pie fixture: its builder, the donut hole ratio, and the slice boundaries
/// in sweep order (fractions of a turn from 12 o'clock).
struct Radial {
    name: &'static str,
    build: fn() -> Box<dyn Widget>,
    hole: f64,
    bounds: &'static [f64],
}

fn regions() -> Box<dyn Widget> {
    let pie = pie_chart(vec![
        ("Europe", 32.0),
        ("Asia", 41.0),
        ("Americas", 19.0),
        ("Africa", 5.0),
        ("Oceania", 3.0),
    ])
    .fold_after(3)
    .title("Regions");
    card(Chart::from(pie))
}

fn tasks() -> Box<dyn Widget> {
    let donut = pie_chart(vec![("Done", 62.0), ("Open", 38.0)])
        .donut(0.6)
        .center("62%")
        .title("Tasks");
    card(Chart::from(donut))
}

const RADIALS: [Radial; 2] = [
    Radial {
        name: "regions",
        build: regions,
        hole: 0.0,
        bounds: &[0.0, 0.32, 0.73, 0.92],
    },
    Radial {
        name: "tasks",
        build: tasks,
        hole: 0.6,
        bounds: &[0.0, 0.62],
    },
];

/// The flat colours a pie paints: the ground, the eight slots, Other.
fn flats(theme: &Theme) -> Vec<Color> {
    let mut v = vec![theme.background];
    v.extend(theme.chart.categorical());
    v.push(theme.chart.other);
    v
}

fn dist(a: Color, b: Color) -> i32 {
    (i32::from(a.r()) - i32::from(b.r())).abs()
        + (i32::from(a.g()) - i32::from(b.g())).abs()
        + (i32::from(a.b()) - i32::from(b.b())).abs()
}

/// The disc: centre and outer radius from every slice-coloured pixel.
fn disc(shot: &Shot, theme: &Theme) -> Option<((f64, f64), f64)> {
    let mut colours = theme.chart.categorical().to_vec();
    colours.push(theme.chart.other);
    let px: Vec<(f64, f64)> = colours.iter().flat_map(|c| shot.pixels_of(*c)).collect();
    if px.is_empty() {
        return None;
    }
    let n = px.len() as f64;
    let c = (
        px.iter().map(|p| p.0).sum::<f64>() / n,
        px.iter().map(|p| p.1).sum::<f64>() / n,
    );
    let r = px
        .iter()
        .map(|p| ((p.0 - c.0).powi(2) + (p.1 - c.1).powi(2)).sqrt())
        .fold(0.0, f64::max);
    Some((c, r))
}

/// One label: its text pixels, and for each whether it lies on a mark.
struct Label {
    pixels: Vec<((i64, i64), bool)>,
}

/// The labels of a rendered radial chart (see the module doc).
fn labels(shot: &Shot, theme: &Theme, r: &Radial, centre: (f64, f64), outer: f64) -> Vec<Label> {
    let inner = outer * r.hole;
    let flats = flats(theme);
    let edge = 2.0 * shot.scale;
    let mut text = Vec::new();
    for y in 0..shot.h as i64 {
        for x in 0..shot.w as i64 {
            let c = shot.px(x, y).unwrap();
            if flats.iter().any(|f| dist(*f, c) <= 6) {
                continue;
            }
            let (dx, dy) = (x as f64 - centre.0, y as f64 - centre.1);
            let rr = dx.hypot(dy);
            if (rr - outer).abs() <= edge || (r.hole > 0.0 && (rr - inner).abs() <= edge) {
                continue;
            }
            let on_mark = rr < outer && rr > inner;
            if on_mark {
                let a = dx.atan2(-dy).rem_euclid(TAU);
                if r.bounds.iter().any(|b| {
                    let d = (a - b * TAU).abs();
                    d.min(TAU - d) * rr <= edge
                }) {
                    continue;
                }
            }
            text.push(((x, y), on_mark));
        }
    }
    // Group text pixels within 4 px of each other.
    let reach = (4.0 * shot.scale).ceil() as i64;
    let mut seen = vec![false; text.len()];
    let mut out = Vec::new();
    for i in 0..text.len() {
        if seen[i] {
            continue;
        }
        seen[i] = true;
        let mut stack = vec![i];
        let mut members = Vec::new();
        while let Some(k) = stack.pop() {
            members.push(text[k]);
            let (p, _) = text[k];
            for (j, q) in text.iter().enumerate() {
                if !seen[j] && (q.0 .0 - p.0).abs() <= reach && (q.0 .1 - p.1).abs() <= reach {
                    seen[j] = true;
                    stack.push(j);
                }
            }
        }
        if members.len() >= 3 {
            out.push(Label { pixels: members });
        }
    }
    out
}

/// What a placement / contrast arm checks on one rendered radial chart.
type Check = fn(&str, &Theme, &Radial, &Shot, (f64, f64), f64) -> Vec<String>;

/// Run `check` over every radial fixture under each theme (on the main
/// thread, catalog installed).
fn each_radial(check: Check) -> Vec<String> {
    crate::common::on_main(move || {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let mut f = Vec::new();
        for (tn, theme) in themes() {
            for r in &RADIALS {
                let shot = shoot(&format!("{}-labels", r.name), tn, &theme, Rc::new(r.build));
                match disc(&shot, &theme) {
                    Some((centre, outer)) => f.extend(check(tn, &theme, r, &shot, centre, outer)),
                    None => f.push(format!("{tn}: {} painted no slice", r.name)),
                }
            }
        }
        f
    })
}

// SEAM-TEST-TAXONOMY: cell=D2 × L5; kind=behavioural; mechanism=a 50 / 50 pie and donut with `.title(..)` paint text ink in the chart's top title band (the band stays ground without a title: the two labels sit left and right), light and dark
#[test]
fn a_pie_and_a_donut_paint_their_title() {
    let findings = each_theme(|tn, theme| {
        let mut f = Vec::new();
        for (kind, hole) in [("pie", None), ("donut", Some(0.6f32))] {
            for titled in [true, false] {
                let build: fn() -> Box<dyn Widget> = match (hole.is_some(), titled) {
                    (false, true) => || {
                        card(Chart::from(
                            pie_chart(vec![("A", 1.0), ("B", 1.0)]).title("Tasks"),
                        ))
                    },
                    (false, false) => || card(Chart::from(pie_chart(vec![("A", 1.0), ("B", 1.0)]))),
                    (true, true) => || {
                        card(Chart::from(
                            pie_chart(vec![("A", 1.0), ("B", 1.0)])
                                .donut(0.6)
                                .title("Tasks"),
                        ))
                    },
                    (true, false) => || {
                        card(Chart::from(
                            pie_chart(vec![("A", 1.0), ("B", 1.0)]).donut(0.6),
                        ))
                    },
                };
                let shot = shoot(&format!("{kind}-title-{titled}"), tn, theme, Rc::new(build));
                // Title ink: pixels near the text colour (a slice's anti-aliased
                // rim is a blend of its hue and the ground, never near it).
                let band = (26.0 * shot.scale) as i64;
                let text = theme.on_background;
                let ink = (0..band)
                    .flat_map(|y| (0..shot.w as i64).map(move |x| (x, y)))
                    .filter(|&(x, y)| shot.px(x, y).is_some_and(|c| dist(c, text) <= 120))
                    .count();
                match (titled, ink) {
                    (true, 0) => f.push(format!("{tn}: a titled {kind} paints no title (its top band is ground)")),
                    (false, n) if n > 0 => f.push(format!("{tn}: an untitled {kind} paints {n} text pixel(s) in the top band (the control)")),
                    _ => {}
                }
            }
        }
        f
    });
    assert!(findings.is_empty(), "[title] {}", findings.join("\n"));
}

// SEAM-TEST-TAXONOMY: cell=D2 × L5; kind=behavioural; mechanism=every slice label of the showcase pie (Regions, fold_after 3) and donut (Tasks, centre 62%) lies wholly on one mark or wholly off every mark — never across a slice's outer or inner edge — light and dark
#[test]
fn slice_labels_never_straddle_a_slice_edge() {
    let findings = each_radial(|tn, theme, r, shot, centre, outer| {
        labels(shot, theme, r, centre, outer)
            .iter()
            .filter(|l| l.pixels.iter().any(|p| p.1) && l.pixels.iter().any(|p| !p.1))
            .map(|l| {
                let on = l.pixels.iter().filter(|p| p.1).count();
                let (x, y) = l.pixels[0].0;
                format!("{tn}: {}: a label near ({x}, {y}) straddles a slice edge ({on} of {} text pixels on the mark)", r.name, l.pixels.len())
            })
            .collect()
    });
    assert!(findings.is_empty(), "[straddle] {}", findings.join("\n"));
}

// SEAM-TEST-TAXONOMY: cell=D2 × L5; kind=behavioural; mechanism=text laid on a mark is inked at least 4.5:1 against that mark (a label's strongest on-mark text pixel against the mark colour under it), light and dark — text wears a text role, never a colour that disappears on the slice
#[test]
fn a_label_on_a_mark_reads_at_four_and_a_half_to_one() {
    let findings = each_radial(|tn, theme, r, shot, centre, outer| {
        let mut slices = theme.chart.categorical().to_vec();
        slices.push(theme.chart.other);
        let mut f = Vec::new();
        for l in labels(shot, theme, r, centre, outer)
            .iter()
            .filter(|l| l.pixels.iter().any(|p| p.1))
        {
            // The mark under the label's on-mark part: the slice colour most
            // found around it.
            let on: Vec<(i64, i64)> = l.pixels.iter().filter(|p| p.1).map(|p| p.0).collect();
            let (x0, y0) = on[on.len() / 2];
            let reach = (8.0 * shot.scale) as i64;
            let mark = slices
                .iter()
                .max_by_key(|s| {
                    (-reach..=reach)
                        .flat_map(|dy| (-reach..=reach).map(move |dx| (dx, dy)))
                        .filter(|&(dx, dy)| shot.px(x0 + dx, y0 + dy) == Some(**s))
                        .count()
                })
                .copied()
                .unwrap();
            let ink = on
                .iter()
                .filter_map(|p| shot.px(p.0, p.1))
                .map(|c| c.contrast_against(mark))
                .fold(0.0, f64::max);
            if ink < 4.5 {
                f.push(format!("{tn}: {}: a label on the mark {mark:?} near ({x0}, {y0}) reads {ink:.2}:1 (min 4.5:1)", r.name));
            }
        }
        f
    });
    assert!(findings.is_empty(), "[contrast] {}", findings.join("\n"));
}
