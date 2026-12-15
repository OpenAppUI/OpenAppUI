//! Symbol glyphs — chevrons, separators, check marks, close crosses — are
//! template ICONS from the bundled `openapp_icons` set, never text.
//!
//! Shaping these symbols as text
//! (`LaidOutParagraph::from_simple_string("▶", ..)`) would be an informal style path:
//! the ink would come from neither `Styled` typography nor the icon colour
//! ladder, and it would depend on the font carrying the codepoint. Widgets
//! instead draw a shared, parse-once [`openapp_icons::shared_icon`] resource through the ONE
//! ladder (`openapp_paint::IconInk`), in a square box sized from the row's
//! font size, like a text glyph.
//!
//! Each widget names its glyphs through a const (`DISCLOSURE_COLLAPSED`, …),
//! so swapping the vocabulary later is a one-line change per widget.

use openapp_geo::space::Committed;
use openapp_geo::Size;
type Point = openapp_geo::space::Point<Committed>;
type Rect = openapp_geo::space::Rect<Committed>;

/// A glyph icon's box per logical px of the text size it replaces. An
/// outline glyph fills about 60% of its box where a text symbol's ink fills
/// about 75% of its em, so the box is a quarter larger than the old text
/// size to keep the ink the same size.
const GLYPH_SIDE_PER_TEXT_PX: f32 = 1.25;

/// The icon box side for a glyph that used to be shaped at `text_size`.
pub(crate) fn glyph_side(text_size: f32) -> f32 {
    text_size * GLYPH_SIDE_PER_TEXT_PX
}
use openapp_icons::OpenIcon;
use openapp_paint::{Color, IconInk, Painter};

/// Draw `glyph` in the `side`-square box centred on `center`, inked `ink`,
/// mirrored about the box centre when `mirror` (a direction-sensitive glyph
/// under RTL). A non-finite or non-positive `side` draws nothing.
///
/// The box is aligned to the device pixel grid: a whole number of device
/// pixels wide, its origin on a device pixel edge. The icon's raster is that
/// many pixels wide, so it lands 1:1 with no resampling, and a mirror maps the
/// grid onto itself. A box straddling half pixels was resampled differently
/// by the CPU raster and the GPU compositor, which moved chevrons by a pixel.
pub(crate) fn draw_glyph_icon(
    painter: &mut dyn Painter,
    scale_factor: f32,
    glyph: OpenIcon,
    center: Point,
    side: f32,
    ink: Color,
    mirror: bool,
) {
    if !(side.is_finite() && side > 0.0) {
        return;
    }
    let Some((origin, side)) = device_aligned_box(center, side, scale_factor) else {
        return;
    };
    let icon = openapp_icons::shared_icon(glyph);
    let Some(image) =
        icon.rasterized_image_or_tinted(side, side, scale_factor, IconInk::inherited(ink))
    else {
        return;
    };
    let dest = Rect {
        origin,
        size: Size {
            width: side,
            height: side,
        },
    };
    openapp_paint::draw_image_maybe_mirrored(painter, &image, dest, mirror);
}

/// The device-pixel-aligned square box for a glyph of about `side` logical px
/// centred on `center`: `(origin, side)` in logical px, where the side is a
/// whole number of device pixels (the nearest to `side`) and the origin lies
/// on the device pixel grid. `None` for a degenerate scale.
///
/// Where the centre's x sits exactly between two grid placements (an odd
/// pixel count on a whole-pixel centre, or an even one on a half-pixel
/// centre), the box shrinks by one device pixel instead of picking a side, so
/// it stays centred and a right-to-left layout mirrors it exactly. Vertical
/// placement never mirrors, so a tie in y simply rounds.
fn device_aligned_box(center: Point, side: f32, scale: f32) -> Option<(Point, f32)> {
    if !(scale.is_finite() && scale > 0.0) {
        return None;
    }
    let mut pixels = (side * scale).round().max(1.0);
    let start = center.x * scale - pixels * 0.5;
    if pixels > 1.0 && ((start - start.floor()) - 0.5).abs() < 1.0 / 1024.0 {
        pixels -= 1.0;
    }
    let edge = |c: f32| (c * scale - pixels * 0.5).round() / scale;
    Some((Point::new(edge(center.x), edge(center.y)), pixels / scale))
}

