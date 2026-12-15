//! **w3-06 — a control label sits on the CAP BAND centre of its box, and it
//! gets there through the ONE placement helper.**
//!
//! `docs/build/style-axes/wave3/w3-06-text-centring.md`. Roughly twenty paint
//! sites hand-roll `(box_height - something) * 0.5`, and the `something`
//! differs per site: the line BOX (Button, SegmentedControl — so cap-height
//! text rides high by the font's descent slack), the FONT SIZE (every trigger:
//! Dropdown, Combobox, MenuButton) or even a CONSTANT while the paragraph
//! shapes at the live size (the SheetView cell). Measured, every labelled
//! control paints its text about one logical pixel above the middle of its own
//! box — the owner's Badge report, generalised.
//!
//! Two arms, one invariant:
//!
//! * **behavioural** — mount the real widget in a real `Runtime`, paint it into
//!   a real Skia raster at 1× and 2×, and measure where the label's ink
//!   actually lands relative to the middle of the widget's own box;
//! * **source** — a POSITIVE rule, so that a neighbouring icon rect is never
//!   mistaken for a text origin: every paragraph draw in this crate takes its
//!   origin from [`openapp_paint::ParagraphPlacement::origin_in`] (and is not
//!   nudged afterwards), or it is declared NOT a boxed label — a whole file in
//!   `NOT_SWEPT`, or one draw carrying a `not-a-boxed-label:` marker with its
//!   reason. A new draw site lands in exactly one of those, or the arm is red.
//!
//! The label is `"HX8"`: three cap-height glyphs, no descender and no
//! x-height-only letter, so the INK the raster measures IS the cap band the
//! helper centres — the arm reads what the eye sees and needs no font metric
//! of its own.
//!
//! **Tolerance.** Skia's textlayout paints a line on its baseline ROUNDED to a
//! whole LOGICAL pixel, so the cap band's centre is quantised to half a logical
//! pixel however the origin is computed; that is `0.5 * scale` device px, plus
//! a little slack for the sub-pixel edge estimate. The arm pins that residue,
//! not a coordinate: an offender misses by one to five device px.
//!
//! AP#18: reverting any swept site to its `(h - x) * 0.5` origin re-REDs its
//! row here.

#![forbid(unsafe_code)]

#[path = "../support/toast_fixture.rs"]
mod toast_fixture;

use std::rc::Rc;
use std::time::{Duration, Instant};

use openapp_geo::{Point, Rect, Size};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::Painter;
use openapp_platform::WindowId;
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::Theme;
use openapp_widget::{Runtime, Styled as _, Widget};
use openapp_widgets::{
    avatar, badge, button, chip, column, combobox, container, dropdown, menu_button,
    notification_banner, row, segmented_control, spacer, toggle_button, Severity, Toast,
    ToastQueue,
};

#[allow(unused_imports)]
use crate::common;
use crate::style_support::scan;
use common::on_main;

const VIEW: Size = Size {
    width: 360.0,
    height: 160.0,
};

/// Three cap-height glyphs: no descender, no x-height-only letter — the ink
/// box IS the cap band.
const LABEL: &str = "HX8";

// ─────────────────────────────────────────────────────────────────────────────
// The raster oracle
// ─────────────────────────────────────────────────────────────────────────────

struct Raster {
    w: usize,
    px: Vec<u8>,
}

impl Raster {
    fn at(&self, x: usize, y: usize) -> [f32; 3] {
        let i = (y * self.w + x) * 4;
        [
            self.px[i] as f32,
            self.px[i + 1] as f32,
            self.px[i + 2] as f32,
        ]
    }
}

/// `Widget::type_name` with the module path and generics stripped.
fn short(t: &str) -> &str {
    let b = t.split('<').next().unwrap_or(t);
    b.rsplit("::").next().unwrap_or(b)
}

