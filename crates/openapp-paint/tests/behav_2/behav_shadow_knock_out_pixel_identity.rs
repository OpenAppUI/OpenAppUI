//! A shadow followed by the fill that hides its interior paints the same
//! pixels as the shadow drawn whole.
//!
//! The raster painter holds a nine-slice shadow blit back for one op. When
//! that op is an opaque solid `fill_rrect`, the part of the shadow the fill
//! covers completely is not drawn. Every other op (here: `save`) draws the
//! shadow whole first, which is the reference. Both frames must match byte
//! for byte across scales, sub-pixel positions, radii, fills that are larger,
//! smaller or elsewhere, and fills that are not opaque.

#![forbid(unsafe_code)]

type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter, Path, Shadow};
use skia_safe::{surfaces, ImageInfo};

const W: i32 = 420;
const H: i32 = 360;

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(x, y),
        size: openapp_geo::Size { width, height },
    }
}

fn read(surface: &mut skia_safe::Surface) -> Vec<u8> {
    let row_bytes = (W as usize) * 4;
    let mut rgba = vec![0u8; (H as usize) * row_bytes];
    let info = ImageInfo::new(
        (W, H),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    assert!(surface.read_pixels(&info, &mut rgba, row_bytes, (0, 0)));
    rgba
}

struct Case {
    scale: f32,
    shift: (f32, f32),
    casting: Rect,
    radius: f32,
    fill: Rect,
    fill_radius: f32,
    paint: Paint,
}

/// One frame: a backdrop, the shadow, then the fill. `whole` puts a
/// `save`/`restore` between the two, so the shadow is drawn whole.
fn frame(case: &Case, whole: bool) -> Vec<u8> {
    let info = ImageInfo::new_n32_premul((W, H), None);
    let surface = surfaces::raster(&info, None, None).expect("surface");
    let mut painter = build_test_painter(surface);
    painter.fill_rect(
        rect(0.0, 0.0, W as f32, H as f32),
        &Paint::Solid(Color::rgba(240, 236, 228, 255)),
    );
    painter.save();
    painter.translate(case.shift.0, case.shift.1);
    painter.scale(case.scale, case.scale);
    let shadow = Shadow::new(
        openapp_geo::space::Point::new(0.0, 3.0),
        9.0,
        Color::rgba(20, 30, 60, 90),
    );
    painter.draw_shadow(&Path::rounded_rect(case.casting, case.radius), &shadow);
    if whole {
        painter.save();
        painter.restore();
    }
    painter.fill_rrect(case.fill, case.fill_radius, &case.paint);
    painter.restore();
    let mut surface = drain_test_painter(painter).expect("surface back");
    read(&mut surface)
}

fn cases() -> Vec<(String, Case)> {
    let opaque = || Paint::Solid(Color::rgba(250, 250, 252, 255));
    let mut out = Vec::new();
    for scale in [1.0f32, 1.25, 2.0] {
        for shift in [(0.0f32, 0.0f32), (0.5, 0.25), (0.984_375, 0.015_625)] {
            for radius in [0.0f32, 6.0, 14.5, 400.0] {
                for size in [(150.0f32, 110.0f32), (150.375, 110.625)] {
                    let casting = rect(24.0, 20.0, size.0, size.1);
                    out.push((
                        format!("scale={scale} shift={shift:?} radius={radius} size={size:?}"),
                        Case {
                            scale,
                            shift,
                            casting,
                            radius,
                            fill: casting,
                            fill_radius: radius,
                            paint: opaque(),
                        },
                    ));
                }
            }
        }
    }
    let casting = rect(24.0, 20.0, 150.0, 110.0);
    let other = |name: &str, fill: Rect, fill_radius: f32, paint: Paint| {
        (
            name.to_string(),
            Case {
                scale: 2.0,
                shift: (0.5, 0.5),
                casting,
                radius: 10.0,
                fill,
                fill_radius,
                paint,
            },
        )
    };
    out.push(other(
        "fill larger than the shadow",
        rect(4.0, 4.0, 190.0, 160.0),
        10.0,
        opaque(),
    ));
    out.push(other(
        "fill smaller and rounder",
        rect(60.0, 50.0, 70.0, 40.0),
        20.0,
        opaque(),
    ));
    out.push(other(
        "fill elsewhere",
        rect(120.0, 100.0, 60.0, 50.0),
        4.0,
        opaque(),
    ));
    out.push(other(
        "translucent fill",
        casting,
        10.0,
        Paint::Solid(Color::rgba(250, 250, 252, 128)),
    ));
    out.push(other(
        "nearly opaque fill",
        casting,
        10.0,
        Paint::Solid(Color::rgba(250, 250, 252, 254)),
    ));
    out
}

#[test]
fn knocked_out_shadow_matches_the_whole_shadow() {
    let cases = cases();
    assert_eq!(cases.len(), 3 * 3 * 4 * 2 + 5);
    for (name, case) in &cases {
        let whole = frame(case, true);
        let held = frame(case, false);
        let differing = whole
            .chunks_exact(4)
            .zip(held.chunks_exact(4))
            .filter(|(a, b)| a != b)
            .count();
        assert_eq!(differing, 0, "{name}: {differing} pixels differ");
    }
}

/// A shadow that is the frame's last op is still drawn: the held-back blit
/// lands when the painter gives its surface back.
#[test]
fn trailing_shadow_is_drawn() {
    let info = ImageInfo::new_n32_premul((W, H), None);
    let surface = surfaces::raster(&info, None, None).expect("surface");
    let mut painter = build_test_painter(surface);
    let shadow = Shadow::new(
        openapp_geo::space::Point::new(0.0, 0.0),
        4.0,
        Color::rgba(0, 0, 0, 255),
    );
    painter.draw_shadow(
        &Path::rounded_rect(rect(40.0, 40.0, 200.0, 160.0), 8.0),
        &shadow,
    );
    let mut surface = drain_test_painter(painter).expect("surface back");
    let rgba = read(&mut surface);
    let at = |x: usize, y: usize| rgba[(y * W as usize + x) * 4 + 3];
    assert_eq!(at(140, 120), 255, "the shadow body is missing");
    assert_eq!(at(5, 5), 0);
}
