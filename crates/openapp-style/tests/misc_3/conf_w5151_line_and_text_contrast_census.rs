//! Card `w5-151` step 1 — MEASURE FIRST: every line and text role's contrast
//! against its grounds, in every stock theme, by default and under
//! increase-contrast.
//!
//! The roles are the theme's derived inks as `crate::defaults` resolves them
//! from the tokens (`Theme::adapted_for_accessibility` applied for the
//! increase-contrast column): the line roles — `rule` (a line between things, a
//! decorative frame), `border` (a control's only silhouette), the scroll thumb
//! over its track, the focus ring — and the text roles — the body and muted
//! inks on the grounds, every fill's `on_*` ink on its fill, the selection ink,
//! the tooltip ink on its bubble. A translucent ink is measured composited
//! onto its ground (the painter's sRGB blend). The consumers of the two line
//! inks are read from the widget sources. The table is written to
//! `target/style-axes-evidence/w5-151/contrast.md` on every run; this leg
//! asserts only that it measured.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::path::Path;

use openapp_paint::Color;
use openapp_style::{defaults, AccessibilityPreferences, Theme};

type ThemeCtor = fn() -> Theme;

/// The stock themes the hosts pin (light / dark) and the DevTools theme.
const STOCK: &[(&str, ThemeCtor)] = &[
    ("light", Theme::light),
    ("dark", Theme::dark),
    ("devtools_graphite", Theme::devtools_graphite),
];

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

/// The ratio of `ink` (composited onto `ground`) against `ground`.
fn ratio(ink: Color, ground: Color) -> f64 {
    over(ink, ground).contrast_against(ground)
}

fn grounds(t: &Theme) -> [(&'static str, Color); 3] {
    [
        ("background", t.background),
        ("surface", t.surface),
        ("secondary", t.secondary),
    ]
}

/// One measured row: (kind, role, ground, ratio).
type Row = (&'static str, String, &'static str, f64);

fn measure(t: &Theme) -> Vec<Row> {
    let mut rows = Vec::new();
    let ring = defaults::focus_outline(t).resolve(t).color;
    for (ground, g) in grounds(t) {
        rows.push(("line", "rule".into(), ground, ratio(defaults::rule(t), g)));
        rows.push((
            "line",
            "border".into(),
            ground,
            ratio(defaults::border(t), g),
        ));
        let track = over(defaults::scroll_track(t), g);
        rows.push((
            "line",
            "scroll thumb over its track".into(),
            ground,
            ratio(defaults::scroll_thumb(t), track),
        ));
        rows.push(("line", "focus ring".into(), ground, ratio(ring, g)));
        rows.push((
            "text",
            "on_background".into(),
            ground,
            ratio(t.on_background, g),
        ));
        rows.push((
            "text",
            "on_background_muted".into(),
            ground,
            ratio(t.on_background_muted, g),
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
        rows.push((
            "text",
            role.into(),
            "its fill",
            ratio(ink, over(fill, t.background)),
        ));
    }
    let bubble = over(defaults::tooltip_fill(t), t.background);
    rows.push((
        "text",
        "tooltip ink on its bubble".into(),
        "background",
        ratio(defaults::tooltip_ink(t), bubble),
    ));
    rows
}

/// Every widget source line that reads a line ink, with the part it paints.
fn consumers(root: &Path, ink: &str) -> Vec<String> {
    let mut out = Vec::new();
    let needle = format!("defaults::{ink}(");
    for dir in ["crates/openapp-widgets/src", "crates/openapp-widget/src"] {
        let mut stack = vec![root.join(dir)];
        while let Some(d) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&d) else {
                continue;
            };
            for e in entries.flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    let text = std::fs::read_to_string(&p).unwrap_or_default();
                    for (n, line) in openapp_test_source::walk::lex(&text)
                        .expect("source-presence input must lex")
                        .without_comments()
                        .lines()
                        .enumerate()
                    {
                        let t = line.trim_start();
                        if line.contains(&needle) && !t.starts_with("\"") {
                            let rel = p.strip_prefix(root).unwrap().display().to_string();
                            out.push(format!("{rel}:{}", n + 1));
                        }
                    }
                }
            }
        }
    }
    out.sort();
    out
}

// SEAM-TEST-TAXONOMY: cell=THEME × L6; kind=census; mechanism=w5-151 — every line role (rule, border, scroll thumb over its track, focus ring) and every text role of every stock theme, by default and under increase-contrast, measured against its grounds from the theme's resolved inks; the table is evidence for the plan gate
#[test]
fn every_line_and_text_role_is_measured_in_every_stock_theme_and_setting() {
    let mut ic = AccessibilityPreferences::default();
    ic.increase_contrast = true;
    let mut text = String::from(
        "# w5-151 — line and text role contrast (WCAG ratio, translucent inks composited onto the ground)\n\n\
         | theme | kind | role | ground | default | increase-contrast | unchanged |\n|---|---|---|---|---|---|---|\n",
    );
    let mut measured = 0;
    for (name, ctor) in STOCK {
        let base = ctor();
        let adapted = base.adapted_for_accessibility(&ic);
        for ((kind, role, ground, d), (_, _, _, a)) in
            measure(&base).into_iter().zip(measure(&adapted))
        {
            let same = if (d - a).abs() < 0.005 { "yes" } else { "" };
            text.push_str(&format!(
                "| {name} | {kind} | {role} | {ground} | {d:.2} | {a:.2} | {same} |\n"
            ));
            measured += 1;
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for ink in ["rule", "border"] {
        let lines = consumers(&root, ink);
        text.push_str(&format!(
            "\n## consumers of `defaults::{ink}` ({})\n\n",
            lines.len()
        ));
        for l in &lines {
            text.push_str(&format!("- {l}\n"));
        }
    }
    let dir = root.join("target/style-axes-evidence/w5-151");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("contrast.md"), text).unwrap();
    assert!(
        measured >= 3 * 26,
        "precondition: the census measured the roles ({measured} rows)"
    );
}
