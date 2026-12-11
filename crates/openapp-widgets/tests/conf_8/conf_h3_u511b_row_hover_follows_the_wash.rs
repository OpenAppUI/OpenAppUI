//! **Heat 3 / U5-11 B — a row's hover rung follows the theme's hover wash.**
//!
//! Every row host's hover rung (`collection_slots`, `selectable_row_slots`)
//! was a constant `ROW_HOVER_ALPHA` (half the quiet selection's alpha) beside a
//! press rung that reads the theme's wash token: under increase-contrast the
//! press floors to 64 while the row hover stays at 12, and a low-feedback theme
//! (a fainter `wash.hover`) keeps the stock row hover. The door (ruling):
//! `row_hover_slot(theme, ground)` derives the rung from `theme.wash.hover`,
//! with the ordering hover < quiet selection guarded at runtime — not coupled
//! to the quiet selection (a low-feedback theme keeps its selection), and with
//! no runtime ground channel (w5-205 / w5-213).
//!
//! Rendered on the page ground of `Theme::light()`, for a ListView row
//! (`collection_slots`) and a SelectableRow (`selectable_row_slots`): the
//! quiet selection's fill is the dominant changed colour with vs without a
//! selected row, and the hover's is the dominant changed colour before vs after
//! a real pointer move onto that row (the `conf_row_hover_is_fainter`
//! measurement). Contrast on the same ground ranks the looks.
//!
//! - increase-contrast: the row hover is HEAVIER than on the same adapted
//!   theme with its hover token put back to the baseline, and still fainter
//!   than the quiet selection;
//! - low feedback (`wash.hover = 8`): the row hover is fainter than stock and
//!   still shows; the quiet selection is unchanged;
//! - the ordering guard (`wash.hover = 120`): the row hover stays fainter than
//!   the quiet selection.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::collections::HashMap;

use openapp_geo::{Alignment, Point, Size};
use openapp_model::{Selection, SelectionMode, VecModel};
use openapp_paint::{Color, Paint};
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_style::{AccessibilityPreferences, Theme};
use openapp_widget::{Sizable as _, Styled as _, Widget, WidgetApp};
use openapp_widgets::{column, container, row, spacer_of, text};

use crate::common::on_main;

const WIN: Size = Size {
    width: 480.0,
    height: 200.0,
};
const PAD: f32 = 16.0;

fn list(wearing: bool) -> Box<dyn Widget> {
    let mut s = Selection::new(SelectionMode::Single);
    if wearing {
        s.click("Drafts".to_string());
    }
    Box::new(
        openapp_widgets::list_view(
            VecModel::from(vec![
                "Inbox".to_string(),
                "Drafts".to_string(),
                "Sent".to_string(),
            ]),
            |s: &String, _| text(s.clone()),
        )
        .selection(Signal::new(s), |s: &String| s.clone())
        .height(96.0),
    )
}

fn selectable_rows(wearing: bool) -> Box<dyn Widget> {
    let r = |label: &'static str, selected: bool| {
        openapp_widgets::selectable_row(text(label))
            .selected(Signal::new(selected))
            .height(24.0)
    };
    Box::new(
        column()
            .child(r("Inbox", false))
            .child(r("Drafts", wearing))
            .child(r("Sent", false)),
    )
}

/// A fixture host: rows built with the middle row selected (`wearing`) or not.
type Host = fn(bool) -> Box<dyn Widget>;

const HOSTS: [(&str, Host); 2] = [("ListView row", list), ("SelectableRow", selectable_rows)];

