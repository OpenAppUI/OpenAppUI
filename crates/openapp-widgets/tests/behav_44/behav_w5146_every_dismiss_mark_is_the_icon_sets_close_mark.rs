//! **Every dismiss mark is the icon set's close mark** (card `w5-146`).
//!
//! Four widgets offer a dismiss affordance: NotificationBanner
//! (`.dismissible`), TabPanel (`.closable`), Chip (`.removable`) and the
//! FindBar's close. TabPanel and Chip drew the icon set's
//! `OpenIcon::CloseX`; the banner drew two hand-made bars UPRIGHT — a "+" —
//! and the FindBar its own crossed strokes. One mark, one source: every
//! dismiss affordance draws `OpenIcon::CloseX` through the shared glyph path.
//!
//! Roster leg (behavioural). Each affordance is painted twice at fixed bounds
//! in both directions: into a `MockPainter` (the icon's destination rect) and
//! into a Skia raster (the pixels there).
//! - The affordance draws its mark as icon IMAGES, one per mark (the banner, a
//!   tab strip, a chip: painted with the affordance on and off; the FindBar,
//!   whose close is always there: one image inside its Close region). A plate
//!   behind the mark (the Chip's disc) is chrome, not a mark; a hand-drawn
//!   mark is pinned by the source arm.
//! - The ink inside each mark's image rect is a DIAGONAL cross: its ink on the
//!   two diagonals outweighs its ink on the two axes — an "×", not a "+".
//!
//! Source arm (AP#15, source presence). The roster is closed: every
//! `pub fn dismissible|closable|removable` builder in openapp-widgets belongs
//! to a roster widget, and no hand-drawn close mark survives (the FindBar's
//! `fn draw_cross`, the banner's `h_bar` / `v_bar`).
//!
//! RED before the card: the banner adds no image (two `FillRect` bars); the
//! FindBar's Close region holds no image; both hand-drawn marks are in the
//! source.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::space::{Committed, Window};
use openapp_geo::{LayoutDirection, WidgetId};
type Rect = openapp_geo::space::Rect<Committed>;
use crate::findbar_fixture;
use findbar_fixture::FindBarFixture;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::Signal;
use openapp_widget::{FindBarRegion, Renderable, Widget, WidgetArena};
use openapp_widgets::{container, find_bar, notification_banner, tab_panel, Chip};

use openapp_widgets_testkit::on_main;

const DIRECTIONS: [LayoutDirection; 2] = [LayoutDirection::Ltr, LayoutDirection::Rtl];

/// Lay out `w` at `bounds` and paint it into `painter` in `direction`.
fn paint_widget<W: Renderable + Widget>(
    w: &mut W,
    bounds: Rect,
    direction: LayoutDirection,
    painter: &mut dyn Painter,
) {
    let fixture = openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light());
    let _style = fixture.computed_style().clone();
    // The prepared geometry (tab headers, close cells) the paint reads — bound
    // once, then prepared again in the PAINT's direction (the testkit prepares
    // left to right; a mounted widget prepares in its window's direction, and
    // TabPanel mirrors its headers and close cells there).
    let mut geometry = openapp_widgets_testkit::FixtureGeometry::default();
    let arena = WidgetArena::new();
    let id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    let app_theme = std::rc::Rc::new(openapp_style::Theme::light());
    let theme = openapp_style::ComputedStyle::from_theme(&app_theme);
    geometry.publish_with_theme(
        w,
        bounds,
        theme.clone(),
        app_theme.clone(),
        direction,
        openapp_widgets_testkit::produced_pseudo_state(w),
    );
    openapp_signals::SignalRuntime::settle_derived();
    // Isolated own-node canvas, explicitly declared in native coordinates.
    let viewport = openapp_geo::space::Rect::<Window>::new(
        bounds.origin.x,
        bounds.origin.y,
        bounds.size.width,
        bounds.size.height,
    );
    openapp_widget::GeometryCtx::new_detached(
        &theme, &app_theme, &arena, id, viewport, 1.0, direction,
    )
    .prepare_detached(w, bounds);
    let mut ctx = fixture
        .clone()
        .scale_factor(1.0)
        .direction(direction)
        .context(painter, id, &arena);
    geometry.paint_body(&mut ctx, w);
}

