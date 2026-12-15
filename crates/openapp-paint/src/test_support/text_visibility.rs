//! Text-visibility structural assertion. Asserts that
//! "something text-shaped" rendered within an expected region. Does
//! NOT verify glyph identity — for that use the existing whole-image
//! PNG golden harness ([`super::golden`]). Complements golden harness
//! by asserting POSITION.
//!
//! # Why this helper exists
//!
//! A theme can render a status line or tab strip as
//! barely-visible dark-grey-on-dark-grey while every PNG golden
//! stays GREEN — the whole-image PerPixelMae comparator with 0.01
//! threshold absorbs small per-pixel drift, and a SHA-difference
//! theme witness only checks that light + dark differ, not that
//! text is positionally present.
//!
//! This helper asserts that within a specified region, AT LEAST
//! `min_pixel_count` pixels of the expected foreground shade
//! (dark-on-light or light-on-dark) are present. The pass condition
//! is "something text-shaped is visible at the expected position";
//! the failure condition is "the region is empty / wrong shade / off
//! by enough pixels that no text rendered there".
//!
//! # Algorithm
//!
//! 1. Decode the PNG to RGBA8.
//! 2. Scan pixels inside `region`, computing each pixel's WCAG
//!    relative luminance.
//! 3. Count pixels whose luminance falls on the expected fg side of
//!    the 0.5 luminance midpoint:
//!    - `expected_fg_is_dark = true` → count pixels with `L < 0.5`.
//!    - `expected_fg_is_dark = false` → count pixels with `L >= 0.5`.
//! 4. Return `Ok` iff `count >= min_pixel_count`.
//!
//! The 0.5 luminance midpoint is a deliberate simplification of full
//! 2-cluster k-means. Documented per the [`super::contrast`] module's
//! honesty caveat: in the pathological near-equal-luminance regime,
//! this helper undercounts but the contrast helper catches the same
//! defect (the regime is unreadable both ways).
//!
//! # min_pixel_count calibration
//!
//! For a 600x22 status-line region (~13,200 pixels), text typically
//! occupies 5-15% of the pixels (per-glyph fill ratio across a
//! rendered string). A conservative `min_pixel_count = 100` floor
//! catches "no text rendered at all" (count ≈ 0) without false-
//! tripping on legitimate short strings (count ≈ 500+).
//!
//! For larger label regions (~200x40 = 8000 pixels), the same
//! conservative `min_pixel_count = 100` floor holds.
//!
//! Callers SHOULD calibrate per region; the helper signature requires
//! an explicit `min_pixel_count` to force the decision rather than
//! buried-default it.

use super::contrast::srgb_relative_luminance;
use openapp_geo::Rect;

/// Error returned by [`assert_pixels_present_in_region`] when the
/// region does not contain enough pixels of the expected foreground
/// shade.
#[derive(Debug)]
pub enum TextVisibilityError {
    /// PNG decoding failed.
    PngDecode(String),
    /// PNG color/depth combination is not RGBA8 or RGB8.
    UnsupportedFormat(String),
    /// Region rect is empty or extends outside the PNG bounds.
    InvalidRegion {
        /// The supplied region.
        region: Rect,
        /// PNG width in pixels.
        png_width: u32,
        /// PNG height in pixels.
        png_height: u32,
    },
    /// Region contains fewer than `min_pixel_count` pixels matching
    /// the expected foreground shade. The defect this helper is
    /// designed to catch.
    InsufficientForegroundPixels {
        /// Pixels actually counted on the expected fg side of the
        /// luminance midpoint.
        actual_count: usize,
        /// Pixels required.
        required_count: usize,
        /// Whether the expected fg was the dark side (`true`) or
        /// light side (`false`) of the 0.5 midpoint.
        expected_fg_is_dark: bool,
        /// Region inspected.
        region: Rect,
    },
}

impl std::fmt::Display for TextVisibilityError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PngDecode(m) => write!(f, "text-visibility: PNG decode failed: {m}"),
            Self::UnsupportedFormat(m) => {
                write!(f, "text-visibility: unsupported PNG format: {m}")
            }
            Self::InvalidRegion {
                region,
                png_width,
                png_height,
            } => write!(
                f,
                "text-visibility: region {region:?} is empty or out of bounds \
                 for PNG {png_width}x{png_height}"
            ),
            Self::InsufficientForegroundPixels {
                actual_count,
                required_count,
                expected_fg_is_dark,
                region,
            } => {
                let side = if *expected_fg_is_dark {
                    "dark (L < 0.5)"
                } else {
                    "light (L >= 0.5)"
                };
                write!(
                    f,
                    "text-visibility: region {region:?} contains only \
                     {actual_count} pixels on the {side} side of the luminance \
                     midpoint; required ≥{required_count}. Either text did not \
                     render at the expected position, OR the rendered text \
                     blends into its background (contrast < ~1.1:1; see \
                     contrast helper)."
                )
            }
        }
    }
}

