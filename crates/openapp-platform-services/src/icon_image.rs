//! Portable capped Skia icon admission, shared by every native backend.

#[cfg(any(target_os = "linux", test))]
pub(crate) fn rgba(bytes: &[u8], size: u32) -> Result<Vec<u8>, openapp_platform::PlatformError> {
    admit_bytes(bytes)?;
    if !(1..=512).contains(&size) {
        return Err(error("icon output size must be within 1..=512"));
    }
    #[cfg(feature = "skia")]
    {
        let image = decode(bytes)?;
        let info = skia_safe::ImageInfo::new(
            (size as i32, size as i32),
            skia_safe::ColorType::RGBA8888,
            skia_safe::AlphaType::Unpremul,
            None,
        );
        let mut surface = skia_safe::surfaces::raster(&info, None, None)
            .ok_or_else(|| error("icon surface allocation failed"))?;
        surface.canvas().clear(skia_safe::Color::TRANSPARENT);
        surface.canvas().draw_image_rect(
            &image,
            None,
            skia_safe::Rect::from_wh(size as f32, size as f32),
            &skia_safe::Paint::default(),
        );
        let mut bytes = vec![0; size as usize * size as usize * 4];
        if !surface.read_pixels(&info, &mut bytes, size as usize * 4, (0, 0)) {
            return Err(error("icon pixel read failed"));
        }
        Ok(bytes)
    }
    #[cfg(not(feature = "skia"))]
    {
        let _ = (bytes, size);
        Err(error("encoded icons require the skia feature"))
    }
}

pub(crate) fn error(message: &str) -> openapp_platform::PlatformError {
    log::warn!("Icon: {message}");
    openapp_platform::PlatformError::Unsupported {
        capability: "encoded-icon",
        backend: "portable-skia",
    }
}

pub(crate) const MAX_ENCODED_BYTES: usize = 64 * 1024 * 1024;
#[cfg(any(feature = "skia", test))]
pub(crate) const MAX_PIXELS: u64 = 16_777_216;
pub(crate) fn admit_bytes(bytes: &[u8]) -> Result<(), openapp_platform::PlatformError> {
    if bytes.len() > MAX_ENCODED_BYTES {
        Err(error("encoded icon exceeds 64 MiB"))
    } else {
        Ok(())
    }
}
#[cfg(any(feature = "skia", test))]
pub(crate) fn admit_dimensions(
    width: i32,
    height: i32,
) -> Result<(), openapp_platform::PlatformError> {
    if width <= 0 || height <= 0 || (width as u64) * (height as u64) > MAX_PIXELS {
        Err(error("invalid or oversized icon dimensions"))
    } else {
        Ok(())
    }
}
/// Bounded file read, including a one-byte over-limit sentinel.
pub(crate) fn read(path: &std::path::Path) -> Result<Vec<u8>, openapp_platform::PlatformError> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|_| error("icon file unavailable"))?;
    let mut bytes = Vec::new();
    file.take(MAX_ENCODED_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| error("icon file read failed"))?;
    admit_bytes(&bytes)?;
    Ok(bytes)
}
#[cfg(feature = "skia")]
pub(crate) fn decode(bytes: &[u8]) -> Result<skia_safe::Image, openapp_platform::PlatformError> {
    admit_bytes(bytes)?;
    let image = skia_safe::Image::from_encoded(skia_safe::Data::new_copy(bytes))
        .ok_or_else(|| error("invalid encoded icon"))?;
    admit_dimensions(image.width(), image.height())?;
    Ok(image)
}
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn validate(bytes: &[u8]) -> Result<(), openapp_platform::PlatformError> {
    admit_bytes(bytes)?;
    #[cfg(feature = "skia")]
    {
        decode(bytes).map(|_| ())
    }
    #[cfg(not(feature = "skia"))]
    {
        Err(error("encoded icons require the skia feature"))
    }
}