/// Mount `build` alone in a definite frame, paint ONE frame into a real Skia
/// raster at `scale`, and return the raster plus the widget's own bounds (from
/// the live hit tree, so the arm never guesses geometry).
fn render(build: fn() -> Box<dyn Widget>, ty: &str, scale: f32) -> (Raster, Rect) {
    openapp_text::install_default_text_model_registry_factory();
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    let mut rt = Runtime::new(WindowId::MAIN);
    rt.subscribe_theme(Signal::new(Theme::light()));
    rt.bind_window_sink(std::rc::Rc::new(
        openapp_widgets_testkit::RecordingWindowSink::with_scale_provider(Rc::new(move || scale)),
    ));
    let root = rt.scope_run(|| -> Box<dyn Widget> {
        // Hug the fixture in both axes: a `column` child would stretch it.
        Box::new(
            column()
                .child(
                    container()
                        .padding(openapp_geo::Insets::uniform(20.0))
                        .body(
                            row()
                                .child(column().child(build()).child(spacer()))
                                .child(spacer()),
                        ),
                )
                .child(spacer()),
        )
    });
    let (id, _) = rt.insert_dyn_scoped(root);
    rt.set_root(id);
    let _ = rt.advance_animations(Duration::from_millis(800));
    SignalRuntime::flush();
    let (w, h) = ((VIEW.width * scale) as i32, (VIEW.height * scale) as i32);
    let info = skia_safe::ImageInfo::new(
        (w, h),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("test surface");
    surface.canvas().clear(skia_safe::Color::WHITE);
    surface.canvas().scale((scale, scale));
    let mut painter = build_test_painter(surface);
    rt.tick(&[], VIEW, &mut painter as &mut dyn Painter);
    let mut rect = None;
    'probe: for y in (2..VIEW.height as i32).step_by(2) {
        for x in (2..VIEW.width as i32).step_by(2) {
            let hit = rt.hit_chain(Point::new(x as f32, y as f32));
            if let Some(e) = hit.into_iter().find(|e| short(e.type_name) == ty) {
                rect = Some(e.bounds);
                break 'probe;
            }
        }
    }
    let rect = rect.unwrap_or_else(|| panic!("{ty} never appears in the hit tree"));
    let mut surface = drain_test_painter(painter).expect("test-mode painter yields surface");
    let mut px = vec![0u8; (w * h * 4) as usize];
    assert!(surface.read_pixels(&info, &mut px, (w * 4) as usize, (0, 0)));
    (Raster { w: w as usize, px }, rect)
}

/// The label ink's vertical centre minus the box's vertical centre, in DEVICE
/// px (negative = the label rides high).
///
/// `region` is the window of the widget's own box that holds the label and
/// nothing else (logical, relative to the box origin); `fill_at` samples the
/// ground the label is painted on, so the oracle needs no colour constant: a
/// pixel counts as ink by how far it departs from that ground, normalised
/// against the strongest departure in the window. The first and last ink rows
/// contribute their coverage as a sub-pixel edge, so the estimate is finer
/// than the device grid.
///
/// `None` when the window holds no ink at all — a label that is never painted.
fn ink_offset(
    r: &Raster,
    rect: Rect,
    scale: f32,
    region: (f32, f32, f32, f32),
    fill_at: (f32, f32),
) -> Option<f32> {
    let d = |v: f32| (v * scale) as usize;
    let ground = r.at(d(rect.origin.x + fill_at.0), d(rect.origin.y + fill_at.1));
    let (x0, y0, x1, y1) = (
        d(rect.origin.x + region.0),
        d(rect.origin.y + region.1),
        d(rect.origin.x + region.2),
        d(rect.origin.y + region.3),
    );
    let diff = |x: usize, y: usize| {
        let p = r.at(x, y);
        (0..3).map(|c| (p[c] - ground[c]).abs()).fold(0.0, f32::max)
    };
    let max = (y0..y1)
        .flat_map(|y| (x0..x1).map(move |x| (x, y)))
        .map(|(x, y)| diff(x, y))
        .fold(0.0, f32::max);
    // Nothing in the window departs from the ground: no ink was painted.
    if max < 8.0 {
        return None;
    }
    let rows: Vec<f32> = (y0..y1)
        .map(|y| (x0..x1).map(|x| diff(x, y) / max).fold(0.0, f32::max))
        .collect();
    let first = rows.iter().position(|v| *v > 0.1)?;
    let last = rows.iter().rposition(|v| *v > 0.1)?;
    let top = (y0 + first) as f32 + 1.0 - rows[first].min(1.0);
    let bottom = (y0 + last) as f32 + rows[last].min(1.0);
    Some((top + bottom) * 0.5 - (rect.origin.y + rect.size.height * 0.5) * scale)
}

