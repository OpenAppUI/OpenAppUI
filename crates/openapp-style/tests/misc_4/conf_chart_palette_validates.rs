//! **Chart heat, lane B — the theme's `ChartPalette` passes the palette
//! validator, light and dark, on every built-in theme.**
//!
//! A Rust port of the data-viz method's palette validator
//! (`validate_palette.js`, references `palette.md` / `color-formula.md`): OKLab
//! / OKLCH, the Machado–Oliveira–Fernandes (2009) severity-1.0 CVD transforms
//! the thresholds are calibrated to, ΔE = Euclidean OKLab distance × 100, WCAG
//! contrast. Every built-in theme (`light`, `dark`, `devtools_graphite`, and
//! each under increase-contrast) is checked against ITS OWN grounds
//! (`background` and `surface`), in its own mode:
//!
//! - categorical (8, fixed order): lightness band (light 0.43–0.77, dark
//!   0.48–0.67), chroma floor 0.10, adjacent-pair CVD ΔE ≥ 8 (the target;
//!   protan / deutan), adjacent normal-vision ΔE ≥ 15 (hard), contrast ≥ 3:1 on
//!   both grounds (selected to clear it, so no relief channel is owed), and
//!   the scatter cap: the first three slots clear the same two floors over ALL
//!   pairs;
//! - sequential (7 steps, low → high magnitude): one hue (spread ≤ 40°),
//!   monotone lightness that RECEDES toward the ground at the low end (light →
//!   dark on a light theme, the anchor flipped on a dark one), adjacent ΔL ≥
//!   0.06, the high end ≥ 3:1 on both grounds;
//! - diverging: two poles of opposite temperature (hue apart ≥ 90°), each ≥
//!   3:1 on both grounds, distinct from each other (normal ΔE ≥ 15, CVD ΔE ≥
//!   8), around a GREY midpoint (chroma ≤ 0.02);
//! - status (Success / Warning / Serious / Error): fixed — the same four in
//!   light and dark — an ordered scale (hue steps green → yellow → orange →
//!   red), no two alike; never identity colours, so no ΔE floor (the method
//!   always pairs status with an icon + label);
//! - the texture: a positive line width under its spacing, a shade in (0, 1),
//!   and the line ink the fill tone-on-tone (OKLab L × (1 − shade), hue held);
//! - Other (series past the eighth, a pie's fold slice): a neutral grey
//!   (chroma ≤ 0.02), ≥ 3:1 on both grounds, normal ΔE ≥ 15 and CVD ΔE ≥ 8
//!   from every categorical slot.
//!
//! The port is pinned to the reference validator's published numbers
//! (`palette.md`: worst adjacent CVD 9.1 light / 8.4 dark, normal 19.6 / 19.3;
//! the first three all-pairs 9.2 / 9.4 and 24.0 / 20.9), and light and dark are
//! each SELECTED (stock light ≠ stock dark) and a brand overrides both through
//! `ThemeSpec`.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_paint::Color;
use openapp_style::{AccessibilityPreferences, ChartPalette, ChartStatus, Theme, ThemeSpec};

// ── the validator, ported ────────────────────────────────────────────────────

const BAND_LIGHT: (f64, f64) = (0.43, 0.77);
const BAND_DARK: (f64, f64) = (0.48, 0.67);
const CHROMA_FLOOR: f64 = 0.10;
const CVD_TARGET: f64 = 8.0;
const NORMAL_FLOOR: f64 = 15.0;
const CONTRAST_MIN: f64 = 3.0;
const ORDINAL_MIN_DL: f64 = 0.06;
const ONE_HUE_SPREAD: f64 = 40.0;
const GREY_CHROMA: f64 = 0.02;

#[derive(Clone, Copy)]
enum Cvd {
    Protan,
    Deutan,
}

/// Machado, Oliveira & Fernandes (2009) at severity 1.0, in linear RGB.
fn machado(kind: Cvd) -> [[f64; 3]; 3] {
    match kind {
        Cvd::Protan => [
            [0.152286, 1.052583, -0.204868],
            [0.114503, 0.786281, 0.099216],
            [-0.003882, -0.048116, 1.051998],
        ],
        Cvd::Deutan => [
            [0.367322, 0.860646, -0.227968],
            [0.280085, 0.672501, 0.047413],
            [-0.011820, 0.042940, 0.968881],
        ],
    }
}