impl std::error::Error for TextVisibilityError {}

/// Assert that at least `min_pixel_count` of the expected foreground
/// shade (dark pixels if `expected_fg_is_dark`, light pixels
/// otherwise) appear within `region` of the rendered PNG.
///
/// Structural witness only — does NOT verify glyph identity. For
/// glyph-identity verification, use the existing whole-image PNG
/// golden harness ([`super::golden`]). This helper complements the
/// golden harness by asserting POSITION + PRESENCE.
///
/// See module docs for algorithm + `min_pixel_count` calibration
/// guidance.
pub fn assert_pixels_present_in_region(
    png_bytes: &[u8],
    region: Rect,
    expected_fg_is_dark: bool,
    min_pixel_count: usize,
) -> Result<(), TextVisibilityError> {
    let (width, height, pixels) = decode_png_rgba(png_bytes)?;
    let (x0, y0, x1, y1) = clamp_region(region, width, height)?;

    let row_bytes = (width as usize) * 4;
    let mut count = 0usize;
    for y in y0..y1 {
        let row_start = (y as usize) * row_bytes;
        for x in x0..x1 {
            let px = row_start + (x as usize) * 4;
            let r = pixels[px];
            let g = pixels[px + 1];
            let b = pixels[px + 2];
            let l = srgb_relative_luminance(r, g, b);
            let matches = if expected_fg_is_dark {
                l < 0.5
            } else {
                l >= 0.5
            };
            if matches {
                count += 1;
            }
        }
    }

    if count >= min_pixel_count {
        Ok(())
    } else {
        Err(TextVisibilityError::InsufficientForegroundPixels {
            actual_count: count,
            required_count: min_pixel_count,
            expected_fg_is_dark,
            region,
        })
    }
}

// ─── Internal helpers (duplicated from contrast.rs to keep the modules
//     independent + the gating clean — both are small, both gated by the
//     same __test-support feature, both decode the same way). ────────────

fn decode_png_rgba(png_bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), TextVisibilityError> {
    let decoder = png::Decoder::new(png_bytes);
    let mut reader = decoder
        .read_info()
        .map_err(|e| TextVisibilityError::PngDecode(e.to_string()))?;
    let info = reader.info().clone();
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let frame = reader
        .next_frame(&mut buf)
        .map_err(|e| TextVisibilityError::PngDecode(e.to_string()))?;
    buf.truncate(frame.buffer_size());
    let pixels = match (info.color_type, info.bit_depth) {
        (png::ColorType::Rgba, png::BitDepth::Eight) => buf,
        (png::ColorType::Rgb, png::BitDepth::Eight) => {
            let mut rgba = Vec::with_capacity(buf.len() / 3 * 4);
            for chunk in buf.chunks_exact(3) {
                rgba.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 0xFF]);
            }
            rgba
        }
        other => {
            return Err(TextVisibilityError::UnsupportedFormat(format!(
                "expected RGBA8 or RGB8; got {:?}/{:?}",
                other.0, other.1
            )));
        }
    };
    Ok((info.width, info.height, pixels))
}

fn clamp_region(
    region: Rect,
    png_width: u32,
    png_height: u32,
) -> Result<(u32, u32, u32, u32), TextVisibilityError> {
    let x0 = region.origin.x.floor().max(0.0) as u32;
    let y0 = region.origin.y.floor().max(0.0) as u32;
    let x1 =
        ((region.origin.x + region.size.width).ceil() as i64).clamp(0, png_width as i64) as u32;
    let y1 =
        ((region.origin.y + region.size.height).ceil() as i64).clamp(0, png_height as i64) as u32;
    if x0 >= png_width || y0 >= png_height || x1 <= x0 || y1 <= y0 {
        return Err(TextVisibilityError::InvalidRegion {
            region,
            png_width,
            png_height,
        });
    }
    Ok((x0, y0, x1, y1))
}

