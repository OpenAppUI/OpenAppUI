//! Every actual paragraph route places a marker on one device grid.
use openapp_geo::{
    space::{Committed, Point, Rect},
    Size,
};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, PaintCacheKey, Painter, Paragraph};
use std::sync::Arc;
struct Marker;
impl openapp_paint::__private::ParagraphSeal for Marker {}
impl Paragraph for Marker {
    fn intrinsic_size(&self) -> Size {
        Size {
            width: 3.0,
            height: 3.0,
        }
    }
    fn record(&self, p: &mut openapp_paint::ParagraphRecorder) {
        let origin = openapp_geo::space::Point::<openapp_geo::space::Local>::ZERO;
        p.fill_rect(
            Rect::new(origin.x, origin.y, 3.0, 3.0),
            &Paint::Solid(Color::rgb(255, 255, 255)),
        );
    }
    fn cache_key(&self) -> Option<PaintCacheKey> {
        Some(PaintCacheKey::new(
            "grid marker".into(),
            "fixture".into(),
            13.0,
            0xffffffff,
            3.0,
        ))
    }
}
fn pixels(route: u8, scale: f32, offset: f32) -> Vec<u8> {
    let surface =
        skia_safe::surfaces::raster_n32_premul(((500.0 * scale) as i32, (60.0 * scale) as i32))
            .unwrap();
    let mut p = build_test_painter(surface);
    p.clear_active_clip(Color::rgba(0, 0, 0, 0));
    p.scale(scale, scale);
    p.translate(offset, 0.0);
    let origin = Point::<Committed>::new(f32::from_bits(139.125f32.to_bits() - 1), 5.375);
    match route {
        0 => p.draw_paragraph(&Marker, origin),
        1 => {
            p.draw_paragraph_cached(Arc::new(Marker), origin);
            p.clear_active_clip(Color::rgba(0, 0, 0, 0));
            p.draw_paragraph_cached(Arc::new(Marker), origin);
        }
        2 => p.draw_recorded_paragraph(&Marker.recorded(), origin),
        3 => p.draw_recorded_paragraph_cached(Marker.recorded(), origin),
        _ => unreachable!(),
    }
    let mut surface = drain_test_painter(p).unwrap();
    let info = skia_safe::ImageInfo::new(
        ((60.0 * scale) as i32, (45.0 * scale) as i32),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let mut data = vec![0; (60.0 * scale) as usize * (45.0 * scale) as usize * 4];
    assert!(surface.read_pixels(
        &info,
        &mut data,
        (60.0 * scale) as usize * 4,
        (((128.0 + offset) * scale) as i32, 0)
    ));
    data
}
#[test]
fn all_four_routes_and_a_real_cache_hit_use_the_same_device_origin() {
    for scale in [1.0, 2.0] {
        let reference = pixels(0, scale, 0.0);
        let ink: Vec<_> = reference.chunks_exact(4).filter(|p| p[3] > 0).collect();
        assert_eq!(
            ink.len(),
            (3.0 * scale) as usize * (3.0 * scale) as usize,
            "nearest-grid marker has exactly its device area"
        );
        assert!(
            ink.iter().all(|p| p[3] == 255),
            "origin decision must align both device edges; no fractional fringe"
        );
        for route in 0..4 {
            for offset in [0.0, 150.0, 289.0] {
                assert!(
                    reference == pixels(route, scale, offset),
                    "route{route}, scale{scale}, offset{offset}: exact paint bytes"
                );
            }
        }
    }
}

#[test]
#[should_panic(expected = "paragraph-origin: singular transform")]
fn a_singular_paragraph_transform_is_refused_before_paint() {
    let surface = skia_safe::surfaces::raster_n32_premul((40, 40)).unwrap();
    let mut p = build_test_painter(surface);
    p.scale(0.0, 1.0);
    p.draw_paragraph(&Marker, Point::new(2.0, 2.0));
}
#[test]
#[should_panic(expected = "paragraph-origin: unsupported perspective")]
fn a_perspective_paragraph_transform_is_refused_before_paint() {
    let surface = skia_safe::surfaces::raster_n32_premul((40, 40)).unwrap();
    let mut p = build_test_painter(surface);
    openapp_paint::test_support::with_test_canvas(&mut p, |canvas| {
        canvas.concat(&skia_safe::Matrix::new_all(
            1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.01, 0.0, 1.0,
        ));
    });
    p.draw_paragraph(&Marker, Point::new(2.0, 2.0));
}

struct RoundedMarker;
impl openapp_paint::__private::ParagraphSeal for RoundedMarker {}
impl Paragraph for RoundedMarker {
    fn intrinsic_size(&self) -> Size {
        Size {
            width: 80.0,
            height: 60.0,
        }
    }
    fn record(&self, p: &mut openapp_paint::ParagraphRecorder) {
        let origin = openapp_geo::space::Point::<openapp_geo::space::Local>::ZERO;
        p.stroke_rrect(
            Rect::new(origin.x + 10.25, origin.y + 10.5, 50.0, 35.0),
            9.25,
            &Paint::Solid(Color::rgba(0, 105, 219, 173)),
            &openapp_paint::Stroke::default().with_width(2.0),
        );
    }
}
fn rounded_recording_pixels(route: u8, scale: f32) -> Vec<u8> {
    let surface = skia_safe::surfaces::raster_n32_premul((240, 180)).unwrap();
    let mut p = build_test_painter(surface);
    p.clear_active_clip(Color::rgba(0, 0, 0, 0));
    p.scale(scale, scale);
    let origin = Point::<Committed>::new(20.0, 20.0);
    match route {
        0 => p.draw_paragraph(&RoundedMarker, origin),
        1 => p.draw_paragraph_cached(Arc::new(RoundedMarker), origin),
        2 => p.draw_recorded_paragraph(&RoundedMarker.recorded(), origin),
        3 => p.draw_recorded_paragraph_cached(RoundedMarker.recorded(), origin),
        _ => unreachable!(),
    }
    let mut surface = drain_test_painter(p).unwrap();
    let info = skia_safe::ImageInfo::new(
        (240, 180),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let mut data = vec![0; 240 * 180 * 4];
    assert!(surface.read_pixels(&info, &mut data, 240 * 4, (0, 0)));
    assert!(
        data.chunks_exact(4).any(|p| p[3] > 0),
        "missing stroke cannot pass"
    );
    data
}
// Typed recording must replay geometry through the RECEIVING kernel; this
// exact control is RED before changing representation, not a lifted allowance.
#[test]
fn recorded_rounded_strokes_replay_receiving_geometry_without_resampling() {
    for scale in [1.0, 1.25, 2.0] {
        let reference = rounded_recording_pixels(0, scale);
        for route in 1..4 {
            assert_eq!(
                reference,
                rounded_recording_pixels(route, scale),
                "exact receiving geometry: route{route}, scale{scale}"
            );
        }
    }
}