fn s2lin(c: f64) -> f64 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn lin(c: Color) -> [f64; 3] {
    [c.r(), c.g(), c.b()].map(|v| s2lin(f64::from(v) / 255.0))
}

fn rel_lum(c: Color) -> f64 {
    let [r, g, b] = lin(c);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn contrast(a: Color, b: Color) -> f64 {
    let (x, y) = (rel_lum(a), rel_lum(b));
    let (hi, lo) = if x >= y { (x, y) } else { (y, x) };
    (hi + 0.05) / (lo + 0.05)
}

fn oklab_lin([r, g, b]: [f64; 3]) -> [f64; 3] {
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    [
        0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
    ]
}

/// OKLCH `(L, C, hue°)`.
fn oklch(c: Color) -> (f64, f64, f64) {
    let [l, a, b] = oklab_lin(lin(c));
    (l, a.hypot(b), b.atan2(a).to_degrees().rem_euclid(360.0))
}

fn simulate(c: Color, kind: Cvd) -> [f64; 3] {
    let [r, g, b] = lin(c);
    machado(kind).map(|row| (row[0] * r + row[1] * g + row[2] * b).clamp(0.0, 1.0))
}

/// ΔE = Euclidean OKLab distance × 100, under `kind` (None: normal vision).
fn delta_e(a: Color, b: Color, kind: Option<Cvd>) -> f64 {
    let p = |c: Color| {
        oklab_lin(match kind {
            Some(k) => simulate(c, k),
            None => lin(c),
        })
    };
    let (x, y) = (p(a), p(b));
    100.0 * ((x[0] - y[0]).powi(2) + (x[1] - y[1]).powi(2) + (x[2] - y[2]).powi(2)).sqrt()
}

fn hex(c: Color) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

/// The pairs a check runs over: neighbours, or every pair.
fn pairs(n: usize, all: bool) -> Vec<(usize, usize)> {
    if all {
        (0..n)
            .flat_map(|i| (i + 1..n).map(move |j| (i, j)))
            .collect()
    } else {
        (1..n).map(|i| (i - 1, i)).collect()
    }
}

/// `(worst CVD ΔE over protan + deutan, worst normal-vision ΔE)` on the pair list.
fn separation(p: &[Color], all: bool) -> (f64, f64) {
    let list = pairs(p.len(), all);
    let cvd = list
        .iter()
        .flat_map(|&(i, j)| [Cvd::Protan, Cvd::Deutan].map(|k| delta_e(p[i], p[j], Some(k))))
        .fold(f64::INFINITY, f64::min);
    let normal = list
        .iter()
        .map(|&(i, j)| delta_e(p[i], p[j], None))
        .fold(f64::INFINITY, f64::min);
    (cvd, normal)
}

/// Every hard-gate finding of a categorical palette against `grounds`, in `dark` mode or not.
fn categorical_findings(
    name: &str,
    p: &[Color],
    dark: bool,
    grounds: &[(&str, Color)],
) -> Vec<String> {
    let mut out = Vec::new();
    let (lo, hi) = if dark { BAND_DARK } else { BAND_LIGHT };
    for (slot, &c) in p.iter().enumerate() {
        let (l, ch, _) = oklch(c);
        if !(lo..=hi).contains(&l) {
            out.push(format!(
                "{name}: categorical {} {} has OKLCH L {l:.3}, outside the band {lo}–{hi}",
                slot + 1,
                hex(c)
            ));
        }
        if ch < CHROMA_FLOOR {
            out.push(format!(
                "{name}: categorical {} {} has chroma {ch:.3} < {CHROMA_FLOOR} (reads grey)",
                slot + 1,
                hex(c)
            ));
        }
        for &(ground, g) in grounds {
            let r = contrast(c, g);
            if r < CONTRAST_MIN {
                out.push(format!(
                    "{name}: categorical {} {} is {r:.2}:1 on {ground} {} (< {CONTRAST_MIN}:1)",
                    slot + 1,
                    hex(c),
                    hex(g)
                ));
            }
        }
    }
    let (cvd, normal) = separation(p, false);
    if cvd < CVD_TARGET {
        out.push(format!(
            "{name}: worst adjacent CVD ΔE {cvd:.2} < {CVD_TARGET}"
        ));
    }
    if normal < NORMAL_FLOOR {
        out.push(format!(
            "{name}: worst adjacent normal-vision ΔE {normal:.2} < {NORMAL_FLOOR}"
        ));
    }
    let (cvd3, normal3) = separation(&p[..3.min(p.len())], true);
    if cvd3 < CVD_TARGET || normal3 < NORMAL_FLOOR {
        out.push(format!("{name}: the first three slots (the scatter cap) all-pairs CVD ΔE {cvd3:.2} / normal {normal3:.2} (want ≥ {CVD_TARGET} / ≥ {NORMAL_FLOOR})"));
    }
    out
}

fn sequential_findings(
    name: &str,
    ramp: &[Color],
    dark: bool,
    grounds: &[(&str, Color)],
) -> Vec<String> {
    let mut out = Vec::new();
    let ls: Vec<f64> = ramp.iter().map(|&c| oklch(c).0).collect();
    // Low magnitude recedes toward the ground: light → dark on light, dark → light on dark.
    let monotone = ls
        .windows(2)
        .all(|w| if dark { w[1] > w[0] } else { w[1] < w[0] });
    if !monotone {
        out.push(format!(
            "{name}: sequential lightness is not monotone away from the ground: {:?}",
            ls.iter()
                .map(|l| (l * 1000.0).round() / 1000.0)
                .collect::<Vec<_>>()
        ));
    }
    for (i, w) in ls.windows(2).enumerate() {
        if (w[1] - w[0]).abs() < ORDINAL_MIN_DL {
            out.push(format!(
                "{name}: sequential steps {} and {} are ΔL {:.3} apart (< {ORDINAL_MIN_DL})",
                i + 1,
                i + 2,
                (w[1] - w[0]).abs()
            ));
        }
    }
    let hues: Vec<f64> = ramp.iter().map(|&c| oklch(c).2).collect();
    let spread = {
        let (mn, mx) = hues
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &h| {
                (a.min(h), b.max(h))
            });
        let s = mx - mn;
        if s > 180.0 {
            360.0 - s
        } else {
            s
        }
    };
    if spread > ONE_HUE_SPREAD {
        out.push(format!(
            "{name}: sequential hue spread {spread:.0}° > {ONE_HUE_SPREAD}° (not one hue)"
        ));
    }
    if let Some(&high) = ramp.last() {
        for &(ground, g) in grounds {
            let r = contrast(high, g);
            if r < CONTRAST_MIN {
                out.push(format!(
                    "{name}: sequential high end {} is {r:.2}:1 on {ground} (< {CONTRAST_MIN}:1)",
                    hex(high)
                ));
            }
        }
    }
    out
}

