//! **Chart heat, lane B — pie / donut and scatter / bubbles, read off the
//! rendered pixels, light and dark.**
//!
//! Every arm mounts a real chart through the public constructors and reads
//! the framebuffer: a slice or dot is the pixels painted EXACTLY in its
//! series' colour, which the one door paints from the theme's `ChartPalette`
//! (`theme.chart.categorical()[slot]`, the slot being key-insertion order).
//!
//! - order (owner ruling): data order, from 12 o'clock, clockwise — the first
//!   slice's pixels lie just clockwise of 12 o'clock, each slice's mean angle
//!   sits in its own sweep;
//! - shares: each slice's painted area is its share of the total;
//! - `.sorted()`: largest first, and a slice keeps its colour (colour follows
//!   the entity, never the rank);
//! - `.fold_after(n)`: the first `n` slices keep their colours, the rest are
//!   ONE "Other" slice of their summed share, painted in none of their colours;
//! - `.donut(ratio)`: nothing is painted in the hole; `.center(text)` inks it;
//! - the 2 px surface gap: walking a ring, two different slices never touch;
//! - labels: a pie's sit outside the disc beside their slice, every donut slice
//!   is labelled (on its band or off the ring — never across an edge, and
//!   readable: `conf_chart_b_labels_and_title`);
//! - `.texture(true)`: each slice carries a darker tone-on-tone line fill, at
//!   45° on even slots and 135° on odd ones;
//! - scatter: one dot per point, at least 8 px across, in data order along x
//!   with y growing up (bubbles: `conf_chart_b_bubbles`; the Other basket:
//!   `conf_chart_b_other_basket`);
//! - the door: no chart file but `palette.rs` reads the theme's chart palette,
//!   and no chart file holds a colour literal.
//!
//! Each fixture is also written to `target/style-axes-evidence/chart-lane-b/`
//! (light and dark) to LOOK at.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::f64::consts::PI;
use std::rc::Rc;

use openapp_geo::{Alignment, Size};
use openapp_paint::{Color, Paint};
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{Sizable as _, Styled as _, Widget, WidgetApp};
use openapp_widgets::container;
use openapp_widgets::{pie_chart, scatter_chart};

use crate::common::on_main;

const WIN: Size = Size {
    width: 360.0,
    height: 320.0,
};

