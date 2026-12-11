//! **TextArea `vertical_align` — REAL rendered-pixel framedump confirmation.**
//!
//! The `behav_text_area_vertical_align` witnesses assert the paint ORIGIN via a
//! `MockPainter` (geometry). This test renders a real `TextArea` through the
//! Skia pipeline in a box much taller than one line and reads the ACTUAL
//! rendered glyph pixels: a single line of "Hello" must land in the vertical
//! band the alignment dictates —
//!
//! * `Top`    → ink in the TOP band, middle + bottom empty (the historical look);
//! * `Center` → ink in the MIDDLE band, top + bottom empty;
//! * `Bottom` → ink in the BOTTOM band, top + middle empty.
//!
//! Each arm also dumps a PNG (unconditionally) so the frame can be eyeballed.
//! Band-aid-immune: the assertions read real non-background pixels in bands keyed
//! off the widget's committed bounds, not a flag or an op-stream shape.

#[allow(unused_imports)]
use crate::common;

use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_text::caret::install_default_text_model_registry_factory;
use openapp_text::EditHistory;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{column, container, text_area, TextArea, TextAreaHandle, VerticalAlign};

const WINDOW_SIZE: Size = Size {
    width: 640.0,
    height: 400.0,
};

/// Light-theme window-clear color (platform default) — the "background".
const WINDOW_CLEAR: [u8; 4] = [0xF5, 0xF5, 0xF7, 0xFF];

/// The editor well: 300 wide, 120 tall — a one-line body has ~100px of vertical
/// slack, so `Top` / `Center` / `Bottom` land in cleanly-separated bands.
const WELL_W: f32 = 300.0;
const WELL_H: f32 = 120.0;

/// Build a `WidgetApp` whose root is a `TextArea` (with `valign`) in a fixed
/// well, seeded with `body` via its handle.
fn build_app(
    valign: VerticalAlign,
    body: &str,
) -> (
    WidgetApp,
    TextAreaHandle<EditHistory<openapp_text::GapBuffer>>,
) {
    install_default_text_model_registry_factory();
    let model = EditHistory::new(openapp_text::GapBuffer::from(body));
    let builder = text_area(model).vertical_align(valign);
    let handle = builder.handle();
    let area: TextArea<EditHistory<openapp_text::GapBuffer>> = builder.build();
    let well = openapp_widget::build_arena::paint_build(|| {
        container().width(WELL_W).height(WELL_H).body(area)
    });
    let root = || WidgetApp::root(column().child(well));
    (WidgetApp::new_once(root), handle)
}

fn bounds_of(
    h: &mut HeadlessHarness<WidgetApp>,
    id: openapp_widget::WidgetId,
) -> openapp_geo::Rect {
    h.widget_bounds(id).expect("widget has committed bounds")
}

/// Ink count in the horizontal band `[y_lo, y_hi)` (logical, relative to the
/// area top) across the left part of the area (where a left-aligned "Hello"
/// sits), in REAL rendered pixels.
#[allow(clippy::too_many_arguments)]
fn band_ink(
    h: &mut HeadlessHarness<WidgetApp>,
    rect: openapp_geo::Rect,
    scale: f32,
    y_lo: f32,
    y_hi: f32,
) -> u32 {
    let x0 = ((rect.origin.x + 2.0) * scale) as u32;
    // "Hello" at 14px is ~40px wide; sample a generous left slice.
    let x1 = ((rect.origin.x + 130.0) * scale).ceil() as u32;
    let py0 = ((rect.origin.y + y_lo) * scale) as u32;
    let py1 = ((rect.origin.y + y_hi) * scale).ceil() as u32;
    h.count_non_background_pixels(x0, py0, x1, py1, WINDOW_CLEAR, 40)
}

/// Render "Hello" in a 120px-tall area with `valign`, dump the frame, and return
/// `(top_band, mid_band, bottom_band)` ink counts.
fn render_and_measure(valign: VerticalAlign, png_name: &str) -> (u32, u32, u32) {
    let (app, handle) = build_app(valign, "Hello");
    let mut h = HeadlessHarness::new(app, WINDOW_SIZE);
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let id = handle.widget_id().expect("area id after first layout");
    let rect = bounds_of(&mut h, id);
    let scale = h.physical_size().0 as f32 / WINDOW_SIZE.width;

    openapp_widgets_testkit::dump(
        &mut h,
        &format!(
            "framedump_text_area_vertical_align/{}",
            png_name.trim_end_matches(".png")
        ),
    )
    .expect("scenario dump");

    // Three cleanly-separated bands over the 120px well.
    let top = band_ink(&mut h, rect, scale, 2.0, 40.0);
    let mid = band_ink(&mut h, rect, scale, 42.0, 80.0);
    let bot = band_ink(&mut h, rect, scale, 82.0, 118.0);
    eprintln!("[TA-valign-frame] {valign:?}: top={top} mid={mid} bot={bot} (rect={rect:?})");
    (top, mid, bot)
}

#[test]
fn top_inks_the_top_band() {
    common::on_main(|| {
        let (top, mid, bot) = render_and_measure(VerticalAlign::Top, "valign_top.png");
        assert!(
            top > 20,
            "Top: expected glyph ink in the TOP band, got {top}px"
        );
        assert!(mid < 10, "Top: middle band must be empty, got {mid}px");
        assert!(bot < 10, "Top: bottom band must be empty, got {bot}px");
    });
}

#[test]
fn center_inks_the_middle_band() {
    common::on_main(|| {
        let (top, mid, bot) = render_and_measure(VerticalAlign::Center, "valign_center.png");
        assert!(
            mid > 20,
            "Center: expected glyph ink in the MIDDLE band, got {mid}px — the line \
             did not drop to the vertical center of the tall box."
        );
        assert!(
            top < 10,
            "Center: the TOP band must be empty (the line moved off the top), got {top}px"
        );
        assert!(bot < 10, "Center: bottom band must be empty, got {bot}px");
    });
}

#[test]
fn bottom_inks_the_bottom_band() {
    common::on_main(|| {
        let (top, mid, bot) = render_and_measure(VerticalAlign::Bottom, "valign_bottom.png");
        assert!(
            bot > 20,
            "Bottom: expected glyph ink in the BOTTOM band, got {bot}px"
        );
        assert!(top < 10, "Bottom: top band must be empty, got {top}px");
        assert!(mid < 10, "Bottom: middle band must be empty, got {mid}px");
    });
}
