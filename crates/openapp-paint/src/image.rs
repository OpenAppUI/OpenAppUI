//! Opaque image type + decode entry points.
//!
//! `Image` wraps an optional Skia image, with a `new_empty()` constructor
//! and decode entry points consumed by [`ImageSource`]:
//! `Image::from_encoded_bytes`
//! (the `Bytes` decode hot-path), `Image::from_skia_image` (the
//! pre-decoded `Image` variant), and `Image::error_placeholder` (the
//! single-pixel transparent surface returned on a decode failure).
//!
//! The Skia-backed storage is `pub(crate)` and feature-gated behind
//! `skia` per the foreign-type-discipline rule. Public construction surfaces are
//! foreign-type-clean: encoded-byte slices, error placeholders, and
//! shared `skia_safe::Image` handles only.
//!
//! [`ImageSource`]: crate::ImageSource

use crate::image_source::ImageDecodeError;

/// Decoded image consumed by [`crate::Painter::draw_image`] and
/// [`crate::Painter::draw_image_cached`].
///
/// The Skia-backed storage is `pub(crate)` so `SkiaPainter` (the `skia` feature) can
/// reach the underlying `skia_safe::Image` without leaking it onto the
/// public surface. Construction surfaces ship via the decode entry
/// points below; the `new_empty()` constructor serves
/// callers that allocate placeholder handles
/// without a decode step.
#[derive(Clone, Debug, Default)]
pub struct Image {
    /// Crate-private; consumed by `SkiaPainter::draw_image` when the
    /// `skia` feature is on. Populated by the [`Self::from_encoded_bytes`]
    /// / `Self::wrap_skia` decode entry points; `None` for
    /// [`Self::error_placeholder`] and [`Self::new_empty`].
    #[cfg(feature = "skia")]
    pub(crate) skia: Option<skia_safe::Image>,
    #[cfg(not(feature = "skia"))]
    _marker: core::marker::PhantomData<()>,
}

impl Image {
    /// Default decoded-image size cap: **256 MiB** of RGBA bytes
    /// (`268_435_456` B ≈ 64 Mpx ≈ 8192²). It accommodates 4K / 12 MP / ~8K
    /// photos and rejects genuine decompression bombs. An app that knowingly
    /// needs a larger surface calls [`Image::from_encoded_bytes_capped`] with a
    /// higher cap.
    pub const DEFAULT_MAX_DECODED_BYTES: u64 = 256 * 1024 * 1024; // 268_435_456

    /// Construct an empty image placeholder.
    pub fn new_empty() -> Self {
        Self::default()
    }

    /// Decode an in-memory encoded byte slice via Skia, under the default
    /// [`Self::DEFAULT_MAX_DECODED_BYTES`] (256 MiB) decoded-size cap.
    ///
    /// Consumes the canonical PNG / JPEG / WebP entry path
    /// (`skia_safe::Image::from_encoded`), then validates the entire raster
    /// under the decoded-size cap. Success retains immutable decoded pixels,
    /// rather than a lazy generator which could fail during later painting.
    ///
    /// This is the single choke-point every remote/disk arrival funnels
    /// through (URL image loader / [`crate::ImageSource::decode`] / asset
    /// hot-reload), so the default cap protects all of them: an image whose
    /// declared `width * height * 4` exceeds the cap returns
    /// [`ImageDecodeError::DecodedSizeExceedsCap`] and is never decoded into
    /// RAM. Callers needing a larger (or smaller) surface
    /// call [`Self::from_encoded_bytes_capped`] with an explicit cap.
    ///
    /// On decode failure returns [`ImageDecodeError::Decode`] with a
    /// human-readable cause string. Truncated files, malformed headers,
    /// and unsupported codec subtypes all funnel through this variant
    /// (Skia does not surface a typed error).
    #[cfg(feature = "skia")]
    pub fn from_encoded_bytes(bytes: &[u8]) -> Result<Self, ImageDecodeError> {
        Self::from_encoded_bytes_capped(bytes, Self::DEFAULT_MAX_DECODED_BYTES)
    }