pub(crate) fn themes() -> [(&'static str, Theme); 2] {
    [("light", Theme::light()), ("dark", Theme::dark())]
}

/// A fixture chart at the window's size (a chart's own size is its widget's
/// sizing rule, not what these arms read).
pub(crate) fn sized<S: openapp_widget::Sizable>(chart: S) -> S {
    chart.width(WIN.width).height(WIN.height)
}

/// What a fixture mounts: called each time the app builds its root.
pub(crate) type Build = Rc<dyn Fn() -> Box<dyn Widget>>;

fn mount(theme: &Theme, build: Build) -> HeadlessHarness<WidgetApp> {
    let ground = theme.background;
    let app = WidgetApp::new(move || {
        WidgetApp::root(
            container()
                .width(WIN.width)
                .height(WIN.height)
                .background(Paint::Solid(ground))
                .align(Alignment::TopLeft)
                .body(build()),
        )
    })
    .theme(Signal::new(theme.clone()));
    let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
        .unpainted()
        .install(app);
    {
        let _ = h.now();
        for _ in 0..6 {
            let _ = h.tick();
        }
    }
    h
}

/// A rendered frame: RGBA, physical width / height, physical px per logical px.
pub(crate) struct Shot {
    pub(crate) rgba: Vec<u8>,
    pub(crate) w: u32,
    pub(crate) h: u32,
    pub(crate) scale: f64,
}

impl Shot {
    pub(crate) fn px(&self, x: i64, y: i64) -> Option<Color> {
        if x < 0 || y < 0 || x >= self.w as i64 || y >= self.h as i64 {
            return None;
        }
        let i = ((y as u32 * self.w + x as u32) * 4) as usize;
        Some(Color::rgba(
            self.rgba[i],
            self.rgba[i + 1],
            self.rgba[i + 2],
            self.rgba[i + 3],
        ))
    }

    /// Every pixel painted exactly in `c`.
    pub(crate) fn pixels_of(&self, c: Color) -> Vec<(f64, f64)> {
        let mut out = Vec::new();
        for y in 0..self.h {
            for x in 0..self.w {
                if self.px(x as i64, y as i64) == Some(c) {
                    out.push((f64::from(x), f64::from(y)));
                }
            }
        }
        out
    }
}

pub(crate) fn shoot(name: &str, theme_name: &str, theme: &Theme, build: Build) -> Shot {
    let mut h = mount(theme, build);
    let (w, hh) = h.physical_size();
    let shot = Shot {
        rgba: h.framebuffer_rgba(),
        w,
        h: hh,
        scale: f64::from(w) / f64::from(WIN.width),
    };
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/style-axes-evidence/chart-lane-b");
    h.snapshot()
        .write_png(&dir.join(format!("{name}-{theme_name}.png")));
    shot
}

pub(crate) fn slot(theme: &Theme, i: usize) -> Color {
    theme.chart.categorical()[i]
}

/// The centre and outer radius of the painted disc (all slice pixels).
fn disc(slices: &[&[(f64, f64)]]) -> Option<((f64, f64), f64)> {
    let all: Vec<(f64, f64)> = slices.iter().flat_map(|s| s.iter().copied()).collect();
    if all.is_empty() {
        return None;
    }
    let n = all.len() as f64;
    let c = (
        all.iter().map(|p| p.0).sum::<f64>() / n,
        all.iter().map(|p| p.1).sum::<f64>() / n,
    );
    let r = all
        .iter()
        .map(|p| ((p.0 - c.0).powi(2) + (p.1 - c.1).powi(2)).sqrt())
        .fold(0.0, f64::max);
    Some((c, r))
}

/// Degrees clockwise from 12 o'clock of `p` around `c` (screen y grows down).
fn angle(c: (f64, f64), p: (f64, f64)) -> f64 {
    (p.0 - c.0)
        .atan2(-(p.1 - c.1))
        .to_degrees()
        .rem_euclid(360.0)
}

/// The circular mean angle of a slice's pixels.
fn mean_angle(c: (f64, f64), px: &[(f64, f64)]) -> f64 {
    let (s, k) = px.iter().fold((0.0, 0.0), |(s, k), &p| {
        let a = angle(c, p).to_radians();
        (s + a.sin(), k + a.cos())
    });
    s.atan2(k).to_degrees().rem_euclid(360.0)
}

fn near_angle(a: f64, b: f64, tol: f64) -> bool {
    let d = (a - b).abs() % 360.0;
    d.min(360.0 - d) <= tol
}

fn pie3() -> Box<dyn Widget> {
    Box::new(sized(pie_chart(vec![("A", 1.0), ("B", 1.0), ("C", 2.0)])))
}

/// Run `check` under each theme (on the main thread, catalog installed).
pub(crate) fn each_theme(check: fn(&str, &Theme) -> Vec<String>) -> Vec<String> {
    on_main(move || {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        themes().iter().flat_map(|(n, t)| check(n, t)).collect()
    })
}

// SEAM-TEST-TAXONOMY: cell=D2 × L5; kind=behavioural; mechanism=a pie paints its slices in DATA order from 12 o'clock clockwise (A, B, C of 1:1:2 have mean angles 45°, 135°, 270° and A's pixels start just past 12 o'clock), in light and dark
#[test]
fn a_pie_runs_in_data_order_from_twelve_o_clock_clockwise() {
    let findings = each_theme(|tn, theme| {
        let shot = shoot("pie", tn, theme, Rc::new(pie3));
        let [a, b, c] = [0, 1, 2].map(|i| shot.pixels_of(slot(theme, i)));
        let Some((centre, _)) = disc(&[&a, &b, &c]) else {
            return vec![format!("{tn}: no slice painted in its series colour")];
        };
        let mut f = Vec::new();
        for (name, px, want) in [("A", &a, 45.0), ("B", &b, 135.0), ("C", &c, 270.0)] {
            if px.is_empty() {
                f.push(format!("{tn}: slice {name} painted no pixel in its colour"));
                continue;
            }
            let m = mean_angle(centre, px);
            if !near_angle(m, want, 8.0) {
                f.push(format!("{tn}: slice {name} sits at {m:.0}° (want ≈{want}° — data order from 12 o'clock, clockwise)"));
            }
        }
        if !a.iter().any(|&p| (1.0..20.0).contains(&angle(centre, p))) {
            f.push(format!(
                "{tn}: the first slice does not start just clockwise of 12 o'clock"
            ));
        }
        f
    });
    assert!(findings.is_empty(), "[pie order] {}", findings.join("\n"));
}

// SEAM-TEST-TAXONOMY: cell=D2 × L5; kind=behavioural; mechanism=each slice's painted area is its share of the total (1:1:2 paints 25 % / 25 % / 50 % of the slice pixels, ± 3 points)
#[test]
fn slice_areas_are_their_shares() {
    let findings = each_theme(|tn, theme| {
        let shot = shoot("pie-shares", tn, theme, Rc::new(pie3));
        let areas = [0, 1, 2].map(|i| shot.pixels_of(slot(theme, i)).len() as f64);
        let total: f64 = areas.iter().sum();
        let mut f = Vec::new();
        if total == 0.0 {
            return vec![format!("{tn}: no slice painted")];
        }
        for (name, a, want) in [
            ("A", areas[0], 0.25),
            ("B", areas[1], 0.25),
            ("C", areas[2], 0.5),
        ] {
            let share = a / total;
            if (share - want).abs() > 0.03 {
                f.push(format!(
                    "{tn}: slice {name} covers {:.1} % of the pie (want {:.0} %)",
                    share * 100.0,
                    want * 100.0
                ));
            }
        }
        f
    });
    assert!(findings.is_empty(), "[pie shares] {}", findings.join("\n"));
}

// SEAM-TEST-TAXONOMY: cell=D2 × L5; kind=behavioural; mechanism=`.sorted()` puts the largest slice first (B of A1 B3 C2 starts at 12 o'clock) and every slice keeps its insertion-order colour (B is still slot 1): colour follows the entity, never the rank
#[test]
fn sorted_puts_the_largest_first_and_colour_follows_the_entity() {
    let findings = each_theme(|tn, theme| {
        let build = || -> Box<dyn Widget> {
            Box::new(sized(
                pie_chart(vec![("A", 1.0), ("B", 3.0), ("C", 2.0)]).sorted(),
            ))
        };
        let shot = shoot("pie-sorted", tn, theme, Rc::new(build));
        let [a, b, c] = [0, 1, 2].map(|i| shot.pixels_of(slot(theme, i)));
        let Some((centre, _)) = disc(&[&a, &b, &c]) else {
            return vec![format!("{tn}: no slice painted")];
        };
        let mut f = Vec::new();
        // Sorted: B (0–180°), C (180–300°), A (300–360°).
        for (name, px, want) in [
            ("B (slot 2)", &b, 90.0),
            ("C (slot 3)", &c, 240.0),
            ("A (slot 1)", &a, 330.0),
        ] {
            if px.is_empty() {
                f.push(format!(
                    "{tn}: {name} painted no pixel in its insertion-order colour"
                ));
                continue;
            }
            let m = mean_angle(centre, px);
            if !near_angle(m, want, 8.0) {
                f.push(format!(
                    "{tn}: {name} sits at {m:.0}° (want ≈{want}°: largest first, colour kept)"
                ));
            }
        }
        f
    });
    assert!(findings.is_empty(), "[pie sorted] {}", findings.join("\n"));
}

// SEAM-TEST-TAXONOMY: cell=D2 × L5; kind=behavioural; mechanism=`.fold_after(2)` keeps the first two slices in their colours and folds C, D, E into ONE "Other" slice of their summed share (30 %), painted in none of their colours, last in the sweep
#[test]
fn fold_after_folds_the_rest_into_one_other_slice() {
    let findings = each_theme(|tn, theme| {
        let build = || -> Box<dyn Widget> {
            Box::new(sized(
                pie_chart(vec![
                    ("A", 4.0),
                    ("B", 3.0),
                    ("C", 1.0),
                    ("D", 1.0),
                    ("E", 1.0),
                ])
                .fold_after(2),
            ))
        };
        let shot = shoot("pie-folded", tn, theme, Rc::new(build));
        let mut f = Vec::new();
        for i in 2..5 {
            if !shot.pixels_of(slot(theme, i)).is_empty() {
                f.push(format!(
                    "{tn}: folded slice in slot {} still painted in its own colour",
                    i + 1
                ));
            }
        }
        let [a, b] = [0, 1].map(|i| shot.pixels_of(slot(theme, i)));
        let Some((centre, r)) = disc(&[&a, &b]) else {
            return vec![format!("{tn}: the kept slices are not painted")];
        };
        // Other: the dominant non-ground colour inside the disc that is neither kept slot.
        let mut counts: HashMap<[u8; 4], usize> = HashMap::new();
        for y in 0..shot.h {
            for x in 0..shot.w {
                let p = (f64::from(x), f64::from(y));
                if ((p.0 - centre.0).powi(2) + (p.1 - centre.1).powi(2)).sqrt() > r * 0.95 {
                    continue;
                }
                let c = shot.px(x as i64, y as i64).unwrap();
                if c != slot(theme, 0) && c != slot(theme, 1) && c != theme.background {
                    *counts.entry([c.r(), c.g(), c.b(), c.a()]).or_insert(0) += 1;
                }
            }
        }
        let Some((other, _)) = counts.into_iter().max_by_key(|(_, n)| *n) else {
            return vec![format!("{tn}: no Other slice")];
        };
        // Its share counts every pixel of that colour, as the kept slices do.
        let other_px = shot.pixels_of(Color::rgba(other[0], other[1], other[2], other[3]));
        let total = (a.len() + b.len() + other_px.len()) as f64;
        let share = other_px.len() as f64 / total;
        if (share - 0.3).abs() > 0.03 {
            f.push(format!(
                "{tn}: Other covers {:.1} % (want 30 %)",
                share * 100.0
            ));
        }
        let m = mean_angle(centre, &other_px);
        if !near_angle(m, 306.0, 8.0) {
            f.push(format!(
                "{tn}: Other sits at {m:.0}° (want ≈306°: after the kept slices)"
            ));
        }
        f
    });
    assert!(findings.is_empty(), "[pie fold] {}", findings.join("\n"));
}

// SEAM-TEST-TAXONOMY: cell=D2 × L5; kind=behavioural; mechanism=`.donut(0.6)` paints no slice pixel inside the hole (within half the outer radius of the centre), and `.center(text)` inks the hole while a bare donut leaves it the ground
#[test]
fn a_donut_has_a_hole_and_the_center_text_inks_it() {
    let findings = each_theme(|tn, theme| {
        let mut f = Vec::new();
        for (name, centered) in [("donut", false), ("donut-center", true)] {
            let build = move || -> Box<dyn Widget> {
                let d = pie_chart(vec![("A", 1.0), ("B", 1.0), ("C", 2.0)]).donut(0.6);
                Box::new(sized(if centered { d.center("Σ 4") } else { d }))
            };
            let shot = shoot(name, tn, theme, Rc::new(build));
            let [a, b, c] = [0, 1, 2].map(|i| shot.pixels_of(slot(theme, i)));
            let Some((centre, r)) = disc(&[&a, &b, &c]) else {
                return vec![format!("{tn}: {name} painted no slice")];
            };
            let in_hole = |p: &(f64, f64)| {
                ((p.0 - centre.0).powi(2) + (p.1 - centre.1).powi(2)).sqrt() < r * 0.5
            };
            let slice_in_hole = a.iter().chain(&b).chain(&c).filter(|p| in_hole(p)).count();
            if slice_in_hole > 0 {
                f.push(format!(
                    "{tn}: {name}: {slice_in_hole} slice pixel(s) inside the hole"
                ));
            }
            let (cx, cy, hr) = (centre.0 as i64, centre.1 as i64, (r * 0.4) as i64);
            let inked = (cy - hr..=cy + hr)
                .flat_map(|y| (cx - hr..=cx + hr).map(move |x| (x, y)))
                .filter(|&(x, y)| shot.px(x, y).is_some_and(|c| c != theme.background))
                .count();
            match (centered, inked) {
                (true, 0) => f.push(format!(
                    "{tn}: {name}: the centre text inks nothing in the hole"
                )),
                (false, n) if n > 0 => f.push(format!(
                    "{tn}: {name}: a bare donut paints {n} pixel(s) in the hole"
                )),
                _ => {}
            }
        }
        f
    });
    assert!(findings.is_empty(), "[donut] {}", findings.join("\n"));
}

// SEAM-TEST-TAXONOMY: cell=D2 × L5; kind=behavioural; mechanism=walking a ring at 80 % of the radius, two different slices never touch: every change of slice colour crosses at least 2 logical px of ground (the surface gap)
#[test]
fn slices_are_separated_by_a_surface_gap() {
    let findings = each_theme(|tn, theme| {
        let shot = shoot("pie-gap", tn, theme, Rc::new(pie3));
        let slots = [0, 1, 2].map(|i| slot(theme, i));
        let px = slots.map(|c| shot.pixels_of(c));
        let Some((centre, r)) = disc(&[&px[0], &px[1], &px[2]]) else {
            return vec![format!("{tn}: no slice painted")];
        };
        let ring = r * 0.8;
        let steps = (2.0 * PI * ring * 4.0) as usize;
        let mut walk = Vec::with_capacity(steps);
        for k in 0..steps {
            let a = 2.0 * PI * k as f64 / steps as f64;
            let (x, y) = (centre.0 + ring * a.sin(), centre.1 - ring * a.cos());
            let c = shot.px(x.round() as i64, y.round() as i64);
            walk.push(c.and_then(|c| slots.iter().position(|s| *s == c)));
        }
        let mut f = Vec::new();
        let step_px = 2.0 * PI * ring / steps as f64;
        let (mut last, mut gap) = (None, 0.0);
        for s in walk.iter().chain(walk.iter()) {
            match (*s, last) {
                (Some(cur), Some(prev)) if cur != prev => {
                    if gap / shot.scale < 1.5 {
                        f.push(format!("{tn}: slices {} and {} meet across {:.1} logical px of ground (want ≥ 2)", prev + 1, cur + 1, gap / shot.scale));
                    }
                    last = Some(cur);
                    gap = 0.0;
                }
                (Some(cur), _) => {
                    last = Some(cur);
                    gap = 0.0;
                }
                (None, _) => gap += step_px,
            }
        }
        f.sort();
        f.dedup();
        f
    });
    assert!(findings.is_empty(), "[surface gap] {}", findings.join("\n"));
}

/// Pixels beyond `k` × the disc radius that are not the ground, binned by
/// their angle into the slices' sweeps (A 0–90°, B 90–180°, C 180–360°).
fn ink_by_sweep(shot: &Shot, theme: &Theme, centre: (f64, f64), r: f64, k: f64) -> [usize; 3] {
    let mut bins = [0usize; 3];
    for y in 0..shot.h {
        for x in 0..shot.w {
            let p = (f64::from(x), f64::from(y));
            if ((p.0 - centre.0).powi(2) + (p.1 - centre.1).powi(2)).sqrt() <= r * k {
                continue;
            }
            if shot
                .px(x as i64, y as i64)
                .is_some_and(|c| c != theme.background)
            {
                let a = angle(centre, p);
                bins[if a < 90.0 {
                    0
                } else if a < 180.0 {
                    1
                } else {
                    2
                }] += 1;
            }
        }
    }
    bins
}

// SEAM-TEST-TAXONOMY: cell=D2 × L5; kind=behavioural; mechanism=a pie's labels are inked OUTSIDE the disc beside each slice (ink beyond the radius in every slice's sweep); every donut slice carries its label, on its band or off the ring in its own sweep (which one, and never across the edge, is conf_chart_b_labels_and_title's)
#[test]
fn pie_labels_sit_outside_and_every_donut_slice_is_labelled() {
    let findings = each_theme(|tn, theme| {
        let mut f = Vec::new();
        let shot = shoot("pie-labels", tn, theme, Rc::new(pie3));
        let px = [0, 1, 2].map(|i| shot.pixels_of(slot(theme, i)));
        let Some((centre, r)) = disc(&[&px[0], &px[1], &px[2]]) else {
            return vec![format!("{tn}: no slice painted")];
        };
        for (name, n) in ["A", "B", "C"]
            .iter()
            .zip(ink_by_sweep(&shot, theme, centre, r, 1.05))
        {
            if n == 0 {
                f.push(format!(
                    "{tn}: pie slice {name} has no label outside the disc"
                ));
            }
        }
        let donut = || -> Box<dyn Widget> {
            Box::new(sized(
                pie_chart(vec![("A", 1.0), ("B", 1.0), ("C", 2.0)]).donut(0.6),
            ))
        };
        let shot = shoot("donut-labels", tn, theme, Rc::new(donut));
        let px = [0, 1, 2].map(|i| shot.pixels_of(slot(theme, i)));
        let Some((centre, r)) = disc(&[&px[0], &px[1], &px[2]]) else {
            return vec![format!("{tn}: donut painted no slice")];
        };
        let outside = ink_by_sweep(&shot, theme, centre, r, 1.05);
        for (i, name) in ["A", "B", "C"].iter().enumerate() {
            let mid = [45.0f64, 135.0, 270.0][i].to_radians();
            let rr = r * 0.8;
            let (x, y) = (centre.0 + rr * mid.sin(), centre.1 - rr * mid.cos());
            let box_px = (-12i64..=12).flat_map(|dy| (-12i64..=12).map(move |dx| (dx, dy)));
            let ink = box_px
                .filter(|&(dx, dy)| {
                    shot.px(x as i64 + dx, y as i64 + dy)
                        .is_some_and(|c| c != slot(theme, i) && c != theme.background)
                })
                .count();
            if ink == 0 && outside[i] == 0 {
                f.push(format!("{tn}: donut slice {name} carries no label, on its band or off the ring in its sweep"));
            }
        }
        f
    });
    assert!(findings.is_empty(), "[labels] {}", findings.join("\n"));
}

/// How often a pixel repeats one step along `(dx, dy)` within `px` (a slice's area).
fn repeat_rate(shot: &Shot, area: &[(f64, f64)], dx: i64, dy: i64) -> f64 {
    let mut same = 0usize;
    let mut n = 0usize;
    for &(x, y) in area {
        let (x, y) = (x as i64, y as i64);
        if let (Some(a), Some(b)) = (shot.px(x, y), shot.px(x + dx, y + dy)) {
            n += 1;
            same += usize::from(a == b);
        }
    }
    same as f64 / n.max(1) as f64
}

// SEAM-TEST-TAXONOMY: cell=D2 × L5; kind=behavioural; mechanism=`.texture(true)` lays a darker tone-on-tone line fill on every slice (a second colour, darker in OKLab L, covers ≥ 10 % of the slice), running at 45° on even slots and 135° on odd ones (pixels repeat along that diagonal more than along the other); without it a slice is one flat colour
#[test]
fn textured_slices_carry_a_diagonal_line_fill() {
    let findings = each_theme(|tn, theme| {
        let mut f = Vec::new();
        let flat = shoot("pie-flat", tn, theme, Rc::new(pie3));
        let textured = shoot(
            "pie-textured",
            tn,
            theme,
            Rc::new(|| -> Box<dyn Widget> {
                Box::new(sized(
                    pie_chart(vec![("A", 1.0), ("B", 1.0), ("C", 2.0)]).texture(true),
                ))
            }),
        );
        let flat_px = [0, 1, 2].map(|i| flat.pixels_of(slot(theme, i)));
        let Some((centre, r)) = disc(&[&flat_px[0], &flat_px[1], &flat_px[2]]) else {
            return vec![format!("{tn}: no slice painted")];
        };
        for i in 0..3 {
            let mid = [45.0f64, 135.0, 270.0][i].to_radians();
            // A patch well inside slice i.
            let (x0, y0) = (
                centre.0 + r * 0.6 * mid.sin(),
                centre.1 - r * 0.6 * mid.cos(),
            );
            let patch: Vec<(f64, f64)> = (-10i64..=10)
                .flat_map(|dy| (-10i64..=10).map(move |dx| (x0 + dx as f64, y0 + dy as f64)))
                .collect();
            let mut colours: HashMap<[u8; 4], usize> = HashMap::new();
            for &(x, y) in &patch {
                if let Some(c) = textured.px(x as i64, y as i64) {
                    *colours.entry([c.r(), c.g(), c.b(), c.a()]).or_insert(0) += 1;
                }
            }
            let fill = slot(theme, i);
            let fill_n = colours
                .get(&[fill.r(), fill.g(), fill.b(), fill.a()])
                .copied()
                .unwrap_or(0);
            let lines = patch.len() - fill_n;
            if (lines as f64) < patch.len() as f64 * 0.10 {
                f.push(format!("{tn}: textured slice {} shows no line fill ({lines} of {} pixels off its colour)", i + 1, patch.len()));
                continue;
            }
            let (along45, along135) = (
                repeat_rate(&textured, &patch, 1, -1),
                repeat_rate(&textured, &patch, 1, 1),
            );
            let (want, got) = if i % 2 == 0 {
                ("45°", along45 > along135)
            } else {
                ("135°", along135 > along45)
            };
            if !got {
                f.push(format!("{tn}: slice {}'s lines do not run at {want} (repeat 45° {along45:.2}, 135° {along135:.2})", i + 1));
            }
            let flat_patch_colours: std::collections::HashSet<_> = patch
                .iter()
                .filter_map(|&(x, y)| flat.px(x as i64, y as i64))
                .collect();
            if flat_patch_colours.len() != 1 {
                f.push(format!(
                    "{tn}: an untextured slice {} is not one flat colour ({} colours)",
                    i + 1,
                    flat_patch_colours.len()
                ));
            }
        }
        f
    });
    assert!(findings.is_empty(), "[texture] {}", findings.join("\n"));
}

/// Connected blobs of exactly `c` (4-neighbour), as `(centroid, pixel count, width)`.
pub(crate) fn blobs(shot: &Shot, c: Color) -> Vec<((f64, f64), usize, f64)> {
    let px = shot.pixels_of(c);
    let mut seen = std::collections::HashSet::new();
    let set: std::collections::HashSet<(i64, i64)> =
        px.iter().map(|&(x, y)| (x as i64, y as i64)).collect();
    let mut out = Vec::new();
    for &(x, y) in &px {
        let start = (x as i64, y as i64);
        if !seen.insert(start) {
            continue;
        }
        let mut stack = vec![start];
        let mut members = Vec::new();
        while let Some(p) = stack.pop() {
            members.push(p);
            for q in [
                (p.0 + 1, p.1),
                (p.0 - 1, p.1),
                (p.0, p.1 + 1),
                (p.0, p.1 - 1),
            ] {
                if set.contains(&q) && seen.insert(q) {
                    stack.push(q);
                }
            }
        }
        let n = members.len();
        let cx = members.iter().map(|p| p.0 as f64).sum::<f64>() / n as f64;
        let cy = members.iter().map(|p| p.1 as f64).sum::<f64>() / n as f64;
        let w = (members.iter().map(|p| p.0).max().unwrap()
            - members.iter().map(|p| p.0).min().unwrap()
            + 1) as f64;
        out.push(((cx, cy), n, w));
    }
    out.retain(|b| b.1 > 4);
    out.sort_by(|a, b| a.0 .0.total_cmp(&b.0 .0));
    out
}

// SEAM-TEST-TAXONOMY: cell=D2 × L5; kind=behavioural; mechanism=a scatter paints one dot per point in the series colour, each ≥ 8 logical px across, left to right in x with y growing UP the screen
#[test]
fn a_scatter_paints_one_dot_per_point() {
    let findings = each_theme(|tn, theme| {
        let build = || -> Box<dyn Widget> {
            Box::new(sized(scatter_chart(vec![
                (1.0, 1.0),
                (2.0, 4.0),
                (3.0, 9.0),
            ])))
        };
        let shot = shoot("scatter", tn, theme, Rc::new(build));
        let dots = blobs(&shot, slot(theme, 0));
        let mut f = Vec::new();
        if dots.len() != 3 {
            return vec![format!(
                "{tn}: {} dot(s) painted in the series colour (want 3)",
                dots.len()
            )];
        }
        for (i, d) in dots.iter().enumerate() {
            if d.2 / shot.scale < 8.0 - 1.0 {
                f.push(format!(
                    "{tn}: dot {} is {:.1} logical px across (want ≥ 8)",
                    i + 1,
                    d.2 / shot.scale
                ));
            }
        }
        if !(dots[0].0 .1 > dots[1].0 .1 && dots[1].0 .1 > dots[2].0 .1) {
            f.push(format!(
                "{tn}: y does not grow up the screen: {:?}",
                dots.iter().map(|d| d.0 .1.round()).collect::<Vec<_>>()
            ));
        }
        f
    });
    assert!(findings.is_empty(), "[scatter] {}", findings.join("\n"));
}

// SEAM-TEST-TAXONOMY: cell=D2 × L1; kind=source-arm; mechanism=the one series-colour door: no chart file but palette.rs reads the theme's chart palette, and no chart file holds a Color literal
#[test]
fn every_chart_file_paints_series_through_the_one_door() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/chart");
    let mut files = Vec::new();
    xtask::walk::collect_rs_files(&dir, &mut files).expect("the chart module");
    assert!(
        files.len() >= 16,
        "the census reads the chart module ({} files)",
        files.len()
    );
    // A read of the theme's chart palette: `ChartPalette` by name, or `.chart.`
    // followed by one of its fields / methods (a chart's own `self.chart.` is
    // not a palette read).
    let palette_member = [
        "categorical",
        "sequential",
        "diverging",
        "status",
        "other",
        "texture",
    ];
    let reads_palette = |line: &str| {
        line.contains("ChartPalette")
            || line.match_indices(".chart.").any(|(i, m)| {
                palette_member
                    .iter()
                    .any(|p| line[i + m.len()..].starts_with(p))
            })
    };
    let mut f = Vec::new();
    for path in &files {
        let rel = path.strip_prefix(&dir).unwrap().display().to_string();
        let lexed = xtask::walk::read_source(path).expect("a chart source lexes");
        for (n, line) in lexed.code().lines().enumerate() {
            if rel != "palette.rs" && reads_palette(line) {
                f.push(format!(
                    "chart/{rel}:{}: reads the chart palette outside the door",
                    n + 1
                ));
            }
            if line.contains("Color::rgb") || line.contains("Color::from_rgba_u32") {
                f.push(format!("chart/{rel}:{}: a colour literal", n + 1));
            }
        }
    }
    assert!(f.is_empty(), "[one door] {}", f.join("\n"));
}
