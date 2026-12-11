//! Compare actual raster ink, including clipped fill and shadow silhouettes.
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter, Path, Shadow, Stroke};
use skia_safe::{surfaces, ImageInfo};

#[derive(Clone, Copy, Debug)]
enum Ink {
    Fill,
    Clip,
    Stroke,
    Silhouette,
    Shadow,
    Material,
}

fn pixels(ink: Ink, bounds: Rect, radius: f32, scale: f32) -> Vec<u8> {
    let info = ImageInfo::new_n32_premul((128, 128), None);
    let mut surface = surfaces::raster(&info, None, None).unwrap();
    surface.canvas().clear(skia_safe::Color::TRANSPARENT);
    let mut painter = build_test_painter(surface);
    painter.scale(scale, scale);
    let white = Paint::Solid(Color::rgb(255, 255, 255));
    match ink {
        Ink::Material => {
            // A sharp backdrop edge distinguishes actual blur from opaque frost.
            painter.fill_rect(
                openapp_geo::space::Rect::new(0.0, 0.0, 128.0, 128.0),
                &white,
            );
            painter.fill_rect(
                openapp_geo::space::Rect::new(
                    bounds.origin.x + bounds.size.width * 0.5,
                    0.0,
                    128.0,
                    128.0,
                ),
                &Paint::Solid(Color::rgb(0, 0, 0)),
            );
            openapp_paint::__private::begin_composition(
                &mut painter,
                bounds,
                radius,
                openapp_paint::BackdropMaterial::new(
                    2.0,
                    1.0,
                    Color::rgba(30, 90, 150, 60),
                    Color::rgb(30, 90, 150),
                ),
                None,
                false,
            );
        }
        Ink::Fill => painter.fill_rrect(bounds, radius, &white),
        Ink::Clip => {
            painter.clip_rrect(bounds, radius);
            painter.fill_rect(
                openapp_geo::space::Rect::new(0.0, 0.0, 128.0, 128.0),
                &white,
            );
        }
        Ink::Stroke => {
            painter.stroke_rrect(bounds, radius, &white, &Stroke::default().with_width(2.0))
        }
        Ink::Silhouette => painter.fill_path(&Path::rounded_rect(bounds, radius), &white),
        Ink::Shadow => painter.draw_shadow(
            &Path::rounded_rect(bounds, radius),
            &Shadow::new(
                openapp_geo::space::Point::new(2.0, -1.0),
                2.0,
                Color::rgba(0, 0, 0, 180),
            )
            .with_spread(1.0),
        ),
    }
    let mut surface = drain_test_painter(painter).unwrap();
    let mut bytes = vec![0; 128 * 128 * 4];
    assert!(surface.read_pixels(&info, &mut bytes, 128 * 4, (0, 0)));
    bytes
}

#[test]
fn invalid_radius_is_square_for_every_raster_surface_operation() {
    let bounds = openapp_geo::space::Rect::new(10.0, 10.0, 20.0, 10.0);
    for ink in [
        Ink::Fill,
        Ink::Clip,
        Ink::Stroke,
        Ink::Silhouette,
        Ink::Shadow,
    ] {
        for radius in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -4.0] {
            let expected = pixels(ink, bounds, 0.0, 2.0);
            assert!(expected.iter().any(|b| *b != 0));
            assert!(
                pixels(ink, bounds, radius, 2.0) == expected,
                "{ink:?}, radius {radius}: invalid radius must be square"
            );
        }
    }
}

#[test]
fn oversized_radius_matches_bounded_radius_across_sizes_and_device_scales() {
    for (width, height, cap) in [(20.0, 10.0, 5.0), (1.0, 8.0, 0.5), (8.0, 1.0, 0.5)] {
        let bounds = openapp_geo::space::Rect::new(10.25, 10.25, width, height);
        for scale in [0.75, 1.0, 1.25, 1.5, 2.0, 3.0] {
            for ink in [
                Ink::Fill,
                Ink::Clip,
                Ink::Stroke,
                Ink::Silhouette,
                Ink::Shadow,
            ] {
                assert!(
                    pixels(ink, bounds, 100.0, scale) == pixels(ink, bounds, cap, scale),
                    "{ink:?}: {width}x{height}, scale {scale}"
                );
            }
        }
    }
}

#[test]
fn rounded_shadow_silhouette_and_fill_have_identical_coverage() {
    let bounds = openapp_geo::space::Rect::new(10.0, 10.0, 20.0, 10.0);
    for radius in [0.0, 2.0, 5.0, 100.0] {
        for scale in [1.0, 1.5, 2.0] {
            assert!(
                pixels(Ink::Fill, bounds, radius, scale)
                    == pixels(Ink::Silhouette, bounds, radius, scale)
            );
        }
    }
}

