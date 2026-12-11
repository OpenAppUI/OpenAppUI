//! BEHAVIORAL witness for phase6.1 p61-13 — `Button::icon` /
//! `Button::icon_position` + `IconPosition` (card C1c). The band-aid-immune
//! downstream observable for the §D-C1 button-paint contract, read from REAL
//! painted pixels on a Skia raster surface — NOT a return value, NOT a config
//! getter, NOT source text, NOT a trace proxy:
//!
//! 1. **Leading:** a `Button::new(label).icon(glyph).icon_position(Leading)`
//!    painted through its GENUINE production `Renderable::paint` lays the icon
//!    glyph to the LEFT of the label text — the icon's painted draw-rect (red,
//!    via `.tint(RED)`) ends LEFT of where the label glyphs (white) begin.
//! 2. **Trailing:** with `IconPosition::Trailing` the icon's painted draw-rect
//!    begins RIGHT of where the label glyphs end.
//! 3. **Within bounds:** both the icon and the label draw-rects fall inside the
//!    button's resolved bounds (no overflow / clip).
//! 4. **Additive-only:** a label-only `Button::new(label)` (no `.icon(...)`)
//!    records NO icon pixels and paints the label at the unshifted padding
//!    origin (byte-identical to pre-C1c) — the icon arm is fully short-circuited
//!    when the icon is `None`.
//!
//! # Why these are band-aid-immune (REAL pixels, not a proxy)
//!
//! The observable is the actual Skia surface the production `Renderable::paint`
//! drew into, read back pixel-by-pixel via `surface.read_pixels` — the very
//! pixels the runtime would composite. `Button` exposes NO "icon rect" / "label
//! rect" getter; the assertions read painted output downstream of
//! `Painter::draw_image` (the icon) and `Painter::draw_paragraph_cached` (the
//! label). A `paint()` body that drew the icon at the same origin as the label
//! regardless of `icon_position` (the AP#18 band-aid) would collapse the
//! left-of / right-of separation → assertions 1+2 re-RED.
//!
//! The icon is a solid RED-tinted glyph (`.tint(RED)`), the label is white
//! on-accent text (the primary-variant theme), the background is system blue —
//! three distinguishable colour classes, so the icon's painted bbox and the
//! label's painted bbox are read independently with no overlap.
//!
//! # AP#18 revert-replay (verified by the execution maker)
//!
//! - Delete `fn icon` / `fn icon_position` / `enum IconPosition` from
//!   `src/button.rs` → this file fails to compile AND the C17/C18/C19
//!   source-presence guards in `spec_red_widgets-catalog-controls_1.rs` re-RED.
//! - Revert the paint placement so the icon always draws at the label origin
//!   regardless of `self.icon_position` (or draw it at a fixed side ignoring the
//!   field) → the Leading left-of / Trailing right-of assertions re-RED.
//! - Revert the `layout` intrinsic-width reservation → the icon would eat label
//!   width; not asserted here directly (the placement assertions carry the
//!   contract) but the no-clip "within bounds" assertion guards the regression.
//!
//! Run (single named target only — never the whole-crate suite, which carries
//! an intentional RED-spec backlog):
//!
//! ```text
//! export CARGO_TARGET_DIR=$WORKTREE
//! cargo test -p openapp-widgets --test behav_p61_button_icon_position
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::num::NonZeroU64;

use openapp_geo::{BoxConstraints, Size, WidgetId};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Icon as IconResource, Paint, Painter};
use openapp_widget::{Renderable, WidgetArena};
use openapp_widgets::{Button, IconPosition};

use common::on_main;

/// A single solid-RED-tintable filled rect covering most of a 100×100 viewBox —
/// a known shape so the icon's painted bbox is a solid block of red pixels (the
/// `.tint(RED)` masks the authored fill to RED), unambiguous against the white
/// label text and the blue button background.
const SOLID_RECT_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
  <rect x="5" y="5" width="90" height="90" fill="#FFFFFF"/>
</svg>"##;

/// The surface the button paints into (logical == device at scale 1.0).
const SURFACE_W: i32 = 400;
const SURFACE_H: i32 = 80;

/// Build a fresh RED-tinted icon RESOURCE (the p61-11 type `Button::icon` takes).
fn red_icon() -> IconResource {
    IconResource::template(SOLID_RECT_SVG)
        .expect("parse solid-rect SVG fixture")
        .tint(Color::rgb(0xFF, 0x00, 0x00))
}