// ─────────────────────────────────────────────────────────────────────────────
// The cases
// ─────────────────────────────────────────────────────────────────────────────

/// A mounted label case: how to build it, how to find it, the window its label
/// lives in and where to sample the ground under that label.
struct LabelCase {
    name: &'static str,
    type_name: &'static str,
    build: fn() -> Box<dyn Widget>,
    /// `(x0, y0, x1, y1)` inside the widget's box, logical, box-relative.
    region: fn(Rect) -> (f32, f32, f32, f32),
    /// A point on the label's own ground, logical, box-relative.
    ground: fn(Rect) -> (f32, f32),
}

fn cases() -> Vec<LabelCase> {
    vec![
        LabelCase {
            name: "Button",
            type_name: "Button",
            build: || Box::new(button(LABEL)),
            region: |r| (4.0, 2.0, r.size.width - 4.0, r.size.height - 2.0),
            ground: |_| (3.0, 3.0),
        },
        LabelCase {
            name: "ToggleButton",
            type_name: "ToggleButton",
            build: || Box::new(toggle_button(LABEL, Signal::new(false))),
            region: |r| (4.0, 2.0, r.size.width - 4.0, r.size.height - 2.0),
            ground: |_| (3.0, 3.0),
        },
        LabelCase {
            name: "SegmentedControl",
            type_name: "SegmentedControl",
            build: || {
                Box::new(
                    segmented_control(Signal::new(0u8))
                        .segment(0, LABEL)
                        .segment(1, "AB"),
                )
            },
            // The first segment only — the second carries its own label.
            region: |r| (6.0, 3.0, r.size.width * 0.5 - 6.0, r.size.height - 3.0),
            ground: |r| (4.0, r.size.height * 0.5),
        },
        LabelCase {
            name: "Dropdown trigger",
            type_name: "Dropdown",
            build: || Box::new(dropdown(Signal::new(0u16)).options(vec![(0u16, LABEL.into())])),
            // Left of the disclosure chevron.
            region: |r| (4.0, 3.0, r.size.width - 30.0, r.size.height - 3.0),
            ground: |_| (3.0, 3.0),
        },
        LabelCase {
            name: "Combobox input",
            type_name: "Combobox",
            build: || Box::new(combobox::<String>(Signal::new(LABEL.to_string()))),
            region: |r| (4.0, 3.0, r.size.width - 30.0, r.size.height - 3.0),
            ground: |_| (3.0, 3.0),
        },
        LabelCase {
            name: "MenuButton trigger",
            type_name: "MenuButton",
            build: || {
                Box::new(menu_button(MenuDef::new(
                    LABEL,
                    vec![MenuItem::item("One", None, "u48.fixture.crates.openapp-widgets.tests.conf_5.conf_style_label_centring.rs:275", openapp_signals::Event::new())],
                )))
            },
            region: |r| (4.0, 3.0, r.size.width - 24.0, r.size.height - 3.0),
            ground: |_| (3.0, 3.0),
        },
        LabelCase {
            name: "Avatar initials",
            type_name: "Avatar",
            // Two cap-height initials, inside the disc.
            build: || Box::new(avatar("Hx Xy")),
            region: |r| {
                (
                    r.size.width * 0.25,
                    r.size.height * 0.15,
                    r.size.width * 0.75,
                    r.size.height * 0.85,
                )
            },
            ground: |r| (r.size.width * 0.5, r.size.height * 0.12),
        },
        LabelCase {
            name: "NotificationBanner",
            type_name: "NotificationBanner",
            build: || {
                Box::new(
                    notification_banner(LABEL)
                        .level(Severity::Info)
                        .visible(Signal::new(true)),
                )
            },
            region: |r| (6.0, 3.0, r.size.width - 6.0, r.size.height - 3.0),
            ground: |r| (r.size.width - 6.0, r.size.height * 0.5),
        },
        // The two badge-chip-styled widgets already centre through the helper:
        // they are the arm's GREEN polarity, so a regression in the helper
        // itself shows up here and not only in the offenders' rows.
        LabelCase {
            name: "Chip",
            type_name: "Chip",
            build: || Box::new(chip(LABEL.to_string())),
            region: |r| (6.0, 2.0, r.size.width - 6.0, r.size.height - 2.0),
            ground: |_| (2.0, 2.0),
        },
        LabelCase {
            name: "Badge count",
            type_name: "Badge",
            build: || Box::new(badge(888u32)),
            region: |r| (3.0, 1.0, r.size.width - 3.0, r.size.height - 1.0),
            ground: |r| (r.size.width * 0.5, 1.5),
        },
    ]
}

