//! BEHAVIORAL witness (real Skia pixels) — Phase 6.2 App-Shell Foundations,
//! icon-sweep B (card p62-09), the **SegmentedControl** per-segment leading
//! glyph leg.
//!
//! Authored at execution time per the card's Acceptance gate § "SegmentedControl
//! + Breadcrumb legs (no committed witness this card; behavioral deliverables)":
//! the icon-sweep's pre-landed RED gate is the Tree pixel witness
//! (`behav_p62_tree_node_icon_leading.rs`); the SegmentedControl + Breadcrumb
//! legs carry their AP#18 arm via the maker-authored behavioral paint witnesses
//! specified in the card, mirroring `behav_p61_button_icon_position.rs`'s
//! real-pixel left-of/right-of idiom.
//!
//! ## The observable (band-aid-immune real pixels)
//!
//! A `SegmentedControl` with one segment built via `.segment_with_icon(value,
//! red_icon, "label")` is painted through its GENUINE production
//! `Renderable::paint` into a fresh surface; the surface is read back
//! pixel-by-pixel. Three distinguishable colour classes (RED-tinted icon /
//! dark label text / the segmented-control container fill) make the bboxes
//! independent.
//!
//! 1. `icon_segment_paints_red_glyph_left_of_label` — the RED glyph's x-extent
//!    ends LEFT of the segment label's rightmost dark text (the glyph is leading,
//!    not overdrawn).
//! 2. `text_only_segment_has_no_icon_pixels` — a sibling `.segment(value,
//!    "label")` (no icon) records NO red icon pixels (the icon arm is fully
//!    short-circuited when `Segment.icon == None`).
//!
//! AP#18: reverting the per-segment paint arm (so no `draw_image` fires) re-REDs
//! assertion 1; reverting the `None` short-circuit (always draw an icon) re-REDs
//! assertion 2.
//!
//! Run (single named target only — never the whole-crate suite):
//!
//! ```text
//! export CARGO_TARGET_DIR=/tmp/p62-target
//! cargo test -p openapp-widgets --test behav_p62_segmented_control_icon_leading
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::Size;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Icon as IconResource, Paint, Painter};
use openapp_signals::Signal;
use openapp_widget::{Widget, WidgetArena};
use openapp_widgets::{segmented_control, Segment};

use common::on_main;

// A solid near-full-bleed white rect; `.tint(RED)` masks it to pure RED.
const SOLID_RECT_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
  <rect x="5" y="5" width="90" height="90" fill="#FFFFFF"/>
</svg>"##;

fn red_icon() -> IconResource {
    IconResource::template(SOLID_RECT_SVG)
        .expect("parse solid-rect SVG fixture")
        .tint(Color::rgb(0xFF, 0x00, 0x00))
}

const SURFACE_W: i32 = 320;
const SURFACE_H: i32 = 80;

/// Paint `w` through its production `Renderable::paint` into a fresh surface.
fn paint_widget<W: Widget + 'static>(w: W) -> skia_safe::Surface {
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let surface = skia_safe::surfaces::raster(&info, None, None).expect("test surface");
    let mut painter = build_test_painter(surface);
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
        },
        &Paint::Solid(Color::rgba(255, 255, 255, 255)),
    );
    let mut arena = WidgetArena::new();
    let (widget_id, _h) = arena.insert(Box::new(w));
    let bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: SURFACE_W as f32,
            height: SURFACE_H as f32,
        },
    };
    // D6 — prepare interaction geometry before painting (the mounted-runtime
    // ordering) so `paint` reads a populated band cache instead of tripping the
    // loud unprepared-geometry guard. docs/geometry-implementation-report.md:66-68.
    let mut geometry_owner = openapp_widgets_testkit::FixtureGeometry::default();
    {
        let theme = openapp_style::Theme::light();
        let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
            &mut painter as &mut dyn Painter,
            &theme,
            1.0,
            widget_id,
            &arena,
        );
        let widget = arena.get(widget_id).expect("widget present");
        paint_prepared_control(&mut geometry_owner, &mut ctx, widget, bounds);
    }
    drain_test_painter(painter).expect("test-mode painter yields surface")
}

fn canonical_rgba_info(w: i32, h: i32) -> skia_safe::ImageInfo {
    skia_safe::ImageInfo::new(
        (w, h),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    )
}

fn read_surface(surface: &mut skia_safe::Surface) -> Vec<u8> {
    let info = canonical_rgba_info(SURFACE_W, SURFACE_H);
    let row_bytes = (SURFACE_W as usize) * 4;
    let mut buf = vec![0u8; (SURFACE_H as usize) * row_bytes];
    let ok = surface.read_pixels(&info, &mut buf, row_bytes, (0, 0));
    assert!(ok, "whole-surface read_pixels failed");
    buf
}