    /// Decode encoded bytes, rejecting any image whose DECODED footprint
    /// (`width * height * 4`, RGBA) would exceed `max_decoded_bytes`.
    ///
    /// skia's `from_encoded` reads the header dims WITHOUT rasterizing, so the
    /// cap is decided pre-allocation: an oversize image returns
    /// [`ImageDecodeError::DecodedSizeExceedsCap`] and is NEVER decoded into RAM.
    /// The reported `bytes` is exact for any real image.
    #[cfg(feature = "skia")]
    pub fn from_encoded_bytes_capped(
        bytes: &[u8],
        max_decoded_bytes: u64,
    ) -> Result<Self, ImageDecodeError> {
        let data = skia_safe::Data::new_copy(bytes);
        match skia_safe::Image::from_encoded(data.clone()) {
            Some(img) => {
                // Widen to u64 BEFORE multiplying so a true bomb (e.g.
                // 40000×40000×4 = 6.4e9) cannot overflow u32. saturating_mul
                // keeps the arithmetic total even at skia's i32::MAX extreme;
                // a saturated value still exceeds any real cap, so the reject
                // still fires. For real images the product is exact.
                let w = img.width().max(0) as u64;
                let h = img.height().max(0) as u64;
                let decoded = w.saturating_mul(h).saturating_mul(4);
                if decoded > max_decoded_bytes {
                    return Err(ImageDecodeError::DecodedSizeExceedsCap {
                        bytes: decoded,
                        cap: max_decoded_bytes,
                    });
                }
                // SkImage accepts incomplete/error-in-input decodes. Require
                // the SAME codec's explicit Success before publishing pixels.
                // Validate in a bounded temporary, then release it before the
                // orientation/color-preserving native raster is materialized.
                let mut codec = skia_safe::Codec::from_data(data)
                    .ok_or_else(|| ImageDecodeError::Decode("image codec unavailable".into()))?;
                let info = codec
                    .info()
                    .with_color_type(skia_safe::ColorType::RGBA8888)
                    .with_alpha_type(skia_safe::AlphaType::Premul);
                let row = info.min_row_bytes();
                let length = row
                    .checked_mul(info.height().max(0) as usize)
                    .ok_or_else(|| ImageDecodeError::Decode("pixel buffer overflow".into()))?;
                let mut pixels = Vec::new();
                pixels
                    .try_reserve_exact(length)
                    .map_err(|_| ImageDecodeError::Decode("pixel allocation failed".into()))?;
                pixels.resize(length, 0);
                let decoded = codec.get_pixels_with_options(&info, &mut pixels, row, None);
                if decoded != skia_safe::codec::Result::Success {
                    return Err(ImageDecodeError::Decode(format!(
                        "image pixel decoding failed: {decoded:?}"
                    )));
                }
                drop(pixels);
                drop(codec);
                let raster = img.make_raster_image(None, None).ok_or_else(|| {
                    ImageDecodeError::Decode("image pixel decoding failed".into())
                })?;
                Ok(Self { skia: Some(raster) })
            }
            None => Err(ImageDecodeError::Decode(format!(
                "skia_safe::Image::from_encoded returned None ({} bytes input)",
                bytes.len()
            ))),
        }
    }

    /// Non-skia stub returning `ImageDecodeError::UnsupportedFormat`.
    ///
    /// Builds without the `skia` feature compile but produce no decode
    /// path; the production paint path requires `skia`. The stub keeps
    /// the public API uniform across feature combinations.
    #[cfg(not(feature = "skia"))]
    pub fn from_encoded_bytes(_bytes: &[u8]) -> Result<Self, ImageDecodeError> {
        Err(ImageDecodeError::UnsupportedFormat(
            "openapp-paint built without `skia` feature".into(),
        ))
    }

    /// Non-skia stub for the capped decode entry — mirrors
    /// [`Self::from_encoded_bytes`]'s stub (returns `UnsupportedFormat`).
    /// Keeps the public API uniform across feature combinations; the real
    /// cap logic lives on the `skia` arm.
    #[cfg(not(feature = "skia"))]
    pub fn from_encoded_bytes_capped(
        _bytes: &[u8],
        _max_decoded_bytes: u64,
    ) -> Result<Self, ImageDecodeError> {
        Err(ImageDecodeError::UnsupportedFormat(
            "openapp-paint built without `skia` feature".into(),
        ))
    }

    /// Wrap a pre-decoded Skia image handle. Zero-cost: stores the handle
    /// directly; the refcount is shared per Skia's `RCHandle` semantics, so
    /// multiple [`Image`] instances wrapping the same handle alias the same
    /// pixel buffer. Crate-visible: the decoders and the icon rasterizer
    /// produce the handle. The [`crate::ImageSource::Image`] variant carries an
    /// [`Image`].
    #[cfg(feature = "skia")]
    pub(crate) fn wrap_skia(image: skia_safe::Image) -> Self {
        Self { skia: Some(image) }
    }

    /// Test-support door for the pre-decoded wrap (Q18): fixtures snapshot
    /// a Skia surface and hand the handle in. Not app API.
    #[cfg(all(feature = "skia", any(test, feature = "__test-support")))]
    #[doc(hidden)]
    pub fn from_skia_image(image: skia_safe::Image) -> Self {
        Self::wrap_skia(image)
    }

    /// Construct the canonical decode-failure placeholder.
    ///
    /// Returns an [`Image`] with no Skia backing (the
    /// `pub(crate) skia: None` state); the painter's `draw_image_cached`
    /// path treats this as a no-op surface (matches the existing
    /// `new_empty()` behavior): an image that failed to load paints
    /// nothing.
    pub fn error_placeholder() -> Self {
        Self::default()
    }

