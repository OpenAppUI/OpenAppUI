use skia_safe::{surfaces, ColorType, ImageInfo};

use super::*;
use crate::skia::painter::SkiaPainter;
use crate::{Color, Image, Paint, Painter};
use openapp_geo::space::Rect as SpaceRect;

const W: i32 = 160;
const H: i32 = 120;

/// A picture with a different colour in every pixel; `alpha` for the pixel
/// at (3, 2), 255 everywhere else.
fn picture(width: i32, height: i32, alpha: u8) -> Image {
    let info = ImageInfo::new(
        (width, height),
        ColorType::RGBA8888,
        AlphaType::Premul,
        None,
    );
    let mut bytes = Vec::new();
    for y in 0..height {
        for x in 0..width {
            let a = if (x, y) == (3, 2) { alpha } else { 255 };
            let scale = |v: i32| (v as u32 * u32::from(a) / 255) as u8;
            bytes.extend_from_slice(&[
                scale((x * 37 + y * 11) % 256),
                scale((x * 5 + y * 71) % 256),
                scale((x * 13 + y * 29 + 90) % 256),
                a,
            ]);
        }
    }
    let image = skia_safe::images::raster_from_data(
        &info,
        skia_safe::Data::new_copy(&bytes),
        width as usize * 4,
    )
    .expect("raster image");
    Image::wrap_skia(image)
}

/// The pixels after `draws` draws of `image` into `dst`, on a canvas scaled
/// by `scale`, over a backdrop, under `clip` if given.
fn drawn(
    image: &Image,
    dst: SpaceRect<openapp_geo::space::Committed>,
    scale: f32,
    clip: Option<SpaceRect<openapp_geo::space::Committed>>,
    draws: u32,
) -> Vec<u8> {
    let info = ImageInfo::new_n32_premul((W, H), None);
    let mut p = SkiaPainter::for_test(surfaces::raster(&info, None, None).expect("surface"));
    p.fill_rect(
        SpaceRect::new(0.0, 0.0, W as f32, H as f32),
        &Paint::Solid(Color::rgb(200, 30, 90)),
    );
    p.save();
    p.scale(scale, scale);
    if let Some(clip) = clip {
        p.clip_rect(clip);
    }
    for _ in 0..draws {
        p.draw_image(image, dst);
    }
    p.restore();
    let mut surface = p.into_test_surface().expect("test painter has its surface");
    let out = ImageInfo::new((W, H), ColorType::RGBA8888, AlphaType::Premul, None);
    let mut pixels = vec![0u8; (W * H * 4) as usize];
    assert!(surface.read_pixels(&out, &mut pixels, (W * 4) as usize, (0, 0)));
    pixels
}

/// One draw goes the general route; later ones may copy rows.
fn general(
    image: &Image,
    dst: SpaceRect<openapp_geo::space::Committed>,
    scale: f32,
    clip: Option<SpaceRect<openapp_geo::space::Committed>>,
) -> Vec<u8> {
    forget();
    let pixels = drawn(image, dst, scale, clip, 1);
    assert_eq!(TAKEN.get(), 0, "a first draw goes the general route");
    pixels
}

#[test]
fn an_opaque_image_drawn_again_is_the_same_pixels() {
    let image = picture(37, 23, 255);
    for (dst, scale, clip) in [
        // Enlarged by a ragged factor.
        (SpaceRect::new(10.0, 8.0, 50.0, 31.0), 2.0, None),
        // Reduced.
        (SpaceRect::new(4.0, 6.0, 20.0, 12.0), 1.0, None),
        // Its own size.
        (SpaceRect::new(40.0, 30.0, 37.0, 23.0), 1.0, None),
        // Half-unit positions that land on whole pixels at this scale.
        (SpaceRect::new(10.5, 8.5, 25.5, 16.0), 2.0, None),
        // Cut by a clip, and hanging off the target.
        (
            SpaceRect::new(-6.0, -4.0, 50.0, 31.0),
            2.0,
            Some(SpaceRect::new(2.0, 1.0, 30.0, 40.0)),
        ),
    ] {
        let expected = general(&image, dst, scale, clip);
        forget();
        let actual = drawn(&image, dst, scale, clip, 3);
        assert_eq!(TAKEN.get(), 2, "{dst:?}: the second and third draw copy");
        assert!(expected == actual, "{dst:?}: pixels differ");
    }
}

#[test]
fn one_copy_serves_every_whole_pixel_position() {
    let image = picture(37, 23, 255);
    let at = |x: f32, y: f32| SpaceRect::new(x, y, 50.0, 31.0);
    let expected = general(&image, at(21.0, 17.5), 2.0, None);
    forget();
    // Seen, then copied, at another position; then drawn here from the copy.
    drawn(&image, at(3.0, 2.0), 2.0, None, 2);
    assert_eq!(TAKEN.get(), 1);
    let actual = drawn(&image, at(21.0, 17.5), 2.0, None, 1);
    assert_eq!(TAKEN.get(), 2, "the copy made elsewhere is drawn here");
    assert!(expected == actual, "pixels differ");
}

#[test]
fn an_image_that_is_not_opaque_or_not_on_whole_pixels_goes_the_general_route() {
    let translucent = picture(37, 23, 120);
    let opaque = picture(37, 23, 255);
    for (image, dst, scale) in [
        (&translucent, SpaceRect::new(10.0, 8.0, 50.0, 31.0), 2.0),
        (&opaque, SpaceRect::new(10.25, 8.0, 50.0, 31.0), 1.0),
        (&opaque, SpaceRect::new(10.0, 8.0, 50.5, 31.0), 1.0),
    ] {
        forget();
        drawn(image, dst, scale, None, 4);
        assert_eq!(TAKEN.get(), 0, "{dst:?}");
    }
}