fn diverging_findings(
    name: &str,
    [neg, mid, pos]: [Color; 3],
    grounds: &[(&str, Color)],
) -> Vec<String> {
    let mut out = Vec::new();
    for (pole, c) in [("negative", neg), ("positive", pos)] {
        for &(ground, g) in grounds {
            let r = contrast(c, g);
            if r < CONTRAST_MIN {
                out.push(format!(
                    "{name}: diverging {pole} pole {} is {r:.2}:1 on {ground} (< {CONTRAST_MIN}:1)",
                    hex(c)
                ));
            }
        }
    }
    let apart = {
        let d = (oklch(neg).2 - oklch(pos).2).abs();
        if d > 180.0 {
            360.0 - d
        } else {
            d
        }
    };
    if apart < 90.0 {
        out.push(format!("{name}: diverging poles {} / {} are {apart:.0}° apart in hue (< 90°: not opposite temperatures)", hex(neg), hex(pos)));
    }
    let normal = delta_e(neg, pos, None);
    let cvd = [Cvd::Protan, Cvd::Deutan]
        .map(|k| delta_e(neg, pos, Some(k)))
        .into_iter()
        .fold(f64::INFINITY, f64::min);
    if normal < NORMAL_FLOOR || cvd < CVD_TARGET {
        out.push(format!("{name}: diverging poles normal ΔE {normal:.2} / CVD ΔE {cvd:.2} (want ≥ {NORMAL_FLOOR} / ≥ {CVD_TARGET})"));
    }
    let c = oklch(mid).1;
    if c > GREY_CHROMA {
        out.push(format!(
            "{name}: diverging midpoint {} has chroma {c:.3} (> {GREY_CHROMA}: not grey)",
            hex(mid)
        ));
    }
    out
}