#[test]
fn material_fallback_invalid_radius_is_square() {
    let bounds = Rect::new(10., 10., 20., 10.);
    let square = pixels(Ink::Material, bounds, 0., 2.);
    assert_ne!(square, pixels(Ink::Material, bounds, 5., 2.));
    for radius in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -4.] {
        assert_eq!(pixels(Ink::Material, bounds, radius, 2.), square);
    }
}
#[test]
fn material_fallback_oversized_radius_is_bounded_at_fractional_scales() {
    for (w, h, cap) in [(20., 10., 5.), (1., 8., 0.5), (8., 1., 0.5)] {
        let bounds = Rect::new(10.25, 10.25, w, h);
        for scale in [0.75, 1., 1.25, 1.5, 2., 3.] {
            assert_eq!(
                pixels(Ink::Material, bounds, 100., scale),
                pixels(Ink::Material, bounds, cap, scale)
            );
        }
    }
}

// Measured focused-owner geometry from the translation sweep. The visible
// outline is width2, offset2; its centreline therefore outsets the target3.
// This reproduces the production surface_chrome snap before the real backend.
fn outline_crop(
    target: Rect,
    radius: f32,
    translation: (f32, f32),
    scroll: f32,
    complex: bool,
) -> Vec<u8> {
    let info = ImageInfo::new(
        (1000, 700),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    let mut surface = surfaces::raster(&info, None, None).unwrap();
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 245, 245, 247));
    let mut painter = build_test_painter(surface);
    if complex {
        painter.clip_to_damage_rects(&[
            openapp_geo::Rect::new(0.0, 0.0, 600.0, 500.0),
            openapp_geo::Rect::new(800.0, 600.0, 100.0, 50.0),
        ]);
    }
    painter.translate(0.0, -scroll);
    let ring = Rect::new(
        target.origin.x + translation.0 - 3.0,
        target.origin.y + translation.1 + scroll - 3.0,
        target.size.width + 6.0,
        target.size.height + 6.0,
    );
    let ring = openapp_paint::snap_stroke_rect(ring, 1.0, 2.0);
    painter.stroke_rrect(
        ring,
        radius + 3.0,
        &Paint::Solid(Color::rgb(0, 105, 219)),
        &Stroke::default().with_width(2.0),
    );
    let mut surface = drain_test_painter(painter).unwrap();
    let mut raw = vec![0; 1000 * 700 * 4];
    assert!(surface.read_pixels(&info, &mut raw, 1000 * 4, (0, 0)));
    // Common enclosing widget crop, exactly the integer translation in the
    // original sweep; the toolbar target is its fractional-position child.
    let width = if target.size.width > 100.0 { 300 } else { 150 };
    let mut crop = Vec::with_capacity(width * 200 * 4);
    for y in 0..200 {
        let start = ((y + translation.1 as usize) * 1000 + translation.0 as usize) * 4;
        crop.extend_from_slice(&raw[start..start + width * 4]);
    }
    assert!(
        crop.chunks_exact(4).any(|px| px == [0, 105, 219, 255]),
        "actual opaque focus stroke must be present"
    );
    crop
}
// RED by design until card w5-166 (registered in scripts/known_red_tests.txt):
// a rounded stroke the window clips is not translation-invariant in the native
// backend (Chip 153 px, Toolbar 33 px). The widgets' conf_7 conf_w568 holds
// through the approved ordered outline oracle; these two pin the backend
// property it does not fix. Evidence and history:
// docs/build/style-axes/reports/evidence/rounded-outline-native-red/.
// DO NOT delete / #[ignore] / weaken — w5-166 turns them green.
fn outline_translation_control(target: Rect, radius: f32) {
    let origin = outline_crop(target, radius, (0.0, 0.0), 0.0, false);
    for (at, scroll) in [((150.0, 110.0), 0.0), ((150.0, 110.0), 260.0)] {
        let moved = outline_crop(target, radius, at, scroll, false);
        let changed = origin
            .chunks_exact(4)
            .zip(moved.chunks_exact(4))
            .filter(|(a, b)| a != b)
            .count();
        assert!(origin==moved,"same closed stroke translated by integer native offset; scroll={scroll}, changed_pixels={changed}");
    }
}
#[test]
fn clipped_chip_focus_outline_preserves_integer_translation() {
    outline_translation_control(Rect::new(0.0, 0.0, 300.0, 200.0), 100.0);
}
#[test]
fn clipped_toolbar_button_focus_outline_preserves_integer_translation() {
    outline_translation_control(Rect::new(0.0, 85.6, 33.34, 28.800001), 6.0);
}
#[test]
fn rounded_focus_outline_full_and_complex_clips_preserve_pixels() {
    for (target, radius) in [
        (Rect::new(0.0, 0.0, 300.0, 200.0), 100.0),
        (Rect::new(0.0, 85.6, 33.34, 28.800001), 6.0),
    ] {
        for (at, scroll) in [
            ((0.0, 0.0), 0.0),
            ((150.0, 110.0), 0.0),
            ((150.0, 110.0), 260.0),
        ] {
            let full = outline_crop(target, radius, at, scroll, false);
            let complex = outline_crop(target, radius, at, scroll, true);
            let changed = full
                .chunks_exact(4)
                .zip(complex.chunks_exact(4))
                .filter(|(a, b)| a != b)
                .count();
            assert!(full==complex,"complex clip fully covering the primitive cannot change its ink; target={target:?}, at={at:?}, scroll={scroll}, changed_pixels={changed}");
        }
    }
}
