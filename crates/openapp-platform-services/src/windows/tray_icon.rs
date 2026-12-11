//! Caller-owned HICONs; encoded images are decoded by Skia, never a custom codec.
use crate::TrayIcon;
use openapp_platform::PlatformError;
use windows::Win32::UI::WindowsAndMessaging::*;
pub(crate) fn failure(reason: impl std::fmt::Display) -> PlatformError {
    log::warn!("Windows tray icon: {reason}");
    PlatformError::Unsupported {
        capability: "tray-icon",
        backend: "windows-notifyicon",
    }
}
pub(crate) struct OwnedIcon(pub(crate) HICON);
impl Drop for OwnedIcon {
    fn drop(&mut self) {
        // SAFETY: all constructors return private, nonshared, caller-owned icon handles.
        let _ = unsafe { DestroyIcon(self.0) };
    }
}
pub(crate) fn load(icon: Option<&TrayIcon>) -> Result<Option<OwnedIcon>, PlatformError> {
    let Some(icon) = icon else {
        return Ok(None);
    };
    let bytes = match icon {
        TrayIcon::FromPath { path, .. } => crate::icon_image::read(path)?,
        TrayIcon::FromBytes { bytes, .. } => bytes.to_vec(),
        TrayIcon::SystemTemplate(_) => {
            return Err(failure(
                "SF Symbol names have no Windows icon representation; supply an image",
            ))
        }
    };
    decode(&bytes).map(Some)
}
#[cfg(not(feature = "skia"))]
fn decode(_: &[u8]) -> Result<OwnedIcon, PlatformError> {
    Err(failure("encoded tray images require the skia feature"))
}
#[cfg(feature = "skia")]
fn decode(bytes: &[u8]) -> Result<OwnedIcon, PlatformError> {
    use skia_safe::{AlphaType, ColorType, ImageInfo};
    use windows::Win32::Graphics::Gdi::*;
    let image = crate::icon_image::decode(bytes)?;
    let (width, height) = (image.width(), image.height());
    let info = ImageInfo::new(
        (width, height),
        ColorType::BGRA8888,
        AlphaType::Premul,
        None,
    );
    let stride = width as usize * 4;
    let mut pixels = vec![0u8; stride * height as usize];
    if !image.read_pixels(
        &info,
        &mut pixels,
        stride,
        (0, 0),
        skia_safe::image::CachingHint::Disallow,
    ) {
        return Err(failure("tray image pixels unavailable"));
    }
    struct Bitmap(HBITMAP);
    impl Drop for Bitmap {
        fn drop(&mut self) {
            // SAFETY: this guard owns an unselected temporary bitmap exclusively.
            let _ = unsafe { DeleteObject(self.0.into()) };
        }
    }
    let bitmap_info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    // SAFETY: validated bounded top-down 32-bit DIB, no mapping/DC; owned output allocation.
    let color = Bitmap(
        unsafe { CreateDIBSection(None, &bitmap_info, DIB_RGB_COLORS, &mut bits, None, 0) }
            .map_err(failure)?,
    );
    if bits.is_null() {
        return Err(failure("icon DIB allocation was empty"));
    }
    // SAFETY: DIB size and tightly packed decoded pixels agree exactly; destinations do not alias.
    unsafe {
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast::<u8>(), pixels.len());
    }
    let mask_stride = (width as usize).div_ceil(16) * 2;
    let mut mask_bits = vec![0u8; mask_stride * height as usize];
    for y in 0..height as usize {
        for x in 0..width as usize {
            if pixels[y * stride + x * 4 + 3] == 0 {
                mask_bits[(height as usize - 1 - y) * mask_stride + x / 8] |= 0x80 >> (x % 8);
            }
        }
    }
    // SAFETY: exact WORD-aligned monochrome mask buffer for validated dimensions.
    let mask =
        Bitmap(unsafe { CreateBitmap(width, height, 1, 1, Some(mask_bits.as_ptr().cast())) });
    if mask.0 .0.is_null() {
        return Err(failure(windows::core::Error::from_thread()));
    }
    let icon_info = ICONINFO {
        fIcon: true.into(),
        hbmMask: mask.0,
        hbmColor: color.0,
        ..Default::default()
    };
    // SAFETY: both temporary bitmaps are live; CreateIconIndirect copies them into the returned owned icon.
    let icon = unsafe { CreateIconIndirect(&icon_info) }.map_err(failure)?;
    Ok(OwnedIcon(icon))
}