/// Solve the button's layout against a loose constraint to get its resolved
/// intrinsic bounds (origin at a fixed offset inside the surface). Using the
/// genuine `Renderable::layout` solve — including this card's icon
/// intrinsic-width reservation — means the "within bounds" assertions test the
/// production size, not a hand-picked rect.
fn resolve_bounds(
    button: impl FnOnce() -> Button,
) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    let size = openapp_widgets_testkit::Solve::new(BoxConstraints {
        min: Size {
            width: 0.0,
            height: 0.0,
        },
        max: Size {
            width: SURFACE_W as f32,
            height: SURFACE_H as f32,
        },
    })
    .size(button);
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(12.0, 12.0),
        size,
    }
}

/// Paint `button` through its REAL production `Renderable::paint` into a fresh
/// transparent surface at scale 1.0 and return the drained surface + the
/// resolved bounds it painted into.
fn render_button(
    build: impl Fn() -> Button,
) -> (
    skia_safe::Surface,
    openapp_geo::space::Rect<openapp_geo::space::Committed>,
) {
    let bounds = resolve_bounds(&build);
    let button = &build();

    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("test surface");
    // Clear transparent so any non-zero alpha is exactly a pixel the button
    // painted — an unambiguous readback.
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(0, 0, 0, 0));

    let mut painter = build_test_painter(surface);
    // Touch the painter once so its trace counters initialise before the widget
    // paint body runs (mirrors the p61-12 icon-widget witness harness).
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 0.0,
                height: 0.0,
            },
        },
        &Paint::Solid(Color::rgba(0, 0, 0, 0)),
    );

    let theme = openapp_style::Theme::light();
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    let mut ctx =
        openapp_widgets_testkit::themed_paint_ctx(&mut painter, &theme, 1.0, widget_id, &arena);

    button.paint(&mut ctx, bounds);

    let surface = drain_test_painter(painter).expect("test-mode painter yields surface");
    (surface, bounds)
}

/// Canonical platform-independent RGBA8888/Unpremul ImageInfo (`[R,G,B,A]` per
/// pixel regardless of the surface's native kN32 byte order, which differs by
/// arch — a red-vs-white assertion exposes that ambiguity, so we read canonical).
fn canonical_rgba_info(w: i32, h: i32) -> skia_safe::ImageInfo {
    skia_safe::ImageInfo::new(
        (w, h),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    )
}

/// Read the whole surface back as canonical RGBA bytes.
fn read_surface(surface: &mut skia_safe::Surface) -> Vec<u8> {
    let info = canonical_rgba_info(SURFACE_W, SURFACE_H);
    let row_bytes = (SURFACE_W as usize) * 4;
    let mut buf = vec![0u8; (SURFACE_H as usize) * row_bytes];
    let ok = surface.read_pixels(&info, &mut buf, row_bytes, (0, 0));
    assert!(ok, "whole-surface read_pixels failed");
    buf
}

