//! BEHAVIORAL witness (real Skia pixels) — Phase 6.2 App-Shell Foundations,
//! icon-sweep B (card p62-09), the **Breadcrumb** per-element leading glyph leg.
//!
//! Authored at execution time per the card's Acceptance gate § "SegmentedControl
//! + Breadcrumb legs (no committed witness this card; behavioral deliverables)":
//! the icon-sweep's pre-landed RED gate is the Tree pixel witness
//! (`behav_p62_tree_node_icon_leading.rs`); the Breadcrumb leg carries its AP#18
//! arm via this maker-authored behavioral paint witness, mirroring
//! `behav_p61_button_icon_position.rs`'s real-pixel left-of/right-of idiom.
//!
//! ## The observable (band-aid-immune real pixels)
//!
//! A `Breadcrumb` over a 2-segment path whose `.icon(f)` closure returns
//! `Some(red_icon)` for the FIRST segment and `None` for the second is painted
//! through its GENUINE production `Renderable::paint`; the surface is read back
//! pixel-by-pixel.
//!
//! 1. `icon_chip_paints_red_glyph_left_of_label` — the first chip's RED glyph
//!    ends LEFT of its label's rightmost dark text (leading, not overdrawn).
//! 2. `no_icon_chip_has_no_icon_pixels` — the second chip (icon_fn returns
//!    None) records NO red pixels (the icon arm is short-circuited).
//!
//! AP#18: reverting the chip-list paint arm (so no `draw_image` fires) re-REDs
//! assertion 1; reverting the `None` short-circuit (draw an icon for every chip)
//! re-REDs assertion 2.
//!
//! Run (single named target only — never the whole-crate suite):
//!
//! ```text
//! export CARGO_TARGET_DIR=/tmp/p62-target
//! cargo test -p openapp-widgets --test behav_p62_breadcrumb_icon_leading
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::Size;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Icon as IconResource, Paint, Painter};
use openapp_signals::Signal;
use openapp_widget::{Widget, WidgetArena};
use openapp_widgets::Breadcrumb;

use common::on_main;

const SOLID_RECT_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
  <rect x="5" y="5" width="90" height="90" fill="#FFFFFF"/>
</svg>"##;

fn red_icon() -> IconResource {
    IconResource::template(SOLID_RECT_SVG)
        .expect("parse solid-rect SVG fixture")
        .tint(Color::rgb(0xFF, 0x00, 0x00))
}

const SURFACE_W: i32 = 320;
const SURFACE_H: i32 = 48;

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
        let mut owner = openapp_widgets_testkit::FixtureGeometry::default();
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
            openapp_geo::Rect::new(0.0, 0.0, SURFACE_W as f32, SURFACE_H as f32),
            ctx.scale_factor,
            ctx.direction,
        );
        geometry.prepare_detached(widget, bounds);
        openapp_signals::SignalRuntime::settle_derived();
        owner.paint_body(&mut ctx, widget);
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

/// Horizontal bbox `(min_x, max_x)` of every pixel matching `pred` within the
/// x-window `[x0, x1)`, or `None`.
fn x_extent_in_cols(
    buf: &[u8],
    x0: i32,
    x1: i32,
    pred: impl Fn(u8, u8, u8, u8) -> bool,
) -> Option<(i32, i32)> {
    let row_bytes = (SURFACE_W as usize) * 4;
    let mut min_x = i32::MAX;
    let mut max_x = -1;
    for y in 0..SURFACE_H {
        for x in x0.max(0)..x1.min(SURFACE_W) {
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

fn is_icon_red(r: u8, g: u8, b: u8, a: u8) -> bool {
    a > 40 && r > 150 && g < 90 && b < 90
}

fn is_text_dark(r: u8, g: u8, b: u8, a: u8) -> bool {
    a > 40 && r < 140 && g < 140 && b < 140
}

fn make_breadcrumb() -> Breadcrumb<&'static str> {
    let path: Signal<Vec<&'static str>> = Signal::new(vec!["Home", "Docs"]);
    // First segment ("Home") carries a leading icon; "Docs" does not.
    Breadcrumb::new(path, |s: &&'static str| (*s).to_string()).icon(|s: &&'static str| {
        if *s == "Home" {
            Some(red_icon())
        } else {
            None
        }
    })
}

#[test]
fn icon_chip_paints_red_glyph_left_of_label() {
    on_main(|| {
        let bc = make_breadcrumb();
        let mut surf = paint_widget(bc);
        let buf = read_surface(&mut surf);

        // The icon chip is the leftmost chip; bound its x-window generously to
        // the left third of the surface (before the chevron to the next chip).
        let win0 = SURFACE_W / 3;
        let (icon_min, icon_max) = x_extent_in_cols(&buf, 0, win0, is_icon_red)
            .expect("the first chip's icon_fn returns Some(icon): the glyph must paint RED");
        let (_t_min, text_max) = x_extent_in_cols(&buf, 0, win0, is_text_dark)
            .expect("the first chip paints dark label text");

        assert!(
            icon_max < text_max,
            "first chip: the icon must paint to the LEFT of the label — icon x-extent \
             ({icon_min}..{icon_max}) must end before the label's right edge (dark text \
             ends at x={text_max})"
        );
    });
}

#[test]
fn no_icon_chip_has_no_icon_pixels() {
    on_main(|| {
        let bc = make_breadcrumb();
        let mut surf = paint_widget(bc);
        let buf = read_surface(&mut surf);

        // The second chip ("Docs", icon_fn -> None) lives to the right of the
        // first chip + chevron. Bound it to the right two-thirds of the surface;
        // the first chip's red icon is confined to the left third.
        let win0 = SURFACE_W / 3;
        assert!(
            x_extent_in_cols(&buf, win0, SURFACE_W, is_icon_red).is_none(),
            "the second chip (icon_fn -> None) must record NO red icon pixels \
             (the icon arm is short-circuited when icon_fn returns None)"
        );
        // Sanity: the first chip DID paint its icon.
        assert!(
            x_extent_in_cols(&buf, 0, win0, is_icon_red).is_some(),
            "the first chip must still paint its icon (breadcrumb render must be live)"
        );
    });
}
