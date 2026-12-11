//! P4.5 V-22 painted-pixel ship-gate — Image widget.
//!
//! Per `docs/build/phase4/INDEX.md` § D8: a 64×64 fixture image
//! renders into the Image widget; the central pixel + corner pixels
//! pass the spec contract. v0.1 ships the painted-pixel assertions
//! rather than full PNG goldens because the decoded-image surface is
//! Skia-allocated and the Image widget's paint body is pixel-stable
//! across runs (no transient state).

use openapp_widget::Styled as _;
use std::sync::Arc;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, ImageSource, Paint, Painter};
use openapp_widgets::{ImageFit, ImageWidget};

const SURFACE_W: i32 = 96;
const SURFACE_H: i32 = 96;
const IMAGE_BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(16.0, 16.0),
    size: Size {
        width: 64.0,
        height: 64.0,
    },
};

/// Build a 64×64 magenta PNG fixture in-memory via skia_safe.
fn build_magenta_png_fixture() -> Arc<[u8]> {
    let info = skia_safe::ImageInfo::new_n32_premul((64, 64), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("test surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 0, 255));
    let snapshot = surface.image_snapshot();
    let data = snapshot
        .encode(None, skia_safe::EncodedImageFormat::PNG, 100)
        .expect("encode png");
    let bytes: Arc<[u8]> = Arc::from(data.as_bytes().to_vec().into_boxed_slice());
    bytes
}

fn render_image_to_surface(img: &ImageWidget) -> skia_safe::Surface {
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("test surface");
    // Clear surface to known white background outside the image
    // bounds, so any paint-body misroute is detectable.
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
    let mut painter = build_test_painter(surface);
    // First, paint white-background fill via the public Painter
    // surface so the trace counters increment (the Avatar/Image paint
    // body relies on the canvas being initialized to a known state).
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
        },
        &Paint::Solid(Color::rgba(255, 255, 255, 255)),
    );
    let fixture = openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light());
    openapp_widgets_testkit::paint_prepared_fixture((img, IMAGE_BOUNDS, &fixture), &mut painter);
    drain_test_painter(painter).expect("test-mode painter yields surface")
}

fn read_pixel(surface: &mut skia_safe::Surface, x: i32, y: i32) -> (u8, u8, u8, u8) {
    let info = skia_safe::ImageInfo::new_n32_premul((1, 1), None);
    let mut buf = [0u8; 4];
    let row_bytes = 4;
    let ok = surface.read_pixels(&info, &mut buf, row_bytes, (x, y));
    assert!(ok, "read_pixels failed at ({},{})", x, y);
    // n32 premul layout is BGRA on Apple; convert to RGBA for asserts.
    (buf[2], buf[1], buf[0], buf[3])
}

// SEAM-TEST-TAXONOMY: cell=D6×L5; kind=ship-gate; mechanism=v22-image-painted-pixel
#[test]
fn image_widget_renders_decoded_pixels_in_bounds_with_cover_fit() {
    let png_bytes = build_magenta_png_fixture();
    let img = ImageWidget::new(ImageSource::Bytes(png_bytes))
        .fit(ImageFit::Cover)
        .corner_radius(8.0);
    let mut surface = render_image_to_surface(&img);
    // Central pixel — the magenta image dominates the 64×64 bounds.
    let center = read_pixel(&mut surface, 48, 48);
    assert_eq!(
        center.0, 255,
        "center pixel red channel should be 255 (magenta image)"
    );
    assert_eq!(center.2, 255, "center pixel blue channel should be 255");
    assert!(
        center.1 < 50,
        "center pixel green channel should be near 0 (magenta = R+B, no G); got {}",
        center.1
    );
}

// SEAM-TEST-TAXONOMY: cell=D6×L5; kind=ship-gate; mechanism=v22-image-painted-pixel
#[test]
fn image_widget_corner_radius_clips_corners() {
    let png_bytes = build_magenta_png_fixture();
    let img = ImageWidget::new(ImageSource::Bytes(png_bytes))
        .fit(ImageFit::Cover)
        .corner_radius(16.0);
    let mut surface = render_image_to_surface(&img);
    // Corner pixel of the image's bounding rect — with corner_radius=16,
    // the top-left corner is clipped, so the corner pixel should be
    // the background (white) instead of magenta.
    let tl_corner = read_pixel(&mut surface, 17, 17);
    // Allow some anti-aliasing slack: corner should be predominantly
    // white (255,255,255) — green channel near 255 confirms the
    // background shows through.
    assert!(
        tl_corner.1 > 200,
        "top-left corner should be clipped to white background \
         (corner_radius=16 in 64×64); got green={}, full={:?}",
        tl_corner.1,
        tl_corner
    );
}
