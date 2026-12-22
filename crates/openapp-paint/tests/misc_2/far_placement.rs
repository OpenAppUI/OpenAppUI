//! Drawing far outside the surface — a cell a million rows below the view — is
//! nothing to draw, never a refusal; and a shape so large that its far edges
//! leave the f32 pixel grid still draws the part on the surface.
use openapp_geo::space::{Committed, Point, Rect};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{
    Color, Image, LinearGradient, Paint, Painter, Path, Shadow, Stroke, StrokePattern,
};
use skia_safe::{surfaces, ImageInfo};

const SIDE: i32 = 64;

/// The surface's bytes after `draw`.
fn pixels(draw: impl FnOnce(&mut dyn Painter)) -> Vec<u8> {
    let info = ImageInfo::new_n32_premul((SIDE, SIDE), None);
    let mut surface = surfaces::raster(&info, None, None).unwrap();
    surface.canvas().clear(skia_safe::Color::TRANSPARENT);
    let mut painter = build_test_painter(surface);
    draw(&mut painter);
    let mut surface = drain_test_painter(painter).unwrap();
    let mut bytes = vec![0; (SIDE * SIDE * 4) as usize];
    assert!(surface.read_pixels(&info, &mut bytes, (SIDE * 4) as usize, (0, 0)));
    bytes
}

fn white() -> Paint {
    Paint::Solid(Color::rgb(255, 255, 255))
}

type Draw = fn(&mut dyn Painter, Rect<Committed>);

const DRAWS: [(&str, Draw); 9] = [
    ("fill_rect", |p, r| p.fill_rect(r, &white())),
    ("fill_rrect", |p, r| p.fill_rrect(r, 6.0, &white())),
    ("gradient", |p, r| {
        let paint = Paint::LinearGradient(LinearGradient::new(
            r.origin,
            Point::new(r.origin.x + r.size.width, r.origin.y),
            vec![(0.0, Color::rgb(255, 0, 0)), (1.0, Color::rgb(0, 0, 255))],
        ));
        p.fill_rrect(r, 6.0, &paint);
    }),
    ("stroke_rrect", |p, r| {
        p.stroke_rrect(r, 6.0, &white(), &Stroke::default());
    }),
    ("dashed", |p, r| {
        let dashed = Stroke::default().with_pattern(StrokePattern::Dashed);
        p.stroke_rrect(r, 6.0, &white(), &dashed);
    }),
    ("stroke_rect", |p, r| {
        p.stroke_rect(r, &white(), &Stroke::default());
    }),
    ("clip", |p, r| {
        p.save();
        p.clip_rrect(r, 6.0);
        p.fill_rect(Rect::new(0.0, 0.0, SIDE as f32, SIDE as f32), &white());
        p.restore();
    }),
    ("image", |p, r| {
        let bytes = openapp_paint::test_support::fixtures::sample_png_bytes(4, 4, [255, 0, 0, 255]);
        p.draw_image(&Image::from_encoded_bytes(&bytes).unwrap(), r);
    }),
    ("shadow", |p, r| {
        let shadow = Shadow::new(Point::new(0.0, 2.0), 4.0, Color::rgb(0, 0, 0));
        p.draw_shadow(&Path::rounded_rect(r, 6.0), &shadow);
    }),
];

// SEAM-TEST-TAXONOMY: cell=PAINT-FAR × L8; kind=mechanism-witness; mechanism=each rectangle-placed painter call 20 to 40 million pixels away, on either axis and side, paints nothing and does not panic
#[test]
fn drawing_far_outside_the_surface_paints_nothing() {
    for far in [20_000_000.0_f32, 40_000_000.0, 1e12] {
        for (x, y) in [(far, 0.0), (0.0, far), (-far, 0.0), (0.0, -far)] {
            for (name, draw) in DRAWS {
                let placed = pixels(|p| draw(p, Rect::new(x, y, 40.0, 24.0)));
                let moved = pixels(|p| {
                    p.translate(x, y);
                    draw(p, Rect::new(0.0, 0.0, 40.0, 24.0));
                });
                for (how, painted) in [("placed", placed), ("moved", moved)] {
                    assert!(
                        painted.iter().all(|&b| b == 0),
                        "{name} {how} at ({x}, {y}) left ink on the surface"
                    );
                }
            }
        }
    }
}

// SEAM-TEST-TAXONOMY: cell=PAINT-FAR × L8; kind=mechanism-witness; mechanism=a rounded fill or clip whose far edge is past the f32 pixel grid draws the same visible pixels, its near corners included, as one that ends just off the surface
#[test]
fn a_shape_longer_than_the_pixel_grid_draws_its_visible_part() {
    let long = 60_000_000.0_f32;
    for (name, draw) in [DRAWS[1], DRAWS[3], DRAWS[6]] {
        for scale in [1.0_f32, 1.25] {
            let at = |rect: Rect<Committed>| {
                pixels(|p| {
                    p.scale(scale, scale);
                    draw(p, rect);
                })
            };
            let below = at(Rect::new(4.0, 4.0, 40.0, long));
            assert_eq!(below, at(Rect::new(4.0, 4.0, 40.0, 400.0)), "{name} down");
            assert!(below.iter().any(|&b| b != 0), "{name} drew something");
            assert_eq!(
                at(Rect::new(4.0, 40.0 - long, 40.0, long)),
                at(Rect::new(4.0, 40.0 - 400.0, 40.0, 400.0)),
                "{name} up"
            );
        }
    }
}
