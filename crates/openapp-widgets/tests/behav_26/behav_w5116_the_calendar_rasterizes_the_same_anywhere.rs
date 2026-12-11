//! **The calendar rasterizes the same wherever it sits** (card `w5-116`).
//!
//! A whole-pixel move of a CalendarView — a placement or a scroll — must not
//! change a single glyph of its month title, weekday names or day numbers. The
//! calendar centres its texts in cells of fractional width (a 300 px month is
//! seven cells of 42.857 px), so a text origin computed in WINDOW space picks
//! up a different floating-point fraction at every placement, and a glyph that
//! sits near a subpixel bin boundary rasterizes into the next bin: conf_4
//! caught "We" at x ≈ 139 against x ≈ 289 (81 pixels). The texts are placed in
//! the widget's LOCAL space, snapped to the device pixel grid, then moved to the
//! box's origin — the same raster at every whole-pixel placement.
//!
//! The sweep varies the subpixel phase on purpose: several whole-pixel
//! placements and one whole-pixel scroll, at 1× and 2×, left to right and right
//! to left (the mirrored x is the one most likely fractional). Each raster is
//! compared with the calendar's raster at the window origin.
//!
//! RED before the snap: the texts' origins were computed in window space.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{LayoutDirection, Rect, Size};
use openapp_platform::{headless::HeadlessHarness, WindowId};
use openapp_signals::Signal;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::Accessible as _;
use openapp_widgets::{calendar_view, column, container, row, spacer_of, CalendarDate};

use crate::common::on_main;

const WIN: Size = Size {
    width: 700.0,
    height: 520.0,
};
const BOX: Size = Size {
    width: 300.0,
    height: 200.0,
};

/// Whole-pixel placements of the calendar's box: `(x, y, scrolled)`. A
/// scrolled placement reaches its window position through a scroll area
/// scrolled by a whole number of pixels.
const PLACEMENTS: &[(f32, f32, bool)] = &[
    (1.0, 0.0, false),
    (3.0, 1.0, false),
    (7.0, 5.0, false),
    (150.0, 110.0, false),
    (289.0, 37.0, false),
    (150.0, 110.0, true),
];

/// Pixels whose per-channel difference sums above this count as differing
/// (antialiasing noise stays below; a glyph moved by a subpixel bin does not).
const CHANNEL_SUM: u32 = 24;

const SCROLL: f32 = 37.0;

fn mount(
    x: f32,
    y: f32,
    scrolled: bool,
    scale: f32,
    direction: LayoutDirection,
) -> HeadlessHarness<WidgetApp> {
    let controller = openapp_widgets::ScrollController::new();
    let scroller = controller.clone();
    let app = WidgetApp::new(move || {
        let calendar = container().width(BOX.width).height(BOX.height).body(
            calendar_view(Signal::new(CalendarDate::from_ymd(2026, 1, 15)))
                .accessibility_label("the calendar"),
        );
        let placed = column()
            .child(spacer_of(if scrolled { SCROLL + y } else { y }))
            .child(row().child(spacer_of(x)).child(calendar));
        if scrolled {
            WidgetApp::root(
                openapp_widgets::scroll_area(placed.child(spacer_of(WIN.height)))
                    .with_controller(scroller.clone()),
            )
        } else {
            WidgetApp::root(placed)
        }
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        let __w606_mount_scale = scale;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .scale_factor(__w606_mount_scale)
            .unpainted()
            .install(__w606_mount_app)
    };
    h.app_mut().set_layout_direction(WindowId::MAIN, direction);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    if scrolled {
        controller
            .scroll_to(openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, SCROLL));
    }
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

/// The calendar's committed rect in window space, and its pixels (RGBA, row
/// by row, at the device scale).
fn raster(h: &mut HeadlessHarness<WidgetApp>, scale: f32) -> (Rect, Vec<[u8; 4]>) {
    let r = h
        .find(openapp_platform::query::Query::label("the calendar"))
        .unique_ax()
        .and_then(|hit| hit.bounds)
        .expect("the calendar publishes its bounds");
    let (w, ph) = h.physical_size();
    let fb = h.framebuffer_rgba();
    let (x0, y0) = (
        (r.origin.x * scale).round() as usize,
        (r.origin.y * scale).round() as usize,
    );
    let (bw, bh) = (
        (r.size.width * scale).round() as usize,
        (r.size.height * scale).round() as usize,
    );
    assert!(
        x0 + bw <= w as usize && y0 + bh <= ph as usize,
        "the calendar at {r:?} lies inside the window"
    );
    let mut out = Vec::with_capacity(bw * bh);
    for y in y0..y0 + bh {
        for x in x0..x0 + bw {
            let o = (y * w as usize + x) * 4;
            out.push([fb[o], fb[o + 1], fb[o + 2], fb[o + 3]]);
        }
    }
    (r, out)
}

/// The calendar's band a differing pixel row falls in: its eight rows are the
/// title, the weekday names and six weeks of day numbers.
fn band(row_px: usize, height_px: usize) -> &'static str {
    match row_px * 8 / height_px.max(1) {
        0 => "the month title",
        1 => "the weekday names",
        _ => "the day numbers",
    }
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=a CalendarView's month title, weekday names and day numbers rasterize identically at every whole-pixel placement and after a whole-pixel scroll, at 1× and 2×, LTR and RTL — its text origins are snapped to the device grid in local space
#[test]
fn the_calendar_rasterizes_the_same_at_every_whole_pixel_placement() {
    on_main(|| {
        let mut failures = Vec::new();
        for scale in [1.0_f32, 2.0] {
            for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
                let (origin_rect, origin) =
                    raster(&mut mount(0.0, 0.0, false, scale, direction), scale);
                let width_px = (origin_rect.size.width * scale).round() as usize;
                let height_px = (origin_rect.size.height * scale).round() as usize;
                for &(x, y, scrolled) in PLACEMENTS {
                    let (rect, pixels) =
                        raster(&mut mount(x, y, scrolled, scale, direction), scale);
                    if pixels.len() != origin.len() {
                        failures.push(format!("{direction:?} @{scale}×: at {rect:?} the calendar is not the size it is at the origin ({origin_rect:?})"));
                        continue;
                    }
                    let mut bands: Vec<&str> = Vec::new();
                    let mut count = 0;
                    let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
                    for (i, (a, b)) in origin.iter().zip(&pixels).enumerate() {
                        let sum: u32 = a
                            .iter()
                            .zip(b.iter())
                            .map(|(s, t)| s.abs_diff(*t) as u32)
                            .sum();
                        if sum > CHANNEL_SUM {
                            count += 1;
                            let (px, py) = (i % width_px.max(1), i / width_px.max(1));
                            (x0, y0, x1, y1) = (x0.min(px), y0.min(py), x1.max(px), y1.max(py));
                            let name = band(py, height_px);
                            if !bands.contains(&name) {
                                bands.push(name);
                            }
                        }
                    }
                    if count > 0 {
                        let how = if scrolled {
                            format!("scrolled by {SCROLL} px to +({x}, {y})")
                        } else {
                            format!("placed at +({x}, {y})")
                        };
                        failures.push(format!(
                            "{direction:?} @{scale}×: {how}, {count} pixels of {} differ from the origin placement's \
                             (device pixels ({x0}, {y0})–({x1}, {y1}) of the calendar)",
                            bands.join(" and ")
                        ));
                    }
                }
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-116 subpixel phase]\n{}",
            failures.join("\n")
        );
    });
}
