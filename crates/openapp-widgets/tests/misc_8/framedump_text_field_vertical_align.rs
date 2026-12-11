//! **TextField `vertical_align` caret centering — REAL rendered-pixel framedump.**
//!
//! The `behav_text_field_vertical_align` witnesses assert the caret RECT via a
//! `MockPainter` (geometry). This test renders a real, FOCUSED `TextField` whose
//! box is stretched well past one row through the Skia pipeline and reads the
//! ACTUAL rendered caret pixels: the narrow caret bar's vertical extent must land
//! in the band the alignment dictates —
//!
//! * `Top`    → caret in the TOP band (historical top-anchored look);
//! * `Center` → caret VERTICALLY SYMMETRIC (equal air above and below — it does
//!              NOT ride the box bottom, the pre-fix defect);
//! * `Bottom` → caret bottom at the box bottom (minus pad).
//!
//! Each arm dumps a PNG (unconditionally) so the frame can be eyeballed and the
//! caret column vertically profiled. Band-aid-immune: the assertions read real
//! caret pixels — the caret column's min/max dark-pixel y — keyed off the
//! widget's committed bounds, not a flag or an op-stream shape.
//!
//! The field is EMPTY (no text, no placeholder) so the ONLY ink inside the pill
//! is the caret bar itself — a clean single column to profile. Per prior findings
//! a headless focus paints the caret at byte 0 (the left padding edge).

#[allow(unused_imports)]
use crate::common;

use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton};
use openapp_text::caret::install_default_text_model_registry_factory;
use openapp_text::EditHistory;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{column, text_field, TextField, TextFieldHandle, VerticalAlign};

const WINDOW_SIZE: Size = Size {
    width: 480.0,
    height: 240.0,
};

/// The field: 260 wide, stretched to 96 tall — one row (~27.6px) has ~68px of
/// vertical slack, so `Top` / `Center` / `Bottom` land in cleanly-separated bands.
const FIELD_W: f32 = 260.0;
const FIELD_H: f32 = 96.0;

/// `TextField::PADDING` (top/bottom = 4/4) mirrored for the caret-column x.
const PAD: f32 = 4.0 + openapp_style::stock_literals::TEXT_FIELD_BORDER_WIDTH;

/// Build a `WidgetApp` whose root is an EMPTY, box-stretched `TextField` (with
/// `valign`). Empty ⇒ the only ink in the pill is the focused caret bar.
fn build_app(
    valign: VerticalAlign,
) -> (
    WidgetApp,
    TextFieldHandle<EditHistory<openapp_text::GapBuffer>>,
) {
    install_default_text_model_registry_factory();
    let builder =
        text_field(EditHistory::new(openapp_text::GapBuffer::new())).vertical_align(valign);
    let handle = builder.handle();
    let field: TextField<EditHistory<openapp_text::GapBuffer>> =
        builder.build().width(FIELD_W).height(FIELD_H);
    let root = move || WidgetApp::root(column().child(field));
    (WidgetApp::new_once(root), handle)
}

fn bounds_of(
    h: &mut HeadlessHarness<WidgetApp>,
    id: openapp_widget::WidgetId,
) -> openapp_geo::Rect {
    h.widget_bounds(id).expect("widget has committed bounds")
}

/// Scan the caret column (a few physical px around the left-padding x where an
/// empty field's byte-0 caret sits) over the field's vertical extent, and return
/// the `(min_y, max_y)` LOGICAL y of the caret's dark pixels — the rendered
/// caret bar's vertical span. `None` if no caret ink was found.
fn caret_vertical_span(
    h: &mut HeadlessHarness<WidgetApp>,
    rect: openapp_geo::Rect,
    scale: f32,
) -> Option<(f32, f32)> {
    // The caret x for an empty field: text_origin.x = bounds.x + PADDING.left.
    let cx = ((rect.origin.x + 6.0 + openapp_style::stock_literals::TEXT_FIELD_BORDER_WIDTH)
        * scale)
        .round() as u32;
    let y0 = (rect.origin.y * scale).floor() as u32;
    let y1 = ((rect.origin.y + rect.size.height) * scale).ceil() as u32;
    let mut min_y: Option<u32> = None;
    let mut max_y: Option<u32> = None;
    for py in y0..y1 {
        // Sample a small horizontal window across the 1px-logical caret bar.
        let mut dark = false;
        for px in cx.saturating_sub(1)..=cx + 2 {
            let p = h.pixel_at(px, py);
            let lum = (u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2])) / 3;
            if lum < 110 {
                dark = true;
                break;
            }
        }
        if dark {
            min_y.get_or_insert(py);
            max_y = Some(py);
        }
    }
    match (min_y, max_y) {
        (Some(a), Some(b)) => Some((a as f32 / scale, b as f32 / scale)),
        _ => None,
    }
}