/// Skia paints a line on a baseline rounded to a whole LOGICAL px, so the cap
/// band's centre is quantised to half a logical px at any scale; `0.15` is the
/// sub-pixel edge estimate's own slack.
fn tolerance(scale: f32) -> f32 {
    0.5 * scale + 0.15
}

#[test]
fn every_control_label_sits_on_its_box_centre() {
    on_main(|| {
        let mut offenders = Vec::new();
        for case in cases() {
            for scale in [1.0f32, 2.0] {
                let (raster, rect) = render(case.build, case.type_name, scale);
                match ink_offset(
                    &raster,
                    rect,
                    scale,
                    (case.region)(rect),
                    (case.ground)(rect),
                ) {
                    None => offenders.push(format!(
                        "{} @{scale}×: NO label ink inside its own box {:?} — the widget \
                         paints no text at all",
                        case.name, rect
                    )),
                    Some(dy) if dy.abs() > tolerance(scale) => offenders.push(format!(
                        "{} @{scale}×: the label's ink centre is {dy:+.2} device px off the \
                         box centre (tolerance ±{:.2}) — it rides {}",
                        case.name,
                        tolerance(scale),
                        if dy < 0.0 { "HIGH" } else { "LOW" },
                    )),
                    Some(_) => {}
                }
            }
        }
        assert!(
            offenders.is_empty(),
            "a control label centres on its CAP BAND, which is the middle of its box \
             (w3-06: every origin through `Paragraph::origin_in`):\n  {}",
            offenders.join("\n  ")
        );
    });
}

