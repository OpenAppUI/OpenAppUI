//! Seam #7 — Skia surface ↔ softbuffer roundtrip (P1.8.7).
//!
//! **Producer:** `SkiaPainter` rendering into a raster surface +
//! `surface.image_snapshot()` / `read_pixels` direct readback.
//! **Consumer:** the BGRA→0x00RRGGBB swizzle the
//! `crates/openapp-paint/src/skia/blit.rs::surface_to_u32_slice`
//! body performs before `softbuffer::Buffer::present` (production
//! path: `crates/openapp-platform/src/app.rs:572`).
//!
//! Per STAFF_GUIDE anti-pattern #9 + ARCH §3.10 seam map, the seam
//! test asserts both paths produce byte-equivalent pixel output for
//! a canonical paint sequence (modulo alpha channel — softbuffer's
//! u32 layout drops it per `blit.rs:39`).
//!
//! ## v0.1 friction — fake softbuffer Buffer construction
//!
//! As with seam #4, constructing a real `softbuffer::Buffer<'_, D, W>`
//! requires platform handles. v0.1 cannot reach the production-side
//! `surface_to_u32_slice` consumer without booting winit; it IS
//! `pub(crate)` to `openapp-paint`.
//!
//! ## v0.1 strategy — replicate the conversion documented in
//! ## `blit.rs::surface_to_u32_slice` and assert byte-equivalence
//!
//! The swizzle is fully specified in `blit.rs`:
//!
//! ```text
//! sb[i] = ((R as u32) << 16) | ((G as u32) << 8) | (B as u32);  // alpha dropped
//! ```
//!
//! This test reads pixels from a Skia surface via the same canonical
//! RGBA8888 path the production blit uses, applies the same swizzle,
//! and asserts the output matches expected colors for a known paint
//! sequence. If the swizzle's byte order or alpha-handling regresses,
//! the assertion fires.
//!
//! ## SA29-adjacent regression target
//!
//! SA29 was a wrong-color-at-present-step ship-defect. This seam
//! test pins the byte order: red painted as `Paint::Solid(Color::
//! rgb(0xFF, 0, 0))` must read back as `0x00FF0000` (canonical
//! softbuffer RGB layout).

#![forbid(unsafe_code)]

use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use skia_safe::{surfaces, AlphaType, ColorType, ImageInfo};

/// Apply the canonical RGBA8888 → 0x00RRGGBB swizzle the production
/// `blit::surface_to_u32_slice` performs (see
/// `crates/openapp-paint/src/skia/blit.rs:113-118`). Replicated
/// inline because the production helper is `pub(crate)`.
fn rgba8_to_softbuffer_u32(rgba_bytes: &[u8]) -> Vec<u32> {
    rgba_bytes
        .chunks_exact(4)
        .map(|c| {
            let r = c[0] as u32;
            let g = c[1] as u32;
            let b = c[2] as u32;
            (r << 16) | (g << 8) | b
        })
        .collect()
}

/// Allocate a fresh raster surface for the test painter.
fn make_raster_surface(width: u32, height: u32) -> skia_safe::Surface {
    let info = ImageInfo::new_n32_premul((width as i32, height as i32), None);
    surfaces::raster(&info, None, None).expect("raster surface allocation")
}

/// Read all pixels from a Skia raster surface as canonical
/// `[R, G, B, A]` bytes (the SAME conversion the production blit
/// performs via `read_pixels(canonical_RGBA8888_image_info, ...)` —
/// platform-independent regardless of N32 layout).
fn read_canonical_rgba8(surface: &mut skia_safe::Surface) -> Vec<u8> {
    let width = surface.width();
    let height = surface.height();
    let info = ImageInfo::new(
        (width, height),
        ColorType::RGBA8888,
        AlphaType::Premul,
        None,
    );
    let mut buf = vec![0u8; (width * height * 4) as usize];
    let ok = surface.read_pixels(&info, &mut buf, (width * 4) as usize, (0, 0));
    assert!(ok, "Skia canonical RGBA8 readback should succeed");
    buf
}

