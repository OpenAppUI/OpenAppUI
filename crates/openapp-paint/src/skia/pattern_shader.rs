//! One bounded native tile producer for screen, recording and PDF pattern paint.
use super::paint_convert::to_color4f;
use crate::{PatternPaint, ShadingPattern};
use skia_safe::{FilterMode, Matrix, Paint, Rect, SamplingOptions, Shader, TileMode};

pub(super) fn shader(pattern: &PatternPaint) -> Shader {
    let size = match pattern.pattern {
        ShadingPattern::Percent(d) if d.whole_percent().is_none() => 20,
        ShadingPattern::Percent(_) => 10,
        _ => 8,
    };
    let bounds = Rect::from_xywh(0., 0., size as f32, size as f32);
    // An immutable tiny image shader is a native derived mask, not authored
    // image source. Unlike PictureShader, PDF preserves its bounded repeating
    // resource instead of rasterizing the entire filled extent.
    let mut tile = skia_safe::surfaces::raster_n32_premul((size, size))
        .expect("native pattern tile is at most four hundred pixels");
    let canvas = tile.canvas();
    let mut ink = Paint::default();
    ink.set_anti_alias(false);
    ink.set_blend_mode(skia_safe::BlendMode::Src);
    ink.set_color4f(to_color4f(pattern.background), None);
    canvas.draw_rect(bounds, &ink);
    ink.set_color4f(to_color4f(pattern.foreground), None);
    // Fixed bounded work independent of the cell, page, zoom or clip area.
    // The permutation visits all one hundred ranks exactly once, so density
    // remains exact without replacing a pattern with its average color.
    for y in 0..size {
        for x in 0..size {
            let selected = match pattern.pattern {
                ShadingPattern::Clear => false,
                ShadingPattern::Solid => true,
                ShadingPattern::Percent(density) => {
                    ((y * size + x) * 37 % (size * size))
                        < i32::from(density.half_percent_units()) * size * size / 200
                }
                ShadingPattern::HorizontalThick => y < 2,
                ShadingPattern::VerticalThick => x < 2,
                ShadingPattern::DiagonalDownThick => (x - y).rem_euclid(size) < 2,
                ShadingPattern::DiagonalUpThick => (x + y + 1).rem_euclid(size) < 2,
                ShadingPattern::CrossThick => x < 2 || y < 2,
                ShadingPattern::DiagonalCrossThick => {
                    (x - y).rem_euclid(size) < 2 || (x + y + 1).rem_euclid(size) < 2
                }
                ShadingPattern::Horizontal => y == 0,
                ShadingPattern::Vertical => x == 0,
                ShadingPattern::DiagonalDown => x == y,
                ShadingPattern::DiagonalUp => x + y == size - 1,
                ShadingPattern::Cross => x == 0 || y == 0,
                ShadingPattern::DiagonalCross => x == y || x + y == size - 1,
            };
            if selected {
                canvas.draw_rect(Rect::from_xywh(x as f32, y as f32, 1., 1.), &ink);
            }
        }
    }
    tile.image_snapshot()
        .to_shader(
            (TileMode::Repeat, TileMode::Repeat),
            SamplingOptions::new(FilterMode::Nearest, skia_safe::MipmapMode::None),
            &Matrix::translate((pattern.origin.x, pattern.origin.y)),
        )
        .expect("bounded native repeating pattern")
}

#[cfg(test)]
mod cowriter_g276_g285_checks {
    use super::*;
    use crate::{Color, ShadingDensity};
    pub(super) fn pixels(
        mask: ShadingPattern,
        origin: (f32, f32),
        alpha: bool,
    ) -> (usize, Vec<u8>) {
        let size = match mask {
            ShadingPattern::Percent(d) if d.whole_percent().is_none() => 20,
            ShadingPattern::Percent(_) => 10,
            _ => 8,
        };
        let mut surface = skia_safe::surfaces::raster_n32_premul((size, size)).unwrap();
        surface.canvas().clear(skia_safe::Color::TRANSPARENT);
        let pattern = PatternPaint {
            pattern: mask,
            foreground: if alpha {
                Color::rgba(0, 0, 0, 128)
            } else {
                Color::rgb(10, 180, 40)
            },
            background: if alpha {
                Color::rgba(0, 0, 0, 0)
            } else {
                Color::rgb(250, 240, 100)
            },
            origin: openapp_geo::space::Point::new(origin.0, origin.1),
        };
        let mut ink = Paint::default();
        ink.set_shader(shader(&pattern));
        surface
            .canvas()
            .draw_rect(Rect::from_xywh(-1.0e10, -1.0e10, 2.0e10, 2.0e10), &ink);
        let info = skia_safe::ImageInfo::new(
            (size, size),
            skia_safe::ColorType::RGBA8888,
            skia_safe::AlphaType::Unpremul,
            None,
        );
        let mut pixels = vec![0; size as usize * size as usize * 4];
        assert!(surface.read_pixels(&info, &mut pixels, size as usize * 4, (0, 0)));
        (size as usize, pixels)
    }
    #[test]
    fn native_masks_have_exact_coverage_phase_and_alpha_with_bounded_resources() {
        for (mask, ink_count) in [
            (ShadingPattern::Clear, 0),
            (ShadingPattern::Solid, 64),
            (ShadingPattern::Percent(ShadingDensity::new(0).unwrap()), 0),
            (
                ShadingPattern::Percent(ShadingDensity::new(35).unwrap()),
                35,
            ),
            (
                ShadingPattern::Percent(ShadingDensity::new(100).unwrap()),
                100,
            ),
            (ShadingPattern::Horizontal, 8),
            (ShadingPattern::Vertical, 8),
            (ShadingPattern::DiagonalDown, 8),
            (ShadingPattern::DiagonalUp, 8),
            (ShadingPattern::Cross, 15),
            (ShadingPattern::DiagonalCross, 16),
        ] {
            let (size, base) = pixels(mask, (0., 0.), false);
            assert_eq!(
                base.chunks_exact(4)
                    .filter(|pixel| *pixel == [10, 180, 40, 255])
                    .count(),
                ink_count
            );
            assert_eq!(
                base.chunks_exact(4)
                    .filter(|pixel| *pixel == [250, 240, 100, 255])
                    .count(),
                size * size - ink_count
            );
            let (_, shifted) = pixels(mask, (3., 5.), false);
            for y in 0..size {
                for x in 0..size {
                    let at = (y * size + x) * 4;
                    let shifted_at = (((y + 5) % size) * size + (x + 3) % size) * 4;
                    assert_eq!(base[at..at + 4], shifted[shifted_at..shifted_at + 4]);
                }
            }
        }
        let (_, alpha) = pixels(
            ShadingPattern::Percent(ShadingDensity::new(35).unwrap()),
            (0., 0.),
            true,
        );
        assert_eq!(
            alpha
                .chunks_exact(4)
                .filter(|pixel| pixel[3] == 128)
                .count(),
            35
        );
        assert_eq!(
            alpha.chunks_exact(4).filter(|pixel| pixel[3] == 0).count(),
            65
        );
    }
}

#[cfg(test)]
mod cowriter_g286_g295_checks;