fn status_findings(name: &str, p: &ChartPalette) -> Vec<String> {
    // A fixed, ordered scale — not identity colours: the method holds status to
    // no ΔE floor (it always ships with an icon + label), only to its ORDER, so
    // the four step from green through yellow and orange to red.
    let all = [
        ChartStatus::Success,
        ChartStatus::Warning,
        ChartStatus::Serious,
        ChartStatus::Error,
    ]
    .map(|s| p.status(s));
    let hues = all.map(|c| oklch(c).2);
    let mut out = Vec::new();
    if !hues.windows(2).all(|w| w[1] < w[0]) {
        out.push(format!(
            "{name}: status hues do not step green → yellow → orange → red: {:?}",
            hues.map(|h| h.round())
        ));
    }
    for (i, j) in pairs(4, true) {
        if all[i] == all[j] {
            out.push(format!("{name}: two status roles share {}", hex(all[i])));
        }
    }
    out
}

fn texture_findings(name: &str, p: &ChartPalette) -> Vec<String> {
    let mut out = Vec::new();
    if !(p.texture_width > 0.0 && p.texture_width < p.texture_spacing) {
        out.push(format!(
            "{name}: texture line width {} must be positive and under its spacing {}",
            p.texture_width, p.texture_spacing
        ));
    }
    if !(p.texture_shade > 0.0 && p.texture_shade < 1.0) {
        out.push(format!(
            "{name}: texture shade {} must lie in (0, 1)",
            p.texture_shade
        ));
    }
    // The line ink is the fill, tone-on-tone: OKLab L reduced by the shade
    // fraction, the hue held (a pattern of the series, never a new colour).
    for (i, fill) in p.categorical().into_iter().enumerate() {
        let ink = p.texture_ink(fill);
        let ((lf, _, hf), (li, ci, hi)) = (oklch(fill), oklch(ink));
        let want = lf * (1.0 - f64::from(p.texture_shade));
        if (li - want).abs() > 0.015 {
            out.push(format!("{name}: texture ink over slot {} has L {li:.3} (want {want:.3} = fill L {lf:.3} × (1 − shade))", i + 1));
        }
        let dh = (hi - hf).abs().min(360.0 - (hi - hf).abs());
        if ci > 0.02 && dh > 12.0 {
            out.push(format!(
                "{name}: texture ink over slot {} turns the hue by {dh:.0}° ({} → {})",
                i + 1,
                hex(fill),
                hex(ink)
            ));
        }
        if ink.a() != fill.a() {
            out.push(format!(
                "{name}: texture ink over slot {} changes the alpha",
                i + 1
            ));
        }
    }
    out
}

/// The "Other" grey (owner ruling 2026-10-22: series past the eighth share it,
/// no hue is repeated or generated): a neutral, readable on both grounds, and
/// apart from every categorical slot in normal vision and under CVD — so the
/// basket never reads as one of the eight series.
fn other_findings(
    name: &str,
    other: Color,
    categorical: &[Color],
    grounds: &[(&str, Color)],
) -> Vec<String> {
    let mut out = Vec::new();
    let (_, c, _) = oklch(other);
    if c > 0.02 {
        out.push(format!(
            "{name}: Other {} has chroma {c:.3} (a neutral grey stays under 0.02)",
            hex(other)
        ));
    }
    for (g, ground) in grounds {
        let k = contrast(other, *ground);
        if k < CONTRAST_MIN {
            out.push(format!(
                "{name}: Other {} is {k:.2}:1 on {g} {} (min {CONTRAST_MIN}:1)",
                hex(other),
                hex(*ground)
            ));
        }
    }
    for (i, slot) in categorical.iter().enumerate() {
        let normal = delta_e(other, *slot, None);
        let cvd =
            delta_e(other, *slot, Some(Cvd::Protan)).min(delta_e(other, *slot, Some(Cvd::Deutan)));
        if normal < NORMAL_FLOOR {
            out.push(format!("{name}: Other {} is normal-vision ΔE {normal:.1} from slot {} {} (floor {NORMAL_FLOOR})", hex(other), i + 1, hex(*slot)));
        }
        if cvd < CVD_TARGET {
            out.push(format!(
                "{name}: Other {} is CVD ΔE {cvd:.1} from slot {} {} (target {CVD_TARGET})",
                hex(other),
                i + 1,
                hex(*slot)
            ));
        }
    }
    out
}

