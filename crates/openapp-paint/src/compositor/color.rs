//! Explicit SDR conversion; input UI bytes are encoded-premultiplied sRGB.
use crate::Color;

/// Linear-light premultiplied red, green, blue and alpha.
pub type LinearRgba = [f32; 4];

pub(super) fn decode(x: f32) -> f32 {
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}
pub(super) fn encode(x: f32) -> f32 {
    if x <= 0.0031308 {
        12.92 * x
    } else {
        1.055 * x.powf(1. / 2.4) - 0.055
    }
}
pub(super) fn from_encoded(pixel: [u8; 4]) -> LinearRgba {
    let a = f32::from(pixel[3]) / 255.;
    if a == 0. {
        return [0.; 4];
    }
    [
        decode(f32::from(pixel[0]) / 255. / a) * a,
        decode(f32::from(pixel[1]) / 255. / a) * a,
        decode(f32::from(pixel[2]) / 255. / a) * a,
        a,
    ]
}
pub(super) fn from_color(color: Color) -> LinearRgba {
    let a = f32::from(color.a()) / 255.;
    [
        decode(f32::from(color.r()) / 255.) * a,
        decode(f32::from(color.g()) / 255.) * a,
        decode(f32::from(color.b()) / 255.) * a,
        a,
    ]
}
pub(super) fn to_straight(pixel: LinearRgba) -> [u8; 4] {
    if pixel[3] <= 0. {
        return [0; 4];
    }
    let byte = |x: f32| (x.clamp(0., 1.) * 255.).round() as u8;
    [
        byte(encode(pixel[0] / pixel[3])),
        byte(encode(pixel[1] / pixel[3])),
        byte(encode(pixel[2] / pixel[3])),
        byte(pixel[3]),
    ]
}
pub(super) fn over(source: LinearRgba, dest: LinearRgba) -> LinearRgba {
    std::array::from_fn(|i| source[i] + dest[i] * (1. - source[3]))
}
/// Premultiplied linear → premultiplied sRGB-encoded (what a UI span, a
/// group layer and the presented frame store).
pub(super) fn to_encoded_premul(pixel: LinearRgba) -> [f32; 4] {
    if pixel[3] <= 0. {
        return [0.; 4];
    }
    std::array::from_fn(|i| {
        if i == 3 {
            pixel[3]
        } else {
            encode((pixel[i] / pixel[3]).clamp(0., 1.)) * pixel[3]
        }
    })
}
/// The inverse of [`to_encoded_premul`].
pub(super) fn from_encoded_premul(pixel: [f32; 4]) -> LinearRgba {
    if pixel[3] <= 0. {
        return [0.; 4];
    }
    std::array::from_fn(|i| {
        if i == 3 {
            pixel[3]
        } else {
            decode((pixel[i] / pixel[3]).clamp(0., 1.)) * pixel[3]
        }
    })
}
/// Source-over in the encoded space, the way Skia and softbuffer compose.
pub(super) fn over_encoded(source: LinearRgba, dest: LinearRgba) -> LinearRgba {
    let (s, d) = (to_encoded_premul(source), to_encoded_premul(dest));
    from_encoded_premul(std::array::from_fn(|i| s[i] + d[i] * (1. - s[3])))
}