/// One roster row: its name, its bounds, and a painter of the widget with the
/// affordance ON (`true`) or OFF (`false`).
struct Row {
    name: &'static str,
    bounds: Rect,
    /// Marks the affordance adds (one per tab for a tab strip).
    marks: usize,
    paint: fn(bool, Rect, LayoutDirection, &mut dyn Painter),
}

fn banner(on: bool, b: Rect, d: LayoutDirection, p: &mut dyn Painter) {
    let mut w = notification_banner("You have unsaved changes.")
        .visible(Signal::new(true))
        .dismissible(on);
    paint_widget(&mut w, b, d, p);
}

fn banner_with_action(on: bool, b: Rect, d: LayoutDirection, p: &mut dyn Painter) {
    let mut w = notification_banner("You have unsaved changes.")
        .visible(Signal::new(true))
        .action("Undo")
        .dismissible(on);
    paint_widget(&mut w, b, d, p);
}

fn tabs(on: bool, b: Rect, d: LayoutDirection, p: &mut dyn Painter) {
    let mut w = openapp_widget::build_arena::paint_build(|| {
        tab_panel(Signal::new(0usize))
            .closable(on)
            .tab(0usize, "Notes", container())
            .tab(1usize, "Tasks", container())
    });
    paint_widget(&mut w, b, d, p);
}

fn chip(on: bool, b: Rect, d: LayoutDirection, p: &mut dyn Painter) {
    let mut w = Chip::new("urgent").removable(on);
    paint_widget(&mut w, b, d, p);
}

fn roster() -> Vec<Row> {
    vec![
        Row {
            name: "NotificationBanner",
            bounds: Rect::new(0.0, 0.0, 360.0, 56.0),
            marks: 1,
            paint: banner,
        },
        Row {
            name: "NotificationBanner with an action",
            bounds: Rect::new(0.0, 0.0, 360.0, 56.0),
            marks: 1,
            paint: banner_with_action,
        },
        Row {
            name: "TabPanel (2 tabs)",
            bounds: Rect::new(0.0, 0.0, 360.0, 120.0),
            marks: 2,
            paint: tabs,
        },
        Row {
            name: "Chip",
            bounds: Rect::new(0.0, 0.0, 160.0, 40.0),
            marks: 1,
            paint: chip,
        },
    ]
}

const FIND_VIEW: Rect = Rect::new(0.0, 0.0, 640.0, 120.0);

fn mock(paint: impl FnOnce(&mut dyn Painter)) -> MockPainter {
    let mut m = MockPainter::new();
    paint(&mut m);
    m
}

/// The image rects of `on` that `off` does not have (the affordance's marks).
fn new_images(on: &MockPainter, off: &MockPainter) -> Vec<Rect> {
    let same = |a: &Rect, b: &Rect| {
        (a.origin.x - b.origin.x).abs() < 0.5
            && (a.origin.y - b.origin.y).abs() < 0.5
            && (a.size.width - b.size.width).abs() < 0.5
            && (a.size.height - b.size.height).abs() < 0.5
    };
    on.image_rects
        .iter()
        .filter(|r| !off.image_rects.iter().any(|o| same(o, r)))
        .copied()
        .collect()
}

/// A raster of `bounds` painted by `paint` over opaque white:
/// (width, height, RGBA rows).
fn raster(bounds: Rect, paint: impl FnOnce(&mut dyn Painter)) -> (i32, i32, Vec<u8>) {
    let surface = skia_safe::surfaces::raster_n32_premul((
        bounds.size.width as i32,
        bounds.size.height as i32,
    ))
    .expect("surface");
    let mut painter = openapp_paint::test_support::build_test_painter(surface);
    painter.fill_rect(bounds, &Paint::Solid(Color::rgba(0xFF, 0xFF, 0xFF, 0xFF)));
    paint(&mut painter);
    let mut surface =
        openapp_paint::test_support::drain_test_painter(painter).expect("the surface back");
    let f = openapp_widgets_testkit::focus_ring::read_rgba(&mut surface);
    (f.width, f.height, f.rgba)
}

