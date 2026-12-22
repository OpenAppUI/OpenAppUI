use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{paint_box_border, Color, Paint, Stroke, StrokePattern};
use skia_safe::{surfaces, ImageInfo};

fn pixels_with_radius(width: f32, pattern: StrokePattern, radius: f32) -> Vec<u8> {
    let info = ImageInfo::new_n32_premul((48, 40), None);
    let mut surface = surfaces::raster(&info, None, None).unwrap();
    surface.canvas().clear(skia_safe::Color::TRANSPARENT);
    let mut painter = build_test_painter(surface);
    paint_box_border(
        &mut painter,
        openapp_geo::space::Rect::new(8.0, 8.0, 32.0, 24.0),
        radius,
        &Paint::Solid(Color::rgb(255, 255, 255)),
        &Stroke::default().with_width(width).with_pattern(pattern),
    );
    let mut surface = drain_test_painter(painter).unwrap();
    let mut bytes = vec![0; 48 * 40 * 4];
    assert!(surface.read_pixels(&info, &mut bytes, 48 * 4, (0, 0)));
    bytes
}

fn pixels(width: f32, pattern: StrokePattern) -> Vec<u8> {
    // A square box takes the kernel's rectangle patterns; a rounded one's are
    // below.
    pixels_with_radius(
        width,
        pattern,
        if pattern == StrokePattern::Solid {
            4.0
        } else {
            0.0
        },
    )
}

#[test]
fn box_border_stays_inside_outer_bounds_and_preserves_inner_space() {
    let p = pixels(4.0, StrokePattern::Solid);
    let alpha = |x: usize, y: usize| p[(y * 48 + x) * 4 + 3];
    assert_eq!(alpha(9, 20), 255);
    assert_eq!(alpha(24, 20), 0);
    for y in 0..40 {
        for x in 0..48 {
            if !(8..40).contains(&x) || !(8..32).contains(&y) {
                assert_eq!(alpha(x, y), 0);
            }
        }
    }
    let thick = pixels(30.0, StrokePattern::Solid);
    assert_eq!(thick[(20 * 48 + 24) * 4 + 3], 255);
}

#[test]
fn box_border_keeps_patterns_and_invalid_width_is_empty() {
    let solid = pixels(2.0, StrokePattern::Solid);
    let dashed = pixels(2.0, StrokePattern::Dashed);
    let dotted = pixels(2.0, StrokePattern::Dotted);
    let ink = |p: &[u8]| p.chunks_exact(4).map(|p| u64::from(p[3])).sum::<u64>();
    assert!(ink(&dashed) > 0 && ink(&dashed) < ink(&solid));
    assert!(ink(&dotted) > 0 && ink(&dotted) < ink(&solid));
    assert_ne!(dotted, dashed);
    for w in [0.0, -1.0, f32::INFINITY, f32::NAN] {
        assert_eq!(ink(&pixels(w, StrokePattern::Solid)), 0);
    }
}

// SEAM-TEST-TAXONOMY: cell=STROKE-PATTERN × L8; kind=mechanism-witness; mechanism=a dashed or dotted border on a rounded box paints gaps inside the box, like one on a square box
#[test]
fn rounded_box_border_patterns_paint_inside_the_box() {
    let ink = |p: &[u8]| p.chunks_exact(4).map(|p| u64::from(p[3])).sum::<u64>();
    let solid = ink(&pixels_with_radius(2.0, StrokePattern::Solid, 4.0));
    for pattern in [StrokePattern::Dashed, StrokePattern::Dotted] {
        let p = pixels_with_radius(2.0, pattern, 4.0);
        assert!(ink(&p) > 0 && ink(&p) < solid, "{pattern:?}");
        for y in 0..40 {
            for x in 0..48 {
                if !(8..40).contains(&x) || !(8..32).contains(&y) {
                    assert_eq!(p[(y * 48 + x) * 4 + 3], 0, "{pattern:?} at ({x}, {y})");
                }
            }
        }
    }
}