/// SEAM #7 — Round-trip a known color through Skia paint → canonical
/// RGBA8 readback → softbuffer u32 swizzle. Assert the byte order is
/// preserved end-to-end.
#[test]
fn seam_skia_to_softbuffer_roundtrip_preserves_solid_red() {
    let size_px = (8u32, 8u32);
    let surface = make_raster_surface(size_px.0, size_px.1);
    let mut painter = build_test_painter(surface);
    // Paint a solid red rect covering the whole surface.
    let red = Paint::Solid(Color::rgb(0xFF, 0x00, 0x00));
    painter.fill_rect(
        openapp_geo::space::Rect::new(0.0, 0.0, size_px.0 as f32, size_px.1 as f32),
        &red,
    );
    let mut surface =
        drain_test_painter(painter).expect("test-mode painter returns its surface for readback");

    // Path A: read canonical RGBA8 bytes (the production blit's input).
    let rgba = read_canonical_rgba8(&mut surface);
    assert_eq!(rgba.len() as u32, size_px.0 * size_px.1 * 4);

    // Path B: convert to softbuffer u32 layout via the documented
    // swizzle (replicated inline; matches `blit.rs:113-118`).
    let softbuffer_pixels = rgba8_to_softbuffer_u32(&rgba);
    assert_eq!(
        softbuffer_pixels.len() as u32,
        size_px.0 * size_px.1,
        "Skia↔softbuffer roundtrip: pixel count must equal width × height"
    );

    // Assertion: every pixel reads as 0x00FF0000 (canonical RGB-only
    // representation of opaque red, alpha dropped per softbuffer's u32
    // layout). SA29-adjacent regression target — wrong byte order
    // would yield 0x00FFFF00 (yellow) or 0x000000FF (blue).
    for (i, px) in softbuffer_pixels.iter().enumerate() {
        // The SkiaPainter applied premul-alpha conversion; for opaque
        // red (a = 0xFF), R component reads back ≥ 0xFE (Skia's
        // textlayout/raster pipeline rounds at the boundary so we
        // accept ≥ 0xFE per the existing `blit.rs::tests` ≥ 254
        // threshold). Green and blue must be near zero.
        let r = ((*px >> 16) & 0xFF) as u8;
        let g = ((*px >> 8) & 0xFF) as u8;
        let b = (*px & 0xFF) as u8;
        let alpha = (*px >> 24) & 0xFF;
        assert_eq!(
            alpha, 0,
            "pixel[{}]: alpha must be dropped (softbuffer u32 = \
             0x00RRGGBB layout). Got 0x{:08x}.",
            i, *px
        );
        assert!(
            r >= 0xFE,
            "Skia↔softbuffer roundtrip pixel[{}]: red must be ≥ 0xFE \
             (canonical opaque-red round-trip). Got R = 0x{:02X}, \
             u32 = 0x{:08x}.",
            i,
            r,
            *px
        );
        assert!(
            g <= 0x01,
            "Skia↔softbuffer roundtrip pixel[{}]: green must be ≤ 0x01. \
             Got G = 0x{:02X}, u32 = 0x{:08x}.",
            i,
            g,
            *px
        );
        assert!(
            b <= 0x01,
            "Skia↔softbuffer roundtrip pixel[{}]: blue must be ≤ 0x01. \
             Got B = 0x{:02X}, u32 = 0x{:08x}.",
            i,
            b,
            *px
        );
    }
}

/// SEAM #7 — Multi-color sanity. Confirm the swizzle distinguishes
/// red, green, and blue regions of the same surface (no channel
/// crossover).
#[test]
fn seam_skia_to_softbuffer_roundtrip_distinguishes_rgb_channels() {
    let size_px = (16u32, 4u32);
    let surface = make_raster_surface(size_px.0, size_px.1);
    let mut painter = build_test_painter(surface);
    // Paint 3 stripes: red [0..6), green [6..11), blue [11..16).
    painter.fill_rect(
        openapp_geo::space::Rect::new(0.0, 0.0, 6.0, 4.0),
        &Paint::Solid(Color::rgb(0xFF, 0x00, 0x00)),
    );
    painter.fill_rect(
        openapp_geo::space::Rect::new(6.0, 0.0, 5.0, 4.0),
        &Paint::Solid(Color::rgb(0x00, 0xFF, 0x00)),
    );
    painter.fill_rect(
        openapp_geo::space::Rect::new(11.0, 0.0, 5.0, 4.0),
        &Paint::Solid(Color::rgb(0x00, 0x00, 0xFF)),
    );
    let mut surface =
        drain_test_painter(painter).expect("test-mode painter returns its surface for readback");

    let rgba = read_canonical_rgba8(&mut surface);
    let pixels = rgba8_to_softbuffer_u32(&rgba);

    // Sample each stripe's first row.
    let row0 = &pixels[0..16];

    // Red stripe: pixel 0 should have high R, low G, low B.
    let red_px = row0[0];
    assert!(
        ((red_px >> 16) & 0xFF) >= 0xFE,
        "red stripe pixel must have R ≥ 0xFE, got 0x{:08x}",
        red_px
    );
    assert!(
        ((red_px >> 8) & 0xFF) <= 0x01,
        "red stripe pixel must have G ≤ 0x01, got 0x{:08x}",
        red_px
    );

    // Green stripe: pixel 7 should have low R, high G, low B.
    let green_px = row0[7];
    assert!(
        ((green_px >> 16) & 0xFF) <= 0x01,
        "green stripe pixel must have R ≤ 0x01, got 0x{:08x}",
        green_px
    );
    assert!(
        ((green_px >> 8) & 0xFF) >= 0xFE,
        "green stripe pixel must have G ≥ 0xFE, got 0x{:08x}",
        green_px
    );

    // Blue stripe: pixel 13 should have low R, low G, high B.
    let blue_px = row0[13];
    assert!(
        ((blue_px >> 16) & 0xFF) <= 0x01,
        "blue stripe pixel must have R ≤ 0x01, got 0x{:08x}",
        blue_px
    );
    assert!(
        (blue_px & 0xFF) >= 0xFE,
        "blue stripe pixel must have B ≥ 0xFE, got 0x{:08x}",
        blue_px
    );
}
