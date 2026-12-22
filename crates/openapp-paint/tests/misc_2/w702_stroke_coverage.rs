//! Exact scene controls for the approved canonical coverage recipe.
use openapp_geo::space::{Committed, Rect};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter, Stroke};
use skia_safe::{surfaces, ImageInfo};
fn render(offset: (f32, f32), scale: f32, pattern: openapp_paint::StrokePattern) -> Vec<u8> {
    let info = ImageInfo::new(
        (1100, 800),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    let mut surface = surfaces::raster(&info, None, None).unwrap();
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 245, 245, 247));
    let mut painter = build_test_painter(surface);
    painter.translate(offset.0, offset.1);
    painter.scale(scale, scale);
    painter.stroke_rrect(
        Rect::<Committed>::new(-3.0, -3.0, 306.0, 206.0),
        103.0,
        &Paint::Solid(Color::rgba(0, 105, 219, 173)),
        &Stroke::default().with_width(2.0).with_pattern(pattern),
    );
    let mut surface = drain_test_painter(painter).unwrap();
    let mut bytes = vec![0; 1100 * 800 * 4];
    assert!(surface.read_pixels(&info, &mut bytes, 4400, (0, 0)));
    let (w, h) = ((300.0 * scale) as usize, (200.0 * scale) as usize);
    let mut crop = Vec::new();
    for y in 0..h {
        let start = ((y + offset.1 as usize) * 1100 + offset.0 as usize) * 4;
        crop.extend_from_slice(&bytes[start..start + w * 4]);
    }
    assert!(
        crop.chunks_exact(4).any(|p| p != [245, 245, 247, 255]),
        "missing stroke"
    );
    crop
}
#[test]
fn alpha_strokes_are_exact_across_clipped_placement_and_tile_seams() {
    // The approved area recipe has no patterned rounded stroke; the painter
    // strokes the path for one, below.
    for scale in [1.0, 1.25, 2.0] {
        let a = render((0.0, 0.0), scale, openapp_paint::StrokePattern::Solid);
        let b = render((150.0, 110.0), scale, openapp_paint::StrokePattern::Solid);
        let changed = a
            .chunks_exact(4)
            .zip(b.chunks_exact(4))
            .filter(|(a, b)| a != b)
            .count();
        assert_eq!(a, b, "scale {scale}: {changed} changed pixels");
    }
}
// SEAM-TEST-TAXONOMY: cell=STROKE-PATTERN × L8; kind=mechanism-witness; mechanism=a dashed or dotted rounded outline paints gaps: less ink than the solid outline, and some
#[test]
fn a_patterned_rounded_stroke_paints_its_gaps() {
    use openapp_paint::StrokePattern::{Dashed, Dotted, Solid};
    let ink = |pattern| {
        render((0.0, 0.0), 1.0, pattern)
            .chunks_exact(4)
            .filter(|p| *p != [245, 245, 247, 255])
            .count()
    };
    let solid = ink(Solid);
    for pattern in [Dashed, Dotted] {
        let painted = ink(pattern);
        assert!(
            painted > 0 && painted < solid,
            "{pattern:?}: {painted} of {solid}"
        );
    }
}
#[test]
#[should_panic(expected = "rounded-stroke: unsupported singular transform")]
fn a_singular_transform_is_an_explicit_refusal() {
    let surface = surfaces::raster_n32_premul((32, 32)).unwrap();
    let mut painter = build_test_painter(surface);
    painter.scale(0.0, 1.0);
    painter.stroke_rrect(
        Rect::new(0.0, 0.0, 10.0, 10.0),
        3.0,
        &Paint::Solid(Color::rgb(255, 255, 255)),
        &Stroke::default(),
    );
}
#[test]
#[should_panic(expected = "rounded-stroke: unsupported perspective transform")]
fn a_perspective_transform_is_an_explicit_refusal() {
    let surface = surfaces::raster_n32_premul((32, 32)).unwrap();
    let mut painter = build_test_painter(surface);
    openapp_paint::test_support::with_test_canvas(&mut painter, |canvas| {
        canvas.set_matrix(
            &skia_safe::Matrix::new_all(1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.01, 0.0, 1.0).into(),
        );
    });
    painter.stroke_rrect(
        Rect::new(0.0, 0.0, 10.0, 10.0),
        3.0,
        &Paint::Solid(Color::rgb(255, 255, 255)),
        &Stroke::default(),
    );
}
