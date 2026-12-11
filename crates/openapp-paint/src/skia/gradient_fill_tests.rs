use skia_safe::{surfaces, ImageInfo};

use super::*;
use crate::skia::painter::SkiaPainter;
use crate::{Color, Paint, Painter};
use openapp_geo::space::{Point, Rect as SpaceRect};

const W: i32 = 96;
const H: i32 = 64;

fn painter() -> SkiaPainter<'static> {
    let info = ImageInfo::new_n32_premul((W, H), None);
    SkiaPainter::for_test(surfaces::raster(&info, None, None).expect("raster surface"))
}

fn gradient(start: (f32, f32), end: (f32, f32), stops: &[(f32, (u8, u8, u8))]) -> LinearGradient {
    LinearGradient::new(
        Point::new(start.0, start.1),
        Point::new(end.0, end.1),
        stops
            .iter()
            .map(|(at, (r, g, b))| (*at, Color::rgb(*r, *g, *b)))
            .collect(),
    )
}

/// The exact colour of the gradient at a device pixel centre, in doubles.
fn expected(g: &LinearGradient, x: i32, y: i32) -> [f64; 3] {
    let (ax, ay) = (
        f64::from(g.end.x - g.start.x),
        f64::from(g.end.y - g.start.y),
    );
    let t = ((f64::from(x) + 0.5 - f64::from(g.start.x)) * ax
        + (f64::from(y) + 0.5 - f64::from(g.start.y)) * ay)
        / (ax * ax + ay * ay);
    let channels = |c: Color| [f64::from(c.r()), f64::from(c.g()), f64::from(c.b())];
    let (first, last) = (g.stops[0], g.stops[g.stops.len() - 1]);
    if t < f64::from(first.0) {
        return channels(first.1);
    }
    for pair in g.stops.windows(2) {
        let (low, high) = (f64::from(pair[0].0), f64::from(pair[1].0));
        if t < high {
            let u = (t - low) / (high - low);
            let (a, b) = (channels(pair[0].1), channels(pair[1].1));
            return [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * u);
        }
    }
    channels(last.1)
}

fn read(p: SkiaPainter<'static>) -> Vec<u8> {
    let mut surface = p.into_test_surface().expect("test painter has its surface");
    let info = ImageInfo::new((W, H), ColorType::RGBA8888, AlphaType::Premul, None);
    let mut pixels = vec![0u8; (W * H * 4) as usize];
    assert!(surface.read_pixels(&info, &mut pixels, (W * 4) as usize, (0, 0)));
    pixels
}

fn rgb(pixels: &[u8], x: i32, y: i32) -> [u8; 3] {
    let at = ((y * W + x) * 4) as usize;
    [pixels[at], pixels[at + 1], pixels[at + 2]]
}

/// Every pixel of the filled rectangle is within half a level of the exact
/// gradient (rounded), pixels outside it keep the backdrop, and alpha is full.
fn assert_exact(g: &LinearGradient, rect: (i32, i32, i32, i32)) {
    let mut p = painter();
    let backdrop = Color::rgb(1, 2, 3);
    p.fill_rect(
        SpaceRect::new(0.0, 0.0, W as f32, H as f32),
        &Paint::Solid(backdrop),
    );
    p.fill_rect(
        SpaceRect::new(rect.0 as f32, rect.1 as f32, rect.2 as f32, rect.3 as f32),
        &Paint::LinearGradient(g.clone()),
    );
    let pixels = read(p);
    for y in 0..H {
        for x in 0..W {
            let got = rgb(&pixels, x, y);
            let inside = x >= rect.0 && x < rect.0 + rect.2 && y >= rect.1 && y < rect.1 + rect.3;
            if !inside {
                assert_eq!(got, [1, 2, 3], "backdrop changed at ({x},{y})");
                continue;
            }
            assert_eq!(pixels[((y * W + x) * 4 + 3) as usize], 255);
            let want = expected(g, x, y);
            for channel in 0..3 {
                let off = (f64::from(got[channel]) - want[channel]).abs();
                assert!(
                    off <= 0.5 + 1e-3,
                    "({x},{y}) channel {channel}: got {} want {:.4}",
                    got[channel],
                    want[channel]
                );
            }
        }
    }
}

const TWO: &[(f32, (u8, u8, u8))] = &[(0.0, (0x5E, 0xDE, 0xB6)), (1.0, (0x30, 0xAC, 0x9A))];
const MANY: &[(f32, (u8, u8, u8))] = &[
    (0.1, (255, 0, 0)),
    (0.4, (0, 255, 0)),
    (0.4, (0, 0, 255)),
    (0.9, (250, 250, 10)),
];