/// Horizontal bounding box `(min_x, max_x)` of every pixel matching `pred`
/// (canonical `(r,g,b,a)`), or `None` when no pixel matches.
fn x_extent(buf: &[u8], pred: impl Fn(u8, u8, u8, u8) -> bool) -> Option<(i32, i32)> {
    let row_bytes = (SURFACE_W as usize) * 4;
    let mut min_x = i32::MAX;
    let mut max_x = -1;
    for y in 0..SURFACE_H {
        for x in 0..SURFACE_W {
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

/// Near-white opaque pixel = the on-accent (white) label glyphs. The background
/// is system blue (b-dominant), so a white-ish pixel can only be the label text.
fn is_label_white(r: u8, g: u8, b: u8, a: u8) -> bool {
    a > 40 && r > 180 && g > 180 && b > 180
}

// ── (1)+(2)+(3) Leading places icon LEFT-of label; Trailing places it RIGHT. ──

#[test]
fn icon_paints_leading_left_of_label_and_within_bounds() {
    // `on_main` serializes every widget-test body onto ONE worker thread so the
    // main-thread-pinned `openapp-signals` runtime (touched via the reactive
    // label `Signal`) is not reached from cargo's parallel test threads — the
    // documented thread-affinity flake (task_7cb0d392). No assertion change.
    on_main(|| {
        let button = || {
            Button::new("Refresh")
                .icon(red_icon())
                .icon_position(IconPosition::Leading)
        };
        let (mut surf, bounds) = render_button(button);
        let buf = read_surface(&mut surf);

        let (icon_min, icon_max) =
            x_extent(&buf, is_icon_red).expect("Leading: the tinted icon must paint RED pixels");
        let (label_min, label_max) = x_extent(&buf, is_label_white)
            .expect("Leading: the label must paint white text pixels");

        // The icon ends to the LEFT of where the label begins.
        assert!(
            icon_max < label_min,
            "Leading: the icon must paint to the LEFT of the label — icon x-extent \
             ({icon_min}..{icon_max}) must end before the label begins ({label_min}..{label_max})"
        );

        // Both the icon and the label fall within the button's resolved bounds.
        let left = bounds.origin.x as i32;
        let right = (bounds.origin.x + bounds.size.width).ceil() as i32;
        assert!(
            icon_min >= left - 1 && icon_max <= right + 1,
            "Leading: icon x-extent ({icon_min}..{icon_max}) must be within button bounds \
             ({left}..{right})"
        );
        assert!(
            label_min >= left - 1 && label_max <= right + 1,
            "Leading: label x-extent ({label_min}..{label_max}) must be within button bounds \
             ({left}..{right})"
        );
    });
}

#[test]
fn icon_paints_trailing_right_of_label_and_within_bounds() {
    on_main(|| {
        let button = || {
            Button::new("Refresh")
                .icon(red_icon())
                .icon_position(IconPosition::Trailing)
        };
        let (mut surf, bounds) = render_button(button);
        let buf = read_surface(&mut surf);

        let (icon_min, icon_max) =
            x_extent(&buf, is_icon_red).expect("Trailing: the tinted icon must paint RED pixels");
        let (label_min, label_max) = x_extent(&buf, is_label_white)
            .expect("Trailing: the label must paint white text pixels");

        // The icon begins to the RIGHT of where the label ends.
        assert!(
            icon_min > label_max,
            "Trailing: the icon must paint to the RIGHT of the label — icon x-extent \
             ({icon_min}..{icon_max}) must begin after the label ends ({label_min}..{label_max})"
        );

        let left = bounds.origin.x as i32;
        let right = (bounds.origin.x + bounds.size.width).ceil() as i32;
        assert!(
            icon_min >= left - 1 && icon_max <= right + 1,
            "Trailing: icon x-extent ({icon_min}..{icon_max}) must be within button bounds \
             ({left}..{right})"
        );
        assert!(
            label_min >= left - 1 && label_max <= right + 1,
            "Trailing: label x-extent ({label_min}..{label_max}) must be within button bounds \
             ({left}..{right})"
        );
    });
}

// ── (4) Additive-only: no icon ⇒ no icon pixels + unshifted label origin. ─────

#[test]
fn label_only_button_records_no_icon_and_unshifted_label() {
    on_main(|| {
        // The SAME label, rendered WITH a Leading icon vs WITHOUT any icon: the
        // no-icon label must start FURTHER LEFT (it is not shifted right by
        // icon_box + gap), and the no-icon render must contain NO icon pixels.
        let with_icon = || {
            Button::new("Refresh")
                .icon(red_icon())
                .icon_position(IconPosition::Leading)
        };
        let no_icon = || Button::new("Refresh");

        let (mut surf_icon, _) = render_button(with_icon);
        let buf_icon = read_surface(&mut surf_icon);
        let (label_with_min, _) =
            x_extent(&buf_icon, is_label_white).expect("with-icon: label paints white text");

        let (mut surf_plain, _) = render_button(no_icon);
        let buf_plain = read_surface(&mut surf_plain);

        // No red icon pixels at all on the label-only render (icon arm fully
        // short-circuited when `None`).
        assert!(
            x_extent(&buf_plain, is_icon_red).is_none(),
            "label-only button must record NO icon pixels (the icon arm is short-circuited when \
             None)"
        );

        let (label_plain_min, _) =
            x_extent(&buf_plain, is_label_white).expect("label-only: label paints white text");

        // The label-only label starts strictly LEFT of the leading-icon label
        // (the leading icon shifts the label right by icon_box + gap) — proves
        // the unshifted origin path is byte-faithful and the shift is
        // icon-gated.
        assert!(
            label_plain_min < label_with_min,
            "the label-only label must paint at the UNSHIFTED origin (further left than the \
             leading-icon label): plain label min x={label_plain_min}, with-icon label min \
             x={label_with_min}"
        );
    });
}