/// Mount the ordinary Toast pill through the shared real-WidgetApp fixture.
/// The unchanged raster oracle finds its actual painted severity fill.
#[test]
fn a_toast_paints_its_message_on_the_pill_centre() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let mut offenders = Vec::new();
        for scale in [1.0f32, 2.0] {
            openapp_widget::animation::set_reduce_motion_for_test(true);
            let theme = Theme::light();
            let queue = ToastQueue::new();
            queue.set_viewport_size(VIEW);
            queue.push_at(Toast::info(LABEL), Instant::now());
            let mut mounted = toast_fixture::ToastFixture::new(
                queue,
                Rect {
                    origin: Point::ZERO,
                    size: VIEW,
                },
                &theme,
            );
            mounted.direction(openapp_geo::LayoutDirection::Ltr);
            mounted.runtime_mut().bind_window_sink(std::rc::Rc::new(
                openapp_widgets_testkit::RecordingWindowSink::with_scale_provider(Rc::new(
                    move || scale,
                )),
            ));
            mounted.advance_animation(Duration::from_millis(400));
            let (w, h) = ((VIEW.width * scale) as i32, (VIEW.height * scale) as i32);
            let info = skia_safe::ImageInfo::new(
                (w, h),
                skia_safe::ColorType::RGBA8888,
                skia_safe::AlphaType::Premul,
                None,
            );
            let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("surface");
            surface.canvas().clear(skia_safe::Color::WHITE);
            surface.canvas().scale((scale, scale));
            let mut painter = build_test_painter(surface);
            mounted.draw(&mut painter as &mut dyn Painter);
            let mut surface = drain_test_painter(painter).expect("surface");
            let mut px = vec![0u8; (w * h * 4) as usize];
            assert!(surface.read_pixels(&info, &mut px, (w * 4) as usize, (0, 0)));
            let raster = Raster { w: w as usize, px };
            // The pill: every pixel of the Info fill.
            let want = theme.info;
            let is_fill = |x: usize, y: usize| {
                let p = raster.at(x, y);
                (p[0] - want.r() as f32).abs() < 3.0
                    && (p[1] - want.g() as f32).abs() < 3.0
                    && (p[2] - want.b() as f32).abs() < 3.0
            };
            let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0usize, 0usize);
            for y in 0..h as usize {
                for x in 0..w as usize {
                    if is_fill(x, y) {
                        x0 = x0.min(x);
                        y0 = y0.min(y);
                        x1 = x1.max(x);
                        y1 = y1.max(y);
                    }
                }
            }
            assert!(x0 != usize::MAX, "@{scale}×: no toast pill was painted");
            let rect = Rect {
                origin: Point::new(x0 as f32 / scale, y0 as f32 / scale),
                size: Size {
                    width: (x1 - x0 + 1) as f32 / scale,
                    height: (y1 - y0 + 1) as f32 / scale,
                },
            };
            // Right of the kind strip, left of the trailing chrome.
            let region = (14.0, 3.0, rect.size.width * 0.6, rect.size.height - 3.0);
            let ground = (rect.size.width - 10.0, rect.size.height * 0.5);
            match ink_offset(&raster, rect, scale, region, ground) {
                None => offenders.push(format!(
                    "@{scale}×: the toast pill {rect:?} carries NO message ink — the message \
                     is announced to assistive technology and never painted"
                )),
                Some(dy) if dy.abs() > tolerance(scale) => offenders.push(format!(
                    "@{scale}×: the message ink centre is {dy:+.2} device px off the pill \
                     centre (tolerance ±{:.2})",
                    tolerance(scale)
                )),
                Some(_) => {}
            }
        }
        assert!(
            offenders.is_empty(),
            "a Toast paints its message, centred on the pill:\n  {}",
            offenders.join("\n  ")
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────────
// The source arm
// ─────────────────────────────────────────────────────────────────────────────

/// Files whose paragraph draws are NOT centred control labels, with the reason.
/// Every paragraph draw in `openapp-widgets/src` is either placed through
/// `origin_in` or lives in a file listed here — a new draw site lands in
/// exactly one of the two sets, or this arm goes red.
const NOT_SWEPT: &[(&str, &str)] = &[
    (
        "code_area.rs",
        "editor content and model line numbers — LineShapeCache stamps Content and owns their fixed monospace line geometry",
    ),
    (
        "editor/paint.rs",
        "shared editor body text — the four model hosts pass prepared model line origins and their viewport scroll; this is not a boxed label",
    ),
    (
        "rich_text_area.rs",
        "editor body text — styled runs on the model's own line geometry",
    ),
    (
        "rich_text_field.rs",
        "editor body text — styled runs on the model's own line geometry",
    ),
    (
        "rich_doc_area/paint.rs",
        "document body text — paged layout owns every origin (page margins, \
         columns, embeds)",
    ),
    (
        "rich_doc_area/content.rs",
        "prepared document content — authored layout owns every origin (page margins, \
         columns, embeds)",
    ),
    (
        "text.rs",
        "the Text widget IS a paragraph in a box: it honours `.text_align` and \
         `.vertical_align` (its own axis property), not a control label's centre",
    ),
];

/// A paragraph draw, with the region of its ENCLOSING FUNCTION that could
/// have produced its origin: from the function's `fn` line down to the call.
/// A window of fixed size would not do — Button builds its label origin some
/// forty lines above the draw, with the whole icon arm in between.
fn draw_sites(code: &[(usize, String)], raw: &[&str]) -> Vec<(usize, String, String)> {
    let mut out = Vec::new();
    for (i, (line_no, code_line)) in code.iter().enumerate() {
        if !(code_line.contains("draw_paragraph(") || code_line.contains("draw_paragraph_cached("))
        {
            continue;
        }
        let from = code[..i]
            .iter()
            .rposition(|(_, c)| c.trim_start().starts_with("fn ") || c.contains(" fn "))
            .unwrap_or(0);
        let to = (i + 8).min(code.len());
        let window: String = code[from..to]
            .iter()
            .map(|(_, c)| c.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        // The site's own COMMENTS, which `production_lines` strips: a draw may
        // declare itself not a boxed label there.
        let lo = line_no.saturating_sub(6);
        let hi = (*line_no).min(raw.len());
        let marker: String = raw[lo..hi].join("\n");
        out.push((*line_no, window, marker));
    }
    out
}

/// A draw that declares itself NOT a label placed in a box, with its reason:
/// `// not-a-boxed-label: <why>` on or just above the call.
fn declared_not_a_label(marker: &str) -> Option<bool> {
    let (_, tail) = marker.split_once("not-a-boxed-label:")?;
    let reason = tail
        .lines()
        .next()
        .unwrap_or("")
        .trim()
        .trim_end_matches("—")
        .trim();
    Some(reason.len() >= 12)
}

/// The origin a draw site hands the painter must come FROM the helper: the
/// positive rule, so a neighbouring icon or swatch rect (placed by
/// `Alignment::resolve`, a different concern) never reads as an offender.
fn placed_by_the_helper(window: &str) -> bool {
    window.contains("origin_in(")
}

/// …and it must not then be nudged INTO PLACE: a halving ASSIGNED to the text
/// origin itself is hand-rolled centring wearing the helper's clothes. The
/// assignment's left side has to name the origin, so a neighbouring `let
/// icon_y = bounds.origin.y + (h - icon_box) * 0.5` — an icon rect, not a text
/// origin — is not mistaken for one. (A clamp, `origin.y.max(..)`, is not a
/// halving and stays allowed: several widgets fence a degenerate box that way.)
fn nudged_origin(window: &str) -> Option<String> {
    window
        .lines()
        .map(str::trim)
        .find(|l| {
            let Some((target, value)) = l.split_once('=') else {
                return false;
            };
            target.contains("origin") && (value.contains("* 0.5") || value.contains("/ 2.0"))
        })
        .map(str::to_string)
}

#[test]
fn no_paint_site_hand_rolls_a_label_origin() {
    let mut offenders = Vec::new();
    let mut seen_not_swept: Vec<&str> = Vec::new();
    for file in scan::all_source_files() {
        let text = std::fs::read_to_string(scan::widgets_src().join(&file))
            .unwrap_or_else(|e| panic!("read {file}: {e}"));
        let code = scan::production_lines(&text);
        let raw: Vec<&str> = text.lines().collect();
        let sites = draw_sites(&code, &raw);
        if sites.is_empty() {
            continue;
        }
        if let Some((name, _)) = NOT_SWEPT.iter().find(|(n, _)| *n == file) {
            seen_not_swept.push(name);
            continue;
        }
        for (line_no, window, marker) in sites {
            match declared_not_a_label(&marker) {
                Some(true) => continue,
                Some(false) => {
                    offenders.push(format!(
                        "{file}:{line_no}: the `not-a-boxed-label:` marker carries no reason \
                         worth reading — say what this draw places instead"
                    ));
                    continue;
                }
                None => {}
            }
            if !placed_by_the_helper(&window) {
                offenders.push(format!(
                    "{file}:{line_no}: this paragraph's origin does not come from \
                     `Paragraph::origin_in(area, TextBox::…, alignment)` — place it through the \
                     one helper, or declare it with a `// not-a-boxed-label: <reason>` marker \
                     (a whole file of body text goes in NOT_SWEPT)"
                ));
            } else if let Some(expr) = nudged_origin(&window) {
                offenders.push(format!(
                    "{file}:{line_no}: the placed origin is then nudged by hand — `{expr}`; the \
                     helper's answer is the origin"
                ));
            }
        }
    }
    // A NOT_SWEPT entry that no longer names a file with a paragraph draw is a
    // stale exemption: the roster must describe the crate as it is.
    for (name, _) in NOT_SWEPT {
        if !seen_not_swept.contains(name) {
            offenders.push(format!(
                "NOT_SWEPT lists `{name}`, which no longer holds a paragraph draw — drop the entry"
            ));
        }
    }
    assert!(
        offenders.is_empty(),
        "every paragraph draw is placed by the ONE helper, or is body text listed \
         with its reason (w3-06):\n  {}",
        offenders.join("\n  ")
    );
}