#[cfg(test)]
mod tests {
    use super::*;
    use openapp_paint::test_support::{build_test_painter, drain_test_painter};

    /// Paint one chevron at `center` (logical px) at device scale 1.5 and read
    /// the raster back.
    fn render(center: Point, mirror: bool) -> Vec<u8> {
        let info = skia_safe::ImageInfo::new_n32_premul((64, 48), None);
        let surface = skia_safe::surfaces::raster(&info, None, None).expect("surface");
        let mut painter = build_test_painter(surface);
        painter.scale(1.5, 1.5);
        draw_glyph_icon(
            &mut painter,
            1.5,
            OpenIcon::ChevronRight,
            center,
            13.0,
            Color::rgba(0, 0, 0, 0xFF),
            mirror,
        );
        let mut surface = drain_test_painter(painter).expect("surface");
        let mut rgba = vec![0u8; 64 * 48 * 4];
        let read = skia_safe::ImageInfo::new(
            (64, 48),
            skia_safe::ColorType::RGBA8888,
            skia_safe::AlphaType::Premul,
            None,
        );
        assert!(surface.read_pixels(&read, &mut rgba, 64 * 4, (0, 0)));
        rgba
    }

    /// A glyph icon lands on whole device pixels: nudging its centre by a
    /// fraction of a device pixel, inside one rounding cell, must not resample
    /// it. A resampled icon is what the CPU raster and the GPU compositor round
    /// differently.
    #[test]
    fn glyph_icon_is_not_resampled_by_a_sub_pixel_nudge() {
        for mirror in [false, true] {
            let at = render(Point::new(20.0, 15.0), mirror);
            let nudged = render(Point::new(20.0 + 0.1 / 1.5, 15.0 + 0.1 / 1.5), mirror);
            assert!(at.iter().any(|&b| b != 0), "mirror={mirror}: nothing drawn");
            assert!(
                at == nudged,
                "mirror={mirror}: a 0.1 device-px nudge changed the icon's pixels"
            );
        }
    }

    /// Right-to-left mirrors a glyph box exactly: the box for the reflected
    /// centre is the reflected box, at every sub-pixel centre (halfway ties
    /// included) and at fractional scales.
    #[test]
    fn aligned_box_mirrors_exactly_about_a_device_pixel_axis() {
        for scale in [1.0_f32, 1.25, 1.5, 2.0, 3.0] {
            let width = 640.0 / scale; // a whole number of device pixels
            for side in [9.0_f32, 12.5, 13.0, 15.0, 16.25] {
                for step in 0..64 {
                    let x = 40.0 + step as f32 / (8.0 * scale);
                    let (ltr, s) = device_aligned_box(Point::new(x, 10.0), side, scale).unwrap();
                    let (rtl, s_rtl) =
                        device_aligned_box(Point::new(width - x, 10.0), side, scale).unwrap();
                    assert_eq!(s, s_rtl, "scale={scale} side={side} x={x}: size");
                    assert!(
                        ((width - ltr.x - s) - rtl.x).abs() < 1e-3,
                        "scale={scale} side={side} x={x}: {} is not the reflection of {}",
                        rtl.x,
                        ltr.x
                    );
                    let device = |v: f32| ((v * scale) - (v * scale).round()).abs() < 1e-3;
                    assert!(device(ltr.x) && device(ltr.y) && device(s), "on the grid");
                    assert!((s * scale - (side * scale).round()).abs() <= 1.0, "size");
                    assert!((ltr.x + s * 0.5 - x).abs() <= 0.5 / scale + 1e-3, "centred");
                }
            }
        }
    }
}