/// Horizontal bbox `(min_x, max_x)` of every pixel matching `pred`, restricted
/// to the left half of the surface (segment 0 of a 2-segment control), or
/// `None`.
fn x_extent_left_half(buf: &[u8], pred: impl Fn(u8, u8, u8, u8) -> bool) -> Option<(i32, i32)> {
    let row_bytes = (SURFACE_W as usize) * 4;
    let mut min_x = i32::MAX;
    let mut max_x = -1;
    for y in 0..SURFACE_H {
        for x in 0..(SURFACE_W / 2) {
            let i = (y as usize) * row_bytes + (x as usize) * 4;
            let (r, g, b, a) = (buf[i], buf[i + 1], buf[i + 2], buf[i + 3]);
            if pred(r, g, b, a) {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
            }
        }
    }
    (max_x >= 0).then_some((min_x, max_x))
}

fn x_extent_right_half(buf: &[u8], pred: impl Fn(u8, u8, u8, u8) -> bool) -> Option<(i32, i32)> {
    let row_bytes = (SURFACE_W as usize) * 4;
    let mut min_x = i32::MAX;
    let mut max_x = -1;
    for y in 0..SURFACE_H {
        for x in (SURFACE_W / 2)..SURFACE_W {
            let i = (y as usize) * row_bytes + (x as usize) * 4;
            let (r, g, b, a) = (buf[i], buf[i + 1], buf[i + 2], buf[i + 3]);
            if pred(r, g, b, a) {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
            }
        }
    }
    (max_x >= 0).then_some((min_x, max_x))
}

/// RED-dominant opaque pixel = the tinted icon glyph.
fn is_icon_red(r: u8, g: u8, b: u8, a: u8) -> bool {
    a > 40 && r > 150 && g < 90 && b < 90
}

/// A dark, opaque, non-red pixel = the theme's near-black label text.
fn is_text_dark(r: u8, g: u8, b: u8, a: u8) -> bool {
    a > 40 && r < 140 && g < 140 && b < 140
}

#[test]
fn icon_segment_paints_red_glyph_left_of_label() {
    on_main(|| {
        // 2-segment control: seg 0 carries an icon, seg 1 is text-only.
        let selected: Signal<u8> = Signal::new(0);
        let sc = segmented_control(selected)
            .segment_with_icon(0u8, red_icon(), "Bold")
            .segment_full(Segment::new(1u8, "Plain"));

        let mut surf = paint_widget(sc);
        let buf = read_surface(&mut surf);

        let (icon_min, icon_max) = x_extent_left_half(&buf, is_icon_red)
            .expect("segment 0 carries Some(icon): the tinted glyph must paint RED pixels");
        let (_t_min, text_max) =
            x_extent_left_half(&buf, is_text_dark).expect("segment 0 paints the dark label text");

        assert!(
            icon_max < text_max,
            "segment 0: the icon must paint to the LEFT of the label — icon x-extent \
             ({icon_min}..{icon_max}) must end before the label's right edge (dark text \
             ends at x={text_max})"
        );
    });
}

#[test]
fn text_only_segment_has_no_icon_pixels() {
    on_main(|| {
        let selected: Signal<u8> = Signal::new(0);
        let sc = segmented_control(selected)
            .segment_with_icon(0u8, red_icon(), "Bold")
            .segment_full(Segment::new(1u8, "Plain"));

        let mut surf = paint_widget(sc);
        let buf = read_surface(&mut surf);

        assert!(
            x_extent_right_half(&buf, is_icon_red).is_none(),
            "segment 1 (no icon) must record NO red icon pixels (the icon arm is \
             short-circuited when Segment.icon is None)"
        );
        // Sanity: the icon DID paint in segment 0 (so the absence in seg 1 is
        // meaningful, not a no-op render).
        assert!(
            x_extent_left_half(&buf, is_icon_red).is_some(),
            "segment 0 must still paint its icon (control render must be live)"
        );
    });
}

fn paint_prepared_control(
    owner: &mut openapp_widgets_testkit::FixtureGeometry,
    ctx: &mut openapp_widget::PaintCtx<'_>,
    widget: &dyn openapp_widget::Widget,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) {
    owner.publish_with_theme(
        widget,
        bounds,
        ctx.theme.clone(),
        ctx.app_theme_handle(),
        ctx.direction,
        ctx.arena.pseudo_state_bits(ctx.widget_id()),
    );
    openapp_signals::SignalRuntime::settle_derived();
    let geometry = openapp_widget::GeometryCtx::new_detached(
        &ctx.theme,
        ctx.app_theme(),
        ctx.arena,
        ctx.widget_id(),
        openapp_geo::Rect::new(0.0, 0.0, bounds.size.width, bounds.size.height),
        ctx.scale_factor,
        ctx.direction,
    );
    geometry.prepare_detached(widget, bounds);
    openapp_signals::SignalRuntime::settle_derived();
    owner.paint_body(ctx, widget);
}