fn mount(theme: &Theme, build: Host, wearing: bool) -> HeadlessHarness<WidgetApp> {
    let ground = theme.background;
    let app = WidgetApp::new(move || {
        WidgetApp::root(
            container()
                .width(WIN.width)
                .height(WIN.height)
                .background(Paint::Solid(ground))
                .align(Alignment::TopLeft)
                .body(
                    column().child(spacer_of(PAD)).child(
                        row()
                            .child(spacer_of(PAD))
                            .child(container().width(420.0).body(build(wearing))),
                    ),
                ),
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

fn frame(h: &mut HeadlessHarness<WidgetApp>) -> (Vec<u8>, u32, f32) {
    let (w, _) = h.physical_size();
    (h.framebuffer_rgba(), w, w as f32 / WIN.width)
}

/// `(dominant changed colour, dominant colour under it, centroid)` between two
/// frames of the same size.
fn diff(a: &[u8], b: &[u8], width: u32, scale: f32) -> Option<(Color, Color, Point)> {
    let (mut fill, mut under) = (HashMap::new(), HashMap::new());
    let (mut n, mut sx, mut sy) = (0usize, 0f64, 0f64);
    for (i, (p, q)) in a.chunks_exact(4).zip(b.chunks_exact(4)).enumerate() {
        if p != q {
            n += 1;
            sx += (i as u32 % width) as f64;
            sy += (i as u32 / width) as f64;
            *fill.entry([p[0], p[1], p[2], p[3]]).or_insert(0usize) += 1;
            *under.entry([q[0], q[1], q[2], q[3]]).or_insert(0usize) += 1;
        }
    }
    let top = |m: HashMap<[u8; 4], usize>| {
        m.into_iter()
            .max_by_key(|(px, k)| (*k, *px))
            .map(|(px, _)| Color::rgba(px[0], px[1], px[2], px[3]))
    };
    let centroid = Point::new(
        (sx / n.max(1) as f64) as f32 / scale,
        (sy / n.max(1) as f64) as f32 / scale,
    );
    Some((top(fill)?, top(under)?, centroid))
}

/// `(hover contrast, quiet-selection contrast)` of one host under `theme`.
fn looks(theme: &Theme, build: Host) -> Result<(f64, f64), String> {
    let (with, width, scale) = frame(&mut mount(theme, build, true));
    let mut h = mount(theme, build, false);
    let (rest, _, _) = frame(&mut h);
    let (selected, under, centre) =
        diff(&with, &rest, width, scale).ok_or("the quiet selection painted nothing")?;
    h.mouse_move(centre);
    {
        let _ = h.now();
        for _ in 0..6 {
            let _ = h.tick();
        }
    }
    let (hovered, _, _) = frame(&mut h);
    let (hover, hover_under, _) =
        diff(&hovered, &rest, width, scale).ok_or("a pointer on the row changes no pixel")?;
    Ok((
        hover.contrast_against(hover_under),
        selected.contrast_against(under),
    ))
}

fn with_hover_wash(mut theme: Theme, alpha: u8) -> Theme {
    theme.wash.hover = alpha;
    theme
}

fn increase_contrast() -> Theme {
    let mut prefs = AccessibilityPreferences::default();
    prefs.increase_contrast = true;
    Theme::light().adapted_for_accessibility(&prefs)
}

type Check = fn(&str, Host) -> Result<Vec<String>, String>;

fn each_host(check: Check) -> Vec<String> {
    on_main(move || {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        HOSTS
            .iter()
            .flat_map(|(name, build)| {
                check(name, *build).unwrap_or_else(|e| vec![format!("{name}: {e}")])
            })
            .collect()
    })
}

// SEAM-TEST-TAXONOMY: cell=D2 × L5; kind=behavioural; mechanism=under increase-contrast a ListView row's and a SelectableRow's rendered hover is heavier than on the same adapted theme with wash.hover put back to the baseline, and still fainter than the quiet selection
#[test]
fn under_increase_contrast_the_row_hover_rises_with_the_wash() {
    let findings = each_host(|name, build| {
        let ic = increase_contrast();
        let (hover, quiet) = looks(&ic, build)?;
        let (baseline_hover, _) = looks(
            &with_hover_wash(ic.clone(), openapp_style::WashScale::baseline().hover),
            build,
        )?;
        let mut out = Vec::new();
        if hover <= baseline_hover {
            out.push(format!("{name}: IC hover {hover:.3}:1 is not heavier than with the baseline hover token {baseline_hover:.3}:1 (wash.hover = {})", ic.wash.hover));
        }
        if hover >= quiet {
            out.push(format!("{name}: IC hover {hover:.3}:1 is not fainter than the quiet selection {quiet:.3}:1"));
        }
        Ok(out)
    });
    assert!(
        findings.is_empty(),
        "[U5-11 B increase-contrast]\n{}",
        findings.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D2 × L5; kind=behavioural; mechanism=on a low-feedback theme (wash.hover 8) a ListView row's and a SelectableRow's rendered hover is fainter than stock and still shows, while the quiet selection is unchanged
#[test]
fn a_low_feedback_theme_washes_rows_fainter_and_keeps_its_selection() {
    let findings = each_host(|name, build| {
        let (stock_hover, stock_quiet) = looks(&Theme::light(), build)?;
        let (hover, quiet) = looks(&with_hover_wash(Theme::light(), 8), build)?;
        let mut out = Vec::new();
        if hover >= stock_hover {
            out.push(format!("{name}: low-feedback hover {hover:.3}:1 is not fainter than stock {stock_hover:.3}:1"));
        }
        if hover <= 1.0 {
            out.push(format!(
                "{name}: low-feedback hover {hover:.3}:1 does not show"
            ));
        }
        if (quiet - stock_quiet).abs() > 1e-9 {
            out.push(format!("{name}: the quiet selection moved with the hover token ({stock_quiet:.3}:1 → {quiet:.3}:1)"));
        }
        Ok(out)
    });
    assert!(
        findings.is_empty(),
        "[U5-11 B low feedback]\n{}",
        findings.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D2 × L5; kind=behavioural; mechanism=on a heavy-feedback theme (wash.hover 120) a ListView row's and a SelectableRow's rendered hover stays fainter than the quiet selection (the runtime ordering guard)
#[test]
fn a_heavy_hover_wash_never_reaches_the_quiet_selection() {
    let findings = each_host(|name, build| {
        let (hover, quiet) = looks(&with_hover_wash(Theme::light(), 120), build)?;
        Ok((hover >= quiet).then(|| format!("{name}: heavy-feedback hover {hover:.3}:1 is not fainter than the quiet selection {quiet:.3}:1")).into_iter().collect())
    });
    assert!(
        findings.is_empty(),
        "[U5-11 B ordering guard]\n{}",
        findings.join("\n")
    );
}