/// The ink inside `r` on its two diagonals and on its two axes (the central
/// crossing excluded): the sum of each pixel's RGB distance from the pixel at
/// `r`'s corner.
fn diagonal_and_axis_ink(frame: &(i32, i32, Vec<u8>), r: Rect) -> (f32, f32) {
    let (w, h, rgba) = frame;
    let px = |x: i32, y: i32| -> [i32; 3] {
        let x = x.clamp(0, w - 1);
        let y = y.clamp(0, h - 1);
        let i = ((y * w + x) * 4) as usize;
        [rgba[i] as i32, rgba[i + 1] as i32, rgba[i + 2] as i32]
    };
    let bg = px(r.origin.x.floor() as i32, r.origin.y.floor() as i32);
    let side = r.size.width.min(r.size.height).max(1.0);
    let (cx, cy) = (
        r.origin.x + r.size.width * 0.5,
        r.origin.y + r.size.height * 0.5,
    );
    let (mut diag, mut axis) = (0.0f32, 0.0f32);
    for y in r.origin.y.floor() as i32..(r.origin.y + r.size.height).ceil() as i32 {
        for x in r.origin.x.floor() as i32..(r.origin.x + r.size.width).ceil() as i32 {
            let c = px(x, y);
            let ink = ((c[0] - bg[0]).abs() + (c[1] - bg[1]).abs() + (c[2] - bg[2]).abs()) as f32;
            let dx = ((x as f32 + 0.5) - cx).abs() / side;
            let dy = ((y as f32 + 0.5) - cy).abs() / side;
            if dx.max(dy) < 0.1 {
                continue;
            }
            if (dx - dy).abs() < 0.1 {
                diag += ink;
            } else if dx.min(dy) < 0.06 {
                axis += ink;
            }
        }
    }
    (diag, axis)
}

fn is_diagonal_cross(frame: &(i32, i32, Vec<u8>), r: Rect) -> Result<(), String> {
    let (diag, axis) = diagonal_and_axis_ink(frame, r);
    if diag > 0.0 && diag > 2.0 * axis {
        Ok(())
    } else {
        Err(format!("the ink in its rect {r:?} is not a diagonal cross: {diag:.0} on the diagonals, {axis:.0} on the axes"))
    }
}

// SEAM-TEST-TAXONOMY: cell=D7 × L5; kind=behavioural; mechanism=every dismiss affordance (NotificationBanner.dismissible, with and without an action; TabPanel.closable; Chip.removable; the FindBar's close) draws its mark as the icon set's close glyph — icon images, no hand-drawn fill — and the ink in each mark's rect is a DIAGONAL cross, both directions
#[test]
fn every_dismiss_affordance_draws_the_icon_sets_close_mark() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        // The FindBar's placeholder and counter keys resolve through a catalog.
        let i18n_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n");
        openapp_i18n::install_translator(std::rc::Rc::new(
            openapp_i18n::FluentTranslator::from_roots(&[openapp_geo::Locale::EN_US], &[i18n_dir])
                .expect("en-US catalog"),
        ));
        let mut failures = Vec::new();
        for d in DIRECTIONS {
            for row in roster() {
                let on = mock(|p| (row.paint)(true, row.bounds, d, p));
                let off = mock(|p| (row.paint)(false, row.bounds, d, p));
                let marks = new_images(&on, &off);
                if marks.len() != row.marks {
                    let bars = on
                        .calls
                        .iter()
                        .filter(|c| matches!(c, PaintCall::FillRect { .. }))
                        .count() as i64
                        - off
                            .calls
                            .iter()
                            .filter(|c| matches!(c, PaintCall::FillRect { .. }))
                            .count() as i64;
                    failures.push(format!(
                        "{} ({d:?}): the affordance adds {} icon image(s) (want {}); it adds {bars} FillRect(s)",
                        row.name,
                        marks.len(),
                        row.marks
                    ));
                    continue;
                }
                let frame = raster(row.bounds, |p| (row.paint)(true, row.bounds, d, p));
                for r in marks {
                    if let Err(e) = is_diagonal_cross(&frame, r) {
                        failures.push(format!("{} ({d:?}): {e}", row.name));
                    }
                }
            }
            // The FindBar: its close is always there — one image inside its
            // Close region.
            // One registered, prepared owner supplies both the regions and the
            // ink, keeping the one-image/diagonal oracle.
            let bar = FindBarFixture::new(find_bar().build(), FIND_VIEW);
            let close = bar
                .region_rect_for_test(d, FIND_VIEW, FindBarRegion::Close, false)
                .expect("the Close region");
            let m = mock(|p| bar.paint_in_direction(p, &openapp_style::Theme::light(), d));
            let inside: Vec<Rect> = m
                .image_rects
                .iter()
                .filter(|r| {
                    let (cx, cy) = (
                        r.origin.x + r.size.width * 0.5,
                        r.origin.y + r.size.height * 0.5,
                    );
                    cx >= close.origin.x
                        && cx <= close.origin.x + close.size.width
                        && cy >= close.origin.y
                        && cy <= close.origin.y + close.size.height
                })
                .copied()
                .collect();
            if inside.len() != 1 {
                failures.push(format!(
                    "FindBar ({d:?}): its Close region {close:?} holds {} icon image(s) (want 1)",
                    inside.len()
                ));
                continue;
            }
            let frame = raster(FIND_VIEW, |p| {
                bar.paint_in_direction(p, &openapp_style::Theme::light(), d)
            });
            if let Err(e) = is_diagonal_cross(&frame, inside[0]) {
                failures.push(format!("FindBar ({d:?}): {e}"));
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-146] a dismiss mark is not the icon set's close mark\n{}",
            failures.join("\n")
        );
    });
}

