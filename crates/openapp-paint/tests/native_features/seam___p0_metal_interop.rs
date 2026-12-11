#![cfg(feature = "wgpu-compositor")]
mod native_roundtrip;

#[test]
fn skia_shared_image_reaches_metal_composition() {
    let image = native_roundtrip::render();
    assert!(image.is_ok(), "native Metal interop failed: {image:?}");
    native_roundtrip::assert_pixels(&image.unwrap());
}
