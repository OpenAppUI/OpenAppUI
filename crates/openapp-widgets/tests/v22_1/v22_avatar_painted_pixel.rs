//! P4.5 V-22 painted-pixel ship-gates — Avatar widget.
//!
//! Per `docs/build/phase4/INDEX.md` § D8: three Avatar goldens —
//! initials (deterministic color), image (cover fit), status indicator
//! (overlay visible). v0.1 ships painted-pixel assertions on the
//! deterministic-color and overlay regions; the assertions are
//! pixel-stable across runs because the color formula is pure-
//! functional and the paint body has no transient state.

use std::sync::Arc;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, ImageSource, Paint, Painter};
use openapp_widgets::{avatar, AvatarShape, AvatarStatus};

const SURFACE_W: i32 = 80;
const SURFACE_H: i32 = 80;
const AVATAR_SIZE: f32 = 48.0;
const AVATAR_BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(16.0, 16.0),
    size: Size {
        width: AVATAR_SIZE,
        height: AVATAR_SIZE,
    },
};

fn build_magenta_png_fixture() -> Arc<[u8]> {
    let info = skia_safe::ImageInfo::new_n32_premul((48, 48), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("test surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 0, 255));
    let snapshot = surface.image_snapshot();
    let data = snapshot
        .encode(None, skia_safe::EncodedImageFormat::PNG, 100)
        .expect("encode png");
    Arc::from(data.as_bytes().to_vec().into_boxed_slice())
}

fn render_avatar<F>(builder: F) -> skia_safe::Surface
where
    F: FnOnce() -> openapp_widgets::Avatar,
{
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("test surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
    let mut painter = build_test_painter(surface);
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
    let av = builder();
    let fixture = openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light());
    openapp_widgets_testkit::paint_prepared_fixture((&av, AVATAR_BOUNDS, &fixture), &mut painter);
    drain_test_painter(painter).expect("test-mode painter yields surface")
}

fn read_pixel(surface: &mut skia_safe::Surface, x: i32, y: i32) -> (u8, u8, u8, u8) {
    let info = skia_safe::ImageInfo::new_n32_premul((1, 1), None);
    let mut buf = [0u8; 4];
    let ok = surface.read_pixels(&info, &mut buf, 4, (x, y));
    assert!(ok, "read_pixels failed at ({},{})", x, y);
    // n32 premul: BGRA → return RGBA tuple.
    (buf[2], buf[1], buf[0], buf[3])
}

// SEAM-TEST-TAXONOMY: cell=D6×L5; kind=ship-gate; mechanism=v22-avatar-painted-pixel
#[test]
fn avatar_initials_renders_deterministic_color_background() {
    // No image → initials fallback path. The background color is
    // the deterministic hash-of-name result.
    let mut surface = render_avatar(|| avatar("Alice Cooper").size(AVATAR_SIZE));
    // Sample the UPPER-INTERIOR of the avatar disk — inside the filled
    // deterministic-color background but ABOVE the initials glyphs.
    //
    // CARD B (initials-centering fix): the initials are now geometrically
    // centered on the avatar via the measured `intrinsic_size()`.
    // Sampling the EXACT geometric center therefore now lands ON the
    // centered white initials, not the background — so this ship-gate
    // samples a point that is background under the CORRECT rendering
    // (upper interior, above the vertically-centered glyph box). The
    // intent is unchanged: prove the deterministic-color background fills
    // the disk (NOT white, NOT pure black/red) on the initials path.
    let sample_x = (AVATAR_BOUNDS.origin.x + AVATAR_SIZE / 2.0) as i32;
    let sample_y = (AVATAR_BOUNDS.origin.y + AVATAR_SIZE * 0.2) as i32;
    let bg = read_pixel(&mut surface, sample_x, sample_y);
    // The sample should NOT be the white surface background.
    let is_background = bg.0 > 250 && bg.1 > 250 && bg.2 > 250;
    assert!(
        !is_background,
        "avatar background sample must show the deterministic-color fill, not the surface white; got {:?}",
        bg
    );
    // The sample should have meaningful saturation — at least one
    // channel < 200 (since lightness=45% caps the brightest channel
    // at ~178/255).
    let has_saturation = bg.0 < 200 || bg.1 < 200 || bg.2 < 200;
    assert!(
        has_saturation,
        "deterministic HSL color (S=60%, L=45%) must produce saturated pixel; got {:?}",
        bg
    );
}

// SEAM-TEST-TAXONOMY: cell=D6×L5; kind=ship-gate; mechanism=v22-avatar-painted-pixel
#[test]
fn avatar_image_variant_overlays_magenta_image() {
    // With image source set, the magenta image renders over the
    // deterministic-color background. Center pixel should be near
    // magenta (R=255, B=255, G~=0).
    let png = build_magenta_png_fixture();
    let mut surface = render_avatar(|| {
        avatar("Bob Smith")
            .size(AVATAR_SIZE)
            .image(ImageSource::Bytes(png.clone()))
    });
    let center_x = (AVATAR_BOUNDS.origin.x + AVATAR_SIZE / 2.0) as i32;
    let center_y = (AVATAR_BOUNDS.origin.y + AVATAR_SIZE / 2.0) as i32;
    let center = read_pixel(&mut surface, center_x, center_y);
    // The center should be magenta (the image), not the deterministic
    // hash-of-name background color.
    assert_eq!(
        center.0, 255,
        "image-variant center red channel should be 255 (magenta); got {:?}",
        center
    );
    assert!(
        center.1 < 50,
        "image-variant center green channel should be near 0; got {}",
        center.1
    );
    assert_eq!(
        center.2, 255,
        "image-variant center blue channel should be 255; got {:?}",
        center
    );
}

// SEAM-TEST-TAXONOMY: cell=D6×L5; kind=ship-gate; mechanism=v22-avatar-painted-pixel
#[test]
fn avatar_status_indicator_renders_overlay_in_corner() {
    // Online status → green dot overlay in bottom-right corner.
    let mut surface = render_avatar(|| {
        avatar("Carol Davis")
            .size(AVATAR_SIZE)
            .shape(AvatarShape::Circle)
            .status(AvatarStatus::Online)
    });
    // Bottom-right corner of the avatar bounds — overlay center.
    let dot_radius = AVATAR_SIZE * 0.15;
    let cx = (AVATAR_BOUNDS.origin.x + AVATAR_SIZE - dot_radius) as i32;
    let cy = (AVATAR_BOUNDS.origin.y + AVATAR_SIZE - dot_radius) as i32;
    let overlay = read_pixel(&mut surface, cx, cy);
    // Online color is RGB (0x34, 0xC7, 0x59) — predominantly green.
    assert!(
        overlay.1 > overlay.0 && overlay.1 > overlay.2,
        "Online status overlay should have green channel dominant; got {:?}",
        overlay
    );
    assert!(
        overlay.1 > 100,
        "Online status overlay green channel should be saturated; got {}",
        overlay.1
    );
}