#[test]
fn a_horizontal_gradient_is_exact() {
    assert_exact(&gradient((8.0, 0.0), (80.0, 0.0), TWO), (4, 6, 88, 50));
}

#[test]
fn a_vertical_gradient_is_exact() {
    assert_exact(&gradient((0.0, 10.0), (0.0, 50.0), TWO), (4, 2, 60, 60));
}

#[test]
fn a_slanted_gradient_is_exact() {
    assert_exact(&gradient((10.0, 5.0), (70.0, 55.0), TWO), (0, 0, W, H));
}

#[test]
fn a_reversed_gradient_is_exact() {
    assert_exact(&gradient((80.0, 60.0), (20.0, 10.0), TWO), (3, 3, 90, 58));
    assert_exact(&gradient((80.0, 0.0), (8.0, 0.0), TWO), (3, 3, 90, 58));
}

#[test]
fn several_stops_with_a_hard_edge_are_exact_away_from_the_edge() {
    // Either side of a hard edge is exact; the pixel the edge crosses may
    // take either colour, so the edge sits between pixel centres here.
    assert_exact(&gradient((0.0, 0.0), (80.0, 0.0), MANY), (0, 0, W, H));
    assert_exact(&gradient((0.0, 0.0), (80.0, 40.0), MANY), (0, 0, W, H));
}

#[test]
fn a_whole_pixel_move_gives_the_same_colours() {
    let g = gradient((10.0, 5.0), (70.0, 55.0), TWO);
    let draw = |shift: f32| {
        let mut p = painter();
        p.save();
        p.translate(shift, shift);
        p.fill_rect(
            SpaceRect::new(8.0, 8.0, 40.0, 30.0),
            &Paint::LinearGradient(g.clone()),
        );
        p.restore();
        read(p)
    };
    let (here, there) = (draw(0.0), draw(7.0));
    for y in 8..38 {
        for x in 8..48 {
            assert_eq!(rgb(&here, x, y), rgb(&there, x + 7, y + 7), "({x},{y})");
        }
    }
}

#[test]
fn the_clip_bounds_the_fill() {
    let g = gradient((0.0, 0.0), (96.0, 0.0), TWO);
    let mut p = painter();
    p.fill_rect(
        SpaceRect::new(0.0, 0.0, W as f32, H as f32),
        &Paint::Solid(Color::rgb(1, 2, 3)),
    );
    p.save();
    p.clip_rect(SpaceRect::new(20.0, 10.0, 30.0, 20.0));
    p.fill_rect(
        SpaceRect::new(0.0, 0.0, W as f32, H as f32),
        &Paint::LinearGradient(g.clone()),
    );
    p.restore();
    let pixels = read(p);
    for y in 0..H {
        for x in 0..W {
            let inside = (20..50).contains(&x) && (10..30).contains(&y);
            assert_eq!(rgb(&pixels, x, y) == [1, 2, 3], !inside, "({x},{y})");
        }
    }
}

fn fill(canvas: &Canvas, rect: Rect, gradient: &LinearGradient) -> bool {
    let Area::Pixels(pixels) = area(canvas, rect) else {
        return false;
    };
    ramp(canvas, gradient, (pixels.left, pixels.top))
        .is_some_and(|ramp| write_ramp(canvas, pixels, &ramp))
}

#[test]
fn fills_this_module_does_not_take_are_declined() {
    let surface = || {
        let info = ImageInfo::new_n32_premul((W, H), None);
        surfaces::raster(&info, None, None).expect("raster surface")
    };
    let rect = Rect::from_xywh(4.0, 4.0, 40.0, 40.0);
    let opaque = gradient((0.0, 0.0), (40.0, 0.0), TWO);

    let mut plain = surface();
    assert!(fill(plain.canvas(), rect, &opaque));

    // A translucent stop must blend, so it is not a plain overwrite.
    let mut translucent = opaque.clone();
    translucent.stops[1].1 = Color::rgba(0, 0, 0, 128);
    assert!(!fill(plain.canvas(), rect, &translucent));

    // An edge between pixel boundaries needs partial coverage.
    assert!(!fill(
        plain.canvas(),
        Rect::from_xywh(4.5, 4.0, 40.0, 40.0),
        &opaque
    ));

    // A rotated target does not keep the rectangle on the pixel grid.
    let mut turned = surface();
    turned.canvas().rotate(10.0, None);
    assert!(!fill(turned.canvas(), rect, &opaque));

    // A clip that is not one rectangle cannot bound a plain overwrite.
    let mut round = surface();
    round
        .canvas()
        .clip_rrect(skia_safe::RRect::new_oval(rect), None, Some(true));
    assert!(!fill(round.canvas(), rect, &opaque));
}