    /// Return `true` iff this image holds a decoded Skia backing.
    ///
    /// Surfaced for the [`crate::ImageCache`] miss path + the
    /// `Image` widget paint body (which routes to [`Self::error_placeholder`]
    /// on `is_decoded() == false`). Pure observability; does not mutate.
    #[cfg(feature = "skia")]
    pub fn is_decoded(&self) -> bool {
        self.skia.is_some()
    }

    /// Non-skia stub — always `false` because the `skia` feature is the
    /// gate for actual decoding.
    #[cfg(not(feature = "skia"))]
    pub fn is_decoded(&self) -> bool {
        false
    }

    /// Pixel width of the decoded image (`0` for an undecoded /
    /// placeholder surface — [`Self::error_placeholder`] / [`Self::new_empty`]).
    ///
    /// A content-derived observable: a hot-reload consumer witnesses a
    /// swapped image by observing its dimensions change. Non-negative
    /// Skia `i32` dims are widened to `u32`.
    #[cfg(feature = "skia")]
    pub fn width(&self) -> u32 {
        self.skia
            .as_ref()
            .map_or(0, |img| img.width().max(0) as u32)
    }

    /// Pixel height of the decoded image (`0` for an undecoded /
    /// placeholder surface). See [`Self::width`].
    #[cfg(feature = "skia")]
    pub fn height(&self) -> u32 {
        self.skia
            .as_ref()
            .map_or(0, |img| img.height().max(0) as u32)
    }

    /// Non-skia stub — no decoded backing exists, so the width is `0`.
    #[cfg(not(feature = "skia"))]
    pub fn width(&self) -> u32 {
        0
    }

    /// Non-skia stub — no decoded backing exists, so the height is `0`.
    #[cfg(not(feature = "skia"))]
    pub fn height(&self) -> u32 {
        0
    }
}

#[cfg(all(test, feature = "skia"))]
mod tests {
    use super::*;
    use crate::test_support::fixtures::sample_png_bytes;

    #[test]
    fn decoded_png_reports_its_dimensions() {
        let png = sample_png_bytes(3, 7, [255, 0, 0, 255]);
        let img = Image::from_encoded_bytes(&png).expect("valid PNG decodes");
        assert!(img.is_decoded());
        assert_eq!((img.width(), img.height()), (3, 7));
    }

    #[test]
    fn placeholder_and_empty_have_zero_dimensions() {
        assert_eq!(
            (
                Image::error_placeholder().width(),
                Image::error_placeholder().height()
            ),
            (0, 0)
        );
        assert_eq!(
            (Image::new_empty().width(), Image::new_empty().height()),
            (0, 0)
        );
    }
}

#[cfg(all(test, feature = "skia"))]
mod pixel_decode_checks {
    #[test]
    fn g236_header_correct_corrupt_pixels_are_refused_under_the_existing_cap() {
        fn crc(bytes: &[u8]) -> u32 {
            let mut c = !0u32;
            for b in bytes {
                c ^= *b as u32;
                for _ in 0..8 {
                    c = (c >> 1) ^ if c & 1 != 0 { 0xedb88320 } else { 0 };
                }
            }
            !c
        }
        let mut surface = skia_safe::surfaces::raster_n32_premul((64, 32)).unwrap();
        surface.canvas().clear(skia_safe::Color::RED);
        let good = surface
            .image_snapshot()
            .encode(None, skia_safe::EncodedImageFormat::PNG, None)
            .unwrap()
            .as_bytes()
            .to_vec();
        let image = super::Image::from_encoded_bytes(&good).unwrap();
        assert_eq!((image.width(), image.height()), (64, 32));
        let mut bad = good.clone();
        let mut at = 8;
        let mut changed = false;
        while at + 12 <= bad.len() {
            let n = u32::from_be_bytes(bad[at..at + 4].try_into().unwrap()) as usize;
            if &bad[at + 4..at + 8] == b"IDAT" {
                bad[at + 8] = 0;
                let checksum = crc(&bad[at + 4..at + 8 + n]);
                bad[at + 8 + n..at + 12 + n].copy_from_slice(&checksum.to_be_bytes());
                changed = true;
                break;
            }
            at += 12 + n;
        }
        assert!(changed);
        assert_eq!(&good[..33], &bad[..33]);
        assert!(matches!(
            super::Image::from_encoded_bytes(&bad),
            Err(crate::ImageDecodeError::Decode(_))
        ));
        assert!(matches!(
            super::Image::from_encoded_bytes_capped(&good, 64 * 32 * 4 - 1),
            Err(crate::ImageDecodeError::DecodedSizeExceedsCap { .. })
        ));
    }
}
