//! Encoded-asset fixture builders for hot-reload + decode tests.
//!
//! Two helpers that manufacture *genuine* encoded bytes in-memory —
//! loadable by [`crate::Image::from_encoded_bytes`] / [`crate::Font::from_bytes`]:
//!
//! - [`sample_png_bytes`] — a solid-color PNG of a caller-chosen size,
//!   encoded via the `png` crate (already pulled by `__test-support`).
//!   Two calls with different dimensions decode to [`crate::Image`]s
//!   with different `width()`/`height()`, giving reload tests a
//!   content-derived observable.
//! - [`host_font_bytes`] — the real underlying font-file bytes of a
//!   host typeface, obtained via `skia_safe::Typeface::to_font_bytes`.
//!   (`Typeface::serialize` does NOT round-trip through the font
//!   manager — its Skia-internal format is rejected by `new_from_data`;
//!   `to_font_bytes` returns the loadable file bytes.) Two different
//!   families yield fonts with different `family_name()`s.
//!
//! Gated with the rest of `test_support` (`feature = "__test-support"` or
//! `all(test, feature = "skia")`), so these never enter a production
//! build. They live here — not in a downstream test crate — because the
//! font helper needs Skia's `FontMgr`, which the Q18 exemption confines
//! to this module.

/// Encode a `width`×`height` solid-`rgba` PNG in memory.
///
/// The bytes are a standard 8-bit RGBA PNG that Skia's
/// `Image::from_encoded` decodes. Panics only on an internal `png`
/// encoder error (never expected for a well-formed in-memory buffer) —
/// acceptable in a test-only helper.
///
/// # Panics
/// If `width` or `height` is `0` (the `png` encoder rejects a
/// zero-dimension image).
pub fn sample_png_bytes(width: u32, height: u32, rgba: [u8; 4]) -> Vec<u8> {
    assert!(
        width > 0 && height > 0,
        "sample_png_bytes requires non-zero dimensions"
    );
    let mut out: Vec<u8> = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .expect("png header write into an in-memory buffer");
        let pixels: Vec<u8> = std::iter::repeat_n(rgba, (width as usize) * (height as usize))
            .flatten()
            .collect();
        writer
            .write_image_data(&pixels)
            .expect("png image-data write into an in-memory buffer");
    }
    out
}

/// Encode a 2×2 four-color PNG in memory, one distinct `rgba` per texel.
///
/// `texels` is row-major: `[top_left, top_right, bottom_left,
/// bottom_right]`. The bytes decode via Skia's `Image::from_encoded`, so
/// a `Paint::Image` with a 1×1 `src` sub-rect selects exactly one of the
/// four corners — the observable the image-shader `src` witnesses pin.
/// Sibling of [`sample_png_bytes`]; __test-support only, never in a
/// production build.
pub fn quad_png_bytes(texels: [[u8; 4]; 4]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, 2, 2);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .expect("png header write into an in-memory buffer");
        let pixels: Vec<u8> = texels.into_iter().flatten().collect();
        writer
            .write_image_data(&pixels)
            .expect("png image-data write into an in-memory buffer");
    }
    out
}

/// The real font-file bytes of a host typeface matching `family` (e.g.
/// `"Helvetica"`), loadable by [`crate::Font::from_bytes`].
///
/// Returns `None` when the host font manager exposes no usable face for
/// the family AND no legacy fallback — never observed on macOS CI, but
/// kept defensive so callers can gracefully skip.
#[cfg(feature = "skia")]
pub fn host_font_bytes(family: &str) -> Option<Vec<u8>> {
    let mgr = skia_safe::FontMgr::new();
    let style = skia_safe::FontStyle::default();
    let tf = mgr
        .match_family_style(family, style)
        .or_else(|| mgr.legacy_make_typeface(None, style))?;
    let (bytes, _ttc_index) = tf.to_font_bytes()?;
    Some(bytes)
}