// ─── Unit tests ────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use openapp_geo::{Point, Size};

    fn full_region(w: u32, h: u32) -> Rect {
        Rect {
            origin: Point::new(0.0, 0.0),
            size: Size {
                width: w as f32,
                height: h as f32,
            },
        }
    }

    fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut buf, width, height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().expect("png header");
            writer.write_image_data(rgba).expect("png write");
        }
        buf
    }

    /// Build an 8x8 white PNG with `n` dark pixels in the top-left.
    fn png_with_n_dark_pixels(n: usize) -> Vec<u8> {
        let mut pixels = vec![0xFFu8; 8 * 8 * 4];
        // Set alpha
        for i in 0..(8 * 8) {
            pixels[i * 4 + 3] = 0xFF;
        }
        for i in 0..n {
            let px = i * 4;
            pixels[px] = 0x00;
            pixels[px + 1] = 0x00;
            pixels[px + 2] = 0x00;
        }
        encode_png(8, 8, &pixels)
    }

    #[test]
    fn ok_when_enough_dark_pixels_on_light_bg() {
        let png = png_with_n_dark_pixels(50);
        assert_pixels_present_in_region(
            &png,
            full_region(8, 8),
            /*expected_fg_is_dark*/ true,
            /*min_pixel_count*/ 30,
        )
        .expect("50 dark pixels >= 30 required");
    }

    #[test]
    fn err_when_too_few_dark_pixels_on_light_bg() {
        // 5 dark pixels, requirement 100 → should fail.
        let png = png_with_n_dark_pixels(5);
        let err = assert_pixels_present_in_region(&png, full_region(8, 8), true, 100)
            .expect_err("5 dark pixels < 100 required must fail");
        match err {
            TextVisibilityError::InsufficientForegroundPixels {
                actual_count,
                required_count,
                expected_fg_is_dark,
                ..
            } => {
                assert_eq!(actual_count, 5);
                assert_eq!(required_count, 100);
                assert!(expected_fg_is_dark);
            }
            other => panic!("expected InsufficientForegroundPixels; got {other:?}"),
        }
    }

    #[test]
    fn ok_when_enough_light_pixels_on_dark_bg() {
        // Inverse: all-dark PNG with N light pixels in top-left, assert
        // expected_fg_is_dark = false.
        let n = 40;
        let mut pixels = vec![0u8; 8 * 8 * 4];
        for i in 0..(8 * 8) {
            pixels[i * 4 + 3] = 0xFF;
        }
        for i in 0..n {
            let px = i * 4;
            pixels[px] = 0xFF;
            pixels[px + 1] = 0xFF;
            pixels[px + 2] = 0xFF;
        }
        let png = encode_png(8, 8, &pixels);
        assert_pixels_present_in_region(&png, full_region(8, 8), false, 30)
            .expect("40 light pixels >= 30 required");
    }

    #[test]
    fn err_when_blank_white_png_asked_for_dark_text() {
        // All-white PNG, asking for dark text → must fail.
        let mut pixels = vec![0xFFu8; 8 * 8 * 4];
        for i in 0..(8 * 8) {
            pixels[i * 4 + 3] = 0xFF;
        }
        let png = encode_png(8, 8, &pixels);
        let err = assert_pixels_present_in_region(&png, full_region(8, 8), true, 1)
            .expect_err("blank white PNG has 0 dark pixels");
        assert!(matches!(
            err,
            TextVisibilityError::InsufficientForegroundPixels {
                actual_count: 0,
                ..
            }
        ));
    }

    #[test]
    fn off_region_pixels_dont_count() {
        // 8x8 PNG. 50 dark pixels at top-left. Ask about the
        // bottom-right 2x2 region → should fail (region has only white
        // pixels there).
        let png = png_with_n_dark_pixels(50);
        let err = assert_pixels_present_in_region(
            &png,
            Rect {
                origin: Point::new(6.0, 6.0),
                size: Size {
                    width: 2.0,
                    height: 2.0,
                },
            },
            true,
            1,
        )
        .expect_err("bottom-right region has no dark pixels");
        assert!(matches!(
            err,
            TextVisibilityError::InsufficientForegroundPixels {
                actual_count: 0,
                ..
            }
        ));
    }

    #[test]
    fn out_of_bounds_region_returns_invalid_region() {
        let png = png_with_n_dark_pixels(0);
        let err = assert_pixels_present_in_region(
            &png,
            Rect {
                origin: Point::new(100.0, 100.0),
                size: Size {
                    width: 10.0,
                    height: 10.0,
                },
            },
            true,
            1,
        )
        .expect_err("region out of bounds");
        assert!(matches!(err, TextVisibilityError::InvalidRegion { .. }));
    }

    #[test]
    fn boundary_min_pixel_count_equal_to_actual_is_ok() {
        // Boundary: actual_count == required_count must be Ok (≥, not >).
        let png = png_with_n_dark_pixels(7);
        assert_pixels_present_in_region(&png, full_region(8, 8), true, 7)
            .expect("count >= required (boundary) must be Ok");
    }
}
