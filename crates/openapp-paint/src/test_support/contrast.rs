//! WCAG 2.1 relative-luminance + contrast-ratio helpers for
//! theme-contrast witnesses.
//!
//! # Why this helper exists
//!
//! A theme witness shaped like
//!
//! ```text
//! assert!(light_png_sha != dark_png_sha);  // pixels differ
//! ```
//!
//! passes as long as the two themes produce DIFFERENT pixels —
//! even if BOTH themes produce unreadable contrast — for example dark-grey
//! text on a dark-grey background in dark mode, while the light and dark
//! goldens still differ pixel-by-pixel.
//!
//! This module ships the WCAG 2.1 relative-luminance + contrast-ratio
//! primitives + a region-sampling helper so theme ship-gates can assert
//! ≥4.5:1 contrast (WCAG AA for normal text) instead of mere SHA
//! inequality.
//!
//! # WCAG 2.1 formulas (verbatim)
//!
//! Per <https://www.w3.org/TR/WCAG21/#dfn-relative-luminance>:
//!
//! ```text
//! For sRGB channels c ∈ {R, G, B} normalized to [0.0, 1.0]:
//!   c_lin = c / 12.92                                if c <= 0.04045
//!   c_lin = ((c + 0.055) / 1.055) ^ 2.4              otherwise
//!
//! Relative luminance L:
//!   L = 0.2126 * R_lin + 0.7152 * G_lin + 0.0722 * B_lin
//!
//! Contrast ratio between two luminances L1 (lighter) and L2 (darker):
//!   ratio = (L1 + 0.05) / (L2 + 0.05)
//! ```
//!
//! Result lies in `[1.0, 21.0]`. WCAG AA requires `>= 4.5:1` for normal
//! text; AAA requires `>= 7:1`.
//!
//! # Region sampling — 2-cluster histogram
//!
//! For a rendered text region, the dominant colors are typically the
//! background fill + the glyph fill. [`region_contrast_ratio`] decodes
//! the supplied PNG, scans pixels inside the region, partitions them
//! into two clusters via a simple luminance midpoint (the
//! `dark_pixels` vs `light_pixels` half-spaces), averages each cluster
//! independently, and returns the WCAG ratio between the two cluster
//! means. The cluster approach is robust to anti-aliasing pixels at
//! glyph edges (they average toward the midpoint and contribute
//! proportionally to both clusters, but the cluster mean still
//! reflects the dominant fg / bg pair).
//!
//! Trade-off: if the region contains MORE than two dominant colors
//! (e.g. a status line over a gradient background), the helper
//! collapses everything below the midpoint into one cluster + above
//! into the other. This is intentional — for ship-gate purposes we
//! want a single fg/bg pair contrast number; multi-color regions
//! should be sampled at finer granularity (sub-region rectangles).
//!
//! # Honesty caveat
//!
//! The 2-cluster split's "luminance midpoint" partitioner is a
//! deliberate simplification of full k-means. Full 2-cluster k-means
//! would be more robust on near-equal-luminance fg/bg pairs (precisely
//! the WCAG-fail case the helper is designed to catch!) — but in that
//! regime the contrast ratio is < 1.5:1 either way, so the WCAG ≥4.5:1
//! gate trips regardless of clusterer quality. The midpoint partitioner
//! is documented + tested below.

use crate::Color;
use openapp_geo::Rect;

/// Compute WCAG 2.1 relative luminance for an sRGB color (0..255
/// channels). See module docs for the formula.
///
/// # Examples
///
/// ```ignore
/// use openapp_paint::test_support::contrast::srgb_relative_luminance;
///
/// assert!((srgb_relative_luminance(0xFF, 0xFF, 0xFF) - 1.0).abs() < 1e-6);
/// assert!((srgb_relative_luminance(0x00, 0x00, 0x00) - 0.0).abs() < 1e-6);
/// ```
pub fn srgb_relative_luminance(r: u8, g: u8, b: u8) -> f64 {
    Color::rgb(r, g, b).luminance()
}

/// Compute WCAG 2.1 contrast ratio between two sRGB colors. Returns a
/// ratio in `[1.0, 21.0]`. WCAG AA requires `>= 4.5` for normal text;
/// AAA requires `>= 7`.
///
/// Alpha is ignored — the contrast contract is between fully composited
/// fg + bg colors. Callers that need alpha-composited contrast must
/// composite the colors against their backdrop before calling.
pub fn contrast_ratio(fg: Color, bg: Color) -> f64 {
    fg.contrast_against(bg)
}

