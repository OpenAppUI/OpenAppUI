//! Card `w5-151` (RED-first) — the line, ring and text contrast rules, ruled
//! at the plan gate (2026-10-10) on the measured table
//! (`conf_w5151_line_and_text_contrast_census`).
//!
//! - **R1** — under increase-contrast each LINE role moves one WCAG bar up:
//!   `rule` (a line between things) clears 3:1 on every adapted ground, and
//!   `border` (a control's only silhouette) clears 4.5:1. Measured before: the
//!   rule 1.82–2.27 and the border 3.30–4.43 under increase-contrast — the
//!   adaptation touched neither.
//! - **R2** — the focus ring clears 3:1 on the background, the surface AND the
//!   `secondary` ground, by default (D1: dark 2.61, graphite 2.42 on
//!   `secondary`) and under increase-contrast against the ADAPTED grounds (D2:
//!   the ring fell to 3.31 / 1.79 in dark).
//! - **R4** — under increase-contrast every TEXT role reaches the enhanced
//!   level, 7:1 (the light muted ink measured 5.07).
//!
//! Every stock theme the hosts pin (light, dark) and the DevTools theme.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use openapp_paint::Color;
use openapp_style::{defaults, AccessibilityPreferences, Theme};

type ThemeCtor = fn() -> Theme;

const STOCK: &[(&str, ThemeCtor)] = &[
    ("light", Theme::light),
    ("dark", Theme::dark),
    ("devtools_graphite", Theme::devtools_graphite),
];

/// WCAG 1.4.11 — a graphic needed to identify a control.
const GRAPHIC: f64 = 3.0;
/// WCAG 1.4.3 — body text; the bar the border reaches under increase-contrast.
const TEXT: f64 = 4.5;
/// WCAG 1.4.6 — enhanced text, the increase-contrast bar for every text role.
const ENHANCED: f64 = 7.0;

fn increase_contrast() -> AccessibilityPreferences {
    let mut prefs = AccessibilityPreferences::default();
    prefs.increase_contrast = true;
    prefs
}

/// `src` over the opaque `ground`, per sRGB channel (the painter's blend).
fn over(src: Color, ground: Color) -> Color {
    let a = f64::from(src.a()) / 255.0;
    let ch = |s: u8, g: u8| (f64::from(s) * a + f64::from(g) * (1.0 - a)).round() as u8;
    Color::rgb(
        ch(src.r(), ground.r()),
        ch(src.g(), ground.g()),
        ch(src.b(), ground.b()),
    )
}

fn ratio(ink: Color, ground: Color) -> f64 {
    over(ink, ground).contrast_against(ground)
}

/// The grounds a control (and its ring) sits on or against.
fn grounds(t: &Theme) -> [(&'static str, Color); 3] {
    [
        ("background", t.background),
        ("surface", t.surface),
        ("secondary", t.secondary),
    ]
}

// SEAM-TEST-TAXONOMY: cell=THEME × L6; kind=guard; mechanism=w5-151 R1 — under increase-contrast the rule ink clears 3:1 and the border ink 4.5:1 on every adapted ground of every stock theme
#[test]
fn under_increase_contrast_every_line_role_moves_one_bar_up() {
    let mut failures = Vec::new();
    for (name, ctor) in STOCK {
        let t = ctor().adapted_for_accessibility(&increase_contrast());
        for (ground, g) in grounds(&t) {
            for (role, ink, bar) in [
                ("rule", defaults::rule(&t), GRAPHIC),
                ("border", defaults::border(&t), TEXT),
            ] {
                let r = ratio(ink, g);
                if r < bar {
                    failures.push(format!(
                        "Theme::{name}() adapted: {role} on the {ground} is {r:.2}:1 (< {bar})"
                    ));
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "w5-151 R1 — a line role under increase-contrast below its bar:\n  {}",
        failures.join("\n  ")
    );
}

fn ring_failures(t: &Theme, label: &str) -> Vec<String> {
    let ring = defaults::focus_outline(t).resolve(t).color;
    grounds(t)
        .into_iter()
        .filter_map(|(ground, g)| {
            let r = ring.contrast_against(g);
            (r < GRAPHIC).then(|| {
                format!("{label}: the focus ring on the {ground} is {r:.2}:1 (< {GRAPHIC})")
            })
        })
        .collect()
}

// SEAM-TEST-TAXONOMY: cell=THEME × L6; kind=guard; mechanism=w5-151 R2 (D1) — by default the focus ring clears 3:1 on the background, the surface and the secondary ground of every stock theme
#[test]
fn the_focus_ring_clears_3_to_1_on_every_ground_by_default() {
    let failures: Vec<String> = STOCK
        .iter()
        .flat_map(|(name, ctor)| ring_failures(&ctor(), &format!("Theme::{name}()")))
        .collect();
    assert!(
        failures.is_empty(),
        "w5-151 D1 — the default focus ring below 3:1:\n  {}",
        failures.join("\n  ")
    );
}

// SEAM-TEST-TAXONOMY: cell=THEME × L6; kind=guard; mechanism=w5-151 R2 (D2) — under increase-contrast the focus ring clears 3:1 on every ADAPTED ground of every stock theme
#[test]
fn the_focus_ring_clears_3_to_1_on_every_adapted_ground() {
    let failures: Vec<String> = STOCK
        .iter()
        .flat_map(|(name, ctor)| {
            ring_failures(
                &ctor().adapted_for_accessibility(&increase_contrast()),
                &format!("Theme::{name}() adapted"),
            )
        })
        .collect();
    assert!(
        failures.is_empty(),
        "w5-151 D2 — the focus ring under increase-contrast below 3:1:\n  {}",
        failures.join("\n  ")
    );
}

// SEAM-TEST-TAXONOMY: cell=THEME × L6; kind=guard; mechanism=w5-151 R4 — under increase-contrast every text role reaches 7:1: the body and muted inks on the background and surface, every fill's on_* ink on its fill, the selection ink and the tooltip ink
#[test]
fn under_increase_contrast_every_text_role_reaches_the_enhanced_level() {
    let mut failures = Vec::new();
    for (name, ctor) in STOCK {
        let t = ctor().adapted_for_accessibility(&increase_contrast());
        let mut pairs: Vec<(String, Color, Color)> = Vec::new();
        for (ground, g) in [("background", t.background), ("surface", t.surface)] {
            pairs.push((format!("on_background on the {ground}"), t.on_background, g));
            pairs.push((
                format!("on_background_muted on the {ground}"),
                t.on_background_muted,
                g,
            ));
        }
        for (role, fill, ink) in [
            ("on_primary on primary", t.primary, t.on_primary),
            ("on_secondary on secondary", t.secondary, t.on_secondary),
            ("on_error on error", t.error, t.on_error),
            ("on_success on success", t.success, t.on_success),
            ("on_warning on warning", t.warning, t.on_warning),
            ("on_info on info", t.info, t.on_info),
            ("on_selection on selection", t.selection, t.on_selection),
        ] {
            pairs.push((role.into(), ink, over(fill, t.background)));
        }
        pairs.push((
            "the tooltip ink on its bubble".into(),
            defaults::tooltip_ink(&t),
            over(defaults::tooltip_fill(&t), t.background),
        ));
        for (role, ink, ground) in pairs {
            let r = ratio(ink, ground);
            if r < ENHANCED {
                failures.push(format!(
                    "Theme::{name}() adapted: {role} is {r:.2}:1 (< {ENHANCED})"
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "w5-151 R4 — a text role under increase-contrast below 7:1:\n  {}",
        failures.join("\n  ")
    );
}