fn src(file: &str) -> String {
    std::fs::read_to_string(format!("{}/src/{file}", env!("CARGO_MANIFEST_DIR"))).expect(file)
}

fn rs_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for e in std::fs::read_dir(dir).expect("src dir") {
        let p = e.expect("entry").path();
        if p.is_dir() {
            rs_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// The roster's sources: the files whose dismiss builders the behaviour leg
/// drives.
const ROSTER_FILES: [&str; 3] = [
    "notification_banner.rs",
    "tab_panel.rs",
    "chip/chip_widget.rs",
];

// SEAM-TEST-TAXONOMY: cell=D7 × L1; kind=source-arm; mechanism=the dismiss roster is closed (every `pub fn dismissible|closable|removable` builder in openapp-widgets is a roster widget's) and no hand-drawn close mark survives (find_bar.rs `fn draw_cross`, notification_banner.rs `h_bar`/`v_bar`); every roster source and the FindBar name OpenIcon::CloseX
#[test]
fn no_hand_drawn_close_mark_survives_and_the_roster_is_closed() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut failures = Vec::new();
    let mut files = Vec::new();
    rs_files(&root, &mut files);
    files.sort();
    for f in files {
        let rel = f
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let s = std::fs::read_to_string(&f).expect("read");
        for builder in [
            "pub fn dismissible(",
            "pub fn closable(",
            "pub fn removable(",
        ] {
            if s.contains(builder) && !ROSTER_FILES.contains(&rel.as_str()) {
                failures.push(format!("{rel}: `{builder}` is a dismiss affordance outside the roster — add it to the behaviour leg"));
            }
        }
    }
    let find = src("find_bar.rs");
    if find.contains("fn draw_cross(") {
        failures.push("find_bar.rs: keeps its hand-drawn close mark `fn draw_cross`".to_owned());
    }
    let banner = src("notification_banner.rs");
    if banner.contains("h_bar") || banner.contains("v_bar") {
        failures.push(
            "notification_banner.rs: keeps its hand-drawn dismiss bars (`h_bar` / `v_bar`)"
                .to_owned(),
        );
    }
    for file in [
        "notification_banner.rs",
        "tab_panel.rs",
        "chip/chip_widget.rs",
        "find_bar.rs",
    ] {
        if !src(file).contains("OpenIcon::CloseX") {
            failures.push(format!("{file}: does not draw `OpenIcon::CloseX`"));
        }
    }
    assert!(
        failures.is_empty(),
        "[w5-146] a close mark is hand-drawn, or the dismiss roster is open\n{}",
        failures.join("\n")
    );
}