/// Render an empty FOCUSED field with `valign`, dump the frame, and return
/// `(rect, caret_min_y, caret_max_y)` in LOGICAL coords.
fn render_focused(valign: VerticalAlign, png_name: &str) -> (openapp_geo::Rect, f32, f32) {
    let (app, handle) = build_app(valign);
    let mut h = HeadlessHarness::new(app, WINDOW_SIZE);
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let id = handle.widget_id().expect("field id after first layout");
    let rect = bounds_of(&mut h, id);

    // Focus the field with a real click at its center so the caret paints.
    let center = openapp_geo::space::Point::new(
        rect.origin.x + rect.size.width / 2.0,
        rect.origin.y + rect.size.height / 2.0,
    );
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: center,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build(),
        );
        h.tick()
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: center,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let scale = h.physical_size().0 as f32 / WINDOW_SIZE.width;

    openapp_widgets_testkit::dump(
        &mut h,
        &format!(
            "framedump_text_field_vertical_align/{}",
            png_name.trim_end_matches(".png")
        ),
    )
    .expect("scenario dump");

    let (cmin, cmax) = caret_vertical_span(&mut h, rect, scale)
        .expect("no caret ink found in the caret column — the focused field drew no caret");
    eprintln!(
        "[TF-valign-frame] {valign:?}: rect={rect:?} caret_y=[{cmin}, {cmax}] \
         top_gap={:.2} bottom_gap={:.2}",
        cmin - (rect.origin.y + PAD),
        (rect.origin.y + rect.size.height - PAD) - cmax
    );
    (rect, cmin, cmax)
}

/// **`Center`'s caret is VERTICALLY SYMMETRIC in the box (the headline).**
///
/// Real rendered caret pixels: equal air above and below the caret bar inside the
/// padded content box. Pre-fix, the taller caret bar rode the box bottom.
#[test]
fn center_caret_is_symmetric_in_pixels() {
    common::on_main(|| {
        let (rect, cmin, cmax) = render_focused(VerticalAlign::Center, "tf_valign_center.png");
        let content_top = rect.origin.y + PAD;
        let content_bottom = rect.origin.y + rect.size.height - PAD;
        let top_gap = cmin - content_top;
        let bottom_gap = content_bottom - cmax;

        assert!(
            top_gap > 4.0 && bottom_gap > 4.0,
            "Center: the caret must sit WELL inside the box (not riding an edge) — \
             top_gap {top_gap:.2}, bottom_gap {bottom_gap:.2}"
        );
        // Symmetric within a couple of physical px (rasterization rounding).
        assert!(
            (top_gap - bottom_gap).abs() < 2.5,
            "Center: the caret bar must be vertically SYMMETRIC in real pixels — \
             top_gap {top_gap:.2} vs bottom_gap {bottom_gap:.2}. A large top gap means \
             the caret is riding the box bottom (the pre-fix defect)."
        );
    });
}

/// **`Top` keeps the caret at the box top (historical look, regression guard).**
#[test]
fn top_caret_rides_the_box_top_in_pixels() {
    common::on_main(|| {
        let (rect, cmin, _cmax) = render_focused(VerticalAlign::Top, "tf_valign_top.png");
        let top_gap = cmin - (rect.origin.y + PAD);
        assert!(
            top_gap < 3.0,
            "Top: the caret must ride the box top (gap {top_gap:.2} ≈ 0)"
        );
    });
}

/// **`Bottom` pins the caret bottom to the box bottom (minus pad).**
#[test]
fn bottom_caret_pins_to_box_bottom_in_pixels() {
    common::on_main(|| {
        let (rect, _cmin, cmax) = render_focused(VerticalAlign::Bottom, "tf_valign_bottom.png");
        let bottom_gap = (rect.origin.y + rect.size.height - PAD) - cmax;
        assert!(
            bottom_gap < 3.0,
            "Bottom: the caret bottom must pin to box_bottom − PAD (gap {bottom_gap:.2} ≈ 0)"
        );
    });
}