/// Error returned by [`region_contrast_ratio`] when the PNG cannot be
/// decoded or the region is invalid.
#[derive(Debug)]
pub enum ContrastError {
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
    /// Region contains zero pixels in one of the luminance clusters.
    /// Common for solid-color regions where contrast is trivially 1.0;
    /// callers can match this to short-circuit.
    SingleClusterRegion {
        /// The single cluster's mean luminance (0.0..1.0).
        mean_luminance: f64,
    },
}

impl std::fmt::Display for ContrastError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PngDecode(m) => write!(f, "contrast: PNG decode failed: {m}"),
            Self::UnsupportedFormat(m) => write!(f, "contrast: unsupported PNG format: {m}"),
            Self::InvalidRegion {
                region,
                png_width,
                png_height,
            } => write!(
                f,
                "contrast: region {region:?} is empty or out of bounds for \
                 PNG {png_width}x{png_height}"
            ),
            Self::SingleClusterRegion { mean_luminance } => write!(
                f,
                "contrast: region contains a single luminance cluster (mean L = \
                 {mean_luminance:.3}); contrast ratio is trivially 1.0 — region \
                 likely has no text rendered"
            ),
        }
    }
}

impl std::error::Error for ContrastError {}

/// Sample dominant fg + bg colors from a rendered PNG region using a
/// 2-cluster luminance-midpoint histogram, and return the WCAG 2.1
/// contrast ratio between the two cluster means.
///
/// # Algorithm
///
/// 1. Decode the PNG to RGBA8 pixels.
/// 2. For each pixel in `region`, compute its sRGB relative luminance.
/// 3. Split pixels into two clusters at the midpoint between the
///    region's min + max luminance.
/// 4. Compute the per-channel mean RGB of each cluster.
/// 5. Return the WCAG contrast ratio between the two cluster means.
///
/// # Returns
///
/// - `Ok(ratio)` — contrast ratio in `[1.0, 21.0]`.
/// - `Err(ContrastError::SingleClusterRegion { .. })` — the region's
///   pixels all fall on one side of the midpoint (e.g. a solid-color
///   region with no text rendered, or a region with sub-threshold
///   anti-aliasing only). Callers asserting "contrast must be ≥4.5"
///   should typically treat this as a failure (no text visible → no
///   contrast to assert) and pair the contrast check with a
///   [`text_visibility`] assertion.
/// - `Err(ContrastError::InvalidRegion { .. })` — region is empty or
///   out of bounds.
/// - `Err(ContrastError::PngDecode(..))` / `UnsupportedFormat(..)` —
///   PNG bytes are not RGBA8/RGB8.
///
/// [`text_visibility`]: super::text_visibility
pub fn region_contrast_ratio(png_bytes: &[u8], region: Rect) -> Result<f64, ContrastError> {
    let (width, height, pixels) = decode_png_rgba(png_bytes)?;
    let (x0, y0, x1, y1) = clamp_region(region, width, height)?;
    if x1 <= x0 || y1 <= y0 {
        return Err(ContrastError::InvalidRegion {
            region,
            png_width: width,
            png_height: height,
        });
    }

    // Pass 1 — compute per-pixel luminance, track min + max.
    let row_bytes = (width as usize) * 4;
    let mut luminances: Vec<f64> = Vec::with_capacity(((x1 - x0) * (y1 - y0)) as usize);
    let mut rgbs: Vec<(u8, u8, u8)> = Vec::with_capacity(luminances.capacity());
    let mut l_min = f64::INFINITY;
    let mut l_max = f64::NEG_INFINITY;
    for y in y0..y1 {
        let row_start = (y as usize) * row_bytes;
        for x in x0..x1 {
            let px = row_start + (x as usize) * 4;
            let r = pixels[px];
            let g = pixels[px + 1];
            let b = pixels[px + 2];
            let l = srgb_relative_luminance(r, g, b);
            l_min = l_min.min(l);
            l_max = l_max.max(l);
            luminances.push(l);
            rgbs.push((r, g, b));
        }
    }

    // Single-cluster early exit: if min ≈ max the region is uniform.
    let l_span = l_max - l_min;
    if l_span < 1e-6 {
        return Err(ContrastError::SingleClusterRegion {
            mean_luminance: (l_min + l_max) * 0.5,
        });
    }

    // Pass 2 — cluster by midpoint, accumulate per-channel sums.
    let midpoint = (l_min + l_max) * 0.5;
    let mut dark_sum = (0u64, 0u64, 0u64, 0u64); // r, g, b, count
    let mut light_sum = (0u64, 0u64, 0u64, 0u64);
    for (i, &l) in luminances.iter().enumerate() {
        let (r, g, b) = rgbs[i];
        if l < midpoint {
            dark_sum.0 += r as u64;
            dark_sum.1 += g as u64;
            dark_sum.2 += b as u64;
            dark_sum.3 += 1;
        } else {
            light_sum.0 += r as u64;
            light_sum.1 += g as u64;
            light_sum.2 += b as u64;
            light_sum.3 += 1;
        }
    }

    // If either cluster is empty, region is single-cluster.
    if dark_sum.3 == 0 || light_sum.3 == 0 {
        let nonempty = if dark_sum.3 == 0 { light_sum } else { dark_sum };
        let mean_l = srgb_relative_luminance(
            (nonempty.0 / nonempty.3) as u8,
            (nonempty.1 / nonempty.3) as u8,
            (nonempty.2 / nonempty.3) as u8,
        );
        return Err(ContrastError::SingleClusterRegion {
            mean_luminance: mean_l,
        });
    }

    let dark_color = Color::rgb(
        (dark_sum.0 / dark_sum.3) as u8,
        (dark_sum.1 / dark_sum.3) as u8,
        (dark_sum.2 / dark_sum.3) as u8,
    );
    let light_color = Color::rgb(
        (light_sum.0 / light_sum.3) as u8,
        (light_sum.1 / light_sum.3) as u8,
        (light_sum.2 / light_sum.3) as u8,
    );

    Ok(contrast_ratio(dark_color, light_color))
}