fn increase_contrast(theme: Theme) -> Theme {
    let mut prefs = AccessibilityPreferences::default();
    prefs.increase_contrast = true;
    theme.adapted_for_accessibility(&prefs)
}

/// Every built-in theme, by name.
fn built_in_themes() -> Vec<(&'static str, Theme)> {
    vec![
        ("light", Theme::light()),
        ("dark", Theme::dark()),
        ("devtools_graphite", Theme::devtools_graphite()),
        (
            "light + increase contrast",
            increase_contrast(Theme::light()),
        ),
        ("dark + increase contrast", increase_contrast(Theme::dark())),
        (
            "devtools_graphite + increase contrast",
            increase_contrast(Theme::devtools_graphite()),
        ),
    ]
}

// ── the arms ─────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D2 × L1; kind=conformance; mechanism=every built-in theme's ChartPalette (light, dark, graphite, each under increase-contrast) passes the ported palette validator against its own background and surface: categorical band / chroma / adjacent CVD ≥ 8 / normal ≥ 15 / 3:1 / the three-slot all-pairs scatter cap, the one-hue monotone sequential ramp, the opposite-pole diverging pair around a grey midpoint, an ordered fixed status scale, a sane texture and an Other grey apart from every slot
#[test]
fn every_built_in_theme_palette_passes_the_validator() {
    let mut findings = Vec::new();
    for (name, theme) in built_in_themes() {
        let p = &theme.chart;
        let grounds = [("background", theme.background), ("surface", theme.surface)];
        findings.extend(categorical_findings(
            name,
            &p.categorical(),
            theme.is_dark(),
            &grounds,
        ));
        findings.extend(sequential_findings(
            name,
            &p.sequential(),
            theme.is_dark(),
            &grounds,
        ));
        findings.extend(diverging_findings(name, p.diverging(), &grounds));
        findings.extend(status_findings(name, p));
        findings.extend(texture_findings(name, p));
        findings.extend(other_findings(name, p.other, &p.categorical(), &grounds));
    }
    assert!(
        findings.is_empty(),
        "[chart palette] {} finding(s):\n{}",
        findings.len(),
        findings.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D2 × L1; kind=conformance; mechanism=light and dark are each SELECTED: the stock dark palette is not the light one (same hue families, stepped for the dark ground), every stock theme carries its mode's palette, and status is fixed (identical in both modes)
#[test]
fn light_and_dark_are_each_selected_and_status_is_fixed() {
    let (light, dark) = (ChartPalette::light(), ChartPalette::dark());
    assert_ne!(
        light.categorical(),
        dark.categorical(),
        "dark is selected for the dark ground, not the light palette reused"
    );
    assert_eq!(
        Theme::light().chart,
        light,
        "the light theme carries the light palette"
    );
    assert_eq!(
        Theme::dark().chart,
        dark,
        "the dark theme carries the dark palette"
    );
    for s in [
        ChartStatus::Success,
        ChartStatus::Warning,
        ChartStatus::Serious,
        ChartStatus::Error,
    ] {
        assert_eq!(
            light.status(s),
            dark.status(s),
            "status {s:?} is fixed, never themed"
        );
    }
    for (slot, (l, d)) in light
        .categorical()
        .into_iter()
        .zip(dark.categorical())
        .enumerate()
    {
        let (hl, hd) = (oklch(l).2, oklch(d).2);
        let apart = {
            let x = (hl - hd).abs();
            if x > 180.0 {
                360.0 - x
            } else {
                x
            }
        };
        assert!(
            apart <= 25.0,
            "slot {} keeps its hue family across modes: {} vs {} ({apart:.0}° apart)",
            slot + 1,
            hex(l),
            hex(d)
        );
    }
}

// SEAM-TEST-TAXONOMY: cell=D2 × L1; kind=behavioural; mechanism=a brand overrides the palette through ThemeSpec in each mode: the resolved light and dark themes carry the brand's light and dark palettes, and the stock themes are untouched
#[test]
fn a_brand_overrides_the_palette_through_theme_spec() {
    let mut brand_light = ChartPalette::light();
    brand_light.categorical_1 = Color::rgb(0x6d, 0x28, 0xd9);
    let mut brand_dark = ChartPalette::dark();
    brand_dark.categorical_1 = Color::rgb(0xa7, 0x8b, 0xfa);
    let light = ThemeSpec::light().with_chart(brand_light.clone()).resolve();
    let dark = ThemeSpec::dark().with_chart(brand_dark.clone()).resolve();
    assert_eq!(
        light.chart, brand_light,
        "the brand's light palette reaches the resolved light theme"
    );
    assert_eq!(
        dark.chart, brand_dark,
        "the brand's dark palette reaches the resolved dark theme"
    );
    assert_eq!(
        Theme::light().chart,
        ChartPalette::light(),
        "the stock light theme is untouched"
    );
}

// SEAM-TEST-TAXONOMY: cell=D2 × L1; kind=self-test; mechanism=the port reproduces the reference validator's published numbers on the reference palette (palette.md: worst adjacent CVD 9.1 light / 8.4 dark, normal 19.6 / 19.3; first three all-pairs CVD 9.2 / 9.4, normal 24.0 / 20.9) and flags a grey, an off-band and a low-contrast slot
#[test]
fn the_port_reproduces_the_reference_validator() {
    let hexes = |s: [u32; 8]| s.map(|v| Color::rgb((v >> 16) as u8, (v >> 8) as u8, v as u8));
    let light = hexes([
        0x2a78d6, 0xeb6834, 0x1baf7a, 0xeda100, 0xe87ba4, 0x008300, 0x6250d6, 0xe34948,
    ]);
    let dark = hexes([
        0x3987e5, 0xd95926, 0x199e70, 0xc98500, 0xd55181, 0x008300, 0x9085e9, 0xe66767,
    ]);
    let near = |got: f64, doc: f64, what: &str| {
        assert!(
            (got - doc).abs() <= 0.05,
            "{what}: port says {got:.3}, palette.md says {doc}"
        )
    };
    let (cvd, normal) = separation(&light, false);
    near(cvd, 9.1, "light adjacent CVD");
    near(normal, 19.6, "light adjacent normal");
    let (cvd, normal) = separation(&dark, false);
    near(cvd, 8.4, "dark adjacent CVD");
    near(normal, 19.3, "dark adjacent normal");
    let (cvd, normal) = separation(&light[..3], true);
    near(cvd, 9.2, "light first-three all-pairs CVD");
    near(normal, 24.0, "light first-three all-pairs normal");
    let (cvd, normal) = separation(&dark[..3], true);
    near(cvd, 9.4, "dark first-three all-pairs CVD");
    near(normal, 20.9, "dark first-three all-pairs normal");
    // The reference light set has its documented sub-3:1 slots on the reference surface.
    let surface = Color::rgb(0xfc, 0xfc, 0xfb);
    let low = categorical_findings("ref", &light, false, &[("surface", surface)])
        .into_iter()
        .filter(|f| f.contains(":1 on"))
        .count();
    assert_eq!(
        low, 3,
        "aqua, yellow and magenta sit below 3:1 on the reference light surface"
    );
    // A grey, an off-band light and a near-twin neighbour are each named.
    let mut bad = light;
    bad[1] = Color::rgb(0x80, 0x80, 0x80);
    bad[2] = Color::rgb(0xf0, 0xf0, 0x80);
    bad[4] = bad[3];
    let f = categorical_findings("bad", &bad, false, &[]);
    assert!(
        f.iter()
            .any(|m| m.contains("categorical 2") && m.contains("chroma")),
        "{f:#?}"
    );
    assert!(
        f.iter()
            .any(|m| m.contains("categorical 3") && m.contains("band")),
        "{f:#?}"
    );
    assert!(f.iter().any(|m| m.contains("normal-vision")), "{f:#?}");
}
