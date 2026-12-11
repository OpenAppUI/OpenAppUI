//! Exact per-placement stroke reference; no comparison tolerance or widget-name dispatch.
use crate::style_support::roster::InvariantStroke;
use openapp_geo::space::{Committed, Point, Rect};
use openapp_paint::{Color, Paint, Path, PathBuilder, Stroke};
#[derive(Debug)]
pub(super) struct Reference {
    recipe: InvariantStroke,
    ink: Color,
    stroke: Stroke,
    expected: Vec<u8>,
}
pub(super) fn observe(
    recipe: InvariantStroke,
    box_rect: Option<Rect<Committed>>,
    path: &Path,
    paint: &Paint,
    stroke: &Stroke,
) -> (Rect<Committed>, Reference, Vec<u8>) {
    let Paint::Solid(ink) = paint else {
        panic!("declared artwork requires solid ink")
    };
    let bounds = path.bounds().expect("declared stroke requires geometry");
    let (rect, expected) = match recipe {
        InvariantStroke::BoxTick => {
            let r = box_rect.expect("box tick must follow its actual box");
            let side = r.size.width;
            let point = |x, y| Point::new(r.origin.x + side * x, r.origin.y + side * y);
            (
                r,
                PathBuilder::new()
                    .move_to(point(0.25, 0.55))
                    .line_to(point(0.44, 0.71))
                    .line_to(point(0.76, 0.29))
                    .build(),
            )
        }
        InvariantStroke::MenuTick => {
            let cx = bounds.origin.x + bounds.size.width * 0.5;
            let cy = bounds.origin.y + bounds.size.height * 0.5;
            let font = openapp_style::Theme::light().type_scale.small;
            let w = font * 0.72;
            let h = font * 0.52;
            (
                bounds,
                PathBuilder::new()
                    .move_to(Point::new(cx - w * 0.5, cy - h * 0.16))
                    .line_to(Point::new(cx - w * 0.5 + w * 0.30, cy + h * 0.5))
                    .line_to(Point::new(cx + w * 0.5, cy - h * 0.5))
                    .build(),
            )
        }
    };
    (
        rect,
        Reference {
            recipe,
            ink: *ink,
            stroke: *stroke,
            expected: tick_raster(&expected, paint, stroke),
        },
        tick_raster(path, paint, stroke),
    )
}
pub(super) fn artwork_matches(
    a: &[u8],
    ar: Option<&Reference>,
    b: &[u8],
    br: Option<&Reference>,
) -> bool {
    match (ar, br) {
        (None, None) => a == b,
        (Some(ar), Some(br)) => {
            ar.recipe == br.recipe
                && ar.ink == br.ink
                && ar.stroke == br.stroke
                && !a.is_empty()
                && !b.is_empty()
                && a == ar.expected
                && b == br.expected
        }
        _ => false,
    }
}
fn tick_raster(path: &Path, paint: &Paint, stroke: &Stroke) -> Vec<u8> {
    use openapp_paint::Painter;
    let rect = path.bounds().expect("recorded stroke has geometry");
    let pad = stroke.width.max(1.0) * 2.0 + 2.0;
    let width = ((rect.size.width + pad * 2.0) * 4.0).ceil() as u32;
    let height = ((rect.size.height + pad * 2.0) * 4.0).ceil() as u32;
    let mut surface = openapp_widgets_testkit::new_skia_surface(width, height);
    surface.canvas().clear(skia_safe::Color::TRANSPARENT);
    let mut painter = openapp_paint::test_support::build_test_painter(surface);
    painter.scale(4.0, 4.0);
    painter.translate(pad - rect.origin.x, pad - rect.origin.y);
    painter.stroke_path(path, paint, stroke);
    let mut surface = openapp_paint::test_support::drain_test_painter(painter).unwrap();
    let info = skia_safe::ImageInfo::new(
        (width as i32, height as i32),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    let mut rgba = vec![0; (width * height * 4) as usize];
    assert!(surface.read_pixels(&info, &mut rgba, width as usize * 4, (0, 0)));
    assert!(
        rgba.chunks_exact(4).any(|pixel| pixel[3] != 0),
        "stroke must contribute actual ink"
    );
    rgba
}
#[test]
fn per_placement_artwork_rejects_missing_changed_or_mismatched_reference() {
    let reference = || Reference {
        recipe: InvariantStroke::BoxTick,
        ink: Color::rgb(0, 0, 0),
        stroke: Stroke::default(),
        expected: vec![1, 2, 3, 255],
    };
    let a = reference();
    let b = reference();
    assert!(artwork_matches(
        &a.expected,
        Some(&a),
        &b.expected,
        Some(&b)
    ));
    assert!(!artwork_matches(&[], Some(&a), &b.expected, Some(&b)));
    assert!(!artwork_matches(
        &[2, 2, 3, 255],
        Some(&a),
        &b.expected,
        Some(&b)
    ));
    assert!(!artwork_matches(&a.expected, None, &b.expected, Some(&b)));
    let mut changed = reference();
    changed.stroke.width += 1.0;
    assert!(!artwork_matches(
        &a.expected,
        Some(&a),
        &changed.expected,
        Some(&changed)
    ));
    let mut changed = reference();
    changed.ink = Color::rgb(255, 0, 0);
    assert!(!artwork_matches(
        &a.expected,
        Some(&a),
        &changed.expected,
        Some(&changed)
    ));
}

#[test]
fn actual_tick_reference_rejects_mirrored_shape_and_preserves_each_placement() {
    crate::common::on_main(|| {
        let paint = Paint::Solid(Color::rgb(0, 0, 0));
        let stroke = Stroke::default();
        let path = |r: Rect<Committed>, flipped: bool| {
            let point = |x, y| {
                Point::new(
                    r.origin.x + r.size.width * if flipped { 1.0 - x } else { x },
                    r.origin.y + r.size.width * y,
                )
            };
            PathBuilder::new()
                .move_to(point(0.25, 0.55))
                .line_to(point(0.44, 0.71))
                .line_to(point(0.76, 0.29))
                .build()
        };
        let left = Rect::new(10.25, 3.0, 18.0, 18.0);
        let right = Rect::new(331.75, 3.0, 18.0, 18.0);
        let (_, a, ab) = observe(
            InvariantStroke::BoxTick,
            Some(left),
            &path(left, false),
            &paint,
            &stroke,
        );
        let (_, b, bb) = observe(
            InvariantStroke::BoxTick,
            Some(right),
            &path(right, false),
            &paint,
            &stroke,
        );
        assert!(artwork_matches(&ab, Some(&a), &bb, Some(&b)));
        let (_, bad, bytes) = observe(
            InvariantStroke::BoxTick,
            Some(right),
            &path(right, true),
            &paint,
            &stroke,
        );
        assert!(!artwork_matches(&ab, Some(&a), &bytes, Some(&bad)));
    });
}
#[test]
fn empty_caret_reflection_rejects_missing_stationary_or_shifted_ink() {
    let left = vec![(6, 3, [1, 2, 3, 0])];
    let right = vec![(329, 3, [1, 2, 3, 0])];
    assert!(super::mirrors_about_the_field(&left, &right, 336.0));
    let empty = Vec::new();
    assert!(!super::mirrors_about_the_field(&empty, &empty, 336.0));
    assert!(!super::mirrors_about_the_field(&left, &left, 336.0));
    assert!(!super::mirrors_about_the_field(
        &left,
        &vec![(328, 3, [1, 2, 3, 0])],
        336.0
    ));
}