// ─── Internal helpers ──────────────────────────────────────────────────────

fn decode_png_rgba(png_bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), ContrastError> {
    let decoder = png::Decoder::new(png_bytes);
    let mut reader = decoder
        .read_info()
        .map_err(|e| ContrastError::PngDecode(e.to_string()))?;
    let info = reader.info().clone();
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let frame = reader
        .next_frame(&mut buf)
        .map_err(|e| ContrastError::PngDecode(e.to_string()))?;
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
            return Err(ContrastError::UnsupportedFormat(format!(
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
) -> Result<(u32, u32, u32, u32), ContrastError> {
    let x0 = region.origin.x.floor().max(0.0) as u32;
    let y0 = region.origin.y.floor().max(0.0) as u32;
    let x1 =
        ((region.origin.x + region.size.width).ceil() as i64).clamp(0, png_width as i64) as u32;
    let y1 =
        ((region.origin.y + region.size.height).ceil() as i64).clamp(0, png_height as i64) as u32;
    if x0 >= png_width || y0 >= png_height || x1 <= x0 || y1 <= y0 {
        return Err(ContrastError::InvalidRegion {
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

    // WCAG 2.1 reference values:
    //   white (#FFFFFF) L = 1.0
    //   black (#000000) L = 0.0
    //   contrast(white, black) = (1.0 + 0.05) / (0.0 + 0.05) = 21.0

    #[test]
    fn luminance_pure_white_is_one() {
        assert!((srgb_relative_luminance(0xFF, 0xFF, 0xFF) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn luminance_pure_black_is_zero() {
        assert!(srgb_relative_luminance(0, 0, 0).abs() < 1e-9);
    }

    #[test]
    fn contrast_white_on_black_is_twenty_one() {
        let ratio = contrast_ratio(Color::rgb(0xFF, 0xFF, 0xFF), Color::rgb(0, 0, 0));
        assert!(
            (ratio - 21.0).abs() < 1e-6,
            "white-on-black must be exactly 21.0; got {ratio}"
        );
    }

    #[test]
    fn contrast_black_on_white_is_twenty_one() {
        // Ratio is symmetric — order does not matter.
        let ratio = contrast_ratio(Color::rgb(0, 0, 0), Color::rgb(0xFF, 0xFF, 0xFF));
        assert!((ratio - 21.0).abs() < 1e-6);
    }

    #[test]
    fn contrast_same_color_is_one() {
        let c = Color::rgb(0x80, 0x80, 0x80);
        let ratio = contrast_ratio(c, c);
        assert!(
            (ratio - 1.0).abs() < 1e-9,
            "identical colors must yield exactly 1.0; got {ratio}"
        );
    }

    // WCAG 2.1 example pair: #777777 on #FFFFFF — documented to be at
    // exactly the WCAG AA boundary (4.48:1, just below AA). We assert
    // the ratio falls in [4.4, 4.6] — exercising the sRGB-gamma branch
    // of the linearize step. Reference: WebAIM contrast calculator.
    #[test]
    fn contrast_mid_grey_on_white_near_wcag_aa_boundary() {
        let ratio = contrast_ratio(Color::rgb(0x77, 0x77, 0x77), Color::rgb(0xFF, 0xFF, 0xFF));
        assert!(
            (4.4..=4.6).contains(&ratio),
            "WCAG reference #777777 on #FFFFFF ratio expected ~4.48; got {ratio}"
        );
    }

    // User-found bug shape: macOS DevTools dark-on-dark text. Background
    // `#1E1E1E` (Theme::dark().background) with hypothetical mid-grey
    // text `#3A3A3C` should produce a contrast ratio FAR below 4.5,
    // demonstrating the helper would catch the user-found defect class.
    #[test]
    fn contrast_dark_grey_text_on_dark_grey_bg_fails_wcag_aa() {
        // openapp-style palette NEUTRAL_BACKDROP_DARK = #1E1E1E
        // openapp-style palette SECONDARY_FILL_DARK = #3A3A3C
        // Both grey; user-found "barely readable" defect class.
        let bg = Color::rgb(0x1E, 0x1E, 0x1E);
        let fg = Color::rgb(0x3A, 0x3A, 0x3C);
        let ratio = contrast_ratio(fg, bg);
        assert!(
            ratio < 4.5,
            "dark-on-dark grey pair must FAIL WCAG AA; got {ratio:.2} (≥4.5)"
        );
    }

    #[test]
    fn region_contrast_synthetic_white_on_black_returns_twenty_one() {
        // Synthesize a 4x4 RGBA8 PNG: half white, half black.
        let mut pixels = Vec::new();
        for y in 0..4 {
            for _x in 0..4 {
                let v = if y < 2 { 0xFF } else { 0x00 };
                pixels.extend_from_slice(&[v, v, v, 0xFF]);
            }
        }
        let png_bytes = encode_test_png(4, 4, &pixels);
        let ratio = region_contrast_ratio(
            &png_bytes,
            Rect {
                origin: Point::new(0.0, 0.0),
                size: Size {
                    width: 4.0,
                    height: 4.0,
                },
            },
        )
        .expect("two-cluster region must yield Ok");
        assert!(
            (ratio - 21.0).abs() < 0.5,
            "synthetic white-on-black PNG should yield ~21; got {ratio}"
        );
    }

    #[test]
    fn region_contrast_solid_region_returns_single_cluster_error() {
        let mut pixels = Vec::new();
        for _ in 0..(4 * 4) {
            pixels.extend_from_slice(&[0x80, 0x80, 0x80, 0xFF]);
        }
        let png_bytes = encode_test_png(4, 4, &pixels);
        let err = region_contrast_ratio(
            &png_bytes,
            Rect {
                origin: Point::new(0.0, 0.0),
                size: Size {
                    width: 4.0,
                    height: 4.0,
                },
            },
        )
        .expect_err("solid-color region must yield SingleClusterRegion error");
        assert!(matches!(err, ContrastError::SingleClusterRegion { .. }));
    }

    #[test]
    fn region_contrast_out_of_bounds_returns_invalid_region() {
        let mut pixels = Vec::new();
        for _ in 0..(4 * 4) {
            pixels.extend_from_slice(&[0x80, 0x80, 0x80, 0xFF]);
        }
        let png_bytes = encode_test_png(4, 4, &pixels);
        let err = region_contrast_ratio(
            &png_bytes,
            Rect {
                origin: Point::new(100.0, 100.0),
                size: Size {
                    width: 10.0,
                    height: 10.0,
                },
            },
        )
        .expect_err("out-of-bounds region must yield InvalidRegion error");
        assert!(matches!(err, ContrastError::InvalidRegion { .. }));
    }

    /// Test helper — encode an RGBA8 pixel buffer as a PNG byte stream.
    fn encode_test_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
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
}
